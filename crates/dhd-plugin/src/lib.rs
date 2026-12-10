//! The Lua plugin host.
//!
//! Plugins are Lua 5.4 files in one folder. While a plugin loads it registers
//! commands and previewers through the global `dhd` table. Later the front end
//! asks the host to run one of them and gets plain data back: a list of
//! [`Effect`]s from a command, a [`Custom`] preview from a previewer. Plugins
//! never touch the UI.
//!
//! Lua lives on a thread of its own. [`Host`] is a cheap handle to it whose
//! calls block until Lua answers, so the front end makes them off its UI
//! thread.
//!
//! A plugin can also leave a program running (`dhd.job`) and be handed what
//! it prints as it comes. News of those is not an answer to anything the
//! front end asked, so it is collected instead, with [`Host::updates`].

mod api;
mod exec;
mod jobs;

pub use jobs::{AT_ONCE, JobKey, Update};

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use mlua::thread::ThreadStatus;
use mlua::{Function, HookTriggers, Lua, Table, Thread, Value, VmState};

/// How long one plugin may take to load.
const LOAD_LIMIT: Duration = Duration::from_secs(2);
/// How long one command may run.
const COMMAND_LIMIT: Duration = Duration::from_secs(10);
/// How long the handlers of one event may take between them.
const EVENT_LIMIT: Duration = Duration::from_secs(2);
/// The things plugins can be told about with `dhd.on`.
///
/// - `cd`: the folder in front changed.
/// - `hover`: the cursor is on another entry.
/// - `open`: a file was opened; `ctx.opened` is the file, `ctx.with` the
///   application's name when one was chosen.
/// - `done`: a file operation finished; `ctx.message` is what the status bar
///   says of it and `ctx.failed` whether anything went wrong.
pub const EVENTS: &[&str] = &["cd", "hover", "open", "done", "refresh"];
/// How long one preview may take.
const PREVIEW_LIMIT: Duration = Duration::from_secs(3);
/// How long a job's function may take over one line, or over the end.
const JOB_LIMIT: Duration = Duration::from_secs(2);
/// How often what running jobs have printed is collected.
const JOB_POLL: Duration = Duration::from_millis(30);
/// How many lines of one job are handed over before the others, and
/// whatever the front end is asking for, get a turn.
const JOB_BATCH: usize = 256;
/// How many jobs that have ended go on answering their keys, the newest
/// ones. The front end keeps what as many had to say.
pub const KEPT: usize = 12;

/// What a command is told about the window it was run from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Context {
    /// The folder being shown.
    pub cwd: PathBuf,
    /// The entry under the cursor.
    pub hovered: Option<PathBuf>,
    /// The marked entries, or the hovered one when nothing is marked.
    pub selected: Vec<PathBuf>,
    pub show_hidden: bool,
    /// What else there is to say, for an event: each becomes a field of the
    /// table the handler is given.
    pub detail: Vec<(&'static str, Detail)>,
}

/// One more thing a handler is told about an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Detail {
    Text(String),
    Path(PathBuf),
    Flag(bool),
}

/// Something a command asked the file manager to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// `dhd.notify(text)`: show a message in the status bar.
    Notify(String),
    /// `dhd.error(text)`: show an error in the status bar.
    Error(String),
    /// `dhd.cd(path)`: show this folder.
    GoTo(PathBuf),
    /// `dhd.reveal(path)`: show the folder this is in, with the cursor on it.
    Reveal(PathBuf),
    /// `dhd.open(path)`: open with the default application.
    Open(PathBuf),
    /// `dhd.run(name)`: run a built-in action, such as `refresh`.
    Run(String),
    /// `dhd.clipboard(text)`: put text on the clipboard.
    Clipboard(String),
    /// `dhd.mark(paths)`: mark these entries of the folder being shown, and
    /// no others.
    Mark(Vec<PathBuf>),
    /// `dhd.segment(name, text)`: show text in the status bar under this
    /// name until it is changed, or with no text, take it away.
    Segment { name: String, text: Option<String> },
    /// `dhd.tag(name, tags)`: show a few letters beside these entries
    /// wherever they are listed, in place of all that was shown under
    /// this name before. With none, take them away.
    Tags {
        name: String,
        tags: Vec<(PathBuf, String)>,
    },
    /// `dhd.prompt { title, default, run }`: ask for a line of text. What is
    /// typed goes back through [`Host::answer`] under this number.
    Prompt {
        id: u64,
        title: String,
        default: String,
    },
    /// `dhd.pick { title, items, run }`: ask for one of a list. The position
    /// of the one chosen goes back through [`Host::answer`].
    Pick {
        id: u64,
        title: String,
        items: Vec<Choice>,
    },
    /// `dhd.show(job)`: put what this job has had to say on show.
    ShowJob(u64),
}

/// A folder a plugin added to the sidebar with `dhd.place`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub path: PathBuf,
    /// The heading it goes under in the sidebar. Without one it joins the
    /// user's own places at the top.
    pub group: Option<String>,
}

/// One row of a list shown with `dhd.pick`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    /// Shown dimmed beside the label.
    pub detail: String,
}

/// What the user gave a question a command asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The text typed at a `dhd.prompt`.
    Text(String),
    /// The position of the row chosen at a `dhd.pick`.
    Choice(usize),
    /// The question was put away unanswered.
    Cancelled,
}

/// A command a plugin registered with `dhd.command`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub name: String,
    /// What the command palette shows.
    pub title: String,
    /// The key the plugin would like, if the user has not bound one.
    pub key: Option<String>,
    /// The plugin it came from.
    pub plugin: String,
    /// Whether the right-click menu of a file or folder offers it.
    pub menu: InMenu,
}

/// Where a command is offered in the menu of a file or folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum InMenu {
    /// Not at all: it is run from its key or the command palette.
    #[default]
    Never,
    /// On anything.
    Always,
    /// On files whose names end like this: lower-case endings without the
    /// dot, such as `md` or `tar.zst`.
    Endings(Vec<String>),
}

impl InMenu {
    /// Whether the menu of something of this name offers the command.
    pub fn offers(&self, name: &str, is_dir: bool) -> bool {
        match self {
            InMenu::Never => false,
            InMenu::Always => true,
            InMenu::Endings(endings) => {
                let name = name.to_lowercase();
                !is_dir
                    && endings
                        .iter()
                        .any(|ending| name.ends_with(&format!(".{ending}")))
            }
        }
    }
}

/// A previewer a plugin registered with `dhd.previewer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Previewer {
    pub name: String,
    pub plugin: String,
    /// Lower-case endings without the dot, such as `md` or `tar.zst`.
    extensions: Vec<String>,
    /// Whole file names, such as `Makefile`.
    names: Vec<String>,
}

impl Previewer {
    fn wants(&self, file_name: &str) -> bool {
        let lower = file_name.to_lowercase();
        self.names.iter().any(|name| name == file_name)
            || self.extensions.iter().any(|extension| {
                lower
                    .strip_suffix(extension.as_str())
                    .is_some_and(|rest| rest.ends_with('.') && rest.len() > 1)
            })
    }
}

/// What a previewer made of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Custom {
    /// Text to show. `syntax` names a kind of file to colour it as, by
    /// extension (`json`, `md`).
    Text {
        text: String,
        syntax: Option<String>,
    },
    /// A picture file to show in place of the file itself.
    Picture(PathBuf),
    /// A plain note, shown the way "Binary file" is.
    Message(String),
}

#[derive(Debug, Default)]
struct Registry {
    commands: Vec<Command>,
    previewers: Vec<Previewer>,
    /// The events some plugin listens for.
    events: Vec<String>,
    places: Vec<Place>,
    errors: Vec<String>,
}

enum Request {
    Run {
        command: String,
        context: Context,
        reply: mpsc::Sender<Result<Vec<Effect>, String>>,
    },
    Preview {
        previewer: usize,
        path: PathBuf,
        reply: mpsc::Sender<Result<Option<Custom>, String>>,
    },
    Answer {
        id: u64,
        answer: Answer,
        context: Context,
        reply: mpsc::Sender<Result<Vec<Effect>, String>>,
    },
    Emit {
        event: String,
        context: Context,
        reply: mpsc::Sender<Result<Vec<Effect>, String>>,
    },
    Press {
        job: u64,
        key: usize,
        context: Context,
        reply: mpsc::Sender<Result<Vec<Effect>, String>>,
    },
}

/// A handle to the loaded plugins. Cloning is cheap; Lua stops when the last
/// handle is dropped, and so does every program the plugins had running.
#[derive(Clone, Default)]
pub struct Host {
    requests: Option<mpsc::Sender<Request>>,
    registry: Arc<Registry>,
    hold: Arc<Hold>,
}

/// What only the handles have: when the last of them goes, nobody is left
/// to hear from the programs the plugins started, and they are stopped.
#[derive(Default)]
struct Hold(Arc<jobs::Shared>);

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.kill_all();
    }
}

impl fmt::Debug for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Host")
            .field("registry", &self.registry)
            .finish_non_exhaustive()
    }
}

impl Host {
    /// Loads every plugin in `dir`: each `name.lua`, and each `name/init.lua`,
    /// in name order. A plugin that fails is reported in [`Host::errors`] and
    /// the rest still load. `reserved` are names commands may not take.
    ///
    /// Without plugins there is no Lua and no thread.
    pub fn start(dir: &Path, reserved: &[&str]) -> Self {
        let files = plugin_files(dir);
        if files.is_empty() {
            return Self::default();
        }

        let (requests, inbox) = mpsc::channel();
        let (ready, loaded) = mpsc::channel();
        let dir = dir.to_path_buf();
        let reserved: Vec<String> = reserved.iter().map(|name| name.to_string()).collect();
        let shared = Arc::new(jobs::Shared::default());
        let spawned = thread::Builder::new().name("dhd-plugins".into()).spawn({
            let shared = shared.clone();
            move || serve(&dir, &files, reserved, &ready, &inbox, &shared)
        });

        let registry = match spawned {
            Ok(_) => loaded.recv().unwrap_or_else(|_| Registry {
                errors: vec!["plugins: Lua stopped while loading".into()],
                ..Registry::default()
            }),
            Err(error) => Registry {
                errors: vec![format!("plugins: could not start Lua: {error}")],
                ..Registry::default()
            },
        };
        Self {
            requests: Some(requests),
            registry: Arc::new(registry),
            hold: Arc::new(Hold(shared)),
        }
    }

    /// News of the programs plugins have running since this was last
    /// asked, in the order it happened. Does not block.
    pub fn updates(&self) -> Vec<Update> {
        self.hold.0.updates()
    }

    /// Asks a program a plugin started to stop. It is killed a little
    /// later if it has not. Does not block: how it ended comes with the
    /// [`Host::updates`].
    pub fn stop(&self, job: u64) {
        self.hold.0.stop(job);
    }

    /// Runs what a job gave one of its keys to, by the key's place in
    /// [`Update::Started`], and returns what it asks for. Blocks.
    pub fn press(&self, job: u64, key: usize, context: Context) -> Result<Vec<Effect>, String> {
        let (reply, result) = mpsc::channel();
        self.ask(
            Request::Press {
                job,
                key,
                context,
                reply,
            },
            &result,
        )
    }

    pub fn commands(&self) -> &[Command] {
        &self.registry.commands
    }

    pub fn previewers(&self) -> &[Previewer] {
        &self.registry.previewers
    }

    /// What went wrong while loading, one line per problem.
    pub fn errors(&self) -> &[String] {
        &self.registry.errors
    }

    /// The folders plugins added to the sidebar.
    pub fn places(&self) -> &[Place] {
        &self.registry.places
    }

    /// Whether any plugin wants to hear of this event, so the front end can
    /// skip the trip to Lua when none does.
    pub fn listens(&self, event: &str) -> bool {
        self.registry.events.iter().any(|known| known == event)
    }

    /// Tells the plugins that listen for it that something happened, and
    /// returns what they ask for. A handler that fails is reported as an
    /// [`Effect::Error`] and the rest still run. Blocks.
    pub fn emit(&self, event: &str, context: Context) -> Result<Vec<Effect>, String> {
        let (reply, result) = mpsc::channel();
        self.ask(
            Request::Emit {
                event: event.to_string(),
                context,
                reply,
            },
            &result,
        )
    }

    /// The previewer that wants this file, if any. The first one registered
    /// wins.
    pub fn previewer_for(&self, path: &Path) -> Option<usize> {
        let name = path.file_name()?.to_string_lossy();
        self.registry
            .previewers
            .iter()
            .position(|previewer| previewer.wants(&name))
    }

    /// Runs a command and returns what it asked for. Blocks until it is done.
    pub fn run(&self, command: &str, context: Context) -> Result<Vec<Effect>, String> {
        let (reply, answer) = mpsc::channel();
        self.ask(
            Request::Run {
                command: command.to_string(),
                context,
                reply,
            },
            &answer,
        )
    }

    /// Gives a command the answer to the question it asked with
    /// `dhd.prompt` or `dhd.pick`, and returns what it asks for next. Blocks.
    pub fn answer(&self, id: u64, answer: Answer, context: Context) -> Result<Vec<Effect>, String> {
        let (reply, result) = mpsc::channel();
        self.ask(
            Request::Answer {
                id,
                answer,
                context,
                reply,
            },
            &result,
        )
    }

    /// Asks a previewer (from [`Host::previewer_for`]) about a file. `None`
    /// means it declined and the built-in preview should be used. Blocks.
    pub fn preview(&self, previewer: usize, path: &Path) -> Result<Option<Custom>, String> {
        let (reply, answer) = mpsc::channel();
        self.ask(
            Request::Preview {
                previewer,
                path: path.to_path_buf(),
                reply,
            },
            &answer,
        )
    }

    fn ask<T>(
        &self,
        request: Request,
        answer: &mpsc::Receiver<Result<T, String>>,
    ) -> Result<T, String> {
        let stopped = || "plugins: Lua is not running".to_string();
        self.requests
            .as_ref()
            .ok_or_else(stopped)?
            .send(request)
            .map_err(|_| stopped())?;
        answer.recv().map_err(|_| stopped())?
    }
}

/// The files that hold plugins, in the order they load.
fn plugin_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| !entry.file_name().as_bytes().starts_with(b"."))
        .filter_map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                let init = path.join("init.lua");
                init.is_file().then_some(init)
            } else {
                (path.extension().is_some_and(|e| e == "lua") && path.is_file()).then_some(path)
            }
        })
        .collect();
    files.sort();
    files
}

/// Changes whenever a plugin is added, removed or saved, so the front end
/// knows to load them again. Other files inside a plugin's folder are not
/// watched.
pub fn stamp(dir: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    plugin_files(dir)
        .into_iter()
        .map(|file| {
            let modified = fs::metadata(&file).and_then(|meta| meta.modified()).ok();
            (file, modified)
        })
        .collect()
}

/// What a plugin is called: `git` for both `git.lua` and `git/init.lua`.
fn plugin_name(dir: &Path, file: &Path) -> String {
    let relative = file.strip_prefix(dir).unwrap_or(file);
    let first = relative.iter().next().unwrap_or(relative.as_os_str());
    Path::new(first)
        .file_stem()
        .unwrap_or(first)
        .to_string_lossy()
        .into_owned()
}

/// Everything Lua-side that outlives one call. Kept as Lua "app data" so the
/// functions behind `dhd.*` can reach it.
struct State {
    /// The plugin being loaded; `None` once loading is over.
    loading: Option<String>,
    reserved: Vec<String>,
    commands: Vec<(Command, Function)>,
    previewers: Vec<(Previewer, Function)>,
    /// What to call when something happens: the event, the plugin, the
    /// function.
    handlers: Vec<(String, String, Function)>,
    places: Vec<Place>,
    /// What the running command has asked for so far.
    effects: Vec<Effect>,
    /// The folder relative paths are taken from.
    cwd: Option<PathBuf>,
    /// A command is running, so questions may be asked.
    in_command: bool,
    /// The question the user is being asked, if any. One at a time: a
    /// command that asks twice is answered for the second.
    waiting: Option<Waiting>,
    /// The number the last question went out under.
    asked: u64,
    /// The programs started with `dhd.job`, by number: those running, and
    /// the last few that ended, which still answer their keys.
    jobs: HashMap<u64, Job>,
    /// Those of them that have ended, oldest first.
    ended: VecDeque<u64>,
    /// A previewer is being asked: nothing may be started from it.
    previewing: bool,
    /// The job whose output was rewritten with `dhd.output` since this
    /// was last looked at.
    rewrote: Option<u64>,
}

/// A program started with `dhd.job`, as Lua knows it.
struct Job {
    /// What it is called, for saying what went wrong with it.
    title: String,
    /// The folder it runs in, which its functions' relative paths are
    /// taken from.
    cwd: Option<PathBuf>,
    running: bool,
    /// What to call with each line it prints.
    line: Option<Function>,
    /// What to call when it ends.
    done: Option<Function>,
    /// What its keys do, in the order they were given.
    keys: Vec<Function>,
    /// Its `line` function failed, so no more lines go to it.
    deaf: bool,
}

/// A question a command asked, and what to do with the answer.
struct Waiting {
    id: u64,
    /// The function to call with the answer, where one was given.
    run: Option<Function>,
    /// Else the command itself, stopped where it asked, to carry on from
    /// there. Filled in once it has stopped.
    thread: Option<Thread>,
    /// For `dhd.pick`: what each row stands for.
    values: Vec<Value>,
}

/// The time by which the running Lua code must be done.
#[derive(Clone)]
struct Deadline(Rc<Cell<Instant>>);

impl Deadline {
    fn set(&self, limit: Duration) {
        self.0.set(Instant::now() + limit);
    }

    fn remaining(&self) -> Duration {
        self.0.get().saturating_duration_since(Instant::now())
    }
}

fn serve(
    dir: &Path,
    files: &[PathBuf],
    reserved: Vec<String>,
    ready: &mpsc::Sender<Registry>,
    inbox: &mpsc::Receiver<Request>,
    shared: &Arc<jobs::Shared>,
) {
    let lua = Lua::new();
    lua.set_app_data(shared.clone());
    let deadline = Deadline(Rc::new(Cell::new(Instant::now() + LOAD_LIMIT)));
    lua.set_app_data(State {
        loading: None,
        reserved,
        commands: Vec::new(),
        previewers: Vec::new(),
        handlers: Vec::new(),
        places: Vec::new(),
        effects: Vec::new(),
        cwd: None,
        in_command: false,
        waiting: None,
        asked: 0,
        jobs: HashMap::new(),
        ended: VecDeque::new(),
        previewing: false,
        rewrote: None,
    });

    let mut errors = Vec::new();
    if let Err(error) = prepare(&lua, dir, &deadline) {
        errors.push(format!("plugins: {}", brief(&error)));
    } else {
        for file in files {
            let name = plugin_name(dir, file);
            deadline.set(LOAD_LIMIT);
            if let Err(message) = load(&lua, file, &name) {
                errors.push(format!("plugin {name}: {message}"));
            }
        }
    }

    let registry = {
        let mut state = lua.app_data_mut::<State>().expect("state is set");
        state.loading = None;
        Registry {
            commands: state.commands.iter().map(|(c, _)| c.clone()).collect(),
            previewers: state.previewers.iter().map(|(p, _)| p.clone()).collect(),
            events: state.handlers.iter().map(|(e, _, _)| e.clone()).collect(),
            places: state.places.clone(),
            errors,
        }
    };
    if ready.send(registry).is_err() {
        return;
    }

    // Ends when every handle is gone.
    loop {
        let busy = lua
            .app_data_ref::<State>()
            .expect("state is set")
            .jobs
            .values()
            .any(|job| job.running);
        // While programs run, what they print is collected between
        // requests, and often enough to be read as it comes.
        let request = if busy {
            match inbox.recv_timeout(JOB_POLL) {
                Ok(request) => Some(request),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match inbox.recv() {
                Ok(request) => Some(request),
                Err(_) => break,
            }
        };
        if let Some(request) = request {
            answer(&lua, &deadline, request);
        }
        tend(&lua, &deadline, shared);
    }
}

/// Does what the front end asked, and sends back what came of it.
fn answer(lua: &Lua, deadline: &Deadline, request: Request) {
    match request {
        Request::Run {
            command,
            context,
            reply,
        } => {
            let _ = reply.send(run(lua, deadline, &command, &context));
        }
        Request::Preview {
            previewer,
            path,
            reply,
        } => {
            let _ = reply.send(preview(lua, deadline, previewer, &path));
        }
        Request::Answer {
            id,
            answer,
            context,
            reply,
        } => {
            let _ = reply.send(answered(lua, deadline, id, answer, &context));
        }
        Request::Emit {
            event,
            context,
            reply,
        } => {
            let _ = reply.send(emit(lua, deadline, &event, &context));
        }
        Request::Press {
            job,
            key,
            context,
            reply,
        } => {
            let _ = reply.send(press(lua, deadline, job, key, &context));
        }
    }
}

/// Sets up the `dhd` table, `require` and the time limit.
fn prepare(lua: &Lua, dir: &Path, deadline: &Deadline) -> mlua::Result<()> {
    api::install(lua, dir, deadline)?;

    // Plugins can `require` their own and each other's files.
    let package: Table = lua.globals().get("package")?;
    let rest: String = package.get("path")?;
    let dir = dir.to_string_lossy();
    package.set("path", format!("{dir}/?.lua;{dir}/?/init.lua;{rest}"))?;

    // Lua code that runs past the deadline is stopped with an error. Time
    // spent inside one call into a library (reading a huge file, say) is not
    // seen until that call returns.
    let deadline = deadline.clone();
    lua.set_global_hook(
        HookTriggers::new().every_nth_instruction(10_000),
        move |_, _| {
            if deadline.remaining().is_zero() {
                Err(mlua::Error::runtime("took too long and was stopped"))
            } else {
                Ok(VmState::Continue)
            }
        },
    )
}

fn load(lua: &Lua, file: &Path, name: &str) -> Result<(), String> {
    let source = fs::read(file).map_err(|error| error.to_string())?;
    lua.app_data_mut::<State>().expect("state is set").loading = Some(name.to_string());
    let shown = file.file_name().unwrap_or_default().to_string_lossy();
    lua.load(source)
        // "=" makes Lua quote the name as it is in messages: `git.lua:3: …`.
        .set_name(format!("={name}/{shown}"))
        .exec()
        .map_err(|error| brief(&error))
}

fn run(
    lua: &Lua,
    deadline: &Deadline,
    command: &str,
    context: &Context,
) -> Result<Vec<Effect>, String> {
    let function = {
        let mut state = lua.app_data_mut::<State>().expect("state is set");
        state.effects.clear();
        state.cwd = Some(context.cwd.clone());
        state
            .commands
            .iter()
            .find(|(known, _)| known.name == command)
            .map(|(_, function)| function.clone())
    }
    .ok_or_else(|| format!("{command}: no such plugin command"))?;

    let called = context_table(lua, context).and_then(|table| {
        deadline.set(COMMAND_LIMIT);
        drive(lua, lua.create_thread(function)?, table)
    });
    let effects = std::mem::take(&mut lua.app_data_mut::<State>().expect("state is set").effects);
    match called {
        Ok(()) => Ok(effects),
        Err(error) => Err(format!("{command}: {}", brief(&error))),
    }
}

/// Calls every handler of an event, in the order they were registered.
fn emit(
    lua: &Lua,
    deadline: &Deadline,
    event: &str,
    context: &Context,
) -> Result<Vec<Effect>, String> {
    let handlers: Vec<(String, Function)> = {
        let mut state = lua.app_data_mut::<State>().expect("state is set");
        state.effects.clear();
        state.cwd = Some(context.cwd.clone());
        state
            .handlers
            .iter()
            .filter(|(known, _, _)| known == event)
            .map(|(_, plugin, function)| (plugin.clone(), function.clone()))
            .collect()
    };
    deadline.set(EVENT_LIMIT);
    for (plugin, function) in handlers {
        let called = context_table(lua, context).and_then(|table| function.call::<()>(table));
        if let Err(error) = called {
            let problem = format!("{plugin}, on {event}: {}", brief(&error));
            lua.app_data_mut::<State>()
                .expect("state is set")
                .effects
                .push(Effect::Error(problem));
        }
    }
    Ok(std::mem::take(
        &mut lua.app_data_mut::<State>().expect("state is set").effects,
    ))
}

/// Runs a command's Lua until it ends or stops to wait for an answer. It
/// runs as a coroutine, so that a question can be asked in the middle
/// (`local name = dhd.prompt("Name:")`) and the rest carried on with later.
fn drive(lua: &Lua, thread: Thread, arguments: impl mlua::IntoLuaMulti) -> mlua::Result<()> {
    commanding(lua, || thread.resume::<()>(arguments))?;
    if thread.status() == ThreadStatus::Resumable {
        let mut state = lua.app_data_mut::<State>().expect("state is set");
        match &mut state.waiting {
            // It asked and is waiting: kept until the answer comes.
            Some(waiting) if waiting.run.is_none() && waiting.thread.is_none() => {
                waiting.thread = Some(thread);
            }
            // It stopped without asking anything: there is nothing to
            // carry on for.
            _ => {}
        }
    }
    Ok(())
}

/// Runs a command's Lua with questions allowed for as long as it runs.
fn commanding<T>(lua: &Lua, call: impl FnOnce() -> mlua::Result<T>) -> mlua::Result<T> {
    lua.app_data_mut::<State>()
        .expect("state is set")
        .in_command = true;
    let result = call();
    lua.app_data_mut::<State>()
        .expect("state is set")
        .in_command = false;
    result
}

/// Hands the answer to the question with this number to the function that
/// was waiting for it.
fn answered(
    lua: &Lua,
    deadline: &Deadline,
    id: u64,
    answer: Answer,
    context: &Context,
) -> Result<Vec<Effect>, String> {
    let waiting = {
        let mut state = lua.app_data_mut::<State>().expect("state is set");
        state.effects.clear();
        state.cwd = Some(context.cwd.clone());
        state.waiting.take_if(|waiting| waiting.id == id)
    }
    .ok_or_else(|| "the plugin is no longer waiting for an answer".to_string())?;

    let called = (|| {
        let value = match &answer {
            Answer::Text(text) => Value::String(lua.create_string(text)?),
            Answer::Choice(index) => waiting.values.get(*index).cloned().unwrap_or(Value::Nil),
            Answer::Cancelled => Value::Nil,
        };
        let thread = match (waiting.run, waiting.thread) {
            // A function given for the answer is not called without one.
            (Some(_), _) if answer == Answer::Cancelled => return Ok(()),
            (Some(run), _) => lua.create_thread(run)?,
            // A command that stopped to ask gets nil, and carries on.
            (None, Some(thread)) => thread,
            (None, None) => return Ok(()),
        };
        let table = context_table(lua, context)?;
        deadline.set(COMMAND_LIMIT);
        drive(lua, thread, (value, table))
    })();
    let effects = std::mem::take(&mut lua.app_data_mut::<State>().expect("state is set").effects);
    match called {
        Ok(()) => Ok(effects),
        Err(error) => Err(brief(&error)),
    }
}

fn preview(
    lua: &Lua,
    deadline: &Deadline,
    previewer: usize,
    path: &Path,
) -> Result<Option<Custom>, String> {
    let (name, function) = {
        let mut state = lua.app_data_mut::<State>().expect("state is set");
        state.cwd = path.parent().map(Path::to_path_buf);
        state
            .previewers
            .get(previewer)
            .map(|(known, function)| (known.name.clone(), function.clone()))
    }
    .ok_or_else(|| "no such previewer".to_string())?;
    let fail = |error: mlua::Error| format!("{name}: {}", brief(&error));

    let file = lua.create_table().map_err(fail)?;
    let fill = || -> mlua::Result<()> {
        file.set("path", lua_path(lua, path)?)?;
        file.set(
            "name",
            lua_path(lua, Path::new(path.file_name().unwrap_or_default()))?,
        )?;
        if let Ok(meta) = fs::metadata(path) {
            file.set("size", meta.len())?;
        }
        Ok(())
    };
    fill().map_err(fail)?;

    deadline.set(PREVIEW_LIMIT);
    lua.app_data_mut::<State>()
        .expect("state is set")
        .previewing = true;
    let made = function.call::<Value>(file);
    // Anything the previewer asked for by mistake is not carried into the
    // next command.
    {
        let mut state = lua.app_data_mut::<State>().expect("state is set");
        state.previewing = false;
        state.effects.clear();
    }
    let made = made.map_err(fail)?;

    let table = match made {
        Value::Nil => return Ok(None),
        Value::String(text) => {
            return Ok(Some(Custom::Text {
                text: text.to_string_lossy(),
                syntax: None,
            }));
        }
        Value::Table(table) => table,
        other => return Err(format!("{name}: returned a {}", other.type_name())),
    };
    let field = |key: &str| table.get::<Option<mlua::LuaString>>(key).map_err(fail);
    if let Some(image) = field("image")? {
        let image = rust_path(&image);
        let base = path.parent().unwrap_or(Path::new("/"));
        Ok(Some(Custom::Picture(base.join(image))))
    } else if let Some(text) = field("text")? {
        Ok(Some(Custom::Text {
            text: text.to_string_lossy(),
            syntax: field("syntax")?.map(|syntax| syntax.to_string_lossy()),
        }))
    } else if let Some(message) = field("message")? {
        Ok(Some(Custom::Message(message.to_string_lossy())))
    } else {
        Err(format!(
            "{name}: returned a table without text, image or message"
        ))
    }
}

/// Runs what a job gave one of its keys to, as a command is run: it may
/// ask questions.
fn press(
    lua: &Lua,
    deadline: &Deadline,
    job: u64,
    key: usize,
    context: &Context,
) -> Result<Vec<Effect>, String> {
    let (title, function) = {
        let mut state = lua.app_data_mut::<State>().expect("state is set");
        state.effects.clear();
        state.cwd = Some(context.cwd.clone());
        state
            .jobs
            .get(&job)
            .and_then(|job| Some((job.title.clone(), job.keys.get(key)?.clone())))
    }
    .ok_or_else(|| "that key no longer does anything".to_string())?;

    let called = context_table(lua, context).and_then(|table| {
        deadline.set(COMMAND_LIMIT);
        drive(lua, lua.create_thread(function)?, table)
    });
    let effects = std::mem::take(&mut lua.app_data_mut::<State>().expect("state is set").effects);
    match called {
        Ok(()) => Ok(effects),
        Err(error) => Err(format!("{title}: {}", brief(&error))),
    }
}

/// What a job's function gave back, as text to show. Nothing and `false`
/// show nothing.
fn said(shown: &mut String, value: &Value) {
    match value {
        Value::Nil | Value::Boolean(false) => {}
        Value::String(text) => shown.push_str(&text.to_string_lossy()),
        other => shown.push_str(&other.to_string().unwrap_or_default()),
    }
}

/// Hands the plugins what their programs have printed since last time, a
/// line at a time, and how any that ended went. What they give back to
/// show, and what they ask for, is left for the front end to collect.
fn tend(lua: &Lua, deadline: &Deadline, shared: &jobs::Shared) {
    let mut ids: Vec<u64> = {
        let state = lua.app_data_ref::<State>().expect("state is set");
        state
            .jobs
            .iter()
            .filter(|(_, job)| job.running)
            .map(|(id, _)| *id)
            .collect()
    };
    ids.sort_unstable();

    for id in ids {
        let Some(running) = shared.get(id) else {
            continue;
        };
        let (lines, end) = running.collect(JOB_BATCH);
        if lines.is_empty() && end.is_none() {
            continue;
        }
        let (title, line, deaf) = {
            let mut state = lua.app_data_mut::<State>().expect("state is set");
            state.effects.clear();
            state.rewrote = None;
            let Some(job) = state.jobs.get(&id) else {
                continue;
            };
            let known = (job.title.clone(), job.line.clone(), job.deaf);
            state.cwd = job.cwd.clone();
            known
        };
        let problem = |lua: &Lua, error: &mlua::Error| {
            lua.app_data_mut::<State>()
                .expect("state is set")
                .effects
                .push(Effect::Error(format!("{title}: {}", brief(error))));
        };

        let mut shown = String::new();
        for text in lines.iter().filter(|_| !deaf) {
            let Some(function) = &line else {
                // Nobody to make anything of it: it is shown as it is.
                shown.push_str(&String::from_utf8_lossy(text));
                shown.push('\n');
                continue;
            };
            deadline.set(JOB_LIMIT);
            let called = lua
                .create_string(text)
                .and_then(|text| function.call::<Value>(text));
            // What it rewrote takes the place of all that was to be
            // added before.
            if lua
                .app_data_mut::<State>()
                .expect("state is set")
                .rewrote
                .take()
                == Some(id)
            {
                shown.clear();
            }
            match called {
                Ok(value) => said(&mut shown, &value),
                // A function that fails would fail on every line after:
                // the program is stopped, and how it ended is still told.
                Err(error) => {
                    problem(lua, &error);
                    if let Some(job) = lua
                        .app_data_mut::<State>()
                        .expect("state is set")
                        .jobs
                        .get_mut(&id)
                    {
                        job.deaf = true;
                    }
                    running.stop();
                    break;
                }
            }
        }

        let mut ended = None;
        if let Some(end) = end {
            shared.forget(id);
            let done = {
                let mut state = lua.app_data_mut::<State>().expect("state is set");
                let done = state.jobs.get_mut(&id).and_then(|job| {
                    job.running = false;
                    job.line = None;
                    job.done.take()
                });
                // It goes on answering its keys until enough have ended
                // after it.
                state.ended.push_back(id);
                while state.ended.len() > KEPT {
                    if let Some(old) = state.ended.pop_front() {
                        state.jobs.remove(&old);
                    }
                }
                done
            };
            if let Some(done) = done {
                deadline.set(JOB_LIMIT);
                let called = (|| {
                    let result = lua.create_table()?;
                    result.set("code", end.code)?;
                    result.set("stopped", end.stopped)?;
                    result.set("stderr", lua.create_string(&end.errors)?)?;
                    done.call::<Value>(result)
                })();
                if lua
                    .app_data_mut::<State>()
                    .expect("state is set")
                    .rewrote
                    .take()
                    == Some(id)
                {
                    shown.clear();
                }
                match called {
                    Ok(value) => said(&mut shown, &value),
                    Err(error) => problem(lua, &error),
                }
            }
            ended = Some(Update::Ended {
                id,
                code: end.code,
                stopped: end.stopped,
            });
        }

        let mut news = Vec::new();
        if !shown.is_empty() {
            news.push(Update::Output { id, text: shown });
        }
        news.extend(ended);
        // Last, so that what the plugin has to say of how it went is what
        // is left showing.
        let effects =
            std::mem::take(&mut lua.app_data_mut::<State>().expect("state is set").effects);
        if !effects.is_empty() {
            news.push(Update::Effects(effects));
        }
        shared.tell(news);
    }
}

fn context_table(lua: &Lua, context: &Context) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("cwd", lua_path(lua, &context.cwd)?)?;
    if let Some(hovered) = &context.hovered {
        table.set("hovered", lua_path(lua, hovered)?)?;
    }
    let selected = lua.create_table()?;
    for path in &context.selected {
        selected.push(lua_path(lua, path)?)?;
    }
    table.set("selected", selected)?;
    table.set("show_hidden", context.show_hidden)?;
    for (name, detail) in &context.detail {
        match detail {
            Detail::Text(text) => table.set(*name, text.as_str())?,
            Detail::Path(path) => table.set(*name, lua_path(lua, path)?)?,
            Detail::Flag(flag) => table.set(*name, *flag)?,
        }
    }
    Ok(table)
}

/// Paths cross into Lua as byte strings, so odd names survive the trip.
fn lua_path(lua: &Lua, path: &Path) -> mlua::Result<mlua::LuaString> {
    lua.create_string(path.as_os_str().as_bytes())
}

fn rust_path(text: &mlua::LuaString) -> PathBuf {
    PathBuf::from(OsString::from_vec(text.as_bytes().to_vec()))
}

/// The one line of an error worth showing in a status bar: what went wrong
/// and where, without the stack.
fn brief(error: &mlua::Error) -> String {
    let mut error = error;
    while let mlua::Error::CallbackError { cause, .. } = error {
        error = cause;
    }
    let text = match error {
        mlua::Error::RuntimeError(message) => message.clone(),
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        other => other.to_string(),
    };
    text.lines().next().unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests;
