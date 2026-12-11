//! Drives the real update loop without a window: key presses go in as
//! messages, and the tasks that `update` returns are run to completion.

use std::fs;
use std::path::{Path, PathBuf};

use iced::futures::StreamExt;
use iced::keyboard::key::Named;
use iced_runtime::Action as RuntimeAction;
use iced_runtime::task::into_stream;

use super::*;
use crate::previewer::Content;

/// Pretend devices that can be mounted, and where. Kept apart by each test
/// using device paths inside its own temporary folder.
pub(super) static MOUNTABLE: std::sync::Mutex<std::collections::BTreeMap<PathBuf, PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());
/// Pretend server addresses and the folders that show them.
pub(super) static CONNECTABLE: std::sync::Mutex<std::collections::BTreeMap<String, PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());
/// Devices and network folders the app asked to eject.
pub(super) static EJECTED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
/// What the app asked to have done as administrator, as it would be said
/// in the dialog. Kept apart by each test's paths being its own.
pub(super) static ASKED_AS_ADMIN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// Folders where the administrator's password is given: under them, what
/// is asked is done. Elsewhere the question is dismissed.
pub(super) static ADMIN_OVER: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Stands in for polkit and the helper. Nothing runs as root: a test that
/// has the password given gets the request done in its own process, after
/// its locked folders are unlocked as only root could.
pub(super) fn as_administrator(
    request: &dhd_core::elevated::Request,
    control: &Control,
) -> ops::Report {
    use dhd_core::elevated::Request;
    use std::os::unix::fs::PermissionsExt;
    ASKED_AS_ADMIN
        .lock()
        .unwrap()
        .push(super::describe(request));
    let granted = ADMIN_OVER
        .lock()
        .unwrap()
        .iter()
        .any(|root| request.first_path().starts_with(root));
    if !granted {
        let mut report = ops::Report::default();
        report.failed.push((
            request.first_path().to_path_buf(),
            dhd_core::Error::Tool("Not done: the password was not given".to_string()),
        ));
        return report;
    }
    let unlock = |folder: &Path| {
        let _ = fs::set_permissions(folder, fs::Permissions::from_mode(0o755));
    };
    match request {
        Request::Copy {
            sources,
            dest,
            begun,
            ..
        }
        | Request::Move {
            sources,
            dest,
            begun,
            ..
        } => {
            unlock(dest);
            sources
                .iter()
                .chain(begun.iter().map(|(source, _)| source))
                .filter_map(|path| path.parent())
                .for_each(unlock);
            // What may not be read as the user, root reads.
            for (source, _) in begun {
                for entry in fs::read_dir(source).into_iter().flatten().flatten() {
                    let _ = fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o755));
                }
            }
        }
        Request::MoveBack(pairs) => pairs
            .iter()
            .flat_map(|(now, before)| [now.parent(), before.parent()])
            .flatten()
            .for_each(unlock),
        Request::Delete(paths) => paths
            .iter()
            .filter_map(|path| path.parent())
            .for_each(unlock),
        Request::Rename { path, .. } => path.parent().into_iter().for_each(unlock),
        Request::Create { parent, .. } => unlock(parent),
    }
    request.perform(control)
}

/// Devices that refuse to be ejected: something is using them.
pub(super) static STUCK: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    /// A folder standing in for the home folder, where a test wants one.
    pub(super) static HOME: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
    /// Text the app put on the clipboard.
    pub(super) static COPIED: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Files the app asked to open with their default application. Each test
    /// runs `update` on its own thread, so each sees only its own.
    /// The commands "Open with" would have started.
    pub(super) static LAUNCHED: std::cell::RefCell<Vec<Vec<String>>> =
        const { std::cell::RefCell::new(Vec::new()) };
    pub(super) static OPENED: std::cell::RefCell<Vec<PathBuf>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// The notifications the desktop would have been asked to show: the
    /// heading and the line under it.
    pub(super) static NOTIFIED: std::cell::RefCell<Vec<(String, String)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// The lines the program that shows operations to the desktop would
    /// have been written.
    pub(super) static TOLD_DESKTOP: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Whether that program is there to be written to.
    pub(super) static DESKTOP_LISTENS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// What the desktop's clipboard would hold by way of files.
    pub(super) static CLIPBOARD: std::cell::RefCell<Option<crate::clip::Files>> =
        const { std::cell::RefCell::new(None) };
    /// The files each drag out of the window would have carried.
    pub(super) static DRAGGED: std::cell::RefCell<Vec<(Vec<PathBuf>, bool)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

struct Harness {
    /// Where this run keeps its visit history.
    state: PathBuf,
    app: App,
    runtime: tokio::runtime::Runtime,
    exited: bool,
    root: PathBuf,
    config: PathBuf,
    _dir: tempfile::TempDir,
}

impl Harness {
    /// A directory tree to browse:
    ///
    /// ```text
    /// root/
    ///   alpha/        (contains inner.txt)
    ///   beta/         (empty)
    ///   .hidden
    ///   one.txt
    ///   two.txt
    ///   three.tar.gz
    /// ```
    fn new() -> Self {
        Self::with_config("")
    }

    fn with_config(config_text: &str) -> Self {
        // Each test starts with nothing on the clipboard that stands in
        // for the desktop's: tests that share a thread share it.
        CLIPBOARD.with_borrow_mut(|held| *held = None);
        Self::with_tabs(config_text, &[""])
    }

    /// Starts with one tab for each of the given folders, named relative to
    /// the root.
    fn with_tabs(config_text: &str, folders: &[&str]) -> Self {
        Self::start(config_text, folders, None)
    }

    /// Started to choose something for another program.
    fn picking(pick: crate::pick::Pick) -> Self {
        Self::start("", &[""], Some(pick))
    }

    fn chosen(&self) -> Option<Vec<PathBuf>> {
        self.app.pick.as_ref().and_then(|pick| pick.chosen())
    }

    /// Started as `dhd --properties NAME` is.
    fn with_properties(name: &str) -> Self {
        Self::start_with("", &[name], None, true)
    }

    fn start(config_text: &str, folders: &[&str], pick: Option<crate::pick::Pick>) -> Self {
        Self::start_with(config_text, folders, pick, false)
    }

    fn start_with(
        config_text: &str,
        folders: &[&str],
        pick: Option<crate::pick::Pick>,
        properties: bool,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap().join("root");
        fs::create_dir_all(root.join("alpha")).unwrap();
        fs::create_dir_all(root.join("beta")).unwrap();
        fs::write(root.join("alpha/inner.txt"), "inner").unwrap();
        fs::write(root.join(".hidden"), "").unwrap();
        fs::write(root.join("one.txt"), "1").unwrap();
        fs::write(root.join("two.txt"), "2").unwrap();
        fs::write(root.join("three.tar.gz"), "3").unwrap();

        let config = dir.path().join("config.toml");
        if !config_text.is_empty() {
            fs::write(&config, config_text).unwrap();
        }

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .build()
            .unwrap();
        // A file among the folders stands for its folder, as on the command
        // line.
        let named: Vec<PathBuf> = folders
            .iter()
            .map(|folder| match *folder {
                "" => root.clone(),
                folder => root.join(folder),
            })
            .collect();
        let (app, task) = App::new(Args {
            start_dirs: named
                .iter()
                .map(|path| match path.is_file() {
                    true => path.parent().unwrap().to_path_buf(),
                    false => path.clone(),
                })
                .collect(),
            reveal: named
                .iter()
                .map(|path| path.is_file().then(|| path.clone()))
                .collect(),
            config_path: Some(config.clone()),
            state_dir: Some(dir.path().join("state")),
            cache_dir: Some(dir.path().join("cache")),
            thumbs_dir: Some(dir.path().join("thumbnails")),
            // Never the real desktop's list of what was opened.
            recent: Some(dir.path().join("share/recently-used.xbel")),
            // Never the real desktop's colours: a file tests can write.
            gtk_css: Some(dir.path().join("gtk-4.0/gtk.css")),
            // Never the real desktop's applications: folders tests can fill.
            apps: dhd_core::apps::Sources {
                data_dirs: vec![dir.path().join("share")],
                mimeapps: vec![dir.path().join("mimeapps.list")],
            },
            // Nor its icons.
            icons: dhd_core::icontheme::Sources {
                icon_dirs: vec![dir.path().join("icons")],
                settings: vec![dir.path().join("kdeglobals")],
            },
            desktop: super::Desktop::Other,
            rounded: true,
            see_through: true,
            restore: false,
            pick,
            print0: false,
            properties,
            check: false,
        });
        let mut harness = Self {
            state: dir.path().join("state"),
            app,
            runtime,
            exited: false,
            root,
            config,
            _dir: dir,
        };
        harness.pump(task);
        harness
    }

    /// Runs a task, feeding every message it produces back into `update`,
    /// until nothing is left to do.
    fn pump(&mut self, task: Task<Message>) {
        let mut queue = vec![task];
        while let Some(task) = queue.pop() {
            let Some(stream) = into_stream(task) else {
                continue;
            };
            let actions: Vec<_> = self.runtime.block_on(stream.collect());
            for action in actions {
                match action {
                    RuntimeAction::Output(message) => queue.push(self.app.update(message)),
                    RuntimeAction::Exit => self.exited = true,
                    _ => {}
                }
            }
        }
    }

    fn send(&mut self, message: Message) {
        let task = self.app.update(message);
        self.pump(task);
    }

    /// Starts again over the same folders, config and state, as when run
    /// with no folder named.
    fn reopen(&mut self) {
        let dir = self.config.parent().unwrap().to_path_buf();
        let (app, task) = App::new(Args {
            start_dirs: vec![self.root.clone()],
            reveal: vec![None],
            config_path: Some(self.config.clone()),
            state_dir: Some(self.state.clone()),
            cache_dir: Some(dir.join("cache")),
            thumbs_dir: Some(dir.join("thumbnails")),
            recent: Some(dir.join("share/recently-used.xbel")),
            gtk_css: Some(dir.join("gtk-4.0/gtk.css")),
            apps: dhd_core::apps::Sources {
                data_dirs: vec![dir.join("share")],
                mimeapps: vec![dir.join("mimeapps.list")],
            },
            icons: dhd_core::icontheme::Sources {
                icon_dirs: vec![dir.join("icons")],
                settings: vec![dir.join("kdeglobals")],
            },
            desktop: super::Desktop::Other,
            rounded: true,
            see_through: true,
            restore: true,
            pick: None,
            print0: false,
            properties: false,
            check: false,
        });
        self.app = app;
        self.exited = false;
        self.pump(task);
    }

    /// Presses keys written in config notation: `"j"`, `"g g"`, `"ctrl+d"`.
    fn keys(&mut self, sequence: &str) {
        for token in sequence.split_whitespace() {
            self.send(key_message(token, false));
        }
    }

    fn names(&self) -> Vec<&str> {
        self.app
            .browser()
            .entries
            .iter()
            .map(|e| e.name.as_str())
            .collect()
    }

    fn under_cursor(&self) -> &str {
        &self.app.browser().current().unwrap().name
    }

    fn cursor_to(&mut self, name: &str) {
        let browser = self.app.browser_mut();
        browser.cursor = browser
            .entries
            .iter()
            .position(|e| e.name == name)
            .unwrap_or_else(|| panic!("{name} is not listed"));
        // Any update lets the preview catch up with the cursor.
        self.send(Message::Progress);
    }

    /// The folder each tab's focused pane shows, by name.
    fn tab_titles(&self) -> Vec<String> {
        self.app
            .tabs
            .iter()
            .map(|tab| tab.browser().title())
            .collect()
    }

    /// The folder each pane of the tab on screen shows, by name.
    fn pane_titles(&self) -> Vec<String> {
        self.app.tab().panes.iter().map(Browser::title).collect()
    }

    /// Pretends an operation over `total` paths is running, and returns its
    /// control so a test can move it along.
    fn fake_job(&mut self, verb: &'static str, total: usize) -> Arc<Control> {
        let control = Arc::new(Control::new());
        self.app.last_job_id += 1;
        self.app.jobs.push(Job {
            id: self.app.last_job_id,
            verb,
            total,
            control: control.clone(),
            started: std::time::Instant::now(),
            touches: super::Touched::Paths(Vec::new()),
            dest: None,
            samples: std::collections::VecDeque::new(),
            told: None,
        });
        control
    }

    /// What the preview pane shows for the entry under the cursor.
    fn preview(&self) -> Option<&Content> {
        self.app.previews.content_for(self.app.browser().current()?)
    }

    /// The preview, which must be text.
    fn preview_text(&self) -> &str {
        match self.preview() {
            Some(Content::Text(text)) => text,
            other => panic!("expected a text preview, got {other:?}"),
        }
    }

    /// Hears from the programs plugins have running until the one with
    /// this number has ended.
    fn until_ended(&mut self, id: u64) -> &Errand {
        self.until(id, |errand| !errand.running())
    }

    /// Hears from the programs plugins have running until this holds of
    /// the one with this number.
    fn until(&mut self, id: u64, holds: impl Fn(&Errand) -> bool) -> &Errand {
        let started = std::time::Instant::now();
        loop {
            self.send(Message::PluginNews);
            if self.app.errands.iter().any(|e| e.id == id && holds(e)) {
                return self.errand(id);
            }
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "{:?}",
                self.app.errands
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Hears from the programs plugins have running until the status bar
    /// has this under this name, or nothing with `None`.
    fn until_segment(&mut self, name: &str, wanted: Option<&str>) {
        let started = std::time::Instant::now();
        loop {
            self.send(Message::PluginNews);
            if self.app.segments.get(name).map(String::as_str) == wanted {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "{:?}",
                self.app.segments
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn errand(&self, id: u64) -> &Errand {
        self.app
            .errands
            .iter()
            .find(|errand| errand.id == id)
            .expect("the errand is kept")
    }

    /// Saves a plugin beside the config file and lets the watcher find it.
    fn write_plugin(&mut self, name: &str, source: &str) {
        let dir = self.config.parent().unwrap().join("plugins");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(name), source).unwrap();
        self.app.plugin_stamp.clear();
        self.send(Message::Watch);
    }

    fn write_config(&mut self, text: &str) {
        fs::write(&self.config, text).unwrap();
        // Make sure the watcher sees a different timestamp.
        self.app.config_stamp = None;
        self.send(Message::Watch);
    }
}

/// Builds the key event iced would deliver for a chord in config notation.
fn key_message(token: &str, captured: bool) -> Message {
    let mut modifiers = Modifiers::empty();
    let mut rest = token;
    for (prefix, flag) in [
        ("ctrl+", Modifiers::CTRL),
        ("alt+", Modifiers::ALT),
        ("shift+", Modifiers::SHIFT),
    ] {
        if let Some(stripped) = rest.strip_prefix(prefix) {
            modifiers |= flag;
            rest = stripped;
        }
    }

    let named = match rest.to_ascii_lowercase().as_str() {
        "enter" => Some(Named::Enter),
        "esc" => Some(Named::Escape),
        "backspace" => Some(Named::Backspace),
        "delete" => Some(Named::Delete),
        "space" => Some(Named::Space),
        "up" => Some(Named::ArrowUp),
        "down" => Some(Named::ArrowDown),
        "left" => Some(Named::ArrowLeft),
        "right" => Some(Named::ArrowRight),
        "home" => Some(Named::Home),
        "end" => Some(Named::End),
        "f2" => Some(Named::F2),
        "f3" => Some(Named::F3),
        "f5" => Some(Named::F5),
        "f6" => Some(Named::F6),
        "tab" => Some(Named::Tab),
        _ => None,
    };
    let key = match named {
        Some(named) => Key::Named(named),
        None => {
            assert_eq!(rest.chars().count(), 1, "unknown test key {token:?}");
            if rest.chars().all(char::is_uppercase) {
                modifiers |= Modifiers::SHIFT;
            }
            Key::Character(rest.into())
        }
    };
    Message::Key {
        key,
        modifiers,
        captured,
        repeat: false,
    }
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

#[test]
fn starts_with_a_sorted_listing() {
    let h = Harness::new();
    assert_eq!(h.app.browser().cwd, h.root);
    assert_eq!(
        h.names(),
        ["alpha", "beta", "one.txt", "three.tar.gz", "two.txt"]
    );
    assert_eq!(h.app.browser().cursor, 0);
    assert!(!h.app.status.is_error, "{}", h.app.status.text);
}

#[test]
fn vim_keys_move_the_cursor() {
    let mut h = Harness::new();
    h.keys("j j");
    assert_eq!(h.under_cursor(), "one.txt");
    h.keys("k");
    assert_eq!(h.under_cursor(), "beta");
    h.keys("G");
    assert_eq!(h.under_cursor(), "two.txt");
    h.keys("j");
    assert_eq!(h.under_cursor(), "two.txt", "cursor stops at the end");

    h.keys("g");
    assert_eq!(h.app.pending_keys(), "g", "first key of a sequence waits");
    assert_eq!(h.under_cursor(), "two.txt");
    h.keys("g");
    assert_eq!(h.under_cursor(), "alpha");
    assert!(h.app.pending.is_empty());

    h.keys("g z j");
    assert_eq!(h.under_cursor(), "beta", "a dead sequence is dropped");
}

#[test]
fn enters_directories_and_keeps_history() {
    let mut h = Harness::new();
    h.keys("j l");
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));
    assert!(h.app.browser().entries.is_empty());

    h.keys("h");
    assert_eq!(h.app.browser().cwd, h.root);
    assert_eq!(h.under_cursor(), "beta", "cursor returns to where we were");

    h.keys("H");
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));
    h.keys("H");
    assert_eq!(h.app.browser().cwd, h.root);
    h.keys("L");
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));

    h.send(Message::GoTo(h.root.join("alpha")));
    assert_eq!(h.names(), ["inner.txt"]);
}

#[test]
fn unreadable_directory_keeps_you_where_you_are() {
    let mut h = Harness::new();
    h.send(Message::GoTo(h.root.join("does-not-exist")));
    assert_eq!(h.app.browser().cwd, h.root);
    assert!(h.app.status.is_error);
    assert_eq!(h.names().len(), 5);
}

#[test]
fn yank_and_paste_copies_marked_entries() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    h.keys("space space");
    assert_eq!(h.app.browser().marked.len(), 2);
    assert_eq!(h.under_cursor(), "two.txt", "marking moves down");

    h.keys("y");
    assert!(h.app.browser().marked.is_empty());
    h.cursor_to("beta");
    h.keys("l p");

    assert_eq!(h.names(), ["one.txt", "three.tar.gz"]);
    assert!(exists(&h.root.join("one.txt")), "copy keeps the source");
    assert!(h.app.yanked.is_some(), "a copy can be pasted again");
    assert!(!h.app.status.is_error, "{}", h.app.status.text);

    // The names are taken now, so what to do is asked; enter keeps both.
    h.keys("p");
    assert!(matches!(h.app.prompt, Some(Prompt::Clash { .. })));
    h.keys("enter");
    assert_eq!(
        h.names(),
        ["one (1).txt", "one.txt", "three.tar (1).gz", "three.tar.gz"],
        "pasting twice never overwrites"
    );
}

#[test]
fn cut_and_paste_moves() {
    let mut h = Harness::new();
    h.cursor_to("two.txt");
    h.keys("x");
    h.cursor_to("alpha");
    h.keys("l p");

    assert_eq!(h.names(), ["inner.txt", "two.txt"]);
    assert_eq!(h.under_cursor(), "two.txt");
    assert!(!exists(&h.root.join("two.txt")));
    assert!(h.app.yanked.is_none(), "a finished cut is used up");
}

#[test]
fn delete_asks_first() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");

    h.keys("D");
    assert!(matches!(h.app.prompt, Some(Prompt::ConfirmDelete { .. })));
    h.keys("j q");
    assert!(!h.exited, "keys do not reach the keymap during a prompt");
    assert_eq!(h.under_cursor(), "one.txt");
    h.keys("n");
    assert!(h.app.prompt.is_none());
    assert!(exists(&h.root.join("one.txt")));

    h.keys("D esc");
    assert!(exists(&h.root.join("one.txt")));

    h.keys("D y");
    assert!(!exists(&h.root.join("one.txt")));
    assert_eq!(h.names(), ["alpha", "beta", "three.tar.gz", "two.txt"]);
    assert_eq!(
        h.under_cursor(),
        "three.tar.gz",
        "cursor stays on the same row"
    );
}

#[test]
fn delete_removes_every_marked_entry() {
    let mut h = Harness::new();
    h.keys("ctrl+a D enter");
    assert!(h.names().is_empty());
    assert!(!exists(&h.root.join("alpha")));
    assert!(
        exists(&h.root.join(".hidden")),
        "unlisted files are untouched"
    );
}

#[test]
fn rename_through_the_prompt() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    h.keys("r");
    assert!(
        matches!(&h.app.prompt, Some(Prompt::Rename { input, .. }) if input == "one.txt"),
        "the prompt starts with the current name"
    );

    // Typing goes to the focused text input, which reports each key as
    // captured; none of it may act on the file list.
    h.send(key_message("q", true));
    h.send(Message::PromptInput("uno.txt".into()));
    h.send(Message::PromptSubmit);

    assert!(!h.exited);
    assert!(h.app.prompt.is_none());
    assert!(exists(&h.root.join("uno.txt")));
    assert!(!exists(&h.root.join("one.txt")));
    assert_eq!(h.under_cursor(), "uno.txt");
}

#[test]
fn rename_onto_an_existing_name_is_refused() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    h.keys("r");
    h.send(Message::PromptInput("two.txt".into()));
    h.send(Message::PromptSubmit);

    assert!(h.app.status.is_error);
    assert_eq!(fs::read_to_string(h.root.join("one.txt")).unwrap(), "1");
    assert_eq!(fs::read_to_string(h.root.join("two.txt")).unwrap(), "2");
}

#[test]
fn new_folder_through_the_prompt() {
    let mut h = Harness::new();
    h.keys("a");
    assert!(matches!(h.app.prompt, Some(Prompt::NewDir { .. })));
    h.send(Message::PromptInput("gamma".into()));
    h.send(Message::PromptSubmit);

    assert!(h.root.join("gamma").is_dir());
    assert_eq!(h.under_cursor(), "gamma");

    h.keys("a esc");
    assert!(h.app.prompt.is_none());
}

#[test]
fn toggles_hidden_files() {
    let mut h = Harness::new();
    h.cursor_to("two.txt");
    h.keys(".");
    assert!(h.names().contains(&".hidden"));
    assert_eq!(h.under_cursor(), "two.txt", "cursor follows the entry");
    h.keys(".");
    assert!(!h.names().contains(&".hidden"));
}

#[test]
fn escape_clears_marks_then_the_yank() {
    let mut h = Harness::new();
    h.keys("y space");
    assert_eq!(h.app.browser().marked.len(), 1);
    h.keys("esc");
    assert!(h.app.browser().marked.is_empty());
    assert!(h.app.yanked.is_some());
    h.keys("esc");
    assert!(h.app.yanked.is_none());
}

#[test]
fn quit_key_exits() {
    let mut h = Harness::new();
    h.keys("q");
    assert!(h.exited);
}

#[test]
fn mouse_selects_and_opens() {
    let mut h = Harness::new();
    h.send(Message::RowPressed {
        browser: 1,
        index: 3,
    });
    assert_eq!(h.under_cursor(), "three.tar.gz");
    h.send(Message::RowOpened {
        browser: 1,
        index: 0,
    });
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    h.send(Message::RowPressed {
        browser: 1,
        index: 99,
    });
    assert_eq!(h.app.browser().cursor, 0, "a stale row index is ignored");
}

#[test]
fn config_sets_keymap_theme_and_layout() {
    let h = Harness::with_config(
        r##"
        [general]
        show_hidden = true

        [theme]
        accent = "#ff8800"
        row_height = 40

        [layout]
        panes = ["files"]

        [keymap]
        preset = "conventional"
        "##,
    );
    assert!(h.names().contains(&".hidden"));
    assert_eq!(h.app.style.accent, iced::Color::from_rgb8(0xff, 0x88, 0x00));
    assert_eq!(h.app.style.row_height, 40.0);
    assert_eq!(h.app.config.layout.panes, [dhd_config::Pane::Files]);
}

#[test]
fn config_changes_apply_live() {
    let mut h = Harness::new();
    h.keys("j");
    assert_eq!(h.under_cursor(), "beta");

    h.write_config(
        r##"
        [theme]
        background = "#000000"

        [keymap]
        preset = "conventional"

        [keymap.bind]
        "ctrl+j" = "cursor_down"
        "##,
    );
    assert_eq!(h.app.status.text, "Config reloaded");
    assert_eq!(h.app.style.background, iced::Color::BLACK);

    h.keys("j");
    assert_eq!(h.under_cursor(), "beta", "vim keys are gone");
    h.keys("down ctrl+j");
    assert_eq!(h.under_cursor(), "three.tar.gz");
    h.keys("f2");
    assert!(matches!(h.app.prompt, Some(Prompt::Rename { .. })));
    h.keys("esc ctrl+c");
    assert!(h.app.yanked.is_some());
}

#[test]
fn broken_config_keeps_the_last_good_one() {
    let mut h = Harness::new();
    h.write_config("[theme]\naccent = \"not a colour\"");
    assert!(h.app.status.is_error);
    assert_eq!(h.app.style.accent, Style::new(&Default::default()).accent);

    h.keys("j");
    assert_eq!(h.under_cursor(), "beta", "the keymap still works");

    h.write_config("[keymap.bind]\n\"z\" = \"no_such_action\"");
    assert!(h.app.status.is_error, "a bad binding is reported");
    assert!(h.app.status.text.contains("no_such_action"));
}

#[test]
fn notices_changes_made_outside_the_app() {
    let mut h = Harness::new();
    h.cursor_to("two.txt");
    fs::write(h.root.join("aaa-new.txt"), "").unwrap();
    h.app.browser_mut().cwd_stamp = None;
    h.send(Message::Watch);

    assert!(h.names().contains(&"aaa-new.txt"));
    assert_eq!(h.under_cursor(), "two.txt");
}

#[test]
fn falls_back_when_the_current_directory_vanishes() {
    let mut h = Harness::new();
    h.keys("l");
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    fs::remove_dir_all(h.root.join("alpha")).unwrap();
    h.send(Message::Watch);

    assert_eq!(h.app.browser().cwd, h.root);
    assert!(h.app.status.is_error);
}

#[test]
fn scrolls_to_keep_the_cursor_visible() {
    let mut h = Harness::new();
    for n in 0..200 {
        fs::write(h.root.join(format!("file{n:03}")), "").unwrap();
    }
    h.keys("ctrl+r");
    assert_eq!(h.app.browser().entries.len(), 205);

    let row = h.app.style.row_height;
    h.send(Message::Scrolled {
        browser: 1,
        y: 0.0,
        height: 10.0 * row,
    });
    h.keys("G");
    assert_eq!(
        h.app.browser().scroll_y,
        195.0 * row,
        "last row sits at the bottom edge"
    );
    h.keys("g g");
    assert_eq!(h.app.browser().scroll_y, 0.0);
    h.keys("ctrl+d");
    assert_eq!(
        h.app.browser().cursor,
        9,
        "a page is one row short of the viewport"
    );
    assert_eq!(h.app.browser().scroll_y, 0.0);
    h.keys("j");
    assert_eq!(h.app.browser().scroll_y, row);
}

/// Types into the open prompt the way the text input reports it.
fn type_into_prompt(h: &mut Harness, text: &str) {
    let mut typed = String::new();
    for c in text.chars() {
        typed.push(c);
        h.send(Message::PromptInput(typed.clone()));
    }
}

#[test]
fn search_jumps_as_you_type() {
    let mut h = Harness::new();
    h.keys("/");
    assert!(matches!(h.app.prompt, Some(Prompt::Search { .. })));

    type_into_prompt(&mut h, "t");
    assert_eq!(h.under_cursor(), "beta", "first name containing t");
    assert_eq!(h.app.active_query(), Some("t"));
    type_into_prompt(&mut h, "tw");
    assert_eq!(h.under_cursor(), "two.txt");

    type_into_prompt(&mut h, "twx");
    assert_eq!(
        h.under_cursor(),
        "alpha",
        "no match waits where the search began"
    );

    h.send(Message::PromptInput("tw".into()));
    h.send(Message::PromptSubmit);
    assert!(h.app.prompt.is_none());
    assert_eq!(h.under_cursor(), "two.txt");
    assert_eq!(h.app.search.as_deref(), Some("tw"));
    assert_eq!(h.app.status.text, "1 match for \"tw\"");
    assert!(!h.app.status.is_error);
}

#[test]
fn search_escape_returns_to_where_you_were() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    h.keys("/");
    type_into_prompt(&mut h, "alp");
    assert_eq!(h.under_cursor(), "alpha", "search wraps around");

    h.keys("esc");
    assert!(h.app.prompt.is_none());
    assert_eq!(h.under_cursor(), "one.txt");
    assert!(h.app.search.is_none());
    assert!(h.app.active_query().is_none());
}

#[test]
fn search_next_and_previous_wrap() {
    let mut h = Harness::new();
    h.keys("n");
    assert_eq!(h.app.status.text, "No search yet");

    h.keys("/");
    type_into_prompt(&mut h, "txt");
    h.send(Message::PromptSubmit);
    assert_eq!(h.under_cursor(), "one.txt");
    assert_eq!(h.app.status.text, "2 matches for \"txt\"");

    h.keys("n");
    assert_eq!(h.under_cursor(), "two.txt");
    assert_eq!(h.app.status.text, "Match 2 of 2 for \"txt\"");
    h.keys("n");
    assert_eq!(h.under_cursor(), "one.txt", "next wraps to the first match");
    h.keys("N");
    assert_eq!(
        h.under_cursor(),
        "two.txt",
        "previous wraps to the last match"
    );
    h.keys("N");
    assert_eq!(h.under_cursor(), "one.txt");

    h.keys("esc");
    assert!(h.app.search.is_none(), "escape drops the highlight first");
    h.keys("n");
    assert_eq!(h.under_cursor(), "one.txt");
}

#[test]
fn search_is_smart_case_and_reports_no_match() {
    let mut h = Harness::new();
    fs::write(h.root.join("README.md"), "").unwrap();
    h.keys("ctrl+r /");
    type_into_prompt(&mut h, "readme");
    assert_eq!(h.under_cursor(), "README.md");
    h.keys("esc /");
    type_into_prompt(&mut h, "Readme");
    h.send(Message::PromptSubmit);
    assert_eq!(h.under_cursor(), "alpha");
    assert!(h.app.status.is_error);
    assert_eq!(h.app.status.text, "No match for \"Readme\"");
}

#[test]
fn empty_search_keeps_the_previous_one() {
    let mut h = Harness::new();
    h.keys("/");
    type_into_prompt(&mut h, "two");
    h.send(Message::PromptSubmit);
    h.keys("g g /");
    h.send(Message::PromptSubmit);
    assert_eq!(h.under_cursor(), "alpha");
    assert_eq!(h.app.search.as_deref(), Some("two"));
}

#[test]
fn conventional_search_keys() {
    let mut h = Harness::with_config("[keymap]\npreset = \"conventional\"");
    h.keys("ctrl+f");
    type_into_prompt(&mut h, "txt");
    h.send(Message::PromptSubmit);
    assert_eq!(h.under_cursor(), "one.txt");
    h.keys("f3");
    assert_eq!(h.under_cursor(), "two.txt");
    h.keys("shift+f3");
    assert_eq!(h.under_cursor(), "one.txt");
}

impl Harness {
    fn palette(&self) -> &Picker {
        self.app.picker.as_ref().expect("the picker is open")
    }

    /// Labels of the picker's matches, best first.
    fn palette_titles(&self) -> Vec<&str> {
        let picker = self.palette();
        picker
            .matches
            .iter()
            .map(|found| picker.items[found.index].label.as_str())
            .collect()
    }

    fn palette_selected(&self) -> &str {
        self.palette_titles()[self.palette().selected]
    }
}

#[test]
fn palette_lists_every_action_with_its_keys() {
    let mut h = Harness::new();
    h.keys(":");

    let palette = h.palette();
    assert_eq!(palette.items.len(), Action::ALL.len() - 1);
    assert_eq!(palette.matches.len(), palette.items.len());
    assert!(!h.palette_titles().contains(&"Command palette"));

    let keys = |action| {
        let item = palette
            .items
            .iter()
            .find(|item| item.target == Target::Run(action))
            .unwrap();
        item.detail.as_str()
    };
    assert_eq!(keys(Action::Quit), "q");
    assert_eq!(keys(Action::CursorDown), "j  down");
    assert_eq!(keys(Action::CursorTop), "g g  home");
}

#[test]
fn palette_filters_and_runs_the_top_match() {
    let mut h = Harness::new();
    h.keys(":");
    h.send(Message::PickerInput("hidden".into()));
    assert_eq!(h.palette_titles(), ["Show or hide hidden files"]);

    h.send(Message::PickerSubmit);
    assert!(h.app.picker.is_none());
    assert!(h.names().contains(&".hidden"));
}

#[test]
fn palette_can_open_a_prompt() {
    let mut h = Harness::new();
    h.keys(":");
    h.send(Message::PickerInput("new fold".into()));
    assert_eq!(h.palette_selected(), "New folder");
    h.send(Message::PickerSubmit);

    assert!(matches!(h.app.prompt, Some(Prompt::NewDir { .. })));
    h.send(Message::PromptInput("from-palette".into()));
    h.send(Message::PromptSubmit);
    assert!(h.root.join("from-palette").is_dir());
}

#[test]
fn palette_arrow_keys_move_and_wrap() {
    let mut h = Harness::new();
    h.keys(":");
    let titles: Vec<String> = h.palette_titles().iter().map(|t| t.to_string()).collect();
    let last = titles.len() - 1;

    h.keys("down");
    assert_eq!(h.palette_selected(), titles[1]);
    h.keys("ctrl+n");
    assert_eq!(h.palette_selected(), titles[2]);
    h.keys("ctrl+p up");
    assert_eq!(h.palette_selected(), titles[0]);

    h.keys("up");
    assert_eq!(h.palette_selected(), titles[last], "up from the top wraps");
    assert_eq!(
        h.palette().first,
        last + 1 - picker::ROWS,
        "the list scrolls to show the selection"
    );
    h.keys("down");
    assert_eq!(h.palette_selected(), titles[0]);
    assert_eq!(h.palette().first, 0);

    for _ in 0..picker::ROWS {
        h.keys("down");
    }
    assert_eq!(h.palette().selected, picker::ROWS);
    assert_eq!(h.palette().first, 1);
}

#[test]
fn palette_typing_never_reaches_the_file_list() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    h.keys(":");
    // "q", "D" and "j" are bound in the keymap; here they are just letters.
    h.keys("q D j");
    assert!(!h.exited);
    assert!(h.app.prompt.is_none());
    assert_eq!(h.under_cursor(), "one.txt");

    h.keys("esc");
    assert!(h.app.picker.is_none());
    h.keys("j");
    assert_eq!(
        h.under_cursor(),
        "three.tar.gz",
        "keys work again once closed"
    );
}

#[test]
fn palette_runs_a_clicked_row_and_ignores_no_match() {
    let mut h = Harness::new();
    h.keys(":");
    h.send(Message::PickerInput("zzzz".into()));
    assert!(h.palette_titles().is_empty());
    h.keys("down");
    h.send(Message::PickerSubmit);
    assert!(h.app.picker.is_none(), "enter with no match just closes");

    h.keys(":");
    h.send(Message::PickerInput("go".into()));
    let position = h
        .palette_titles()
        .iter()
        .position(|title| *title == "Go to last item")
        .unwrap();
    h.send(Message::PickerChoose(position));
    assert_eq!(h.under_cursor(), "two.txt");

    h.keys(":");
    h.send(Message::PickerClose);
    assert!(h.app.picker.is_none());
}

#[test]
fn palette_opens_from_the_conventional_keymap() {
    let mut h = Harness::with_config("[keymap]\npreset = \"conventional\"");
    h.keys("ctrl+P");
    h.send(Message::PickerInput("quit".into()));
    assert_eq!(h.palette_selected(), "Quit");
    assert_eq!(h.palette().items.last().unwrap().detail, "ctrl+q");
    h.send(Message::PickerSubmit);
    assert!(h.exited);
}

#[test]
fn file_finder_reveals_a_file_deep_in_the_tree() {
    let mut h = Harness::new();
    h.keys("f");
    assert_eq!(h.palette().kind, picker::Kind::Files);
    assert!(!h.palette().loading, "the tree has been collected");
    assert_eq!(
        h.palette_titles(),
        [
            "alpha/",
            "beta/",
            "one.txt",
            "three.tar.gz",
            "two.txt",
            "alpha/inner.txt"
        ],
        "nearest levels first, hidden files left out"
    );

    h.send(Message::PickerInput("inn".into()));
    assert_eq!(h.palette_titles(), ["alpha/inner.txt"]);
    h.send(Message::PickerSubmit);

    assert!(h.app.picker.is_none());
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    assert_eq!(h.under_cursor(), "inner.txt");
    h.keys("H");
    assert_eq!(
        h.app.browser().cwd,
        h.root,
        "revealing is a normal step in the history"
    );
}

#[test]
fn file_finder_reveals_folders_and_follows_the_hidden_setting() {
    let mut h = Harness::new();
    h.keys("f");
    h.send(Message::PickerInput("beta".into()));
    h.send(Message::PickerSubmit);
    assert_eq!(
        h.app.browser().cwd,
        h.root,
        "a folder in this directory is selected, not entered"
    );
    assert_eq!(h.under_cursor(), "beta");

    h.keys(". f");
    assert!(h.palette_titles().contains(&".hidden"));
}

#[test]
fn late_or_stale_walk_results_are_ignored() {
    let mut h = Harness::new();
    let walked = Arc::new(walk::walk(&h.root, false, 100));

    h.send(Message::Walked(h.root.clone(), walked.clone()));
    assert!(h.app.picker.is_none(), "no picker is open");

    h.keys(":");
    h.send(Message::Walked(h.root.clone(), walked.clone()));
    assert_eq!(h.palette().kind, picker::Kind::Commands);
    assert_eq!(h.palette().items.len(), Action::ALL.len() - 1);

    h.keys("esc f");
    let before = h.palette().items.len();
    h.send(Message::Walked(h.root.join("alpha"), walked));
    assert_eq!(
        h.palette().items.len(),
        before,
        "results for another folder"
    );
}

#[test]
fn jump_lists_visited_folders_and_goes_there() {
    let mut h = Harness::new();
    h.keys("z");
    assert_eq!(h.palette().kind, picker::Kind::Jump);
    assert!(
        h.palette_titles().is_empty(),
        "only the current folder so far"
    );
    assert_eq!(h.palette().empty_text(), "No folders visited yet");
    h.keys("esc");

    h.keys("l h j l h");
    assert_eq!(h.app.browser().cwd, h.root);
    h.keys("z");
    let mut titles: Vec<String> = h.palette_titles().iter().map(|t| t.to_string()).collect();
    titles.sort();
    assert_eq!(
        titles,
        [
            h.root.join("alpha").display().to_string(),
            h.root.join("beta").display().to_string()
        ],
        "visited folders other than the current one"
    );

    h.send(Message::PickerInput("alp".into()));
    h.send(Message::PickerSubmit);
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
}

#[test]
fn visits_are_saved_and_frequent_folders_rank_first() {
    let mut h = Harness::new();
    h.keys("l h l h j l h");

    let saved = Frecency::load(&h.state.join("frecency.tsv"));
    assert_eq!(saved, h.app.frecency);
    let ranked = saved.ranked(now());
    // root: 4 visits, alpha: 2, beta: 1.
    assert_eq!(
        ranked,
        [
            h.root.as_path(),
            &h.root.join("alpha"),
            &h.root.join("beta")
        ]
    );
}

#[test]
fn a_vanished_folder_drops_out_of_the_jump_list() {
    let mut h = Harness::new();
    h.keys("l h");
    fs::remove_dir_all(h.root.join("alpha")).unwrap();

    h.keys("z");
    h.send(Message::PickerSubmit);
    assert_eq!(h.app.browser().cwd, h.root);
    assert!(h.app.status.is_error);

    h.keys("z");
    assert!(h.palette_titles().is_empty());
    let saved = Frecency::load(&h.state.join("frecency.tsv"));
    assert_eq!(saved.ranked(now()), [h.root.as_path()]);
}

#[test]
fn palette_offers_the_finders() {
    let mut h = Harness::new();
    h.keys(":");
    h.send(Message::PickerInput("find".into()));
    assert_eq!(h.palette_selected(), "Find file");
    assert_eq!(h.palette().item_at(0).unwrap().detail, "f");
    h.send(Message::PickerSubmit);
    assert_eq!(h.palette().kind, picker::Kind::Files);
}

#[test]
fn tabs_open_switch_and_close() {
    let mut h = Harness::new();
    h.keys("j t");
    assert_eq!(h.app.tabs.len(), 2);
    assert_eq!(h.app.active, 1);
    assert_eq!(
        h.app.browser().cwd,
        h.root,
        "a new tab starts where you are"
    );
    assert_eq!(h.under_cursor(), "beta", "with the cursor where it was");

    h.keys("k l");
    assert_eq!(h.tab_titles(), ["root", "alpha"]);
    h.keys("g t");
    assert_eq!(h.app.active, 0);
    assert_eq!(h.app.browser().cwd, h.root, "each tab keeps its own folder");
    assert_eq!(h.under_cursor(), "beta", "and its own cursor");
    h.keys("g T");
    assert_eq!(h.app.active, 1, "previous wraps around");
    h.keys("]");
    assert_eq!(h.app.active, 0);

    h.send(Message::TabPressed(1));
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    h.send(Message::TabPressed(7));
    assert_eq!(h.app.active, 1, "no such tab");

    h.keys("ctrl+w");
    assert_eq!(h.tab_titles(), ["root"]);
    assert_eq!(h.app.active, 0);
    assert!(!h.exited);
    h.keys("ctrl+w");
    assert!(h.exited, "closing the last tab closes the window");
}

#[test]
fn closing_an_earlier_tab_keeps_the_current_one() {
    let mut h = Harness::new();
    h.keys("t l t h j l");
    assert_eq!(h.tab_titles(), ["root", "alpha", "beta"]);
    assert_eq!(h.app.active, 2);

    h.send(Message::TabClosed(0));
    assert_eq!(h.tab_titles(), ["alpha", "beta"]);
    assert_eq!(h.app.active, 1);
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));
}

#[test]
fn a_new_tab_is_not_counted_as_a_visit() {
    let mut h = Harness::new();
    h.keys("t t w");
    let saved = h.app.frecency.serialize();
    assert!(saved.starts_with("1\t"), "one visit to the root: {saved}");
}

#[test]
fn split_panes_browse_independently() {
    let mut h = Harness::new();
    h.keys("tab");
    assert!(
        h.app.status.text.contains("split"),
        "nothing to switch to yet"
    );

    h.keys("w");
    assert_eq!(h.pane_titles(), ["root", "root"]);
    assert_eq!(h.app.tab().focus, 0, "the keyboard stays where it was");

    h.keys("tab l");
    assert_eq!(h.pane_titles(), ["root", "alpha"]);
    h.keys("tab j");
    assert_eq!(h.app.tab().focus, 0);
    assert_eq!(h.under_cursor(), "beta");

    // Clicking a row gives its pane the keyboard.
    let right = h.app.tab().panes[1].id;
    h.send(Message::RowPressed {
        browser: right,
        index: 0,
    });
    assert_eq!(h.app.tab().focus, 1);
    assert_eq!(h.under_cursor(), "inner.txt");

    // Unsplitting keeps the pane with the keyboard.
    h.keys("w");
    assert_eq!(h.pane_titles(), ["alpha"]);
    assert_eq!(h.app.tab().focus, 0);
}

#[test]
fn yank_in_one_pane_and_paste_in_the_other() {
    let mut h = Harness::new();
    h.keys("w tab l tab");
    h.cursor_to("one.txt");
    h.keys("y tab p");

    assert!(exists(&h.root.join("alpha/one.txt")));
    assert_eq!(h.names(), ["inner.txt", "one.txt"]);
    assert_eq!(h.under_cursor(), "one.txt");

    // A cut moves the file, and the pane it left is brought up to date too.
    h.keys("x tab");
    assert_eq!(h.app.tab().focus, 0);
    h.cursor_to("beta");
    h.keys("l p h");
    assert!(exists(&h.root.join("beta/one.txt")));
    h.keys("tab");
    assert_eq!(
        h.names(),
        ["inner.txt"],
        "the other pane saw the file leave"
    );
}

#[test]
fn both_panes_follow_changes_on_disk() {
    let mut h = Harness::new();
    h.keys("w tab l");
    fs::write(h.root.join("alpha/new.txt"), "").unwrap();
    fs::write(h.root.join("zzz.txt"), "").unwrap();
    for browser in &mut h.app.tabs[0].panes {
        browser.cwd_stamp = None;
    }
    h.send(Message::Watch);

    assert_eq!(h.names(), ["inner.txt", "new.txt"]);
    h.keys("tab");
    assert!(h.names().contains(&"zzz.txt"));
}

#[test]
fn dual_layout_starts_split_and_follows_the_config() {
    let mut h = Harness::with_config("[layout]\nmode = \"dual\"");
    assert_eq!(h.pane_titles(), ["root", "root"]);
    assert_eq!(h.names().len(), 5, "both panes are listed");
    h.keys("tab");
    assert_eq!(h.names().len(), 5);
    assert!(
        h.app.frecency.serialize().starts_with("1\t"),
        "starting split is one visit"
    );

    h.keys("t");
    assert_eq!(h.pane_titles().len(), 2, "new tabs start split too");

    h.write_config("[layout]\nmode = \"single\"");
    assert!(h.app.tabs.iter().all(|tab| !tab.is_split()));
    h.write_config("[layout]\nmode = \"dual\"");
    assert!(h.app.tabs.iter().all(|tab| tab.is_split()));
}

#[test]
fn miller_layout_loads_the_parent_folder() {
    let mut h = Harness::with_config("[layout]\nmode = \"miller\"");
    let parent = h
        .app
        .browser()
        .parent
        .as_ref()
        .expect("the parent is loaded");
    assert_eq!(parent.path, h.root.parent().unwrap());
    assert!(
        parent
            .names
            .iter()
            .any(|name| name.name == "root" && name.is_dir)
    );

    h.keys("l");
    let parent = h.app.browser().parent.as_ref().unwrap();
    assert_eq!(parent.path, h.root);
    let names: Vec<&str> = parent.names.iter().map(|name| name.name.as_str()).collect();
    assert_eq!(
        names,
        ["alpha", "beta", "one.txt", "three.tar.gz", "two.txt"]
    );

    // A late answer for a folder that has been left is dropped.
    h.send(Message::Peeked {
        browser: 1,
        path: PathBuf::from("/elsewhere"),
        names: Vec::new(),
    });
    assert_eq!(h.app.browser().parent.as_ref().unwrap().path, h.root);
}

#[test]
fn single_layout_does_not_load_the_parent() {
    let h = Harness::new();
    assert!(h.app.browser().parent.is_none());
}

#[test]
fn a_listing_for_a_closed_tab_is_dropped() {
    let mut h = Harness::new();
    h.keys("t");
    let closed = h.app.browser().id;
    h.keys("ctrl+w");
    h.send(Message::Listed(
        Listing {
            browser: closed,
            generation: 1,
            path: h.root.join("alpha"),
            focus: Focus::Top,
            history: History::Push,
        },
        Ok(Vec::new()),
    ));
    assert_eq!(h.app.browser().cwd, h.root);
    assert_eq!(h.names().len(), 5);
}

#[test]
fn the_window_draws_in_every_layout() {
    for mode in ["single", "dual", "miller"] {
        let mut h = Harness::with_config(&format!("[layout]\nmode = \"{mode}\""));
        let _ = h.app.view();
        h.keys("t l w");
        let _ = h.app.view();
        h.keys(":");
        let _ = h.app.view();
    }
}

#[test]
fn each_folder_on_the_command_line_gets_a_tab() {
    let mut h = Harness::with_tabs("", &["", "alpha", "beta"]);
    assert_eq!(h.tab_titles(), ["root", "alpha", "beta"]);
    assert_eq!(h.app.active, 0);
    assert_eq!(h.names().len(), 5);
    h.keys("g t");
    assert_eq!(
        h.names(),
        ["inner.txt"],
        "background tabs are listed as well"
    );
}

/// Renders the window as it stands into `target/screenshots/<name>-….png`.
fn shoot(h: &Harness, name: &str) {
    shoot_sized(h, name, INITIAL_WINDOW);
}

/// As [`shoot`], of a window of another size. The app is told the size
/// with `Message::Resized`; this is only how much of it is drawn.
fn shoot_sized(h: &Harness, name: &str, size: (f32, f32)) {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    fs::create_dir_all(&directory).unwrap();
    // An existing image would be compared against instead of replaced.
    for entry in fs::read_dir(&directory).unwrap().flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        if file.starts_with(&format!("{name}-")) {
            fs::remove_file(entry.path()).unwrap();
        }
    }

    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(size.0, size.1),
        h.app.view(),
    );
    let snapshot = ui.snapshot(&h.app.theme()).unwrap();
    assert!(snapshot.matches_image(directory.join(name)).unwrap());
}

/// Renders the window without opening one, for looking at layouts. Run with
///
/// ```text
/// ICED_TEST_BACKEND=tiny-skia cargo test -p dhd -- --ignored renders_screenshots
/// ```
///
/// and find the images in `target/screenshots`.
#[test]
#[ignore = "writes images for a person to look at"]
fn renders_screenshots() {
    let mut h = Harness::with_tabs("", &["", "alpha", "beta"]);
    fs::write(
        h.root.join("two.rs"),
        "fn main() {\n    let chevrons = 7;\n    println!(\"{chevrons} locked\");\n}\n",
    )
    .unwrap();
    image::RgbaImage::from_fn(320, 200, |x, y| {
        image::Rgba([(x * 255 / 320) as u8, (y * 255 / 200) as u8, 160, 255])
    })
    .save(h.root.join("gate.png"))
    .unwrap();
    h.keys("ctrl+r");
    shoot(&h, "preview-folder");
    h.cursor_to("two.rs");
    shoot(&h, "preview-code");
    h.cursor_to("gate.png");
    shoot(&h, "preview-picture");
    h.cursor_to("three.tar.gz");
    shoot(&h, "preview-nothing");
    h.keys("g g j space j");
    shoot(&h, "tabs");
    h.keys("w tab g g l");
    shoot(&h, "split");
    h.keys("f");
    h.send(Message::PickerInput("txt".into()));
    shoot(&h, "find-file");
    h.keys("esc z");
    shoot(&h, "jump");

    let mut h = Harness::with_config("[layout]\nmode = \"miller\"");
    h.keys("l");
    shoot(&h, "miller");
}

#[test]
fn opening_a_file_hands_it_to_the_default_application() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    h.keys("l");
    assert_eq!(h.app.status.text, "Opened one.txt");
    assert_eq!(h.app.browser().cwd, h.root, "a file is not entered");
    OPENED.with_borrow(|opened| assert_eq!(*opened, [h.root.join("one.txt")]));
}

#[test]
fn narrow_lists_drop_columns_before_names() {
    use crate::view::Columns;
    let all = Columns {
        size: true,
        date: true,
    };

    let mut h = Harness::new();
    assert_eq!(h.app.columns(), all, "the default window has room");
    h.keys("w");
    assert_eq!(
        h.app.columns(),
        Columns {
            size: true,
            date: false
        },
        "two lists beside the sidebar and preview: the date goes first"
    );

    h.send(Message::Resized(iced::Size::new(900.0, 700.0)));
    assert_eq!(
        h.app.columns(),
        Columns {
            size: false,
            date: false
        },
        "then the size"
    );
    h.send(Message::Resized(iced::Size::new(1500.0, 800.0)));
    assert_eq!(h.app.columns(), all);

    let h = Harness::with_config("[layout]\npanes = [\"files\"]\nmode = \"dual\"");
    assert_eq!(h.app.columns(), all, "without side panes two lists fit");
}

#[test]
fn a_finished_operation_leaves_no_job_behind() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    h.keys("y p");
    assert!(h.app.jobs.is_empty());
    assert_eq!(h.app.job_status(), None);
    assert_eq!(h.app.status.text, "Copied 1 item");
}

#[test]
fn running_operations_show_progress() {
    let mut h = Harness::new();
    h.fake_job("Copying", 5);
    assert_eq!(
        h.app.job_status().as_deref(),
        Some("Copying 1 of 5…  ·  ctrl+c to stop")
    );

    let control = h.fake_job("Moving", 1);
    assert_eq!(
        h.app.job_status().as_deref(),
        Some("Moving… +1 more  ·  ctrl+c to stop"),
        "the newest operation is the one shown"
    );
    let _ = h.app.view();

    h.write_config("[keymap.bind]\n\"ctrl+c\" = \"none\"");
    assert_eq!(h.app.job_status().as_deref(), Some("Moving… +1 more"));
    drop(control);
}

#[test]
fn the_newest_operation_is_paused_and_let_go_on() {
    let mut h = Harness::new();
    h.keys("ctrl+z");
    assert_eq!(h.app.status.text, "Nothing is running");

    let first = h.fake_job("Copying", 3);
    let second = h.fake_job("Moving", 12);
    h.app.jobs[1].dest = Some(h.root.join("beta"));
    second.set_total(4 * 1024 * 1024);
    second.set_bytes(1024 * 1024);
    let now = std::time::Instant::now();
    let lately = [(now - Duration::from_secs(2), 0), (now, 1024 * 1024)];
    h.app.jobs[1].samples = lately.into();
    assert!(h.app.jobs[1].figures().ends_with("s left"));

    // Paused, it says so wherever it is shown, and says no speed.
    h.keys("ctrl+z");
    assert!(second.is_paused() && !first.is_paused());
    assert_eq!(h.app.status.text, "Moving is paused (ctrl+z lets it go on)");
    assert_eq!(h.app.jobs[1].title(), "Moving 1 of 12 to beta, paused");
    assert_eq!(h.app.jobs[1].figures(), "1.0 MiB of 4.0 MiB");
    assert_eq!(
        h.app.job_status().as_deref(),
        Some("Moving 1 of 12 (1.0 MiB), paused +1 more  ·  ctrl+z to go on")
    );
    assert!(h.app.jobs_keys().contains("ctrl+z lets it go on"));
    h.app.progress_panel = Some(true);
    let _ = h.app.view();

    // The same key lets it go on.
    h.keys("ctrl+z");
    assert!(!second.is_paused());
    assert_eq!(h.app.status.text, "Moving goes on");
    assert_eq!(h.app.jobs[1].title(), "Moving 1 of 12 to beta");
    assert!(h.app.jobs_keys().contains("ctrl+z pauses it"));
    assert!(h.app.job_status().unwrap().ends_with("ctrl+c to stop"));

    // One that is paused is let go on though another has begun since.
    h.keys("ctrl+z");
    let third = h.fake_job("Deleting", 2);
    h.keys("ctrl+z");
    assert!(!second.is_paused() && !third.is_paused());
    assert_eq!(h.app.status.text, "Moving goes on");
    drop(h.app.jobs.pop());

    // Stopped while paused, it is stopping, and is not paused any more.
    h.keys("ctrl+z");
    h.keys("ctrl+c");
    assert!(second.is_cancelled() && !second.is_paused());
    assert_eq!(h.app.jobs[1].title(), "Stopping…");
    h.keys("ctrl+z");
    assert_eq!(h.app.status.text, "It is stopping, and cannot be paused");
}

#[test]
fn stop_cancels_the_newest_operation() {
    let mut h = Harness::new();
    h.keys("ctrl+c");
    assert_eq!(h.app.status.text, "Nothing is running");

    let first = h.fake_job("Copying", 3);
    let second = h.fake_job("Deleting", 2);
    h.keys("ctrl+c");
    assert!(second.is_cancelled());
    assert!(!first.is_cancelled());
    assert_eq!(h.app.job_status().as_deref(), Some("Stopping…"));
}

#[test]
fn quitting_waits_for_running_operations() {
    let mut h = Harness::new();
    h.fake_job("Copying", 3);

    h.keys("q");
    assert!(!h.exited);
    assert_eq!(
        h.app.status.text,
        "Still working: wait, or stop it with ctrl+c"
    );
    h.send(Message::CloseRequested);
    assert!(!h.exited, "the window's close button is held back too");
    h.keys("ctrl+w");
    assert!(!h.exited, "and so is closing the last tab");

    h.app.jobs.clear();
    h.send(Message::CloseRequested);
    assert!(h.exited);
}

#[test]
fn a_stopped_copy_reports_what_it_did() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("a.txt");
    fs::write(&source, "a").unwrap();
    let control = Control::new();
    control.cancel();
    let bin = dhd_core::undo::FolderBin::new(dir.path().join("bin"));

    let done = Op::Copy {
        sources: vec![source],
        dest: dir.path().to_path_buf(),
        clash: ops::Clash::KeepBoth,
        begun: Vec::new(),
    }
    .run(&control, &bin);
    assert_eq!(done.message, "Stopped before anything was done");
    assert!(!done.is_error);

    let done = Op::Move {
        sources: vec![dir.path().join("a.txt")],
        dest: dir.path().join("elsewhere"),
        clash: ops::Clash::KeepBoth,
        begun: Vec::new(),
    }
    .run(&control, &bin);
    assert!(
        !done.consumed_cut,
        "a stopped move keeps the cut for another try"
    );
}

#[test]
fn the_preview_follows_the_cursor() {
    let mut h = Harness::new();
    let Some(Content::Directory { names, total }) = h.preview() else {
        panic!("expected a folder preview, got {:?}", h.preview());
    };
    assert_eq!((names.len(), *total), (1, 1));
    assert_eq!(names[0].name, "inner.txt");

    h.keys("j");
    assert!(
        matches!(h.preview(), Some(Content::Directory { total: 0, .. })),
        "beta is empty"
    );
    h.keys("j");
    assert_eq!(h.preview_text(), "1");
    h.keys("G");
    assert_eq!(h.preview_text(), "2");
    let _ = h.app.view();
}

#[test]
fn the_preview_is_renewed_when_the_file_changes() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    assert_eq!(h.preview_text(), "1");

    fs::write(h.root.join("one.txt"), "line one\nline two\n").unwrap();
    h.keys("ctrl+r");
    assert_eq!(h.under_cursor(), "one.txt");
    assert_eq!(h.preview_text(), "line one\nline two");
}

#[test]
fn folder_previews_follow_the_hidden_setting() {
    let mut h = Harness::new();
    fs::write(h.root.join("alpha/.secret"), "").unwrap();
    h.keys("ctrl+r");
    assert!(matches!(
        h.preview(),
        Some(Content::Directory { total: 1, .. })
    ));

    h.keys(".");
    h.cursor_to("alpha");
    assert!(matches!(
        h.preview(),
        Some(Content::Directory { total: 2, .. })
    ));
}

#[test]
fn unreadable_kinds_say_why_in_the_preview() {
    let mut h = Harness::new();
    fs::write(h.root.join("blob"), [0u8, 1, 2, 3]).unwrap();
    h.keys("ctrl+r");
    h.cursor_to("blob");
    assert!(matches!(h.preview(), Some(Content::Nothing(reason)) if reason == "Binary file"));
    let _ = h.app.view();
}

#[test]
fn no_previews_are_loaded_without_a_preview_pane() {
    let mut h = Harness::with_config("[layout]\npanes = [\"sidebar\", \"files\"]");
    h.keys("j j");
    assert!(h.preview().is_none());

    h.write_config("");
    assert!(h.preview().is_some(), "bringing the pane back loads one");
}

#[test]
fn code_previews_are_coloured_in_the_configured_theme() {
    let mut h = Harness::new();
    fs::write(h.root.join("main.rs"), "fn main() {}\n").unwrap();
    h.keys("ctrl+r");
    h.cursor_to("main.rs");

    let colour_of_fn = |h: &Harness| match h.preview() {
        Some(Content::Code { lines, truncated }) => {
            assert!(!truncated);
            assert_eq!(lines[0][0].text, "fn");
            lines[0][0].color
        }
        other => panic!("expected coloured code, got {other:?}"),
    };
    assert_eq!(
        h.app.style.syntax, "OneHalfDark",
        "the default theme is dark"
    );
    let dark = colour_of_fn(&h);
    let _ = h.app.view();

    h.write_config("[theme]\nsurface = \"#f4f0e6\"");
    assert_eq!(
        h.app.style.syntax, "OneHalfLight",
        "auto follows the surface"
    );
    assert_ne!(
        colour_of_fn(&h),
        dark,
        "the preview is redone in the new theme"
    );

    h.write_config("[theme]\nsyntax = \"nord\"");
    assert_eq!(h.app.style.syntax, "Nord");
    assert!(!h.app.status.is_error);

    h.write_config("[theme]\nsyntax = \"no-such-theme\"");
    assert!(h.app.status.is_error);
    assert!(
        h.app
            .status
            .text
            .contains("no theme called \"no-such-theme\"")
    );
    assert!(
        h.app.status.text.contains("gruvbox-dark"),
        "the choices are listed"
    );
    assert_eq!(
        h.app.style.syntax, "OneHalfDark",
        "and a fitting theme is used"
    );
}

#[test]
fn plain_text_previews_stay_plain() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    assert!(matches!(h.preview(), Some(Content::Text(_))));
}

#[test]
fn plugin_commands_run_from_keys_and_the_palette() {
    let mut h = Harness::new();
    assert!(h.app.plugins.commands().is_empty());
    h.write_plugin(
        "tour.lua",
        r#"
        dhd.command {
            name = "into-alpha", title = "Tour: into alpha", key = "B",
            run = function(ctx)
                dhd.cd("alpha")
                dhd.notify(ctx.hovered:match("[^/]+$") .. " hovered, " .. #ctx.selected .. " selected")
            end,
        }
        dhd.command { name = "find-two", key = "j", run = function() dhd.reveal("two.txt") end }
        dhd.command { name = "broken", run = function() error("no good") end }
        dhd.command { name = "mixed", run = function(ctx)
            dhd.open(ctx.hovered)
            dhd.clipboard(ctx.hovered)
            dhd.run("toggle_hidden")
            dhd.run("nope")
        end }
        "#,
    );
    assert_eq!(h.app.status.text, "Plugins reloaded");

    // Its own key, since nothing else uses `B`.
    h.cursor_to("one.txt");
    h.keys("space j space B");
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    assert_eq!(h.app.status.text, "two.txt hovered, 2 selected");
    h.keys("h");

    // `j` was taken, so that command is reached from the palette instead.
    h.cursor_to("alpha");
    h.keys("j");
    assert_eq!(h.under_cursor(), "beta", "j still moves down");
    h.keys(":");
    for c in "find-two".chars() {
        let input = format!("{}{c}", h.palette().input);
        h.send(Message::PickerInput(input));
    }
    assert_eq!(h.palette_selected(), "find-two");
    h.send(Message::PickerSubmit);
    assert_eq!(h.under_cursor(), "two.txt");

    // The palette shows the key beside the title.
    h.keys(":");
    let tour = h
        .palette()
        .items
        .iter()
        .find(|item| item.label == "Tour: into alpha")
        .expect("plugin commands are listed");
    assert_eq!(tour.detail, "B");
    h.keys("esc");

    // A key from the config file.
    h.write_config("[keymap.bind]\n\"g b\" = \"broken\"\n\"g m\" = \"mixed\"");
    h.keys("g b");
    assert!(h.app.status.is_error);
    assert_eq!(h.app.status.text, "broken: tour/tour.lua:10: no good");

    h.cursor_to("one.txt");
    let hidden = h.app.show_hidden;
    h.keys("g m");
    OPENED.with(|opened| {
        assert_eq!(opened.borrow().last(), Some(&h.root.join("one.txt")));
    });
    COPIED.with_borrow(|copied| {
        assert_eq!(*copied, [h.root.join("one.txt").display().to_string()]);
    });
    assert_ne!(h.app.show_hidden, hidden, "built-in actions can be run");
    assert_eq!(h.app.status.text, "dhd.run: no action called \"nope\"");
}

#[test]
fn a_broken_plugin_is_reported_and_fixed_by_saving_it_again() {
    let mut h = Harness::new();
    h.write_plugin("oops.lua", "dhd.command { name = 'x' }");
    assert!(h.app.status.is_error);
    assert_eq!(
        h.app.status.text,
        "plugin oops: dhd.command: run is missing"
    );

    h.write_plugin(
        "oops.lua",
        "dhd.command { name = 'x', run = function() end }",
    );
    assert_eq!(h.app.status.text, "Plugins reloaded");
    assert_eq!(h.app.plugins.commands().len(), 1);
}

#[test]
fn a_plugin_can_preview_a_kind_of_file() {
    let mut h = Harness::new();
    fs::write(h.root.join("gate.addr"), "7 chevrons").unwrap();
    fs::write(h.root.join("code.addr"), "{}").unwrap();
    fs::write(h.root.join("skip.addr"), "left alone").unwrap();
    fs::write(h.root.join("bad.addr"), "").unwrap();
    fs::write(h.root.join("pic.addr"), "").unwrap();
    image::RgbaImage::from_pixel(8, 8, image::Rgba([0, 120, 200, 255]))
        .save(h.root.join("gate.png"))
        .unwrap();
    h.write_plugin(
        "addr.lua",
        r#"
        dhd.previewer {
            name = "address",
            extensions = { "addr" },
            preview = function(file)
                if file.name == "skip.addr" then return nil end
                if file.name == "bad.addr" then error("cannot dial") end
                if file.name == "pic.addr" then return { image = "gate.png" } end
                if file.name == "code.addr" then return { text = '{"locked": true}', syntax = "json" } end
                local f = assert(io.open(file.path))
                local body = f:read("a")
                f:close()
                return "Address: " .. body .. "\n" .. file.size .. " bytes"
            end,
        }
        "#,
    );
    h.keys("ctrl+r");

    h.cursor_to("gate.addr");
    assert_eq!(h.preview_text(), "Address: 7 chevrons\n10 bytes");

    h.cursor_to("code.addr");
    let Some(Content::Code { lines, .. }) = h.preview() else {
        panic!("expected coloured text, got {:?}", h.preview());
    };
    let text: String = lines[0].iter().map(|span| span.text.as_str()).collect();
    assert_eq!(text, r#"{"locked": true}"#);

    h.cursor_to("skip.addr");
    assert_eq!(
        h.preview_text(),
        "left alone",
        "declined: the built-in preview"
    );

    h.cursor_to("bad.addr");
    assert!(
        matches!(h.preview(), Some(Content::Nothing(why)) if why == "address: addr/addr.lua:7: cannot dial"),
        "{:?}",
        h.preview()
    );

    h.cursor_to("pic.addr");
    assert!(
        matches!(h.preview(), Some(Content::Picture { .. })),
        "{:?}",
        h.preview()
    );

    // Other files are untouched.
    h.cursor_to("one.txt");
    assert_eq!(h.preview_text(), "1");
}

#[test]
fn several_marked_entries_are_renamed_together() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    h.keys("space");
    h.cursor_to("two.txt");
    h.keys("space r");

    let bulk = |h: &Harness| match &h.app.prompt {
        Some(Prompt::BulkRename(bulk)) => bulk.clone(),
        other => panic!("expected the bulk rename, got {other:?}"),
    };
    assert_eq!(
        bulk(&h).paths,
        [h.root.join("one.txt"), h.root.join("two.txt")]
    );
    assert_eq!(bulk(&h).counts(), (0, 0), "nothing typed, nothing changes");
    let _ = h.app.view();

    // A pattern that cannot be used is explained and nothing happens.
    h.send(Message::BulkFind("(".into()));
    assert!(bulk(&h).plan.is_err());
    let _ = h.app.view();
    h.send(Message::PromptSubmit);
    assert!(h.app.status.is_error && h.app.status.text.starts_with("Find: "));
    assert!(
        h.app.prompt.is_some(),
        "the prompt stays open to be put right"
    );

    // Names that would clash are refused too.
    h.send(Message::BulkFind(String::new()));
    h.keys("tab");
    assert!(bulk(&h).in_replace);
    h.send(Message::BulkReplace("same".into()));
    assert_eq!(bulk(&h).counts(), (0, 2));
    let _ = h.app.view();
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.status.text, "2 items cannot be renamed like this");
    assert_eq!(
        h.names(),
        ["alpha", "beta", "one.txt", "three.tar.gz", "two.txt"]
    );

    h.send(Message::BulkReplace("note-{n}".into()));
    assert_eq!(bulk(&h).counts(), (2, 0));
    h.send(Message::PromptSubmit);
    assert!(h.app.prompt.is_none());
    assert_eq!(h.app.status.text, "Renamed 2 items");
    assert_eq!(
        h.names(),
        ["alpha", "beta", "note-1.txt", "note-2.txt", "three.tar.gz"]
    );
    assert!(h.app.browser().marked.is_empty());
    assert_eq!(h.under_cursor(), "note-1.txt");

    // A pattern, this time, and escape to back out.
    h.keys("space space r");
    h.send(Message::BulkFind("note-".into()));
    h.send(Message::BulkReplace("n".into()));
    assert_eq!(bulk(&h).counts(), (2, 0));
    h.keys("esc");
    assert!(h.app.prompt.is_none());
    assert!(h.names().contains(&"note-1.txt"));
    assert_eq!(h.app.browser().marked.len(), 2, "the marks are kept");

    // Typing with the overlay open never reaches the file list.
    h.keys("r");
    h.keys("j d q");
    assert!(matches!(h.app.prompt, Some(Prompt::BulkRename(_))));
    assert_eq!(h.names().len(), 5);
}

#[test]
fn one_marked_entry_is_renamed_the_ordinary_way() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    h.keys("space r");
    assert!(matches!(h.app.prompt, Some(Prompt::Rename { .. })));
}

#[test]
#[ignore = "writes images for a person to look at"]
fn renders_screenshots_of_bulk_rename() {
    let mut h = Harness::new();
    for name in [
        "IMG_0412.jpeg",
        "IMG_0413.jpeg",
        "IMG_0420.jpeg",
        "trip-02.jpeg",
    ] {
        fs::write(h.root.join(name), "").unwrap();
    }
    h.keys("ctrl+r");
    h.cursor_to("IMG_0412.jpeg");
    h.keys("space space space space r");
    h.send(Message::BulkReplace("trip-{n:02}".into()));
    shoot(&h, "bulk-rename");
}

#[test]
fn archives_are_made_and_unpacked() {
    let mut h = Harness::new();
    fs::remove_file(h.root.join("three.tar.gz")).unwrap();
    h.keys("ctrl+r");

    // One entry gives the archive its name, without the extension.
    h.cursor_to("one.txt");
    h.keys("E");
    let Some(Prompt::Compress { sources, input }) = &h.app.prompt else {
        panic!("expected the compress prompt, got {:?}", h.app.prompt);
    };
    assert_eq!(sources, &[h.root.join("one.txt")]);
    assert_eq!(input, "one.zip");
    let _ = h.app.view();
    h.keys("esc");

    // Several take the folder's name; the ending can be changed.
    h.cursor_to("alpha");
    h.keys("space");
    h.cursor_to("two.txt");
    h.keys("space E");
    let Some(Prompt::Compress { input, .. }) = &h.app.prompt else {
        panic!("expected the compress prompt, got {:?}", h.app.prompt);
    };
    assert_eq!(input, "root.zip");
    h.send(Message::PromptInput("pack.tar.zst".into()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.status.text, "Created pack.tar.zst");
    assert_eq!(h.under_cursor(), "pack.tar.zst");
    assert!(h.app.browser().marked.is_empty());

    // Unpacking makes a folder named after the archive.
    h.keys("e");
    assert_eq!(h.app.status.text, "Extracted 1 item");
    assert_eq!(h.under_cursor(), "pack");
    assert_eq!(
        fs::read_to_string(h.root.join("pack/alpha/inner.txt")).ok(),
        fs::read_to_string(h.root.join("alpha/inner.txt")).ok()
    );
    assert!(h.root.join("pack/two.txt").is_file());

    // The same name again is refused, and so is a name that is no archive.
    h.cursor_to("one.txt");
    h.keys("E");
    h.send(Message::PromptInput("pack.tar.zst".into()));
    h.send(Message::PromptSubmit);
    assert!(h.app.status.is_error, "{}", h.app.status.text);
    h.keys("E");
    h.send(Message::PromptInput("one.txt.bak".into()));
    h.send(Message::PromptSubmit);
    assert!(
        h.app
            .status
            .text
            .starts_with("End the archive's name with one of:")
    );

    h.cursor_to("one.txt");
    h.keys("e");
    assert_eq!(h.app.status.text, "Nothing here is an archive");

    // The ending offered comes from the config.
    h.write_config("[general]\narchive_format = \"tar.xz\"");
    h.cursor_to("beta");
    h.keys("E");
    assert!(
        matches!(&h.app.prompt, Some(Prompt::Compress { input, .. }) if input == "beta.tar.xz")
    );
    h.keys("esc");
    h.write_config("[general]\narchive_format = \"rar\"");
    assert!(
        h.app
            .status
            .text
            .contains("general.archive_format must be one of: zip")
    );
}

#[test]
fn every_archive_format_in_the_config_can_be_written() {
    for format in dhd_config::ARCHIVE_FORMATS {
        let ending = format!(".{format}");
        assert!(
            dhd_core::archive::WRITABLE.contains(&ending.as_str()),
            "{format}"
        );
    }
    assert_eq!(
        dhd_config::ARCHIVE_FORMATS.len(),
        dhd_core::archive::WRITABLE.len()
    );
}

/// A stick mounted on `alpha`, a camera card that is not mounted but can be
/// (on `beta`), and an internal drive that refuses.
fn pretend_drives(h: &mut Harness) -> [dhd_core::devices::Volume; 3] {
    use dhd_core::devices::Volume;
    let volume = |name: &str, mount_point: Option<PathBuf>, removable| Volume {
        device: h.root.join("dev").join(name),
        drive: h.root.join("dev").join(name),
        name: name.to_string(),
        mount_point,
        removable,
        size: 62_000_000_000,
        filesystem: "exfat".to_string(),
    };
    let drives = [
        volume("STICK", Some(h.root.join("alpha")), true),
        volume("CAMERA", None, true),
        volume("Windows", None, false),
    ];
    MOUNTABLE
        .lock()
        .unwrap()
        .insert(drives[1].device.clone(), h.root.join("beta"));
    h.send(Message::Devices(Ok(drives.to_vec())));
    drives
}

#[test]
fn a_phone_is_listed_with_the_drives_and_opened_as_a_folder() {
    use dhd_core::devices::Volume;
    let mut h = Harness::new();
    let portable = |name: &str, number: &str, kind: &str| Volume {
        device: h.root.join("dev/bus/usb/001").join(number),
        drive: h.root.join("dev/bus/usb/001").join(number),
        name: name.to_string(),
        mount_point: None,
        removable: true,
        size: 0,
        filesystem: kind.to_string(),
    };
    let phone = portable("Google Pixel 7", "012", "mtp");
    let locked = portable("Old Phone", "013", "mtp");
    let camera = portable("EOS 90D", "014", "ptp");
    // What the desktop shows the phone as, once it is unlocked.
    let shown = h.root.join("alpha");
    MOUNTABLE
        .lock()
        .unwrap()
        .insert(phone.device.clone(), shown.clone());
    h.send(Message::Devices(Ok(vec![
        phone.clone(),
        locked.clone(),
        camera.clone(),
    ])));
    let _ = h.app.view();

    // Among the drives, saying what each is and what it wants.
    h.keys("g d");
    assert_eq!(
        h.palette_titles(),
        ["Google Pixel 7", "Old Phone", "EOS 90D"]
    );
    assert_eq!(
        h.palette().items[0].detail,
        "phone  ·  unlock it, and allow file transfer on its screen"
    );
    assert!(h.palette().items[2].detail.starts_with("camera"));
    h.send(Message::PickerInput("pixel".to_string()));
    h.send(Message::PickerSubmit);
    assert_eq!(h.app.browser().cwd, shown);
    assert_eq!(h.app.status.text, "Opened Google Pixel 7");
    assert_eq!(h.names(), ["inner.txt"]);

    // Again, from the sidebar: it is only gone to.
    h.keys("h");
    h.send(Message::VolumePressed(phone.device.clone()));
    assert_eq!(h.app.browser().cwd, shown);

    // One that is locked says what to do about it, and nothing moves.
    h.send(Message::VolumePressed(locked.device.clone()));
    assert!(h.app.status.is_error);
    assert_eq!(
        h.app.status.text,
        "Could not open Old Phone: unlock it and choose file transfer on its screen, \
         then try again"
    );
    assert_eq!(h.app.browser().cwd, shown);

    // Its menu opens it; there is nothing to eject.
    h.send(Message::MenuOpen(MenuOn::Volume(camera.device.clone())));
    assert_eq!(menu_titles(&h), ["Open"]);
    h.send(Message::MenuClose);
    let _ = h.app.view();

    // The desktop lists the folder it shows the phone as among its
    // servers. Here the phone is listed once, with the drives, and is no
    // longer something waiting to be opened.
    use dhd_core::remote::{Remote, Via};
    let gvfs = h.root.join("gvfs");
    let its_folder = gvfs.join("mtp:host=Google_Pixel_7_1A2B");
    let camera_folder = gvfs.join("gphoto2:host=Canon_EOS_90D");
    fs::create_dir_all(&its_folder).unwrap();
    fs::write(its_folder.join("on the phone.txt"), "").unwrap();
    fs::create_dir_all(&camera_folder).unwrap();
    let server = Remote {
        name: "me@build (sftp)".to_string(),
        path: h.root.join("beta"),
        via: Via::Gvfs,
    };
    let folder_of = |path: &Path| Remote {
        name: path.file_name().unwrap().to_string_lossy().into_owned(),
        path: path.to_path_buf(),
        via: Via::Gvfs,
    };
    MOUNTABLE
        .lock()
        .unwrap()
        .insert(phone.device.clone(), its_folder.clone());
    h.send(Message::VolumePressed(phone.device.clone()));
    assert_eq!(h.app.browser().cwd, its_folder);
    h.send(Message::Remotes(vec![
        folder_of(&its_folder),
        server.clone(),
    ]));
    let listed = |h: &Harness| -> Vec<String> {
        h.app
            .network()
            .iter()
            .map(|remote| remote.name.clone())
            .collect()
    };
    assert_eq!(listed(&h), ["me@build (sftp)"]);
    assert_eq!(
        h.app
            .sidebar_lines()
            .iter()
            .flatten()
            .filter(|line| **line == its_folder)
            .count(),
        1
    );
    let _ = h.app.view();
    h.keys("g d");
    assert_eq!(
        h.palette_titles(),
        ["Google Pixel 7", "Old Phone", "EOS 90D", "me@build (sftp)"]
    );
    assert_eq!(
        h.palette().items[0].detail,
        format!("phone  ·  open  ·  {}", its_folder.display())
    );
    h.keys("esc");

    // Pressed again it is only gone to: no one is asked for it twice.
    MOUNTABLE.lock().unwrap().remove(&phone.device);
    h.keys("h");
    h.send(Message::VolumePressed(phone.device.clone()));
    assert_eq!(h.app.browser().cwd, its_folder);
    assert!(!h.app.status.is_error, "{}", h.app.status.text);

    // A camera's folder that something else opened: with one camera and
    // one such folder, there is no doubt whose it is.
    h.send(Message::Remotes(vec![
        folder_of(&its_folder),
        folder_of(&camera_folder),
        server.clone(),
    ]));
    assert_eq!(listed(&h), ["me@build (sftp)"]);
    h.send(Message::VolumePressed(camera.device.clone()));
    assert_eq!(h.app.browser().cwd, camera_folder);
    // The other phone was not opened from here, and nothing says the
    // folder is its: it is left waiting.
    h.send(Message::MenuOpen(MenuOn::Volume(locked.device.clone())));
    assert_eq!(menu_titles(&h), ["Open"]);
    h.send(Message::MenuClose);

    // Where the desktop lets go of it, so does the phone's own menu; and
    // it is spoken of by its own name.
    h.send(Message::VolumePressed(phone.device.clone()));
    h.send(Message::MenuOpen(MenuOn::Volume(phone.device.clone())));
    assert_eq!(
        menu_titles(&h),
        [
            "Open",
            "Open in a new tab",
            "-",
            "Disconnect",
            "-",
            "Properties"
        ]
    );
    pick_from_menu(&mut h, "Disconnect");
    assert!(EJECTED.lock().unwrap().contains(&its_folder));
    assert_eq!(h.app.status.text, "Disconnected from Google Pixel 7");
    assert!(!h.app.browser().cwd.starts_with(&its_folder));
    // Gone from what the desktop lists, it waits to be opened again.
    h.send(Message::Remotes(vec![server.clone()]));
    h.send(Message::MenuOpen(MenuOn::Volume(phone.device.clone())));
    assert_eq!(menu_titles(&h), ["Open"]);
    h.send(Message::MenuClose);

    // KDE keeps its own and closes it when unused: nothing to offer.
    let kde = Remote {
        name: "Pixel 7 (mtp)".to_string(),
        path: h.root.join("kio/mtp/Pixel 7"),
        via: Via::Kio,
    };
    fs::create_dir_all(&kde.path).unwrap();
    MOUNTABLE
        .lock()
        .unwrap()
        .insert(phone.device.clone(), kde.path.clone());
    h.send(Message::VolumePressed(phone.device.clone()));
    h.send(Message::Remotes(vec![kde.clone(), server.clone()]));
    assert_eq!(listed(&h), ["me@build (sftp)"]);
    h.send(Message::MenuOpen(MenuOn::Volume(phone.device.clone())));
    assert_eq!(
        menu_titles(&h),
        ["Open", "Open in a new tab", "-", "Properties"]
    );
    h.send(Message::MenuClose);
    let _ = h.app.view();

    // Unplugged, with its folder still about for a moment: there is no
    // phone to list it with, so it is not hidden.
    h.send(Message::Devices(Ok(vec![camera.clone()])));
    assert_eq!(listed(&h), ["Pixel 7 (mtp)", "me@build (sftp)"]);
}

#[test]
fn drives_are_opened_mounted_and_ejected() {
    let mut h = Harness::new();
    assert!(h.app.devices.is_empty(), "tests never list the real drives");
    let [stick, camera, windows] = pretend_drives(&mut h);
    let _ = h.app.view();

    // A mounted drive is simply gone to.
    h.send(Message::VolumePressed(stick.device.clone()));
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    let _ = h.app.view();

    // One that is not mounted is mounted first.
    h.send(Message::VolumePressed(camera.device.clone()));
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));
    assert_eq!(h.app.status.text, "Mounted CAMERA");

    h.send(Message::VolumePressed(windows.device.clone()));
    assert!(h.app.status.is_error);
    assert!(
        h.app.status.text.ends_with("Not authorized"),
        "{}",
        h.app.status.text
    );
    assert_eq!(h.app.browser().cwd, h.root.join("beta"), "nothing moved");

    // From the keyboard: the picker lists them with their details.
    pretend_drives(&mut h);
    h.keys("g d");
    // The drives alone: places have a picker of their own.
    let places = 0;
    assert_eq!(h.palette_titles(), ["STICK", "CAMERA", "Windows"]);
    let detail = &h.palette().items[places].detail;
    assert!(detail.starts_with("57.7 GiB  ·  exfat  ·  "), "{detail}");
    assert!(
        h.palette().items[places + 1]
            .detail
            .ends_with("not mounted")
    );
    h.send(Message::PickerInput("STICK".to_string()));
    h.send(Message::PickerSubmit);
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));

    // Ejecting sends every pane on the drive somewhere that will still exist.
    h.keys("t l");
    h.keys("g e");
    assert!(EJECTED.lock().unwrap().contains(&stick.device));
    assert_eq!(h.app.status.text, "STICK can be unplugged");
    for tab in &h.app.tabs {
        assert_eq!(tab.browser().cwd, h.root, "{:?}", tab.browser().cwd);
    }

    // Nothing to eject here.
    h.keys("g e");
    assert_eq!(
        h.app.status.text,
        "This folder is not on a drive or server to eject"
    );

    h.send(Message::Devices(Err("lsblk is not installed".into())));
    assert_eq!(
        h.app.status.text,
        "Could not list the drives: lsblk is not installed"
    );
    assert!(h.app.devices.is_empty());
}

#[test]
#[ignore = "writes images for a person to look at"]
fn renders_screenshots_of_drives() {
    let mut h = Harness::new();
    pretend_drives(&mut h);
    h.send(Message::GoTo(h.root.join("alpha")));
    shoot(&h, "drives");
}

#[test]
fn servers_are_connected_to_and_left() {
    use dhd_core::remote::{Remote, Via};

    let mut h = Harness::new();
    assert!(h.app.remotes.is_empty(), "tests never list the real mounts");
    // An address no other test uses.
    let address = format!(
        "sftp://me@host-{}/srv",
        h.root.display().to_string().len() + std::process::id() as usize
    );
    CONNECTABLE
        .lock()
        .unwrap()
        .insert(address.clone(), h.root.join("alpha"));

    // A wrong address keeps the prompt open and runs nothing.
    h.keys("g c");
    assert!(matches!(h.app.prompt, Some(Prompt::Connect { .. })));
    let _ = h.app.view();
    h.send(Message::PromptInput("example".into()));
    h.send(Message::PromptSubmit);
    assert!(h.app.status.text.starts_with("Not an address"));
    assert!(h.app.prompt.is_some());

    // One that cannot be reached says so.
    h.send(Message::PromptInput("smb://nowhere/share".into()));
    h.send(Message::PromptSubmit);
    assert!(h.app.prompt.is_none());
    assert_eq!(
        h.app.status.text,
        "Could not connect to smb://nowhere/share"
    );
    assert_eq!(h.app.browser().cwd, h.root);

    h.keys("g c");
    h.send(Message::PromptInput(format!("  {address} ")));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    assert_eq!(h.app.status.text, format!("Connected to {address}"));

    // Mounted locations are listed with the drives, and in the sidebar.
    let remote = |name: &str, folder: &str, via| Remote {
        name: name.to_string(),
        path: h.root.join(folder),
        via,
    };
    let remotes = vec![
        remote("me@build (sftp)", "alpha", Via::Gvfs),
        remote("//nas/films", "beta", Via::System),
    ];
    h.send(Message::Remotes(remotes.clone()));
    let _ = h.app.view();
    h.keys("g d");
    // With the server that was connected to, to connect to again.
    assert_eq!(
        h.palette_titles(),
        ["me@build (sftp)", "//nas/films", address.as_str()]
    );
    h.send(Message::PickerInput("nas".to_string()));
    h.send(Message::PickerSubmit);
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));

    // What the system mounted is not DHD's to take down.
    h.keys("g e");
    assert!(h.app.status.is_error);
    assert!(
        h.app.status.text.contains("mounted by the system"),
        "{}",
        h.app.status.text
    );

    h.send(Message::GoTo(h.root.join("alpha")));
    h.keys("g e");
    assert!(EJECTED.lock().unwrap().contains(&h.root.join("alpha")));
    assert_eq!(h.app.status.text, "Disconnected from me@build (sftp)");
    assert_eq!(h.app.browser().cwd, h.root, "the pane left first");
}

#[test]
fn a_file_is_chosen_for_another_program_instead_of_opened() {
    use crate::pick::{Kind, Pick};

    let mut h = Harness::picking(Pick::new(Kind::File));
    assert!(h.app.title().starts_with("Open file — "));
    let _ = h.app.view();

    // Folders are still entered.
    h.cursor_to("alpha");
    h.keys("enter");
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    assert!(!h.exited);
    h.keys("h");

    // Accepting on a folder chooses nothing.
    h.cursor_to("beta");
    h.keys("ctrl+enter");
    assert!(h.app.status.is_error && !h.exited);

    // One file is wanted, so two marked ones are refused.
    h.cursor_to("one.txt");
    h.keys("space space ctrl+enter");
    assert_eq!(h.app.status.text, "Only one file can be chosen");
    assert!(!h.exited);
    h.keys("esc");

    h.cursor_to("two.txt");
    h.keys("enter");
    assert!(h.exited);
    assert_eq!(h.chosen(), Some(vec![h.root.join("two.txt")]));
    OPENED.with_borrow(|opened| assert!(opened.is_empty(), "nothing was opened"));
}

#[test]
fn several_files_are_chosen_by_marking_them() {
    use crate::pick::{Filter, Kind, Pick};

    let mut pick = Pick::new(Kind::Files);
    pick.filters = vec![
        Filter::parse("Text:*.txt").unwrap(),
        Filter::parse("Everything:*").unwrap(),
    ];
    let mut h = Harness::picking(pick);
    assert_eq!(h.names(), ["alpha", "beta", "one.txt", "two.txt"]);
    let _ = h.app.view();

    // The other file type brings the rest into view, wherever one goes.
    h.keys("alt+f");
    assert_eq!(h.app.status.text, "Showing Everything");
    assert_eq!(
        h.names(),
        ["alpha", "beta", "one.txt", "three.tar.gz", "two.txt"]
    );
    h.send(Message::Run(Action::NextFilter));
    assert_eq!(h.names(), ["alpha", "beta", "one.txt", "two.txt"]);
    h.keys("l");
    assert_eq!(h.names(), ["inner.txt"]);
    h.keys("h");

    // A marked folder cannot be handed over as a file.
    h.cursor_to("beta");
    h.keys("space space ctrl+enter");
    assert_eq!(
        h.app.status.text,
        "Only files can be chosen: unmark the rest"
    );
    h.keys("esc");
    assert!(!h.exited, "the first escape only clears the marks");

    h.cursor_to("one.txt");
    h.keys("space space");
    h.send(Message::Run(Action::Choose));
    assert!(h.exited);
    assert_eq!(
        h.chosen(),
        Some(vec![h.root.join("one.txt"), h.root.join("two.txt")])
    );
}

#[test]
fn folders_are_chosen_by_standing_in_them_or_marking_them() {
    use crate::pick::{Kind, Pick};

    let mut h = Harness::picking(Pick::new(Kind::Folder));
    assert_eq!(h.names(), ["alpha", "beta"], "files are not shown");
    h.keys("l");
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    assert!(h.names().is_empty());
    h.keys("ctrl+enter");
    assert!(h.exited);
    assert_eq!(h.chosen(), Some(vec![h.root.join("alpha")]));

    let mut h = Harness::picking(Pick::new(Kind::Folders));
    h.keys("ctrl+a ctrl+enter");
    assert_eq!(
        h.chosen(),
        Some(vec![h.root.join("alpha"), h.root.join("beta")])
    );

    let mut h = Harness::picking(Pick::new(Kind::Folder));
    h.cursor_to("beta");
    h.keys("space ctrl+enter");
    assert_eq!(h.chosen(), Some(vec![h.root.join("beta")]));
}

#[test]
fn a_name_to_save_under_is_asked_for() {
    use crate::pick::{Kind, Pick};

    let mut pick = Pick::new(Kind::Save);
    pick.name = "draft.txt".into();
    let mut h = Harness::picking(pick);
    assert_eq!(h.names().len(), 5, "everything is shown");
    let _ = h.app.view();

    h.keys("ctrl+enter");
    let Some(Prompt::SaveAs { input }) = &h.app.prompt else {
        panic!("no name prompt");
    };
    assert_eq!(input, "draft.txt");
    let _ = h.app.view();

    // Names that cannot be saved under keep the prompt open.
    for (name, complaint) in [
        ("  ", "Type a name to save under"),
        (
            "alpha/x.txt",
            "A name cannot contain /: go to the folder first",
        ),
        ("alpha", "alpha is a folder"),
    ] {
        h.send(Message::PromptInput(name.into()));
        h.send(Message::PromptSubmit);
        assert_eq!(h.app.status.text, complaint);
        assert!(matches!(h.app.prompt, Some(Prompt::SaveAs { .. })) && !h.exited);
    }

    // A name that is taken is asked about first.
    h.send(Message::PromptInput("one.txt".into()));
    h.send(Message::PromptSubmit);
    assert!(matches!(
        h.app.prompt,
        Some(Prompt::ConfirmOverwrite { .. })
    ));
    let _ = h.app.view();
    h.keys("n");
    assert!(h.app.prompt.is_none() && !h.exited);

    // Opening a file offers its name.
    h.cursor_to("two.txt");
    h.keys("enter");
    let Some(Prompt::SaveAs { input }) = &h.app.prompt else {
        panic!("no name prompt");
    };
    assert_eq!(input, "two.txt");
    h.send(Message::PromptSubmit);
    h.keys("y");
    assert!(h.exited);
    assert_eq!(h.chosen(), Some(vec![h.root.join("two.txt")]));
    assert_eq!(
        fs::read_to_string(h.root.join("two.txt")).unwrap(),
        "2",
        "nothing is written"
    );

    let mut pick = Pick::new(Kind::Save);
    pick.name = "draft.txt".into();
    let mut h = Harness::picking(pick);
    h.keys("l ctrl+enter");
    h.send(Message::PromptInput(" notes.md ".into()));
    // The buttons work while the name is being typed; others do not.
    h.send(Message::Run(Action::GoHome));
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    h.send(Message::Run(Action::Choose));
    assert!(h.exited);
    assert_eq!(h.chosen(), Some(vec![h.root.join("alpha/notes.md")]));

    let mut h = Harness::picking(Pick::new(Kind::Save));
    h.keys("ctrl+enter");
    h.send(Message::Run(Action::Quit));
    assert!(h.exited);
    assert_eq!(h.chosen(), None);
}

#[test]
fn picking_can_be_given_up() {
    use crate::pick::{Kind, Pick};

    let mut h = Harness::picking(Pick::new(Kind::Files));
    h.keys("q");
    assert!(h.exited);
    assert_eq!(h.chosen(), None);

    let mut h = Harness::picking(Pick::new(Kind::Files));
    h.keys("esc");
    assert!(
        h.exited,
        "escape with nothing to clear closes, like a dialog"
    );
    assert_eq!(h.chosen(), None);

    let mut h = Harness::picking(Pick::new(Kind::Save));
    h.send(Message::Run(Action::Quit));
    assert!(h.exited);
    assert_eq!(h.chosen(), None);

    // The same keys do nothing of the kind in the file manager itself.
    let mut h = Harness::new();
    h.keys("esc ctrl+enter");
    assert!(!h.exited);
    assert_eq!(
        h.app.status.text,
        "No other program is waiting for a choice"
    );
    h.keys("alt+f");
    assert!(h.app.status.is_error);
    h.cursor_to("one.txt");
    assert_eq!(h.names().len(), 5);
}

#[test]
#[ignore = "writes screenshots; run it by name"]
fn renders_screenshots_of_picking() {
    use crate::pick::{Filter, Kind, Pick};

    let mut pick = Pick::new(Kind::Files);
    pick.title = Some("Attach files".into());
    pick.accept = Some("Attach".into());
    pick.filters = vec![
        Filter::parse("Text:*.txt").unwrap(),
        Filter::parse("Everything:*").unwrap(),
    ];
    let mut h = Harness::picking(pick);
    h.cursor_to("one.txt");
    h.keys("space");
    shoot(&h, "pick-files");

    let mut pick = Pick::new(Kind::Save);
    pick.name = "draft.txt".into();
    let mut h = Harness::picking(pick);
    h.keys("ctrl+enter");
    shoot(&h, "pick-save");
}

#[test]
fn a_folder_is_gone_to_by_typing_its_path() {
    let mut h = Harness::new();
    fs::create_dir(h.root.join("alps")).unwrap();
    let root = h.root.display().to_string();

    // The prompt starts from the folder being shown.
    h.keys("g l");
    let Some(Prompt::GoTo { input }) = &h.app.prompt else {
        panic!("no prompt");
    };
    assert_eq!(input, &format!("{root}/"));
    let _ = h.app.view();

    // Relative to here.
    h.send(Message::PromptInput("alpha".into()));
    h.send(Message::PromptSubmit);
    assert!(h.app.prompt.is_none());
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));

    h.keys("ctrl+l");
    h.send(Message::PromptInput(" ../beta/ ".into()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));

    // From the root, and back with the history.
    h.keys("g l");
    h.send(Message::PromptInput(format!("{root}/alpha/../alps")));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.browser().cwd, h.root.join("alps"));
    h.keys("H");
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));

    // A file: its folder, with the cursor on it.
    h.keys("g l");
    h.send(Message::PromptInput("../two.txt".into()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.browser().cwd, h.root);
    assert_eq!(h.under_cursor(), "two.txt");

    // Nowhere: said beside the text, which stays to be put right.
    h.keys("g l");
    h.send(Message::PromptInput("alhpa".into()));
    h.send(Message::PromptSubmit);
    assert!(h.app.status.is_error);
    assert_eq!(h.app.status.text, format!("{root}/alhpa is not there"));
    assert!(matches!(h.app.prompt, Some(Prompt::GoTo { .. })));
    let _ = h.app.view();
    h.send(Message::PromptInput("al".into()));
    assert!(h.app.status.text.is_empty(), "typing clears the complaint");

    // Tab fills in folder names.
    let typed = |h: &Harness| match &h.app.prompt {
        Some(Prompt::GoTo { input }) => input.clone(),
        other => panic!("{other:?}"),
    };
    h.keys("tab");
    assert_eq!(typed(&h), "alp");
    assert_eq!(h.app.status.text, "alpha  alps");
    h.send(Message::PromptInput("alph".into()));
    h.keys("tab");
    assert_eq!(typed(&h), "alpha/");
    assert!(h.app.status.text.is_empty());
    h.send(Message::PromptInput("o".into()));
    h.keys("tab");
    assert_eq!(typed(&h), "o", "files are not offered");
    assert!(h.app.status.is_error);

    h.keys("esc");
    assert!(h.app.prompt.is_none());
    assert_eq!(h.app.browser().cwd, h.root);
}

#[test]
#[ignore = "writes screenshots; run it by name"]
fn renders_screenshots_of_go_to() {
    let mut h = Harness::new();
    fs::create_dir(h.root.join("alps")).unwrap();
    h.keys("g l");
    h.send(Message::PromptInput("~/Dev/al".into()));
    h.send(Message::PromptInput("al".into()));
    h.keys("tab");
    shoot(&h, "go-to");
}

#[test]
fn an_archive_is_extracted_to_a_chosen_folder() {
    let mut h = Harness::new();
    fs::remove_file(h.root.join("three.tar.gz")).unwrap();
    h.keys("ctrl+r");
    let root = h.root.display().to_string();

    // Something to unpack: alpha/ (holding inner.txt) and one.txt.
    h.cursor_to("alpha");
    h.keys("space");
    h.cursor_to("one.txt");
    h.keys("space E");
    h.send(Message::PromptInput("pack.zip".into()));
    h.send(Message::PromptSubmit);
    assert!(h.root.join("pack.zip").is_file());

    // Not an archive: nothing is asked.
    h.cursor_to("two.txt");
    h.keys("alt+e");
    assert!(h.app.prompt.is_none() && h.app.status.is_error);

    // The folder offered is one named after the archive, here.
    h.cursor_to("pack.zip");
    h.keys("alt+e");
    let Some(Prompt::ExtractTo { input, .. }) = &h.app.prompt else {
        panic!("no prompt: {:?}", h.app.prompt);
    };
    assert_eq!(input, &format!("{root}/pack/"));
    let _ = h.app.view();
    h.send(Message::PromptSubmit);
    assert!(h.app.prompt.is_none());
    assert_eq!(h.app.status.text, "Extracted 1 item");
    assert_eq!(
        fs::read_to_string(h.root.join("pack/one.txt")).unwrap(),
        "1"
    );
    assert!(h.root.join("pack/alpha/inner.txt").is_file());
    assert_eq!(h.under_cursor(), "pack");

    // Anywhere else can be typed, Tab helping; nothing there is replaced.
    fs::write(h.root.join("beta/one.txt"), "mine").unwrap();
    h.cursor_to("pack.zip");
    h.keys("alt+e");
    h.send(Message::PromptInput("be".into()));
    h.keys("tab");
    let Some(Prompt::ExtractTo { input, .. }) = &h.app.prompt else {
        panic!("no prompt");
    };
    assert_eq!(input, "beta/");
    h.send(Message::PromptSubmit);
    assert!(h.app.status.is_error);
    assert_eq!(
        h.app.status.text,
        "Extracted 1 item, 1 item already there and left as it was"
    );
    assert_eq!(
        fs::read_to_string(h.root.join("beta/one.txt")).unwrap(),
        "mine"
    );
    assert!(h.root.join("beta/alpha/inner.txt").is_file());

    // A file is not a place to extract to.
    h.cursor_to("pack.zip");
    h.keys("alt+e");
    h.send(Message::PromptInput("two.txt".into()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.status.text, format!("{root}/two.txt is not a folder"));
    assert!(matches!(h.app.prompt, Some(Prompt::ExtractTo { .. })));
    h.keys("esc");

    // With two panes, the other pane's folder is offered.
    h.keys("w tab");
    h.send(Message::GoTo(h.root.join("beta")));
    h.keys("tab");
    assert_eq!(h.app.browser().cwd, h.root);
    h.cursor_to("pack.zip");
    h.keys("alt+e");
    let Some(Prompt::ExtractTo { input, .. }) = &h.app.prompt else {
        panic!("no prompt");
    };
    assert_eq!(input, &format!("{root}/beta/pack/"));
    h.send(Message::PromptSubmit);
    assert!(h.root.join("beta/pack/alpha/inner.txt").is_file());
}

#[test]
fn the_desktop_colours_are_followed_and_the_blue_is_the_fallback() {
    let rgb = |color: iced::Color| color.into_rgba8();
    let mut h = Harness::new();
    let blue = rgb(h.app.style.accent);
    assert_eq!(
        blue,
        [0x4f, 0xb3, 0xd9, 0xff],
        "nothing to follow: the built-in blue"
    );

    // Matugen (or anything else) writes GTK's colours: picked up as it does.
    let gtk = h.config.parent().unwrap().join("gtk-4.0");
    fs::create_dir(&gtk).unwrap();
    fs::write(gtk.join("gtk.css"), "@import 'wallpaper-colors.css';").unwrap();
    fs::write(
        gtk.join("wallpaper-colors.css"),
        "@define-color view_bg_color #161f32;\n@define-color view_fg_color #e0e2ef;\n\
         @define-color accent_color #b2c5ff;\n@define-color sidebar_bg_color #232c3f;\n",
    )
    .unwrap();
    h.send(Message::Watch);
    assert_eq!(rgb(h.app.style.accent), [0xb2, 0xc5, 0xff, 0xff]);
    assert_eq!(rgb(h.app.style.background), [0x16, 0x1f, 0x32, 0xff]);
    let sidebar = h.app.style.part(&[("sidebar", &[])]);
    assert_eq!(rgb(sidebar.background.unwrap()), [0x23, 0x2c, 0x3f, 0xff]);
    assert!(!h.app.status.is_error);
    let _ = h.app.view();

    // A new wallpaper: the imported file changes, not the one that names it.
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(
        gtk.join("wallpaper-colors.css"),
        "@define-color view_bg_color #fdf8ff;\n@define-color view_fg_color #1c1b20;\n\
         @define-color accent_color #65558f;\n",
    )
    .unwrap();
    h.send(Message::Watch);
    assert_eq!(rgb(h.app.style.accent), [0x65, 0x55, 0x8f, 0xff]);
    assert_eq!(h.app.style.syntax, dhd_core::highlight::DEFAULT_LIGHT);

    // A colour written in the config stays put; the rest keep following.
    h.write_config("[theme]\naccent = \"#ff0000\"\n");
    h.send(Message::Watch);
    assert_eq!(rgb(h.app.style.accent), [0xff, 0x00, 0x00, 0xff]);
    assert_eq!(rgb(h.app.style.background), [0xfd, 0xf8, 0xff, 0xff]);

    // A theme.css beside the config, as a Matugen template writes it, comes
    // before GTK's colours.
    let own = h.config.parent().unwrap().join("theme.css");
    h.write_config("");
    h.send(Message::Watch);
    fs::write(
        &own,
        ":root {\n  --background: #101418;\n  --text: #e0e2e8;\n  --accent: #9ccbfb;\n}\n",
    )
    .unwrap();
    h.send(Message::Watch);
    assert_eq!(rgb(h.app.style.accent), [0x9c, 0xcb, 0xfb, 0xff]);
    // One that is wrong is said, and the blue stands in.
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(
        &own,
        "--background: #101418; --text: #e0e2e8; --accent: sky;",
    )
    .unwrap();
    h.send(Message::Watch);
    assert!(h.app.status.is_error, "{}", h.app.status.text);
    assert!(h.app.status.text.contains("\"sky\" is not a colour"));
    assert_eq!(rgb(h.app.style.accent), blue);

    // Naming the built-in theme: the blue, whatever the desktop says.
    fs::remove_file(&own).unwrap();
    h.write_config("[theme]\nname = \"dhd-dark\"\n");
    h.send(Message::Watch);
    assert_eq!(rgb(h.app.style.accent), blue);
}

#[test]
fn themes_are_css_files_tried_on_and_kept() {
    let rgb = |color: iced::Color| color.into_rgba8();
    let nord = [0x88, 0xc0, 0xd0, 0xff];
    let blue = [0x4f, 0xb3, 0xd9, 0xff];

    // A theme of one's own, beside the built-in ones.
    let mut h = Harness::new();
    let themes = h.config.parent().unwrap().join("themes");
    fs::create_dir(&themes).unwrap();
    fs::write(
        themes.join("mine.css"),
        ":root { --background: #000000; --text: #ffffff; --accent: #ff8800; --radius: 0; \
         --row-height: 40px; }",
    )
    .unwrap();

    h.keys("T");
    let picker = h.app.picker.as_ref().unwrap();
    assert_eq!(picker.items[0].label, "auto");
    assert!(picker.items.iter().any(|item| item.label == "mine"));
    assert!(picker.items.len() > 10);
    assert_eq!(picker.selected, 0, "the theme in use is the one selected");

    // Typing narrows the list and tries the first match on.
    h.send(Message::PickerInput("nord".to_string()));
    assert_eq!(rgb(h.app.style.accent), nord);
    let _ = h.app.view();
    // Escape takes it off again.
    h.keys("esc");
    assert!(h.app.picker.is_none());
    assert_eq!(rgb(h.app.style.accent), blue);
    assert_eq!(h.app.theme_name, "auto");
    assert!(!h.state.join("theme").exists());

    // Moving through the list tries each on; enter keeps it.
    h.keys("T");
    h.send(Message::PickerInput("mine".to_string()));
    assert_eq!(rgb(h.app.style.accent), [0xff, 0x88, 0x00, 0xff]);
    let row = h.app.style.part(&[("files", &[]), ("row", &[])]);
    assert_eq!(
        (row.border.radius.top_left, h.app.style.row_height),
        (0.0, 40.0)
    );
    let _ = h.app.view();
    h.send(Message::PickerInput("nor".to_string()));
    h.send(Message::PickerSubmit);
    assert!(h.app.picker.is_none());
    assert_eq!(rgb(h.app.style.accent), nord);
    assert_eq!(h.app.style.syntax, "Nord");
    assert_eq!(h.app.status.text, "Theme: nord");
    assert_eq!(fs::read_to_string(h.state.join("theme")).unwrap(), "nord\n");
    // It outlasts a reload of the config, and is the one selected next time.
    h.write_config("[theme]\nfont_size = 15\n");
    assert_eq!(rgb(h.app.style.accent), nord);
    h.keys("T");
    let picker = h.app.picker.as_ref().unwrap();
    assert_eq!(picker.item_at(picker.selected).unwrap().label, "nord");
    // Enter on a search that matches nothing changes nothing.
    h.send(Message::PickerInput("zzzz".to_string()));
    h.send(Message::PickerSubmit);
    assert!(h.app.picker.is_none());
    assert_eq!(rgb(h.app.style.accent), nord);

    // The theme's own file changing shows at once.
    fs::write(
        themes.join("nord.css"),
        "--background: #000; --text: #fff; --accent: #00ff00;",
    )
    .unwrap();
    h.send(Message::Watch);
    assert_eq!(rgb(h.app.style.accent), [0x00, 0xff, 0x00, 0xff]);
    fs::remove_file(themes.join("nord.css")).unwrap();
    h.send(Message::Watch);
    assert_eq!(rgb(h.app.style.accent), nord);

    // Naming a theme in the config file ends the pick.
    h.write_config("[theme]\nname = \"dracula\"\n");
    assert_eq!(h.app.theme_name, "dracula");
    assert_eq!(rgb(h.app.style.accent), [0xbd, 0x93, 0xf9, 0xff]);
    // A pick still holds for now, and says how long for.
    h.keys("T");
    h.send(Message::PickerInput("gruvbox-dark".to_string()));
    h.send(Message::PickerSubmit);
    assert_eq!(h.app.theme_name, "gruvbox-dark");
    assert!(
        h.app.status.text.contains("until DHD is closed"),
        "{}",
        h.app.status.text
    );
    // A name that is no theme is said, with the ones there are.
    h.write_config("[theme]\nname = \"dracul\"\n");
    assert!(h.app.status.is_error);
    assert!(
        h.app.status.text.contains("no theme called \"dracul\""),
        "{}",
        h.app.status.text
    );
    assert_eq!(rgb(h.app.style.accent), blue);

    // Every theme there is draws, and names a theme for code that exists.
    let mut h = Harness::new();
    for theme in dhd_config::themes::list(None) {
        h.keys("T");
        h.send(Message::PickerInput(theme.name.clone()));
        h.send(Message::PickerSubmit);
        assert_eq!(h.app.theme_name, theme.name);
        assert!(
            !h.app.status.is_error,
            "{}: {}",
            theme.name, h.app.status.text
        );
        assert_eq!(h.app.style.syntax_warning, None, "{}", theme.name);
        let _ = h.app.view();
    }
}

#[test]
fn the_window_frames_itself_to_suit_the_desktop() {
    use super::{Desktop, Frame};

    assert_eq!(Desktop::detect("KDE", false), Desktop::Other);
    assert_eq!(Desktop::detect("niri", false), Desktop::Tiling);
    assert_eq!(Desktop::detect("", true), Desktop::Tiling);
    assert_eq!(Desktop::detect("ubuntu:GNOME", false), Desktop::Gnome);
    assert_eq!(Desktop::detect("sway:wlroots", false), Desktop::Tiling);

    // No title bar: a hairline, rounded corners and all three buttons.
    let mut h = Harness::new();
    assert!(h.app.own_frame() && h.app.framed());
    assert_eq!(h.app.window_radius(), 10.0);
    assert_eq!(h.app.window_buttons(), (true, true));
    let _ = h.app.view();

    // Filling the screen squares the corners.
    h.send(Message::Maximized(true));
    assert!(!h.app.framed());
    assert_eq!(h.app.window_radius(), 0.0);
    let _ = h.app.view();
    h.send(Message::Maximized(false));

    // Where windows are tiled the compositor frames them.
    h.app.desktop = Desktop::Tiling;
    assert!(!h.app.framed());
    assert_eq!(h.app.window_buttons(), (false, false));
    let _ = h.app.view();
    h.app.desktop = Desktop::Gnome;
    assert_eq!(h.app.window_buttons(), (false, true));

    // The config has the last word.
    h.write_config("[window]\nbuttons = \"all\"\ncorner_radius = 4\n");
    assert_eq!(h.app.window_buttons(), (true, true));
    assert_eq!(h.app.window_radius(), 4.0);
    h.write_config("[window]\ndecorations = true\n");
    assert!(!h.app.own_frame() && !h.app.framed());
    assert_eq!(h.app.window_buttons(), (false, false));
    assert_eq!(h.app.window_radius(), 0.0);
    let _ = h.app.view();
    h.write_config("[window]\ncorner_radius = 99\n");
    assert!(h.app.status.is_error, "{}", h.app.status.text);

    // The close button leaves like the key does; the others only ask the
    // desktop.
    let mut h = Harness::new();
    h.send(Message::Window(Frame::Minimize));
    h.send(Message::Window(Frame::ToggleMaximize));
    h.send(Message::Window(Frame::Drag));
    assert!(!h.exited);
    h.send(Message::Window(Frame::Close));
    assert!(h.exited);

    // The header's arrows go where the keys go.
    let mut h = Harness::new();
    h.keys("l");
    h.send(Message::Run(Action::ParentDir));
    assert_eq!(h.app.browser().cwd, h.root);
    h.send(Message::Run(Action::Back));
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
}

/// The look, in the built-in colours and in the ones this desktop's Matugen
/// setup has written for GTK (read, never written).
#[test]
#[ignore = "writes screenshots; run it by name"]
fn renders_screenshots_of_the_look() {
    let dress = |h: &mut Harness| {
        fs::create_dir_all(h.root.join("Projects/dhd")).unwrap();
        fs::write(h.root.join("notes.md"), "# Notes\n\nSome *text*.\n").unwrap();
        pretend_drives(h);
        h.send(Message::GoTo(h.root.clone()));
        h.cursor_to("one.txt");
        h.keys("space");
        h.cursor_to("alpha");
    };

    let mut h = Harness::new();
    dress(&mut h);
    shoot(&h, "look-blue");

    let real = dirs::config_dir().unwrap().join("gtk-4.0");
    let mut h = Harness::new();
    let gtk = h.config.parent().unwrap().join("gtk-4.0");
    fs::create_dir(&gtk).unwrap();
    for entry in fs::read_dir(&real).into_iter().flatten().flatten() {
        if entry
            .path()
            .extension()
            .is_some_and(|ending| ending == "css")
        {
            let _ = fs::copy(entry.path(), gtk.join(entry.file_name()));
        }
    }
    h.send(Message::Watch);
    dress(&mut h);
    shoot(&h, "look-desktop");
}

/// Every built-in theme, one picture each, for a contact sheet.
#[test]
#[ignore = "writes screenshots; run it by name"]
fn renders_screenshots_of_every_theme() {
    for theme in dhd_config::themes::list(None) {
        let mut h = Harness::new();
        fs::create_dir_all(h.root.join("Projects/dhd")).unwrap();
        fs::write(
            h.root.join("two.rs"),
            "fn main() {\n    println!(\"hello\");\n}\n",
        )
        .unwrap();
        pretend_drives(&mut h);
        h.send(Message::GoTo(h.root.clone()));
        h.keys("T");
        h.send(Message::PickerInput(theme.name.clone()));
        h.send(Message::PickerSubmit);
        h.cursor_to("one.txt");
        h.keys("space");
        h.cursor_to("two.rs");
        shoot(&h, &format!("theme-{}", theme.name));
    }
}

#[test]
fn a_file_named_at_the_start_is_shown_in_its_folder() {
    // As "Show in folder" does it: dhd <file>.
    let h = Harness::with_tabs("", &["two.txt", "alpha", ".hidden"]);
    assert_eq!(h.tab_titles(), ["root", "alpha", "root"]);
    assert_eq!(h.app.browser().cwd, h.root);
    assert_eq!(h.under_cursor(), "two.txt");
    // A hidden file is shown, which takes showing hidden files.
    let last = &h.app.tabs[2].panes[0];
    assert_eq!(last.entries[last.cursor].name, ".hidden");
}

#[test]
fn a_number_typed_first_says_how_far_to_go() {
    let mut h = Harness::new();
    let root = h.root.clone();
    for number in 10..40 {
        fs::write(root.join(format!("file-{number}.txt")), "").unwrap();
    }
    h.keys("ctrl+r g g");
    let at = |h: &Harness| h.app.browser().cursor;
    let last = h.app.browser().entries.len() - 1;
    assert!(last > 30);
    assert_eq!(at(&h), 0);

    // Down and up by a number, with the letters and with the arrows. The
    // number is shown while it waits for its key, and gone once used.
    h.keys("5");
    assert_eq!((h.app.count, h.app.pending_keys().as_str()), (Some(5), "5"));
    let _ = h.app.view();
    h.keys("j");
    assert_eq!((at(&h), h.app.count), (5, None));
    h.keys("1 2 down");
    assert_eq!(at(&h), 17);
    h.keys("3 k");
    assert_eq!(at(&h), 14);
    h.keys("1 0 up");
    assert_eq!(at(&h), 4);
    // Without a number the keys go one, as ever.
    h.keys("j");
    assert_eq!(at(&h), 5);
    // Further than there is to go is as far as there is.
    h.keys("9 9 9 j");
    assert_eq!(at(&h), last);
    h.keys("9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 9 k");
    assert_eq!(at(&h), 0);

    // The keys for the first and the last entry go to the one of that
    // number, counted from one. The number comes before the whole binding.
    h.keys("7 G");
    assert_eq!(at(&h), 6);
    h.keys("1 2 g");
    assert_eq!(h.app.pending_keys(), "12 g");
    assert_eq!(h.app.hint_heading(), "12 g …");
    h.keys("g");
    assert_eq!((at(&h), h.app.count), (11, None));
    h.keys("G");
    assert_eq!(at(&h), last);

    // A nought begins no number, and counts inside one.
    h.keys("g g 0");
    assert_eq!(h.app.count, None);
    h.keys("j");
    assert_eq!(at(&h), 1);
    h.keys("g g 2 0 j");
    assert_eq!(at(&h), 20);

    // Escape takes the number back and does no more: the marks stay.
    h.keys("g g space");
    assert_eq!(h.app.browser().marked.len(), 1);
    h.keys("4 esc");
    assert_eq!(h.app.count, None);
    assert_eq!(h.app.browser().marked.len(), 1);
    h.keys("j");
    assert_eq!(at(&h), 2);
    h.keys("esc");
    assert!(h.app.browser().marked.is_empty());

    // A key that does not move is done once, whatever the number: five
    // things are not trashed by a slip.
    h.keys("g g");
    let first = h.under_cursor().to_string();
    let listed = h.app.browser().entries.len();
    h.keys("5 d");
    assert_eq!(h.app.browser().entries.len(), listed - 1);
    assert!(!h.names().contains(&first.as_str()));
    assert_eq!(h.app.count, None);
    h.keys("u");
    // A key bound to nothing drops the number with itself.
    h.keys("g g 5 K j");
    assert_eq!(at(&h), 1);

    // A number is not carried into a question, a list or a menu.
    h.keys("g g 6 :");
    assert!(h.app.picker.is_some());
    h.keys("esc");
    assert_eq!(h.app.count, None);
    h.keys("j");
    assert_eq!(at(&h), 1);

    // A digit bound to something is that, and no number.
    h.write_config("[keymap.bind]\n\"3\" = \"cursor_bottom\"\n");
    h.keys("g g 3");
    assert_eq!((at(&h), h.app.count), (last, None));
    h.keys("g g 2 j");
    assert_eq!(at(&h), 2);

    // In a grid the keys that go along a row count too, and the ones
    // that go down go that many rows.
    h.write_config("");
    h.keys(", g g g 3 l");
    assert_eq!(at(&h), 3);
    h.keys("2 h");
    assert_eq!(at(&h), 1);
    let (_, columns) = h.app.pitch(h.app.browser());
    assert!(columns > 1);
    h.keys("2 j");
    assert_eq!(at(&h), 1 + 2 * columns);
    h.keys(", g");

    // The other keys count the same.
    h.write_config("[keymap]\npreset = \"conventional\"\n");
    h.keys("home 4 down");
    assert_eq!(at(&h), 4);
    h.keys("9 home");
    assert_eq!(at(&h), 8);
}

#[test]
fn the_entries_can_be_numbered_to_count_by() {
    use dhd_config::Numbers;
    let mut h = Harness::new();
    let numbers = |h: &Harness| -> Vec<Option<usize>> {
        let browser = h.app.browser();
        (0..browser.entries.len())
            .map(|index| h.app.row_number(browser, index))
            .collect()
    };
    let listed = h.app.browser().entries.len();
    assert!(listed >= 5);
    h.keys("g g");

    // None, until asked for.
    assert_eq!(h.app.config.layout.numbers, Numbers::Off);
    assert!(numbers(&h).iter().all(Option::is_none));

    // From the cursor: each entry has how far it is, and the one under
    // the cursor its place in the list. They follow the cursor.
    h.keys(", #");
    assert_eq!(h.app.status.text, "Entries are numbered from the cursor");
    assert_eq!(numbers(&h)[..4], [Some(1), Some(1), Some(2), Some(3)]);
    let _ = h.app.view();
    h.keys("2 j");
    assert_eq!(
        numbers(&h)[..5],
        [Some(2), Some(1), Some(3), Some(1), Some(2)]
    );
    // What a number says is how far the keys go.
    let wanted = h.app.browser().entries[4].name.clone();
    h.keys("2 j");
    assert_eq!(h.under_cursor(), wanted);
    let _ = h.app.view();

    // From the top: each entry's place, wherever the cursor is.
    h.keys(", #");
    assert_eq!(h.app.status.text, "Entries are numbered from the top");
    assert_eq!(numbers(&h), (1..=listed).map(Some).collect::<Vec<_>>());
    let wanted = h.app.browser().entries[2].name.clone();
    h.keys("3 G");
    assert_eq!(h.under_cursor(), wanted);
    let _ = h.app.view();
    // A grid has none to draw, and is drawn as ever.
    h.keys(", g");
    let _ = h.app.view();
    h.keys(", g");

    // And none again.
    h.keys(", #");
    assert_eq!(h.app.status.text, "Entries are not numbered");
    assert!(numbers(&h).iter().all(Option::is_none));

    // The config says how it starts, and the key is for the run.
    h.write_config("[layout]\nnumbers = \"relative\"\n");
    assert_eq!(h.app.config.layout.numbers, Numbers::Relative);
    assert_eq!(
        numbers(&h)[h.app.browser().cursor],
        Some(h.app.browser().cursor + 1)
    );
    h.write_config("[layout]\nnumbers = \"sideways\"\n");
    assert!(h.app.status.is_error, "{}", h.app.status.text);
    h.write_config("[keymap]\npreset = \"conventional\"\n");
    assert_eq!(h.app.config.layout.numbers, Numbers::Off);
    h.keys("ctrl+alt+l");
    assert_eq!(h.app.config.layout.numbers, Numbers::Relative);
    let _ = h.app.view();
}

#[test]
fn a_prefix_key_shows_what_can_follow() {
    let mut h = Harness::new();
    assert!(h.app.key_hints().is_empty());
    h.keys("g");
    let hints = h.app.key_hints();
    assert!(hints.contains(&("g".to_string(), "Go to first item".to_string())));
    assert!(hints.contains(&("h".to_string(), "Go to home folder".to_string())));
    assert_eq!(hints.len(), 22);
    let _ = h.app.view();
    // Finishing the binding, or leaving it, puts them away.
    h.keys("g");
    assert!(h.app.key_hints().is_empty());
    h.keys("g esc");
    assert!(h.app.pending.is_empty() && h.app.key_hints().is_empty());

    // A plugin's command is listed by its title, and they can be turned off.
    h.write_config("[keymap.bind]\n\"g x\" = \"quit\"\n");
    h.keys("g");
    assert!(
        h.app
            .key_hints()
            .contains(&("x".to_string(), "Quit".to_string()))
    );
    h.keys("esc");
    h.write_config("[general]\nkey_hints = false\n");
    h.keys("g");
    assert!(h.app.key_hints().is_empty());
    assert_eq!(h.app.pending.len(), 1, "the keys still work");
}

#[test]
#[ignore = "writes screenshots; run it by name"]
fn renders_screenshots_of_key_hints() {
    let mut h = Harness::new();
    h.keys("g");
    shoot(&h, "key-hints");
}

#[test]
fn lists_are_sorted_from_the_keys_and_the_column_titles() {
    let mut h = Harness::with_config("[general]\nsort_scope = \"everywhere\"\n");
    fs::write(h.root.join("big.bin"), vec![0u8; 5000]).unwrap();
    h.keys("ctrl+r");
    assert_eq!(
        h.names(),
        [
            "alpha",
            "beta",
            "big.bin",
            "one.txt",
            "three.tar.gz",
            "two.txt"
        ]
    );

    // By size: the largest first, folders still before files.
    h.keys(", s");
    assert_eq!(h.names()[..3], ["alpha", "beta", "big.bin"]);
    assert_eq!(h.app.status.text, "Sorted by size, largest first");
    // The same again turns it round, as does the key for that.
    h.keys(", s");
    assert_eq!(h.names().last(), Some(&"big.bin"));
    h.keys(", r");
    assert_eq!(h.names()[2], "big.bin");
    // A click on a column title does what the keys do.
    h.send(Message::SortBy(dhd_config::Sort::Name));
    assert_eq!(
        h.names()[2..],
        ["big.bin", "one.txt", "three.tar.gz", "two.txt"]
    );
    h.send(Message::SortBy(dhd_config::Sort::Name));
    assert_eq!(
        h.names()[2..],
        ["two.txt", "three.tar.gz", "one.txt", "big.bin"]
    );
    assert_eq!(h.app.status.text, "Sorted by name, Z first");
    let _ = h.app.view();

    // It outlasts a config reload that says nothing new about sorting, and
    // gives way to one that does.
    h.write_config("[general]\nsort_scope = \"everywhere\"\n[theme]\nfont_size = 15\n");
    assert_eq!(h.names()[2], "two.txt");
    // And it holds in every folder.
    fs::write(h.root.join("alpha/zed.txt"), "").unwrap();
    h.cursor_to("alpha");
    h.keys("l");
    assert_eq!(h.names(), ["zed.txt", "inner.txt"]);
    h.keys("h");
    h.write_config("[general]\nsort_scope = \"everywhere\"\nsort = \"size\"\n");
    assert_eq!(h.names().last(), Some(&"big.bin"));
    h.keys(", m");
    assert_eq!(h.app.status.text, "Sorted by date, newest first");
}

#[test]
fn an_empty_file_is_made() {
    let mut h = Harness::new();
    h.keys("A");
    assert!(matches!(h.app.prompt, Some(Prompt::NewFile { .. })));
    h.send(Message::PromptInput("notes.md".to_string()));
    h.send(Message::PromptSubmit);
    assert!(h.root.join("notes.md").is_file());
    assert_eq!(h.under_cursor(), "notes.md");
    // Never over something that is there.
    fs::write(h.root.join("notes.md"), "kept").unwrap();
    h.keys("A");
    h.send(Message::PromptInput("notes.md".to_string()));
    h.send(Message::PromptSubmit);
    assert!(h.app.status.is_error);
    assert_eq!(fs::read_to_string(h.root.join("notes.md")).unwrap(), "kept");
}

#[test]
fn folders_are_bookmarked_and_the_sidebar_is_set_in_the_config() {
    let mut h = Harness::new();
    assert!(h.app.bookmarks.is_empty());
    h.keys("l");
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    h.keys("b");
    assert_eq!(h.app.status.text, "Bookmarked alpha");
    assert_eq!(h.app.bookmarks.len(), 1);
    assert_eq!(
        fs::read_to_string(h.state.join("bookmarks")).unwrap(),
        format!("{}\n", h.root.join("alpha").display())
    );
    let _ = h.app.view();

    // It is reachable from the keyboard with the places; the drives have
    // a picker to themselves.
    h.keys("h g d");
    assert!(h.palette_titles().is_empty());
    h.keys("esc g p");
    let picker = h.app.picker.as_ref().unwrap();
    assert_eq!(picker.placeholder(), "Go to a place or bookmark");
    assert!(picker.items.iter().any(|item| item.label == "Home"));
    h.send(Message::PickerInput("alpha".to_string()));
    h.send(Message::PickerSubmit);
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));

    // Unless the config asks for one list of everywhere there is to go.
    h.write_config("[general]\nall_destinations = true\n");
    pretend_drives(&mut h);
    h.keys("g d");
    let titles = h.palette_titles();
    assert_eq!(titles[0], "Home");
    assert!(titles.contains(&"alpha") && titles.contains(&"STICK"));
    assert_eq!(h.palette().placeholder(), "Go to a place or drive");
    h.keys("esc");
    h.write_config("");

    // The same key takes the bookmark away again.
    h.keys("b");
    assert_eq!(h.app.status.text, "Removed the bookmark for alpha");
    assert!(h.app.bookmarks.is_empty());
    assert_eq!(fs::read_to_string(h.state.join("bookmarks")).unwrap(), "");

    // The places at the top come from the config when it lists them.
    let usual = h.app.places.len();
    h.write_config(&format!(
        "[sidebar]\nplaces = [\n  {{ name = \"Start\", path = \"{}\" }},\n  {{ path = \"{}\" }},\n  {{ path = \"~\" }},\n]\n",
        h.root.display(),
        h.root.join("beta").display()
    ));
    let names: Vec<&str> = h
        .app
        .places
        .iter()
        .map(|place| place.name.as_str())
        .collect();
    assert_eq!(names[..2], ["Start", "beta"]);
    assert_eq!(h.app.places[2].path, dirs::home_dir().unwrap());
    // A place that is listed already needs no bookmark.
    h.send(Message::GoTo(h.root.join("beta")));
    h.keys("b");
    assert_eq!(h.app.status.text, "beta is in the sidebar already");
    let _ = h.app.view();
    h.write_config("");
    assert_eq!(h.app.places.len(), usual);
}

/// How long the things done on every key press take in a very large folder.
/// Prints the timings; run it by name to see them.
#[test]
#[ignore = "a measurement, slow to set up"]
fn measures_a_very_large_folder() {
    use std::time::Instant;

    let mut h = Harness::new();
    let big = h.root.join("big");
    fs::create_dir(&big).unwrap();
    for index in 0..50_000 {
        fs::write(big.join(format!("file-{index:05}.txt")), "").unwrap();
    }

    let started = Instant::now();
    h.send(Message::GoTo(big.clone()));
    let listed = started.elapsed();
    assert_eq!(h.names().len(), 50_000);

    let started = Instant::now();
    for _ in 0..20 {
        let _ = h.app.view();
    }
    let drawn = started.elapsed() / 20;

    let started = Instant::now();
    for _ in 0..200 {
        h.keys("j");
    }
    let moved = started.elapsed() / 200;

    let started = Instant::now();
    h.keys("G");
    let _ = h.app.view();
    let jumped = started.elapsed();

    let started = Instant::now();
    h.keys("ctrl+a");
    let _ = h.app.view();
    let marked = started.elapsed();

    let started = Instant::now();
    h.keys("/");
    h.send(Message::PromptInput("4999".to_string()));
    let searched = started.elapsed();

    eprintln!(
        "50,000 files: list {listed:?}, build view {drawn:?}, move cursor {moved:?}, \
         jump to end and draw {jumped:?}, mark all and draw {marked:?}, search {searched:?}"
    );
    // Generous ceilings: a key press must stay well inside one frame.
    assert!(drawn.as_millis() < 8, "building the view took {drawn:?}");
    assert!(moved.as_millis() < 8, "moving the cursor took {moved:?}");
}

#[test]
fn a_file_is_opened_with_an_application_of_ones_choosing() {
    let mut h = Harness::new();
    let share = h.config.parent().unwrap().join("share");
    let apps = share.join("applications");
    fs::create_dir_all(share.join("mime")).unwrap();
    fs::create_dir_all(&apps).unwrap();
    fs::write(share.join("mime/globs2"), "50:text/plain:*.txt\n").unwrap();
    fs::write(
        apps.join("mimeinfo.cache"),
        "[MIME Cache]\ntext/plain=editor.desktop;pager.desktop;\n",
    )
    .unwrap();
    for (id, name, exec) in [
        ("editor.desktop", "Editor", "editor %F"),
        ("pager.desktop", "Pager", "pager --file %f"),
        ("paint.desktop", "Paint", "paint %U"),
    ] {
        fs::write(
            apps.join(id),
            format!("[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\n"),
        )
        .unwrap();
    }
    LAUNCHED.with_borrow_mut(Vec::clear);

    h.cursor_to("one.txt");
    h.keys("O");
    assert_eq!(h.palette_titles(), ["Editor", "Pager", "Paint"]);
    let details: Vec<&str> = h
        .palette()
        .items
        .iter()
        .map(|item| item.detail.as_str())
        .collect();
    assert_eq!(details, ["default", "", "other application"]);
    let _ = h.app.view();
    h.send(Message::PickerInput("pag".to_string()));
    h.send(Message::PickerSubmit);
    let one = h.root.join("one.txt").display().to_string();
    let two = h.root.join("two.txt").display().to_string();
    assert_eq!(
        LAUNCHED.with_borrow(Vec::clone),
        [vec!["pager".to_string(), "--file".to_string(), one.clone()]]
    );
    assert_eq!(h.app.status.text, "Opened one.txt with Pager");

    // Marked files go together where the application takes a list, and
    // one at a time where it does not.
    LAUNCHED.with_borrow_mut(Vec::clear);
    h.cursor_to("one.txt");
    h.keys("space");
    h.cursor_to("two.txt");
    h.keys("space O");
    // The desktop's default still leads; the one used last for this kind
    // of file is next, and says so.
    assert_eq!(h.palette_titles(), ["Editor", "Pager", "Paint"]);
    assert_eq!(h.palette().items[0].detail, "default");
    assert_eq!(h.palette().items[1].detail, "last used");
    h.send(Message::PickerInput("editor".to_string()));
    h.send(Message::PickerSubmit);
    assert_eq!(
        LAUNCHED.with_borrow(Vec::clone),
        [vec!["editor".to_string(), one.clone(), two.clone()]]
    );
    assert_eq!(
        fs::read_to_string(h.state.join("open-with")).unwrap(),
        "text/plain\teditor.desktop\tpager.desktop\n"
    );
    assert_eq!(h.app.status.text, "Opened 2 items with Editor");
    LAUNCHED.with_borrow_mut(Vec::clear);
    h.keys("O");
    h.send(Message::PickerInput("pager".to_string()));
    h.send(Message::PickerSubmit);
    assert_eq!(LAUNCHED.with_borrow(Vec::len), 2);

    // Escape starts nothing.
    LAUNCHED.with_borrow_mut(Vec::clear);
    h.keys("O esc");
    assert!(h.app.picker.is_none());
    assert!(LAUNCHED.with_borrow(Vec::is_empty));
    assert!(
        OPENED.with_borrow(Vec::is_empty),
        "and nothing opened the usual way"
    );
}

#[test]
fn a_plugin_command_asks_for_text_and_for_a_choice() {
    let mut h = Harness::new();
    h.write_plugin(
        "ask.lua",
        r#"
        dhd.command { name = "ask", key = "g a", run = function()
            dhd.pick { title = "Which one?", items = { "plain", { label = "Fancy", detail = "new", value = 7 } },
                run = function(value)
                    dhd.prompt { title = "Say:", default = "hello", run = function(text, ctx)
                        dhd.notify(text .. " " .. tostring(value) .. " " .. ctx.cwd:match("[^/]+$"))
                    end }
                end }
        end }
        "#,
    );
    assert_eq!(h.app.status.text, "Plugins reloaded");

    h.keys("g a");
    assert_eq!(h.palette_titles(), ["plain", "Fancy"]);
    assert_eq!(h.palette().placeholder(), "Which one?");
    let _ = h.app.view();
    h.send(Message::PickerInput("fan".to_string()));
    h.send(Message::PickerSubmit);
    assert!(h.app.picker.is_none());
    let Some(Prompt::Plugin { title, input, .. }) = &h.app.prompt else {
        panic!("{:?}", h.app.prompt);
    };
    assert_eq!((title.as_str(), input.as_str()), ("Say:", "hello"));
    let _ = h.app.view();
    // The answer is given where the cursor is by then.
    h.send(Message::PromptInput("well".to_string()));
    h.send(Message::PromptSubmit);
    assert!(h.app.prompt.is_none());
    assert_eq!(h.app.status.text, "well 7 root");

    // Escape answers nothing, and a question put by plugins that have since
    // been loaded again is taken down.
    h.keys("g a esc");
    assert!(h.app.picker.is_none());
    h.keys("g a");
    assert!(h.app.picker.is_some());
    h.write_plugin("other.lua", "");
    assert!(h.app.picker.is_none());
}

#[test]
fn the_tabs_of_the_last_run_come_back_when_asked_for() {
    // Left alone, a new run starts where it is told to.
    let mut h = Harness::new();
    h.keys("l t q");
    assert!(h.exited);
    assert!(!h.state.join("session").exists());
    h.reopen();
    assert_eq!(h.tab_titles(), ["root"]);

    h.write_config("[general]\nrestore_tabs = true\n");
    // Three tabs: alpha, then root split with beta and the keyboard in
    // beta, then one whose folder will be gone by the next run.
    h.keys("l t h j l w h tab");
    assert_eq!(h.pane_titles(), ["root", "beta"]);
    assert_eq!(h.app.tab().focus, 1);
    h.keys("t");
    fs::create_dir(h.root.join("gone")).unwrap();
    h.send(Message::GoTo(h.root.join("gone")));
    h.keys("[");
    assert_eq!(h.tab_titles(), ["alpha", "beta", "gone"]);
    h.keys("q");
    assert!(h.exited);
    fs::remove_dir(h.root.join("gone")).unwrap();

    h.reopen();
    assert_eq!(h.tab_titles(), ["alpha", "beta"]);
    assert_eq!(h.app.active, 1);
    assert_eq!(h.pane_titles(), ["root", "beta"]);
    assert_eq!(h.app.tab().focus, 1);
    assert!(h.names().is_empty(), "beta is listed, and is empty");
    h.keys("tab");
    assert_eq!(h.names().len(), 5, "and so is root");
    let _ = h.app.view();

    // What was kept: a line a tab, the one in front starred. The tab whose
    // folder has gone is still written down, in case it comes back.
    let kept = fs::read_to_string(h.state.join("session")).unwrap();
    assert_eq!(kept.lines().count(), 3);
    assert!(kept.lines().nth(1).unwrap().starts_with("*1\t"), "{kept}");
}

#[test]
fn plugins_are_told_of_the_folder_in_front_and_write_in_the_window() {
    let mut h = Harness::new();
    let usual = h.app.places.len();
    h.write_plugin(
        "here.lua",
        &format!(
            r#"
            dhd.place {{ name = "Beta", path = "{root}/beta" }}
            dhd.on("cd", function(ctx)
                local name = ctx.cwd:match("[^/]+$")
                dhd.segment("here", "at " .. name)
                if name == "root" then dhd.mark {{ "one.txt", "two.txt", "missing" }} end
                if name == "beta" then error("no good") end
            end)
            "#,
            root = h.root.display()
        ),
    );
    // Told at once where it is.
    assert_eq!(h.app.segments["here"], "at root");
    assert_eq!(h.app.browser().marked.len(), 2);
    assert_eq!(h.app.places.len(), usual + 1);
    assert_eq!(h.app.places[usual].name, "Beta");
    let _ = h.app.view();

    // And again on going somewhere, or turning to another tab.
    h.keys("esc l");
    assert_eq!(h.app.segments["here"], "at alpha");
    h.keys("t h");
    assert_eq!(h.app.segments["here"], "at root");
    h.keys("[");
    assert_eq!(h.app.segments["here"], "at alpha");
    // A handler that fails says so and leaves the rest standing.
    h.send(Message::GoTo(h.root.join("beta")));
    assert_eq!(h.app.segments["here"], "at beta");
    assert_eq!(h.app.status.text, "here, on cd: here/here.lua:7: no good");
    assert!(h.app.status.is_error);

    // Without the plugin, what it put in the window goes.
    fs::remove_file(h.config.parent().unwrap().join("plugins/here.lua")).unwrap();
    h.send(Message::Watch);
    assert!(h.app.segments.is_empty());
    assert_eq!(h.app.places.len(), usual);
}

#[test]
fn the_row_under_the_mouse_is_remembered_until_the_keyboard_takes_over() {
    use super::Hover;

    let mut h = Harness::new();
    let id = h.app.browser().id;
    h.send(Message::Hovered(Hover::Row(id, 2)));
    assert_eq!(h.app.hover, Some(Hover::Row(id, 2)));
    let _ = h.app.view();
    // Leaving a row the mouse is no longer over changes nothing.
    h.send(Message::Unhovered(Hover::Row(id, 1)));
    assert_eq!(h.app.hover, Some(Hover::Row(id, 2)));
    h.send(Message::Unhovered(Hover::Row(id, 2)));
    assert_eq!(h.app.hover, None);
    h.send(Message::Hovered(Hover::Row(id, 3)));
    h.keys("j");
    assert_eq!(h.app.hover, None);
    h.keys(":");
    h.send(Message::Hovered(Hover::Pick(1)));
    let _ = h.app.view();
    assert_eq!(h.app.hover, Some(Hover::Pick(1)));
}

#[test]
fn the_folder_being_shown_is_opened_with_an_application() {
    let mut h = Harness::new();
    let share = h.config.parent().unwrap().join("share");
    let apps = share.join("applications");
    fs::create_dir_all(&apps).unwrap();
    fs::write(
        apps.join("mimeinfo.cache"),
        "[MIME Cache]\ninode/directory=dhd.desktop;files.desktop;ide.desktop;\n",
    )
    .unwrap();
    for (id, name, exec) in [
        ("dhd.desktop", "DHD", "dhd %F"),
        ("files.desktop", "Files", "files %U"),
        ("ide.desktop", "IDE", "ide %F"),
        ("paint.desktop", "Paint", "paint %f"),
    ] {
        fs::write(
            apps.join(id),
            format!("[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\n"),
        )
        .unwrap();
    }
    LAUNCHED.with_borrow_mut(Vec::clear);

    // Whatever is marked or under the cursor, it is the folder that opens;
    // an empty folder will do. DHD does not offer itself.
    h.keys("j l");
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));
    assert!(h.names().is_empty());
    h.keys("g o");
    assert_eq!(h.palette_titles(), ["Files", "IDE", "Paint"]);
    assert_eq!(
        h.palette().placeholder(),
        "Open the folder beta with which application?"
    );
    let _ = h.app.view();
    h.send(Message::PickerInput("ide".to_string()));
    h.send(Message::PickerSubmit);
    assert_eq!(
        LAUNCHED.with_borrow(Vec::clone),
        [vec![
            "ide".to_string(),
            h.root.join("beta").display().to_string()
        ]]
    );
    assert_eq!(h.app.status.text, "Opened beta with IDE");

    // Asked again, here or in another folder, the IDE leads; a kind of
    // file keeps its own memory, and both outlast the run.
    h.keys("h g o");
    assert_eq!(h.palette_titles(), ["IDE", "Files", "Paint"]);
    assert_eq!(h.palette().items[0].detail, "last used");
    h.keys("esc q");
    h.reopen();
    h.keys("g o");
    assert_eq!(h.palette_titles(), ["IDE", "Files", "Paint"]);
    h.keys("esc");

    // For a file, the question is the usual one.
    h.keys("O");
    assert_eq!(h.palette().placeholder(), "Open with which application?");
}

#[test]
fn file_operations_are_taken_back_newest_first() {
    let mut h = Harness::new();
    h.keys("u");
    assert_eq!(h.app.status.text, "Nothing to undo");

    // A copy, a rename, a new folder, a move and a trashing, in that order.
    h.cursor_to("one.txt");
    h.keys("y");
    h.cursor_to("alpha");
    h.keys("l p");
    assert!(h.root.join("alpha/one.txt").exists());
    h.keys("h");
    h.cursor_to("two.txt");
    h.keys("r");
    h.send(Message::PromptInput("deux.txt".to_string()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.status.text, "Renamed to deux.txt");
    h.keys("a");
    h.send(Message::PromptInput("made".to_string()));
    h.send(Message::PromptSubmit);
    assert!(h.root.join("made").is_dir());
    h.cursor_to("deux.txt");
    h.keys("x");
    h.cursor_to("beta");
    h.keys("l p h");
    assert!(h.root.join("beta/deux.txt").exists() && !h.root.join("deux.txt").exists());
    h.cursor_to("three.tar.gz");
    h.keys("d");
    assert_eq!(h.app.status.text, "Trashed 1 item");
    assert!(!h.root.join("three.tar.gz").exists());
    // Never the desktop's trash: a folder of the test's own.
    let bin = h.config.parent().unwrap().join("bin");
    assert!(bin.join("three.tar.gz").exists());

    h.keys("u");
    assert_eq!(
        h.app.status.text,
        "Undid the trash: 1 item restored from the trash"
    );
    assert_eq!(
        fs::read_to_string(h.root.join("three.tar.gz")).unwrap(),
        "3"
    );
    assert_eq!(h.under_cursor(), "three.tar.gz");

    h.keys("u");
    assert_eq!(h.app.status.text, "Undid the move: 1 item put back");
    assert!(h.root.join("deux.txt").exists() && !h.root.join("beta/deux.txt").exists());
    assert_eq!(h.under_cursor(), "deux.txt");

    h.keys("u");
    assert_eq!(
        h.app.status.text,
        "Undid the new folder: 1 item moved to the trash"
    );
    assert!(!h.root.join("made").exists() && bin.join("made").is_dir());

    h.keys("u");
    assert_eq!(h.app.status.text, "Undid the rename: 1 item put back");
    assert!(h.root.join("two.txt").exists() && !h.root.join("deux.txt").exists());

    // The copy's place has been taken back by hand: nothing is left to undo.
    fs::remove_file(h.root.join("alpha/one.txt")).unwrap();
    h.keys("u");
    assert!(h.app.status.is_error);
    assert!(
        h.app.status.text.starts_with("Could not undo the copy: "),
        "{}",
        h.app.status.text
    );
    h.keys("u");
    assert_eq!(h.app.status.text, "Nothing to undo");

    // What is deleted for good is not offered back, and an undo is not
    // itself undone.
    h.cursor_to("one.txt");
    h.keys("D");
    h.send(Message::PromptSubmit);
    assert!(!h.root.join("one.txt").exists());
    h.keys("u");
    assert_eq!(h.app.status.text, "Nothing to undo");
}

#[test]
fn a_folder_keeps_the_order_it_was_given() {
    let mut h = Harness::new();
    fs::write(h.root.join("alpha/zed.txt"), "").unwrap();
    fs::write(h.root.join("big.bin"), vec![0u8; 5000]).unwrap();
    h.keys("ctrl+r");

    // Sorted here, and only here.
    h.keys(", s");
    assert_eq!(
        h.app.status.text,
        "Sorted by size, largest first, in this folder"
    );
    assert_eq!(h.names()[..3], ["alpha", "beta", "big.bin"]);
    let _ = h.app.view();
    h.keys("l");
    assert_eq!(h.names(), ["inner.txt", "zed.txt"]);
    h.keys(", r");
    assert_eq!(h.app.status.text, "Sorted by name, Z first, in this folder");
    assert_eq!(h.names(), ["zed.txt", "inner.txt"]);
    h.keys("h");
    assert_eq!(h.names()[2], "big.bin", "the order here was not touched");
    assert_eq!(
        fs::read_to_string(h.state.join("sorts")).unwrap(),
        format!(
            "name\t1\t{}\nsize\t1\t{}\n",
            h.root.join("alpha").display(),
            h.root.display()
        )
    );

    // It is there again the next time.
    h.keys("q");
    h.reopen();
    assert_eq!(h.names()[2], "big.bin");
    h.keys("l");
    assert_eq!(h.names(), ["zed.txt", "inner.txt"]);

    // Put back to the usual order, a folder is no longer written down.
    h.keys(", n");
    assert_eq!(h.app.status.text, "Sorted by name, in this folder");
    assert_eq!(h.names(), ["inner.txt", "zed.txt"]);
    assert!(
        !fs::read_to_string(h.state.join("sorts"))
            .unwrap()
            .contains("alpha")
    );

    // Told to sort everywhere, the folders' own orders stand aside.
    h.write_config("[general]\nsort_scope = \"everywhere\"\n");
    h.keys("h");
    assert_eq!(h.names()[2..4], ["big.bin", "one.txt"], "by name again");
    h.write_config("");
    assert_eq!(h.names()[2], "big.bin", "and come back with the setting");
}

#[test]
fn plugins_are_told_of_the_cursor_of_files_opened_and_of_work_done() {
    let mut h = Harness::new();
    h.write_plugin(
        "watch.lua",
        r#"
        dhd.on("hover", function(ctx)
            dhd.segment("on", ctx.hovered and ctx.hovered:match("[^/]+$") or nil)
        end)
        dhd.on("open", function(ctx)
            dhd.segment("opened", ctx.opened:match("[^/]+$") .. " with " .. tostring(ctx.with))
        end)
        dhd.on("done", function(ctx)
            dhd.segment("done", ctx.message .. (ctx.failed and " (failed)" or ""))
        end)
        "#,
    );
    assert_eq!(h.app.segments["on"], "alpha");
    h.keys("j");
    assert_eq!(h.app.segments["on"], "beta");
    // In an empty folder there is nothing under the cursor.
    h.keys("l");
    assert!(!h.app.segments.contains_key("on"));
    h.keys("h");
    assert_eq!(h.app.segments["on"], "beta");

    h.cursor_to("one.txt");
    h.keys("l");
    assert_eq!(h.app.segments["opened"], "one.txt with nil");
    OPENED.with_borrow_mut(Vec::clear);

    h.keys("a");
    h.send(Message::PromptInput("made".to_string()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.segments["done"], "Created made");
    assert_eq!(h.app.segments["on"], "made");
    h.keys("a");
    h.send(Message::PromptInput("made".to_string()));
    h.send(Message::PromptSubmit);
    assert!(h.app.segments["done"].ends_with("already exists (failed)"));
}

#[test]
fn icons_come_from_the_desktops_theme_when_asked_for() {
    let mut h = Harness::new();
    assert!(h.app.desktop_icons.is_none(), "DHD's own unless asked");

    // A small theme of the test's own, and a desktop set to use it.
    let dir = h.config.parent().unwrap().to_path_buf();
    let theme = dir.join("icons/Mine");
    let drawing = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="red"/></svg>"#;
    for file in [
        "places/16/folder.svg",
        "places/16/user-home.svg",
        "mimetypes/16/text-plain.svg",
        "mimetypes/16/application-x-generic.svg",
    ] {
        fs::create_dir_all(theme.join(file).parent().unwrap()).unwrap();
        fs::write(theme.join(file), drawing).unwrap();
    }
    fs::write(
        theme.join("index.theme"),
        "[Icon Theme]\nName=Mine\nDirectories=places/16,mimetypes/16\n\n\
         [places/16]\nSize=16\nContext=Places\n\n[mimetypes/16]\nSize=16\nContext=MimeTypes\n",
    )
    .unwrap();
    fs::write(dir.join("kdeglobals"), "[Icons]\nTheme=Mine\n").unwrap();
    fs::create_dir_all(dir.join("share/mime")).unwrap();
    fs::write(dir.join("share/mime/globs2"), "50:text/plain:*.txt\n").unwrap();

    h.write_config("[theme]\nicons = \"desktop\"\n");
    let icons = h
        .app
        .desktop_icons
        .as_ref()
        .expect("the desktop's theme is found");
    assert_eq!(icons.name, "Mine");
    assert!(icons.folder(16).is_some());
    assert!(icons.file("one.txt", 16).is_some());
    // A kind the theme has nothing particular for gets its family's icon,
    // and one it has nothing for at all is left to DHD's own.
    assert!(icons.file("three.tar.gz", 16).is_some());
    assert!(icons.place(crate::icons::Icon::Home, 16).is_some());
    assert!(icons.place(crate::icons::Icon::Music, 16).is_none());
    assert!(icons.place(crate::icons::Icon::Close, 16).is_none());
    assert!(!h.app.status.is_error, "{}", h.app.status.text);
    let _ = h.app.view();

    // A theme by name, and one that is not installed.
    h.write_config("[theme]\nicons = \"Mine\"\n");
    assert!(h.app.desktop_icons.is_some());
    h.write_config("[theme]\nicons = \"Absent\"\n");
    assert!(h.app.desktop_icons.is_none());
    assert_eq!(
        h.app.status.text,
        "There is no icon theme called \"Absent\"; using DHD's own icons"
    );
    h.write_config("");
    assert!(h.app.desktop_icons.is_none());
}

/// Renders a window whose icons come from an icon theme: one made here, of
/// plain shapes, never the desktop's. Folders are an orange drawing, text
/// files a green one, and everything else a blue picture (a PNG).
#[test]
#[ignore = "writes images to target/screenshots"]
fn renders_screenshots_of_desktop_icons() {
    let mut h = Harness::new();
    let dir = h.config.parent().unwrap().to_path_buf();
    let theme = dir.join("icons/Shapes");
    let drawing = |fill: &str| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="1" y="3" width="14" height="11" rx="2" fill="{fill}"/></svg>"#
        )
    };
    for (file, fill) in [
        ("places/16/folder.svg", "#e8a33d"),
        ("places/16/user-home.svg", "#d9534f"),
        ("mimetypes/16/text-plain.svg", "#5cb85c"),
    ] {
        fs::create_dir_all(theme.join(file).parent().unwrap()).unwrap();
        fs::write(theme.join(file), drawing(fill)).unwrap();
    }
    image::RgbaImage::from_pixel(32, 32, image::Rgba([70, 140, 230, 255]))
        .save(theme.join("mimetypes/16/application-x-generic.png"))
        .unwrap();
    fs::write(
        theme.join("index.theme"),
        "[Icon Theme]\nName=Shapes\nDirectories=places/16,mimetypes/16\n\n\
         [places/16]\nSize=16\nContext=Places\n\n[mimetypes/16]\nSize=16\nContext=MimeTypes\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("share/mime")).unwrap();
    fs::write(dir.join("share/mime/globs2"), "50:text/plain:*.txt\n").unwrap();
    h.write_config("[theme]\nname = \"dhd-dark\"\nicons = \"Shapes\"\n");
    assert!(h.app.desktop_icons.is_some());
    h.cursor_to("one.txt");
    h.keys("space k");
    shoot(&h, "desktop-icons");
}

#[test]
fn files_and_folders_are_made_along_a_path_and_taken_back_whole() {
    let mut h = Harness::new();
    h.keys("A");
    h.send(Message::PromptInput("sub/deep/note.txt".to_string()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.status.text, "Created sub/deep/note.txt");
    assert!(h.root.join("sub/deep/note.txt").is_file());
    // The cursor is on the part of it that is listed here.
    assert_eq!(h.under_cursor(), "sub");

    // A closing slash makes a folder from the file key too.
    h.keys("A");
    h.send(Message::PromptInput("sub/more/".to_string()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.status.text, "Created sub/more/");
    assert!(h.root.join("sub/more").is_dir());
    h.keys("a");
    h.send(Message::PromptInput("x/y".to_string()));
    h.send(Message::PromptSubmit);
    assert!(h.root.join("x/y").is_dir());

    // Paths start here: none leads out.
    for bad in ["/tmp/dhd-never", "../never", "a//b"] {
        h.keys("A");
        h.send(Message::PromptInput(bad.to_string()));
        h.send(Message::PromptSubmit);
        assert!(h.app.status.is_error, "{bad}");
    }

    // Undo takes back all that one of them made, and no more.
    h.keys("u");
    assert!(!h.root.join("x").exists());
    h.keys("u");
    assert!(!h.root.join("sub/more").exists());
    assert!(h.root.join("sub/deep/note.txt").is_file());
    h.keys("u");
    assert!(!h.root.join("sub").exists());
}

#[test]
fn what_was_undone_is_done_again_until_something_new_happens() {
    let mut h = Harness::new();
    h.keys("U");
    assert_eq!(h.app.status.text, "Nothing to redo");

    h.cursor_to("one.txt");
    h.keys("r");
    h.send(Message::PromptInput("uno.txt".to_string()));
    h.send(Message::PromptSubmit);
    h.cursor_to("two.txt");
    h.keys("d");
    assert!(!h.root.join("two.txt").exists());

    h.keys("u u");
    assert!(h.root.join("one.txt").exists() && h.root.join("two.txt").exists());
    h.keys("U");
    assert_eq!(h.app.status.text, "Redid the rename: 1 item moved again");
    assert!(h.root.join("uno.txt").exists() && !h.root.join("one.txt").exists());
    assert_eq!(h.under_cursor(), "uno.txt");
    h.keys("U");
    assert_eq!(
        h.app.status.text,
        "Redid the trash: 1 item moved to the trash"
    );
    assert!(!h.root.join("two.txt").exists());
    h.keys("U");
    assert_eq!(h.app.status.text, "Nothing to redo");

    // And what was redone is undone like anything else.
    h.keys("u");
    assert_eq!(
        h.app.status.text,
        "Undid the trash: 1 item restored from the trash"
    );
    assert_eq!(fs::read_to_string(h.root.join("two.txt")).unwrap(), "2");
    h.keys("u");
    assert!(h.root.join("one.txt").exists());

    // Something new in between leaves nothing to redo.
    h.keys("a");
    h.send(Message::PromptInput("fresh".to_string()));
    h.send(Message::PromptSubmit);
    h.keys("U");
    assert_eq!(h.app.status.text, "Nothing to redo");
    assert!(h.root.join("one.txt").exists());
}

#[test]
fn paths_are_copied_and_a_terminal_is_opened_here() {
    let mut h = Harness::new();
    COPIED.with_borrow_mut(Vec::clear);
    LAUNCHED.with_borrow_mut(Vec::clear);

    h.cursor_to("one.txt");
    h.keys("c p");
    let one = h.root.join("one.txt").display().to_string();
    assert_eq!(COPIED.with_borrow(Vec::clone), std::slice::from_ref(&one));
    assert_eq!(h.app.status.text, format!("Copied the path {one}"));
    // Marked entries go together, a line each.
    h.keys("space");
    h.cursor_to("two.txt");
    h.keys("space c p");
    let two = h.root.join("two.txt").display().to_string();
    assert_eq!(COPIED.with_borrow(Vec::clone)[1], format!("{one}\n{two}"));
    assert_eq!(h.app.status.text, "Copied 2 paths");

    // A terminal starts in the folder being shown. Nothing is started for
    // real here, and the machine's $TERMINAL is not looked at.
    h.cursor_to("alpha");
    h.keys("l g s");
    let alpha = format!("in {}", h.root.join("alpha").display());
    assert_eq!(
        LAUNCHED.with_borrow(Vec::clone),
        [vec!["xdg-terminal-exec".to_string(), alpha.clone()]]
    );
    assert!(h.app.status.text.is_empty());
    h.write_config("[general]\nterminal = \"kitty --single-instance\"\n");
    h.keys("g s");
    assert_eq!(
        LAUNCHED.with_borrow(Vec::clone)[1],
        ["kitty", "--single-instance", alpha.as_str()]
    );

    // The order of what is tried: the config's alone, else the
    // environment's first.
    let names = |setting: &str, preferred: Option<&str>| -> Vec<String> {
        super::terminals(setting, preferred)
            .iter()
            .map(|command| command[0].to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(names("foot", Some("kitty")), ["foot"]);
    assert_eq!(
        names("", Some("ghostty"))[..2],
        ["ghostty", "xdg-terminal-exec"]
    );
    assert_eq!(names(" ", None)[0], "xdg-terminal-exec");
}

#[test]
fn folders_are_given_letters_to_come_back_by() {
    let mut h = Harness::new();
    h.keys("'");
    assert_eq!(h.app.status.text, "No folder has a letter yet");
    assert!(h.app.prompt.is_none());

    h.cursor_to("alpha");
    h.keys("l m a");
    assert_eq!(h.app.status.text, "alpha is at a");
    assert!(h.app.prompt.is_none());
    h.keys("h");
    h.cursor_to("beta");
    h.keys("l m B h");
    assert_eq!(
        fs::read_to_string(h.state.join("letters")).unwrap(),
        format!(
            "B\t{}\na\t{}\n",
            h.root.join("beta").display(),
            h.root.join("alpha").display()
        )
    );

    // Waiting for the letter, the ones there are are listed.
    h.keys("'");
    let hints = h.app.key_hints();
    assert_eq!(hints.len(), 2);
    assert_eq!(hints[1].0, "a");
    assert!(hints[1].1.ends_with("alpha"), "{}", hints[1].1);
    assert_eq!(h.app.hint_heading(), "Folders with a letter");
    let _ = h.app.view();
    h.keys("a");
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    assert!(h.app.prompt.is_none());
    h.keys("' B");
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));

    // A letter nobody has, a key that is no letter, and escape.
    h.keys("' z");
    assert_eq!(h.app.status.text, "No folder has the letter z");
    h.keys("' enter");
    assert!(h.app.prompt.is_some(), "still waiting");
    h.keys("esc");
    assert!(h.app.prompt.is_none());
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));

    // They are there in the next run; a folder's own letter again takes
    // it away, and a letter moves to the folder it is given to next.
    h.reopen();
    assert_eq!(h.app.letters.len(), 2);
    h.keys("' a m a");
    assert_eq!(h.app.status.text, "alpha no longer has the letter a");
    h.keys("m B");
    assert_eq!(h.app.letters[&'B'], h.root.join("alpha"));
    assert_eq!(h.app.letters.len(), 1);

    // A folder that has gone since is said to be gone.
    h.keys("h");
    fs::remove_dir_all(h.root.join("alpha")).unwrap();
    h.keys("' B");
    assert!(h.app.status.is_error);
    assert!(h.app.status.text.ends_with("is no longer there"));
}

#[test]
fn a_plugin_command_waits_for_answers_and_hears_of_escape() {
    let mut h = Harness::new();
    h.write_plugin(
        "wait.lua",
        r#"
        dhd.place { name = "Build", path = "/srv/build", group = "Work" }
        dhd.place { name = "Logs", path = "/srv/logs", group = "Work" }
        dhd.command { name = "ask", key = "B", run = function()
            local name = dhd.prompt("Name:", "new")
            if not name then
                dhd.notify("no name")
                return
            end
            local kind = dhd.pick("Kind of " .. name .. "?", { "file", "folder" })
            dhd.notify(kind and (name .. " as a " .. kind) or "no kind")
        end }
        "#,
    );
    assert!(!h.app.status.is_error, "{}", h.app.status.text);

    h.keys("B");
    assert!(
        matches!(&h.app.prompt, Some(Prompt::Plugin { title, input, .. }) if title == "Name:" && input == "new")
    );
    h.send(Message::PromptInput("plan".to_string()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.palette().placeholder(), "Kind of plan?");
    h.send(Message::PickerInput("fold".to_string()));
    h.send(Message::PickerSubmit);
    assert_eq!(h.app.status.text, "plan as a folder");
    assert!(h.app.picker.is_none() && h.app.prompt.is_none());

    // Escape at either question is an answer too: none.
    h.keys("B esc");
    assert_eq!(h.app.status.text, "no name");
    h.keys("B");
    h.send(Message::PromptSubmit);
    assert!(h.app.picker.is_some());
    h.keys("esc");
    assert!(h.app.picker.is_none());
    assert_eq!(h.app.status.text, "no kind");

    // Places a plugin gives a heading to are listed under it, apart from
    // the places at the top, and are gone to by name like the rest.
    assert_eq!(h.app.place_groups.len(), 1);
    assert_eq!(h.app.place_groups[0].0, "Work");
    assert_eq!(h.app.place_groups[0].1.len(), 2);
    assert!(h.app.places.iter().all(|place| place.name != "Build"));
    let _ = h.app.view();
    h.keys("g p");
    let logs = h
        .palette()
        .items
        .iter()
        .find(|item| item.label == "Logs")
        .expect("listed with the places");
    assert!(logs.detail.starts_with("Work  ·  "), "{}", logs.detail);
}

/// A theme with rules of its own: a sidebar of another colour, square
/// rows with a line around the cursor's, bold folders, a header that
/// stands out.
const RULED_THEME: &str = "\
:root {
  --background: #101418; --text: #e6e6e6; --accent: #ffb000;
  --ink: #0b0d10;
}
.header { background: var(--ink); }
.header .path .step:current { color: var(--accent); font-weight: bold; }
.sidebar { background: #1b2530; }
.sidebar .row:active { background: var(--accent); color: var(--ink); }
.sidebar .row:active .icon { color: var(--ink); }
.files .row { border-radius: 0; }
.files .row:selected { background: transparent; border: 2px solid var(--accent); }
.files .row:folder .name { font-weight: bold; }
.files .row .date { font-style: italic; font-size: 11px; }
.status { background: var(--accent); color: var(--ink); }
.preview { background: color-mix(in srgb, var(--accent) 12%, var(--background)); }
";

#[test]
fn a_theme_restyles_parts_of_the_window_and_picks_its_icons() {
    let mut h = Harness::new();
    let rgb = |color: iced::Color| color.into_rgba8();
    let themes = h.config.parent().unwrap().join("themes");
    fs::create_dir(&themes).unwrap();
    fs::write(themes.join("mine.css"), RULED_THEME).unwrap();

    let usual = h.app.style.part(&[("sidebar", &[])]).background.unwrap();
    h.write_config("[theme]\nname = \"mine\"\n");
    assert!(!h.app.status.is_error, "{}", h.app.status.text);
    let part = |h: &Harness, path: &[dhd_config::look::Node<'_>]| h.app.style.part(path);

    // The parts the theme has rules for are as it says.
    let sidebar = part(&h, &[("sidebar", &[])]);
    assert_ne!(sidebar.background.unwrap(), usual);
    assert_eq!(rgb(sidebar.background.unwrap()), [0x1b, 0x25, 0x30, 0xff]);
    let cursor = part(&h, &[("files", &[]), ("row", &["selected"])]);
    assert_eq!(cursor.background, None, "transparent is nothing drawn");
    assert_eq!(cursor.border.width, 2.0);
    assert_eq!(rgb(cursor.border.color), [0xff, 0xb0, 0x00, 0xff]);
    assert_eq!(cursor.border.radius.top_left, 0.0);
    let folder = part(&h, &[("files", &[]), ("row", &["folder"]), ("name", &[])]);
    assert_eq!(folder.font.weight, iced::font::Weight::Bold);
    let file = part(&h, &[("files", &[]), ("row", &[]), ("name", &[])]);
    assert_eq!(file.font.weight, iced::font::Weight::Normal);
    let date = part(&h, &[("files", &[]), ("row", &[]), ("date", &[])]);
    assert_eq!(date.font.style, iced::font::Style::Italic);
    assert_eq!(date.sized(0.0), 11.0);
    // What it has no rule for is as ever, in its colours.
    let hover = part(&h, &[("header", &[]), ("button", &["hover"])]);
    assert_eq!(hover.background, Some(h.app.style.border));
    let facts = part(&h, &[("status", &[]), ("facts", &[])]);
    assert_eq!(rgb(facts.color), [0x0b, 0x0d, 0x10, 0xff], "passed down");
    // And it draws: every pane, a split, the picker, a prompt.
    h.cursor_to("one.txt");
    h.keys("space");
    let _ = h.app.view();
    h.keys("ctrl+w v");
    let _ = h.app.view();
    h.keys(":");
    let _ = h.app.view();
    h.keys("esc");
    h.keys("a");
    let _ = h.app.view();
    h.keys("esc");

    // A rule that is wrong is said, with where it is, and costs the theme
    // nothing else.
    fs::write(
        themes.join("mine.css"),
        format!("{RULED_THEME}.sidebar .row {{ colr: red; }}\n.footer {{ color: red; }}\n"),
    )
    .unwrap();
    h.send(Message::Watch);
    assert!(h.app.status.is_error);
    assert!(
        h.app
            .status
            .text
            .starts_with("mine.css:16: colr is not something a rule can set"),
        "{}",
        h.app.status.text
    );
    assert!(
        h.app.status.text.ends_with("(and 1 more like it)"),
        "{}",
        h.app.status.text
    );
    let sidebar = part(&h, &[("sidebar", &[])]);
    assert_eq!(rgb(sidebar.background.unwrap()), [0x1b, 0x25, 0x30, 0xff]);

    // A theme may name the icons that go with it.
    let dir = h.config.parent().unwrap().to_path_buf();
    let icons = dir.join("icons/Mine");
    fs::create_dir_all(icons.join("places/16")).unwrap();
    fs::write(
        icons.join("places/16/folder.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="red"/></svg>"#,
    )
    .unwrap();
    fs::write(
        icons.join("index.theme"),
        "[Icon Theme]\nName=Mine\nDirectories=places/16\n\n[places/16]\nSize=16\nContext=Places\n",
    )
    .unwrap();
    assert!(h.app.desktop_icons.is_none());
    fs::write(
        themes.join("mine.css"),
        format!("{RULED_THEME}:root {{ --icons: Mine; }}\n"),
    )
    .unwrap();
    h.send(Message::Watch);
    assert_eq!(h.app.desktop_icons.as_ref().unwrap().name, "Mine");
    let _ = h.app.view();
    // Trying another theme on takes its icons off, and coming back puts
    // them on again.
    h.keys("T");
    h.send(Message::PickerInput("nord".to_string()));
    assert!(h.app.desktop_icons.is_none());
    h.keys("esc");
    assert!(h.app.desktop_icons.is_some());
    // The config's own word on icons wins over the theme's.
    h.write_config("[theme]\nname = \"mine\"\nicons = \"dhd\"\n");
    assert!(h.app.desktop_icons.is_none());
    h.write_config("[theme]\nname = \"mine\"\n");
    assert!(h.app.desktop_icons.is_some());
    // Icons that are not installed are said, and DHD's own are used.
    fs::write(
        themes.join("mine.css"),
        format!("{RULED_THEME}:root {{ --icons: Absent; }}\n"),
    )
    .unwrap();
    h.send(Message::Watch);
    assert!(h.app.desktop_icons.is_none());
    assert_eq!(
        h.app.status.text,
        "There is no icon theme called \"Absent\"; using DHD's own icons"
    );
}

/// A theme that restyles parts of the window, to look at.
#[test]
#[ignore = "writes images to target/screenshots"]
fn renders_screenshots_of_a_theme_with_rules() {
    let mut h = Harness::new();
    let themes = h.config.parent().unwrap().join("themes");
    fs::create_dir(&themes).unwrap();
    fs::write(themes.join("mine.css"), RULED_THEME).unwrap();
    fs::create_dir_all(h.root.join("Projects/dhd")).unwrap();
    fs::write(h.root.join("notes.md"), "# Notes\n\nSome *text*.\n").unwrap();
    pretend_drives(&mut h);
    h.write_config("[theme]\nname = \"mine\"\n");
    h.send(Message::GoTo(h.root.clone()));
    h.cursor_to("one.txt");
    h.keys("space");
    h.cursor_to("beta");
    shoot(&h, "theme-with-rules");
}

#[test]
fn opening_a_program_asks_and_then_runs_it() {
    use std::os::unix::fs::PermissionsExt;

    let mut h = Harness::new();
    // The first bytes of a compiled program, which is all that is read.
    let mut compiled = b"\x7fELF\x02\x01\x01\x00".to_vec();
    compiled.extend([0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0x3e, 0]);
    let make = |name: &str, bytes: &[u8], mode: u32| {
        let path = h.root.join(name);
        fs::write(&path, bytes).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        path
    };
    let tool = make("tool", &compiled, 0o755);
    let download = make("Thing.AppImage", &compiled, 0o644);
    let script = make("build.sh", b"#!/bin/sh\necho hi\n", 0o755);
    let launcher = make(
        "Editor.desktop",
        b"[Desktop Entry]\nType=Application\nName=My Editor\nExec=my-editor --new %F\nPath=/opt\n",
        0o644,
    );
    let root = h.root.clone();
    h.send(Message::GoTo(root.clone()));
    let launched = || LAUNCHED.with_borrow(Vec::clone);
    let here = format!("in {}", root.display());
    let text = |path: &Path| path.to_string_lossy().into_owned();
    LAUNCHED.with_borrow_mut(Vec::clear);
    OPENED.with_borrow_mut(Vec::clear);

    // It is asked about first, and "no" or escape leaves it be.
    h.cursor_to("tool");
    h.keys("l");
    assert!(matches!(h.app.prompt, Some(Prompt::Run { .. })));
    let _ = h.app.view();
    h.keys("j");
    assert_eq!(
        h.app.browser().current().unwrap().name,
        "tool",
        "the question has the keyboard"
    );
    h.keys("n");
    assert!(h.app.prompt.is_none());
    h.keys("l esc");
    assert!(h.app.prompt.is_none());
    assert_eq!(launched(), [] as [Vec<String>; 0]);

    // The dialog's buttons answer as the keys do, and a click outside it
    // is a no.
    h.keys("l");
    h.send(Message::RunAnswer(None));
    assert!(h.app.prompt.is_none());
    assert_eq!(launched(), [] as [Vec<String>; 0]);
    h.keys("l");
    h.send(Message::RunAnswer(Some(crate::app::RunAs::Itself)));
    assert_eq!(launched().len(), 1);
    LAUNCHED.with_borrow_mut(Vec::clear);
    // A stray click's answer, with no question up, does nothing.
    h.send(Message::RunAnswer(Some(crate::app::RunAs::Itself)));
    assert_eq!(launched(), [] as [Vec<String>; 0]);

    // Enter held down a moment too long opens the question and does not
    // answer it: only a fresh press does.
    h.keys("enter");
    let Message::Key { key, modifiers, .. } = key_message("enter", false) else {
        unreachable!()
    };
    for _ in 0..3 {
        h.send(Message::Key {
            key: key.clone(),
            modifiers,
            captured: false,
            repeat: true,
        });
    }
    assert!(h.app.prompt.is_some(), "still asking");
    assert_eq!(launched(), [] as [Vec<String>; 0]);
    h.keys("n");

    // "y", or enter, runs it where it is. The desktop is never asked to.
    h.keys("l y");
    assert_eq!(launched(), [vec![text(&tool), here.clone()]]);
    assert_eq!(h.app.status.text, "Started tool");
    h.keys("l enter");
    assert_eq!(launched().len(), 2);
    OPENED.with_borrow(|opened| assert!(opened.is_empty()));

    // "t" runs it in a terminal that waits to be read: the one the
    // config names, or the first there is.
    LAUNCHED.with_borrow_mut(Vec::clear);
    h.keys("l t");
    let command = launched().remove(0);
    assert_eq!(command[..3], ["xdg-terminal-exec", "sh", "-c"]);
    assert!(
        command[3].contains("Press enter to close"),
        "{}",
        command[3]
    );
    assert_eq!(command[4..], ["sh".to_string(), text(&tool), here.clone()]);
    h.write_config("[general]\nterminal = \"kitty --single-instance\"\n");
    LAUNCHED.with_borrow_mut(Vec::clear);
    h.cursor_to("tool");
    h.keys("l t");
    assert_eq!(
        launched()[0][..4],
        ["kitty", "--single-instance", "sh", "-c"]
    );
    // Each terminal is given the command the way it takes one.
    h.write_config("[general]\nterminal = \"/usr/bin/alacritty\"\n");
    LAUNCHED.with_borrow_mut(Vec::clear);
    h.cursor_to("tool");
    h.keys("l t");
    assert_eq!(launched()[0][..4], ["/usr/bin/alacritty", "-e", "sh", "-c"]);

    // A download is not yet marked as one that may run: saying yes marks
    // it, and then runs it.
    LAUNCHED.with_borrow_mut(Vec::clear);
    h.cursor_to("Thing.AppImage");
    h.keys("l");
    let _ = h.app.view();
    assert_eq!(
        fs::metadata(&download).unwrap().permissions().mode() & 0o111,
        0
    );
    h.keys("y");
    assert_eq!(
        fs::metadata(&download).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(launched(), [vec![text(&download), here.clone()]]);

    // A script can be opened as the text it is, which a program cannot.
    LAUNCHED.with_borrow_mut(Vec::clear);
    h.cursor_to("build.sh");
    h.keys("l");
    let _ = h.app.view();
    h.keys("o");
    OPENED.with_borrow(|opened| assert_eq!(*opened, std::slice::from_ref(&script)));
    assert_eq!(launched(), [] as [Vec<String>; 0]);
    h.cursor_to("tool");
    h.keys("l o");
    assert!(h.app.prompt.is_some(), "o is no answer for a program");
    h.keys("n");

    // A launcher starts what it names, where it asks to be started.
    h.cursor_to("Editor.desktop");
    h.keys("l");
    let _ = h.app.view();
    h.keys("y");
    assert_eq!(launched(), [["my-editor", "--new", "in /opt"]]);
    assert_eq!(h.app.status.text, "Started My Editor");
    let _ = launcher;

    // The config can say to run without asking, though a download is
    // still asked about; or to leave programs to the desktop, as before.
    LAUNCHED.with_borrow_mut(Vec::clear);
    OPENED.with_borrow_mut(Vec::clear);
    fs::set_permissions(&download, fs::Permissions::from_mode(0o644)).unwrap();
    h.write_config("[general]\nprograms = \"run\"\n");
    h.cursor_to("tool");
    h.keys("l");
    assert!(h.app.prompt.is_none());
    assert_eq!(launched(), [vec![text(&tool), here.clone()]]);
    h.cursor_to("Thing.AppImage");
    h.keys("l");
    assert!(h.app.prompt.is_some());
    h.keys("n");
    h.write_config("[general]\nprograms = \"open\"\n");
    h.cursor_to("tool");
    h.keys("l");
    assert!(h.app.prompt.is_none());
    OPENED.with_borrow(|opened| assert_eq!(*opened, std::slice::from_ref(&tool)));

    // Any other file goes to the desktop, as it always did.
    h.write_config("");
    OPENED.with_borrow_mut(Vec::clear);
    h.cursor_to("one.txt");
    h.keys("l");
    OPENED.with_borrow(|opened| assert_eq!(*opened, [root.join("one.txt")]));
}

/// The dialog that asks whether to run a program, to look at.
#[test]
#[ignore = "writes images to target/screenshots"]
fn renders_screenshots_of_running_a_program() {
    use std::os::unix::fs::PermissionsExt;

    let mut h = Harness::new();
    let mut compiled = b"\x7fELF\x02\x01\x01\x00".to_vec();
    compiled.extend([0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0x3e, 0]);
    for (name, bytes, mode) in [
        ("Thing.AppImage", compiled.as_slice(), 0o644),
        ("tool", compiled.as_slice(), 0o755),
        ("build.sh", b"#!/bin/sh\necho hi\n".as_slice(), 0o755),
    ] {
        let path = h.root.join(name);
        fs::write(&path, bytes).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    }
    h.send(Message::GoTo(h.root.clone()));
    h.cursor_to("tool");
    h.keys("l");
    shoot(&h, "run-program");
    h.keys("n");
    h.cursor_to("build.sh");
    h.keys("l");
    shoot(&h, "run-script");
    h.keys("n");
    h.cursor_to("Thing.AppImage");
    h.keys("l");
    shoot(&h, "run-download");
    h.keys("n");

    // What is asked when pasted names are taken.
    fs::write(h.root.join("beta/one.txt"), "old").unwrap();
    fs::create_dir(h.root.join("beta/alpha")).unwrap();
    for name in ["alpha", "one.txt", "two.txt"] {
        h.cursor_to(name);
        h.keys("space");
    }
    h.keys("y");
    h.cursor_to("beta");
    h.keys("l p");
    shoot(&h, "paste-clash");
    h.keys("n h");

    // The menu a right click brings up, and the trash.
    let id = h.app.browser().id;
    h.cursor_to("two.txt");
    h.keys("d");
    h.cursor_to("build.sh");
    h.keys("d");
    let index = h.names().iter().position(|n| *n == "three.tar.gz").unwrap();
    h.send(Message::MenuOpen(MenuOn::Row { browser: id, index }));
    if let Some(menu) = &mut h.app.menu {
        menu.at = Some(iced::Point::new(430.0, 230.0));
    }
    shoot(&h, "menu");
    h.send(Message::MenuClose);
    h.keys("g b");
    shoot(&h, "trash");
}

#[test]
fn pasting_onto_taken_names_asks_what_to_do() {
    let mut h = Harness::new();
    let (root, beta) = (h.root.clone(), h.root.join("beta"));
    let read = |path: PathBuf| fs::read_to_string(path).unwrap();
    fs::write(root.join("one.txt"), "new one").unwrap();
    fs::write(root.join("alpha/inner.txt"), "new inner").unwrap();
    fs::create_dir(beta.join("alpha")).unwrap();
    fs::write(beta.join("one.txt"), "old one").unwrap();
    fs::write(beta.join("alpha/inner.txt"), "old inner").unwrap();
    fs::write(beta.join("alpha/mine.txt"), "only here").unwrap();
    h.send(Message::GoTo(root.clone()));
    for name in ["alpha", "one.txt", "two.txt"] {
        h.cursor_to(name);
        h.keys("space");
    }
    h.keys("y");
    h.cursor_to("beta");
    h.keys("l");

    // Two of the three are in the way: nothing happens until it is said
    // what should.
    h.keys("p");
    let Some(Prompt::Clash { clashing, .. }) = &h.app.prompt else {
        panic!("{:?}", h.app.prompt);
    };
    assert_eq!(*clashing, [root.join("alpha"), root.join("one.txt")]);
    let _ = h.app.view();
    assert_eq!(h.names(), ["alpha", "one.txt"]);
    // No, escape, and a click outside the dialog all call it off.
    h.keys("n p esc p");
    h.send(Message::ClashAnswer(None));
    assert!(h.app.prompt.is_none());
    assert_eq!(h.names(), ["alpha", "one.txt"]);
    assert_eq!(read(beta.join("one.txt")), "old one");

    // Skipping pastes only what nothing is in the way of.
    h.keys("p s");
    assert_eq!(h.names(), ["alpha", "one.txt", "two.txt"]);
    assert_eq!(read(beta.join("one.txt")), "old one");
    assert_eq!(
        h.app.status.text,
        "Copied 1 item, 2 items already there and left as they were"
    );

    // Replacing puts what was there in the trash. The folder is merged:
    // what only the old one held is still there.
    h.keys("p r");
    assert!(!h.app.status.is_error, "{}", h.app.status.text);
    assert_eq!(
        h.app.status.text,
        "Copied 3 items, 3 items replaced and now in the trash"
    );
    assert_eq!(h.names(), ["alpha", "one.txt", "two.txt"]);
    assert_eq!(read(beta.join("one.txt")), "new one");
    assert_eq!(read(beta.join("alpha/inner.txt")), "new inner");
    assert_eq!(read(beta.join("alpha/mine.txt")), "only here");
    assert_eq!(
        read(root.join("one.txt")),
        "new one",
        "a copy keeps the source"
    );
    assert_eq!(h.app.bin.list().unwrap().len(), 3, "nothing is lost");

    // Undoing takes away what the paste made, and never the folder that
    // was there before it.
    h.keys("u");
    assert!(!beta.join("one.txt").exists());
    assert!(!beta.join("alpha/inner.txt").exists());
    assert_eq!(read(beta.join("alpha/mine.txt")), "only here");

    // A cut that replaces moves, and the cut is spent.
    fs::write(beta.join("one.txt"), "in the way").unwrap();
    h.send(Message::GoTo(root.clone()));
    h.cursor_to("one.txt");
    h.keys("x");
    h.cursor_to("beta");
    h.keys("l p r");
    assert_eq!(read(beta.join("one.txt")), "new one");
    assert!(!root.join("one.txt").exists());
    assert!(h.app.yanked.is_none());
    // Keeping both is what enter gives.
    fs::write(root.join("one.txt"), "another").unwrap();
    h.send(Message::GoTo(root.clone()));
    h.cursor_to("one.txt");
    h.keys("y");
    h.cursor_to("beta");
    h.keys("l p enter");
    assert_eq!(read(beta.join("one (1).txt")), "another");
}

#[test]
fn the_trash_is_looked_into_put_back_from_and_emptied() {
    let mut h = Harness::new();
    let root = h.root.clone();
    fs::write(root.join("one.txt"), "one").unwrap();
    assert_eq!(h.app.places.last().unwrap().name, "Trash");
    let trash = h.app.trash_home();
    assert_eq!(h.app.places.last().unwrap().path, trash);

    // Only the trash holds anything to put back, and empty says so.
    h.keys("R");
    assert_eq!(
        h.app.status.text,
        "Only what is in the trash can be put back"
    );
    h.keys("g X");
    assert_eq!(h.app.status.text, "The trash is empty");
    assert!(h.app.prompt.is_none());

    for name in ["one.txt", "two.txt", "three.tar.gz"] {
        h.cursor_to(name);
        h.keys("d");
    }
    fs::write(root.join(".secret"), "s").unwrap();
    h.keys(".");
    h.cursor_to(".secret");
    h.keys("d .");

    // It lists what is in it under the names the things had, hidden or
    // not, and says where the one under the cursor was.
    h.keys("g b");
    assert_eq!(h.app.browser().cwd, trash);
    assert!(h.app.in_trash());
    assert_eq!(h.names(), [".secret", "one.txt", "three.tar.gz", "two.txt"]);
    h.cursor_to("one.txt");
    let binned = h
        .app
        .binned(&h.app.browser().current().unwrap().path)
        .unwrap();
    assert_eq!(binned.from, root.join("one.txt"));
    let _ = h.app.view();

    // Nothing is made, pasted or renamed in it.
    for keys in ["a", "A", "r", "p", "x", "E"] {
        h.keys(keys);
        assert_eq!(
            h.app.status.text, "Nothing is changed in the trash. Put it back first",
            "{keys}"
        );
        assert!(h.app.prompt.is_none(), "{keys}");
    }

    // One goes back where it was, and that can be undone.
    h.cursor_to("one.txt");
    h.keys("R");
    assert_eq!(h.app.status.text, "Put back 1 item");
    assert_eq!(fs::read_to_string(root.join("one.txt")).unwrap(), "one");
    assert_eq!(h.names(), [".secret", "three.tar.gz", "two.txt"]);
    h.keys("u");
    assert!(!root.join("one.txt").exists());
    assert_eq!(h.names(), [".secret", "one.txt", "three.tar.gz", "two.txt"]);
    // Several marked ones go back together.
    h.cursor_to("one.txt");
    h.keys("space");
    h.cursor_to("two.txt");
    h.keys("space R");
    assert!(root.join("one.txt").exists() && root.join("two.txt").exists());
    assert_eq!(h.names(), [".secret", "three.tar.gz"]);

    // Deleting here is for good, so it asks; trash and delete mean the same.
    h.cursor_to("three.tar.gz");
    h.keys("d");
    assert!(matches!(
        h.app.prompt,
        Some(Prompt::ConfirmPurge {
            everything: false,
            ..
        })
    ));
    let _ = h.app.view();
    h.keys("n");
    assert_eq!(h.names(), [".secret", "three.tar.gz"]);
    h.keys("D y");
    assert_eq!(h.app.status.text, "Deleted 1 item");
    assert_eq!(h.names(), [".secret"]);
    assert!(
        h.app
            .undo_stack
            .last()
            .is_none_or(|(what, _)| *what != "delete")
    );

    // Emptying takes the rest, from wherever it is asked.
    h.send(Message::GoTo(root.clone()));
    h.cursor_to("one.txt");
    h.keys("d g X");
    let Some(Prompt::ConfirmPurge {
        paths,
        everything: true,
    }) = &h.app.prompt
    else {
        panic!("{:?}", h.app.prompt);
    };
    assert_eq!(paths.len(), 2);
    let _ = h.app.view();
    h.keys("y");
    assert!(h.app.bin.list().unwrap().is_empty());
    h.keys("g b");
    assert_eq!(h.names(), [] as [&str; 0]);
}

/// The titles of the menu that is up, with a dash for each line.
fn menu_titles(h: &Harness) -> Vec<String> {
    let menu = h.app.menu.as_ref().expect("a menu is up");
    menu.items
        .iter()
        .map(|item| match item {
            MenuItem::Do { title, .. } => title.clone(),
            MenuItem::Line => "-".to_string(),
        })
        .collect()
}

/// Chooses the item of the menu with this title.
fn pick_from_menu(h: &mut Harness, wanted: &str) {
    let index = menu_titles(h)
        .iter()
        .position(|title| title == wanted)
        .unwrap_or_else(|| panic!("no {wanted} in {:?}", menu_titles(h)));
    h.send(Message::MenuPick(index));
}

#[test]
fn a_right_click_brings_up_a_menu_for_what_was_clicked() {
    let mut h = Harness::new();
    let root = h.root.clone();
    let id = h.app.browser().id;
    let row = |h: &Harness, name: &str| MenuOn::Row {
        browser: id,
        index: h.names().iter().position(|n| *n == name).unwrap(),
    };

    // A click on something that is not marked is about that alone: the
    // cursor goes there and the marks are dropped.
    h.cursor_to("alpha");
    h.keys("space space");
    assert_eq!(h.app.browser().marked.len(), 2);
    h.send(Message::MenuOpen(row(&h, "one.txt")));
    assert_eq!(h.under_cursor(), "one.txt");
    assert!(h.app.browser().marked.is_empty());
    assert_eq!(
        menu_titles(&h),
        [
            "Open",
            "Open with…",
            "-",
            "Cut",
            "Copy",
            "Paste",
            "Copy the path",
            "-",
            "Rename…",
            "Compress…",
            "-",
            "Move to trash",
            "Delete permanently",
            "-",
            "SHA-256…",
            "Properties"
        ]
    );
    // Each names the key that does the same.
    let menu = h.app.menu.clone().unwrap();
    assert!(menu.items.contains(&MenuItem::Do {
        title: "Cut".to_string(),
        keys: "x".to_string(),
        what: MenuDo::Action(Action::Cut),
    }));
    let _ = h.app.view();

    // The keyboard goes along it, over the lines and round the ends, and
    // the list underneath stays where it is.
    assert_eq!(menu.cursor, 0);
    h.keys("j j");
    assert_eq!(h.app.menu.as_ref().unwrap().cursor, 3);
    h.keys("k k k");
    assert_eq!(h.app.menu.as_ref().unwrap().cursor, 15);
    assert_eq!(h.under_cursor(), "one.txt");
    // Any other key, or a click elsewhere, puts it away and does nothing.
    h.keys("x");
    assert!(h.app.menu.is_none() && h.app.yanked.is_none());
    h.send(Message::MenuOpen(row(&h, "one.txt")));
    h.send(Message::MenuClose);
    assert!(h.app.menu.is_none());

    // Choosing does what the item says.
    h.send(Message::MenuOpen(row(&h, "one.txt")));
    pick_from_menu(&mut h, "Move to trash");
    assert!(h.app.menu.is_none());
    assert!(!root.join("one.txt").exists());
    // With enter too, on the item the keyboard is on.
    h.send(Message::MenuOpen(row(&h, "two.txt")));
    h.keys("j j j enter");
    assert_eq!(
        h.app.yanked.as_ref().map(|yank| yank.paths.clone()),
        Some(vec![root.join("two.txt")])
    );

    // A click on one of several marked is about them all.
    h.cursor_to("alpha");
    h.keys("space space");
    h.send(Message::MenuOpen(row(&h, "alpha")));
    assert_eq!(h.app.browser().marked.len(), 2);
    assert!(menu_titles(&h).contains(&"Rename together…".to_string()));
    assert!(
        menu_titles(&h).contains(&"Paste".to_string()),
        "something is yanked"
    );
    h.send(Message::MenuClose);
    h.keys("esc");

    // An archive can be unpacked, and a folder opened in a tab of its own.
    h.send(Message::MenuOpen(row(&h, "three.tar.gz")));
    assert!(menu_titles(&h).contains(&"Extract here".to_string()));
    h.send(Message::MenuOpen(row(&h, "alpha")));
    assert!(!menu_titles(&h).contains(&"Open with…".to_string()));
    pick_from_menu(&mut h, "Open in a new tab");
    assert_eq!(h.app.tabs.len(), 2);
    assert_eq!(h.app.browser().cwd, root.join("alpha"));

    // Under the rows the menu is the folder's.
    let id = h.app.browser().id;
    h.send(Message::MenuOpen(MenuOn::Folder(id)));
    let titles = menu_titles(&h);
    assert_eq!(titles[..3], ["New folder…", "New file…", "Paste"]);
    assert!(titles.contains(&"Bookmark this folder".to_string()));
    let _ = h.app.view();
    pick_from_menu(&mut h, "Bookmark this folder");
    assert_eq!(h.app.bookmarks.len(), 1);

    // A folder in the sidebar has one, and a bookmark can be taken away
    // from it without going there.
    h.send(Message::GoTo(root.clone()));
    h.send(Message::MenuOpen(MenuOn::Place(root.join("alpha"))));
    assert_eq!(
        menu_titles(&h),
        [
            "Open",
            "Open in a new tab",
            "-",
            "Rename the bookmark…",
            "Remove the bookmark",
            "-",
            "Properties"
        ]
    );
    pick_from_menu(&mut h, "Remove the bookmark");
    assert!(h.app.bookmarks.is_empty());
    assert_eq!(h.app.browser().cwd, root);
    h.send(Message::MenuOpen(MenuOn::Place(root.join("beta"))));
    pick_from_menu(&mut h, "Open");
    assert_eq!(h.app.browser().cwd, root.join("beta"));

    // The trash's own offers to empty it, and what is in it to be put back.
    let trash = h.app.trash_home();
    h.send(Message::MenuOpen(MenuOn::Place(trash.clone())));
    assert_eq!(menu_titles(&h).last().unwrap(), "Empty the trash");
    pick_from_menu(&mut h, "Open");
    let id = h.app.browser().id;
    h.send(Message::MenuOpen(MenuOn::Row {
        browser: id,
        index: 0,
    }));
    assert_eq!(menu_titles(&h)[..2], ["Put back", "Delete for good"]);
    pick_from_menu(&mut h, "Put back");
    assert!(root.join("one.txt").exists());

    // A key asks for the menu of what the cursor is on, or of the folder
    // when it is empty; and a question that is up keeps the screen.
    h.keys("g m");
    assert_eq!(menu_titles(&h)[0], "Empty the trash");
    assert_eq!(h.app.menu.as_ref().unwrap().at, None);
    let _ = h.app.view();
    h.keys("esc");
    h.send(Message::GoTo(root.clone()));
    h.cursor_to("two.txt");
    h.keys("D");
    h.send(Message::MenuOpen(row(&h, "two.txt")));
    assert!(h.app.menu.is_none());
}

#[test]
fn files_are_dragged_out_and_dropped_in() {
    let mut h = Harness::new();
    let root = h.root.clone();
    let id = h.app.browser().id;
    let index = |h: &Harness, name: &str| h.names().iter().position(|n| *n == name).unwrap();
    let dragged = || DRAGGED.with_borrow(Vec::clone);
    let press = |h: &mut Harness, name: &str| {
        let index = index(h, name);
        h.send(Message::RowPressed { browser: id, index });
    };
    DRAGGED.with_borrow_mut(Vec::clear);

    // The mouse going down on a row and moving off makes a drag of it.
    press(&mut h, "one.txt");
    h.send(Message::DragBegin(std::time::Instant::now()));
    assert_eq!(dragged(), [(vec![root.join("one.txt")], true)]);
    // The press is spent: moving on does not drag again.
    h.send(Message::DragBegin(std::time::Instant::now()));
    assert_eq!(dragged().len(), 1);
    // A press that was somewhere else, or long ago, is no drag of a row.
    press(&mut h, "one.txt");
    let earlier = std::time::Instant::now() - Duration::from_secs(5);
    h.send(Message::DragBegin(earlier));
    assert_eq!(dragged().len(), 1);

    // On one of several marked, everything marked goes; on one that is
    // not, that one alone, and the marks stay.
    h.cursor_to("alpha");
    h.keys("space space");
    press(&mut h, "beta");
    h.send(Message::DragBegin(std::time::Instant::now()));
    assert_eq!(dragged()[1].0, [root.join("alpha"), root.join("beta")]);
    press(&mut h, "two.txt");
    h.send(Message::DragBegin(std::time::Instant::now()));
    assert_eq!(dragged()[2].0, [root.join("two.txt")]);
    assert_eq!(h.app.browser().marked.len(), 2);
    h.keys("esc");
    // Nothing is dragged from under a question.
    h.cursor_to("two.txt");
    h.keys("D");
    press(&mut h, "one.txt");
    h.send(Message::DragBegin(std::time::Instant::now()));
    assert_eq!(dragged().len(), 3);
    h.keys("n");

    // What is dropped on the window is copied into the folder in front.
    let elsewhere = root.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("dropped.txt"), "from outside").unwrap();
    fs::write(elsewhere.join("one.txt"), "another one").unwrap();
    let drop = |paths: Vec<PathBuf>| {
        Message::Dropped(crate::dnd::Event::Dropped {
            paths,
            x: 10.0,
            y: 10.0,
            own: false,
        })
    };
    h.send(drop(vec![
        elsewhere.join("dropped.txt"),
        elsewhere.join("gone.txt"),
    ]));
    assert_eq!(h.app.status.text, "Copied 1 item");
    assert_eq!(
        fs::read_to_string(root.join("dropped.txt")).unwrap(),
        "from outside"
    );
    assert!(elsewhere.join("dropped.txt").exists(), "a drop copies");
    // Where the name is taken it asks, as a paste does.
    h.send(drop(vec![elsewhere.join("one.txt")]));
    assert!(matches!(h.app.prompt, Some(Prompt::Clash { .. })));
    // A second drop waits for the answer.
    h.send(drop(vec![elsewhere.join("dropped.txt")]));
    assert_eq!(
        h.app.status.text,
        "Answer what is asked first, then drop again"
    );
    h.keys("r");
    assert_eq!(
        fs::read_to_string(root.join("one.txt")).unwrap(),
        "another one"
    );

    // Nothing is dropped into the trash.
    h.keys("g b");
    h.send(drop(vec![elsewhere.join("dropped.txt")]));
    assert!(
        h.app
            .status
            .text
            .starts_with("Nothing is dropped into the trash")
    );
    assert!(
        h.app.bin.list().unwrap().len() == 1,
        "only what was replaced"
    );

    // Nor among the files opened lately, which are a list and no folder.
    h.keys("g L");
    h.send(drop(vec![elsewhere.join("dropped.txt")]));
    assert!(
        h.app
            .status
            .text
            .starts_with("Nothing is put among the files opened lately"),
        "{}",
        h.app.status.text
    );
    let stands_for_it = h.app.recent_home.clone().unwrap();
    assert_eq!(fs::read_dir(stands_for_it).unwrap().count(), 0);
}

#[test]
fn files_are_dragged_from_one_pane_to_the_other() {
    use crate::dnd::Event;

    let mut h = Harness::new();
    let root = h.root.clone();
    DRAGGED.with_borrow_mut(Vec::clear);
    // Two lists side by side: the root on the left, beta on the right.
    h.keys("w");
    let (left, right) = (h.app.tab().panes[0].id, h.app.tab().panes[1].id);
    h.keys("tab");
    h.cursor_to("beta");
    h.keys("l tab");
    assert_eq!(h.app.tab().panes[1].cwd, root.join("beta"));
    assert_eq!(h.app.browser().id, left);

    // Where each list is, from the window and the layout: the sidebar is
    // on the left of them and the preview on the right.
    let sidebar = h.app.config.layout.sidebar_width + 1.0;
    let lists = h.app.window_width - sidebar - h.app.config.layout.preview_width - 1.0;
    let (in_left, in_right) = (sidebar + lists * 0.25, sidebar + lists * 0.75);
    assert_eq!(h.app.pane_at(in_left), Some(left));
    assert_eq!(h.app.pane_at(in_right), Some(right));
    assert_eq!(h.app.pane_at(sidebar - 5.0), None);
    assert_eq!(h.app.pane_at(sidebar + lists + 5.0), None);

    // A drag that begins with the view split may come back to the window.
    let index = h.names().iter().position(|n| *n == "one.txt").unwrap();
    h.cursor_to("two.txt");
    h.keys("space");
    h.cursor_to("one.txt");
    h.keys("space");
    h.send(Message::RowPressed {
        browser: left,
        index,
    });
    h.send(Message::DragBegin(std::time::Instant::now()));
    let (paths, within) = DRAGGED.with_borrow(|dragged| dragged[0].clone());
    assert_eq!(paths, [root.join("one.txt"), root.join("two.txt")]);
    assert!(within);

    // Over the other list, that list says it would take them; over the one
    // they came from nothing does, since a drop there changes nothing.
    let over = |x: f32| {
        Message::Dropped(Event::Over {
            x: x as f64,
            y: 300.0,
            own: true,
        })
    };
    let drop = |paths: &[PathBuf], x: f32| {
        Message::Dropped(Event::Dropped {
            paths: paths.to_vec(),
            x: x as f64,
            y: 300.0,
            own: true,
        })
    };
    h.send(over(in_left));
    assert_eq!(h.app.drop_over, None);
    h.send(over(in_right));
    assert_eq!(h.app.drop_over, Some((right, None)));
    let _ = h.app.view();
    h.send(Message::Dropped(Event::Left));
    assert_eq!(h.app.drop_over, None);

    // Dropped where they came from, nothing happens.
    h.send(over(in_left));
    h.send(drop(&paths, in_left));
    assert!(h.app.menu.is_none() && h.app.prompt.is_none());
    assert!(root.join("one.txt").exists());

    // Dropped on the other list, what to do is asked there.
    h.send(Message::RowPressed {
        browser: left,
        index,
    });
    h.send(Message::DragBegin(std::time::Instant::now()));
    h.send(over(in_right));
    h.send(drop(&paths, in_right));
    assert_eq!(h.app.drop_over, None);
    assert_eq!(menu_titles(&h), ["Move here", "Copy here", "-", "Cancel"]);
    assert_eq!(
        h.app.menu.as_ref().unwrap().at,
        Some(iced::Point::new(in_right, 300.0))
    );
    let _ = h.app.view();
    // Cancel leaves everything where it was.
    pick_from_menu(&mut h, "Cancel");
    assert!(root.join("one.txt").exists() && !root.join("beta/one.txt").exists());

    // Copy keeps what was dragged; the list it went to has the keyboard.
    h.send(drop(&paths, in_right));
    pick_from_menu(&mut h, "Copy here");
    assert_eq!(h.app.status.text, "Copied 2 items");
    assert_eq!(h.app.browser().id, right);
    assert!(root.join("one.txt").exists() && root.join("beta/one.txt").exists());
    // Move is what enter gives. The names are taken now, so that is asked
    // about as for any paste; and what was moved is no longer marked.
    h.send(drop(&paths, in_right));
    h.keys("enter");
    assert!(matches!(
        h.app.prompt,
        Some(Prompt::Clash { cut: true, .. })
    ));
    h.keys("r");
    assert!(!root.join("one.txt").exists() && !root.join("two.txt").exists());
    assert!(root.join("beta/two.txt").exists());
    assert!(h.app.tab().panes[0].marked.is_empty());
    // Undo puts them back in the list they came from.
    h.keys("u");
    assert!(root.join("one.txt").exists() && root.join("two.txt").exists());

    // What comes from another program lands in the list it is dropped on,
    // not the one with the keyboard.
    let elsewhere = root.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("dropped.txt"), "from outside").unwrap();
    h.keys("tab");
    assert_eq!(h.app.browser().id, left);
    h.send(Message::Dropped(Event::Dropped {
        paths: vec![elsewhere.join("dropped.txt")],
        x: in_right as f64,
        y: 300.0,
        own: false,
    }));
    assert!(root.join("beta/dropped.txt").exists());
    assert!(!root.join("dropped.txt").exists());
    // Off the lists, on the preview say, it is the one with the keyboard.
    h.keys("tab");
    assert!(h.app.pane_at(h.app.window_width - 20.0).is_none());
    h.send(Message::Dropped(Event::Dropped {
        paths: vec![elsewhere.join("dropped.txt")],
        x: (h.app.window_width - 20.0) as f64,
        y: 300.0,
        own: false,
    }));
    assert!(root.join("dropped.txt").exists());
}

/// A drag between the panes of a split view, to look at.
#[test]
#[ignore = "writes images to target/screenshots"]
fn renders_screenshots_of_a_drag_between_panes() {
    let mut h = Harness::new();
    h.keys("w tab");
    h.cursor_to("beta");
    h.keys("l tab");
    let (left, right) = (h.app.tab().panes[0].id, h.app.tab().panes[1].id);
    let index = h.names().iter().position(|n| *n == "one.txt").unwrap();
    h.send(Message::RowPressed {
        browser: left,
        index,
    });
    h.send(Message::DragBegin(std::time::Instant::now()));
    h.app.drop_over = Some((right, None));
    shoot(&h, "drag-over-pane");
    h.send(Message::Dropped(crate::dnd::Event::Dropped {
        paths: vec![h.root.join("one.txt")],
        x: 640.0,
        y: 260.0,
        own: true,
    }));
    shoot(&h, "drag-dropped");
}

#[test]
fn what_is_yanked_can_be_pasted_as_links() {
    let mut h = Harness::new();
    let root = h.root.clone();
    h.keys("P");
    assert_eq!(
        h.app.status.text,
        "Nothing to paste: copy or cut something first"
    );

    h.cursor_to("one.txt");
    h.keys("space");
    h.cursor_to("alpha");
    h.keys("space x");
    h.cursor_to("beta");
    h.keys("l P");
    assert_eq!(h.app.status.text, "Linked 2 items");
    // Each link leads to the thing itself, which has not moved though it
    // was cut; and is still there to be pasted.
    assert_eq!(
        fs::read_link(root.join("beta/one.txt")).unwrap(),
        root.join("one.txt")
    );
    assert_eq!(
        fs::read_link(root.join("beta/alpha")).unwrap(),
        root.join("alpha")
    );
    assert!(root.join("one.txt").exists() && h.app.yanked.is_some());
    // A second time, the names are taken: the links go in beside them.
    h.keys("P");
    assert!(root.join("beta/one (1).txt").is_symlink());
    // Undo takes away the links, not what they lead to.
    h.keys("u u");
    assert!(!root.join("beta/one.txt").is_symlink() && !root.join("beta/alpha").is_symlink());
    assert!(root.join("one.txt").exists() && root.join("alpha").is_dir());
}

#[test]
fn names_are_copied_and_marks_set_by_a_pattern() {
    let mut h = Harness::new();
    let root = h.root.clone();
    COPIED.with_borrow_mut(Vec::clear);

    h.cursor_to("one.txt");
    h.keys("c n");
    assert_eq!(COPIED.with_borrow(Vec::clone), ["one.txt"]);
    assert_eq!(h.app.status.text, "Copied the name one.txt");

    let marked = |h: &Harness| {
        let mut names: Vec<String> = h
            .app
            .browser()
            .marked
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    // A pattern with a star is the whole name.
    h.keys("*");
    assert!(matches!(h.app.prompt, Some(Prompt::MarkPattern { .. })));
    let _ = h.app.view();
    h.send(Message::PromptInput("*.TXT".into()));
    h.send(Message::PromptSubmit);
    assert!(h.app.prompt.is_none());
    assert_eq!(marked(&h), ["one.txt", "two.txt"]);
    assert_eq!(h.app.status.text, "Marked 2 items");
    // Several names are copied a line each.
    h.keys("c n");
    assert_eq!(COPIED.with_borrow(Vec::clone)[1], "one.txt\ntwo.txt");
    // Plain text is a part of the name, and adds to what is marked.
    h.keys("*");
    h.send(Message::PromptInput("alp".into()));
    h.send(Message::PromptSubmit);
    assert_eq!(marked(&h), ["alpha", "one.txt", "two.txt"]);
    h.keys("*");
    h.send(Message::PromptInput("nothing-like-this".into()));
    h.send(Message::PromptSubmit);
    assert_eq!(
        h.app.status.text,
        "Nothing here is named like nothing-like-this"
    );
    // Turned about: what was not marked is, and what was is not.
    h.keys("v");
    assert_eq!(marked(&h), ["beta", "three.tar.gz"]);
    assert!(root.join("beta").is_dir());
}

#[test]
fn clicks_with_ctrl_and_shift_mark() {
    use iced::keyboard::Modifiers;

    let mut h = Harness::new();
    let id = h.app.browser().id;
    let index = |h: &Harness, name: &str| h.names().iter().position(|n| *n == name).unwrap();
    let press = |h: &mut Harness, name: &str| {
        let index = index(h, name);
        h.send(Message::RowPressed { browser: id, index });
    };
    let marked = |h: &Harness| {
        let mut names: Vec<String> = h
            .app
            .browser()
            .marked
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };

    // A plain click moves the cursor and marks nothing.
    press(&mut h, "beta");
    assert_eq!(h.under_cursor(), "beta");
    assert!(marked(&h).is_empty());
    // With ctrl, the row clicked is marked, or unmarked again.
    h.send(Message::Held(Modifiers::CTRL));
    press(&mut h, "two.txt");
    press(&mut h, "alpha");
    assert_eq!(marked(&h), ["alpha", "two.txt"]);
    press(&mut h, "two.txt");
    assert_eq!(marked(&h), ["alpha"]);
    // With shift, everything from the cursor to the row clicked is.
    h.send(Message::Held(Modifiers::default()));
    press(&mut h, "beta");
    h.send(Message::Held(Modifiers::SHIFT));
    press(&mut h, "three.tar.gz");
    assert_eq!(marked(&h), ["alpha", "beta", "one.txt", "three.tar.gz"]);
    assert_eq!(h.under_cursor(), "three.tar.gz");
    // And upwards as well as down.
    h.keys("esc");
    h.send(Message::Held(Modifiers::default()));
    press(&mut h, "two.txt");
    h.send(Message::Held(Modifiers::SHIFT));
    press(&mut h, "one.txt");
    assert!(marked(&h).contains(&"three.tar.gz".to_string()));
    assert!(marked(&h).contains(&"two.txt".to_string()));
}

#[test]
fn properties_say_what_a_thing_is_and_change_who_may_use_it() {
    use std::os::unix::fs::PermissionsExt;

    use super::Holds;
    use dhd_core::props::Kind;

    let mut h = Harness::new();
    let root = h.root.clone();
    let mode = |name: &str| fs::metadata(root.join(name)).unwrap().permissions().mode() & 0o777;
    fs::set_permissions(root.join("one.txt"), fs::Permissions::from_mode(0o644)).unwrap();

    // One file: what it is, and its size at once.
    h.cursor_to("one.txt");
    h.keys("g i");
    let props = h.app.props.as_ref().unwrap();
    let facts = props.facts.as_ref().unwrap();
    assert_eq!((facts.kind, facts.mode), (Kind::File, 0o644));
    assert!(matches!(props.holds, Holds::Known(tally) if tally.files == 1));
    let _ = h.app.view();
    // The keys go to the switches and nowhere else: j does not move the
    // cursor in the list behind.
    h.keys("l space");
    assert_eq!(mode("one.txt"), 0o444, "the owner may no longer write");
    h.keys("space");
    assert_eq!(mode("one.txt"), 0o644);
    h.keys("j j l");
    assert_eq!(h.app.props.as_ref().unwrap().cursor, 8);
    h.keys("x");
    assert_eq!(mode("one.txt"), 0o645, "everyone else may run it");
    assert_eq!(h.under_cursor(), "one.txt");
    // A click on a switch does the same and takes the keyboard there.
    h.send(Message::PropsToggle(8));
    h.send(Message::PropsToggle(3));
    assert_eq!(mode("one.txt"), 0o604);
    assert_eq!(h.app.props.as_ref().unwrap().cursor, 3);
    assert_eq!(
        h.app.props.as_ref().unwrap().facts.as_ref().unwrap().mode,
        0o604
    );
    h.keys("esc");
    assert!(h.app.props.is_none());

    // A folder: what it holds is added up.
    fs::write(root.join("alpha/inside.txt"), "four").unwrap();
    fs::create_dir(root.join("alpha/deeper")).unwrap();
    h.cursor_to("alpha");
    h.keys("g i");
    let props = h.app.props.as_ref().unwrap();
    assert_eq!(props.facts.as_ref().unwrap().kind, Kind::Folder);
    let Holds::Known(tally) = props.holds else {
        panic!("not added up: {:?}", props.holds);
    };
    assert!(tally.bytes >= 4 && tally.files >= 1 && tally.folders >= 2);
    let _ = h.app.view();
    h.keys("q");

    // Several marked: their sum, and no switches.
    h.cursor_to("one.txt");
    h.keys("space");
    h.cursor_to("alpha");
    h.keys("space g i");
    let props = h.app.props.as_ref().unwrap();
    assert!(props.facts.is_none());
    assert_eq!(props.paths, [root.join("alpha"), root.join("one.txt")]);
    assert!(matches!(props.holds, Holds::Known(tally) if tally.files >= 2));
    let before = mode("one.txt");
    h.keys("space");
    assert_eq!(mode("one.txt"), before);
    let _ = h.app.view();
    h.send(Message::PropsClose);
    assert!(h.app.props.is_none());
    h.keys("esc");

    // And from the menu.
    h.cursor_to("two.txt");
    h.keys("g m");
    assert!(menu_titles(&h).contains(&"Properties".to_string()));
    pick_from_menu(&mut h, "Properties");
    assert_eq!(h.app.props.as_ref().unwrap().paths, [root.join("two.txt")]);
}

/// The properties, to look at.
#[test]
#[ignore = "writes images to target/screenshots"]
fn renders_screenshots_of_properties() {
    let mut h = Harness::new();
    fs::write(h.root.join("alpha/inside.txt"), "four").unwrap();
    h.cursor_to("one.txt");
    h.keys("g i l");
    shoot(&h, "properties-file");
    h.keys("esc");
    h.cursor_to("alpha");
    h.keys("g i");
    shoot(&h, "properties-folder");
    h.keys("esc space");
    h.cursor_to("two.txt");
    h.keys("space g i");
    shoot(&h, "properties-several");
}

#[test]
fn files_are_dropped_onto_a_folder_in_the_list() {
    use crate::dnd::Event;

    let mut h = Harness::new();
    let root = h.root.clone();
    DRAGGED.with_borrow_mut(Vec::clear);
    let id = h.app.browser().id;
    let row = h.app.style.row_height;
    // Where the rows begin, worked out from the window.
    let top = h.app.list_top();
    let x = (h.app.config.layout.sidebar_width + 40.0) as f64;
    let y_of = |h: &Harness, name: &str| {
        let index = h.names().iter().position(|n| *n == name).unwrap();
        (top + (index as f32 + 0.5) * row) as f64
    };
    let index_of = |h: &Harness, name: &str| h.names().iter().position(|n| *n == name).unwrap();

    // From another program, onto a folder: copied into it, not beside it.
    let elsewhere = root.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("dropped.txt"), "from outside").unwrap();
    let outside = vec![elsewhere.join("dropped.txt")];
    let y = y_of(&h, "beta");
    h.send(Message::Dropped(Event::Over { x, y, own: false }));
    assert_eq!(h.app.drop_over, Some((id, Some(index_of(&h, "beta")))));
    let _ = h.app.view();
    h.send(Message::Dropped(Event::Dropped {
        paths: outside.clone(),
        x,
        y,
        own: false,
    }));
    assert!(root.join("beta/dropped.txt").exists() && !root.join("dropped.txt").exists());
    assert_eq!(h.app.drop_over, None);
    // Onto a file, or under the rows, it goes into the list's own folder.
    let y = y_of(&h, "one.txt");
    h.send(Message::Dropped(Event::Over { x, y, own: false }));
    assert_eq!(h.app.drop_over, Some((id, None)));
    h.send(Message::Dropped(Event::Dropped {
        paths: outside,
        x,
        y: (top + 9.5 * row) as f64,
        own: false,
    }));
    assert!(root.join("dropped.txt").exists());

    // One of the list's own files, dragged onto a folder beside it.
    let index = index_of(&h, "two.txt");
    h.send(Message::RowPressed { browser: id, index });
    h.send(Message::DragBegin(std::time::Instant::now()));
    assert!(
        DRAGGED.with_borrow(|dragged| dragged[0].1),
        "it may come back"
    );
    let dragged = vec![root.join("two.txt")];
    // Over its own list, off the folders, nothing would take it.
    h.send(Message::Dropped(Event::Over {
        x,
        y: y_of(&h, "one.txt"),
        own: true,
    }));
    assert_eq!(h.app.drop_over, None);
    let y = y_of(&h, "alpha");
    h.send(Message::Dropped(Event::Over { x, y, own: true }));
    assert_eq!(h.app.drop_over, Some((id, Some(index_of(&h, "alpha")))));
    h.send(Message::Dropped(Event::Dropped {
        paths: dragged,
        x,
        y,
        own: true,
    }));
    assert_eq!(
        menu_titles(&h),
        ["Move into alpha", "Copy into alpha", "-", "Cancel"]
    );
    h.keys("enter");
    assert!(root.join("alpha/two.txt").exists() && !root.join("two.txt").exists());
    assert_eq!(h.app.status.text, "Moved 1 item");
    h.keys("u");
    assert!(root.join("two.txt").exists());

    // A folder is not dropped into itself: over its own row there is
    // nothing to take it, and a drop there does nothing.
    let index = index_of(&h, "alpha");
    h.send(Message::RowPressed { browser: id, index });
    h.send(Message::DragBegin(std::time::Instant::now()));
    let y = y_of(&h, "alpha");
    h.send(Message::Dropped(Event::Over { x, y, own: true }));
    assert_eq!(h.app.drop_over, None);
    h.send(Message::Dropped(Event::Dropped {
        paths: vec![root.join("alpha")],
        x,
        y,
        own: true,
    }));
    assert!(h.app.menu.is_none() && root.join("alpha").is_dir());

    // The list scrolled: the rows are further up than they were.
    h.send(Message::Scrolled {
        browser: id,
        y: row,
        height: 10.0 * row,
    });
    h.send(Message::Dropped(Event::Over {
        x,
        y: (top + 0.5 * row) as f64,
        own: false,
    }));
    assert_eq!(h.app.drop_over, Some((id, Some(1))));
}

/// A drop onto a folder's row, to look at: the row lit is the one that the
/// place worked out for it says is under the pointer.
#[test]
#[ignore = "writes images to target/screenshots"]
fn renders_screenshots_of_a_drop_onto_a_folder() {
    let mut h = Harness::new();
    let x = (h.app.config.layout.sidebar_width + 60.0) as f64;
    // Half a row below where the rows begin is the first row; one and a
    // half, the second.
    let y = (h.app.list_top() + 1.5 * h.app.style.row_height) as f64;
    h.send(Message::Dropped(crate::dnd::Event::Over {
        x,
        y,
        own: false,
    }));
    shoot(&h, "drop-on-folder");
    // With tabs and a split view there is more above the rows.
    h.keys("t w");
    let y = (h.app.list_top() + 1.5 * h.app.style.row_height) as f64;
    h.send(Message::Dropped(crate::dnd::Event::Over {
        x,
        y,
        own: false,
    }));
    shoot(&h, "drop-on-folder-split-tabs");
}

#[test]
fn the_preview_pane_is_hidden_and_shown_with_a_key() {
    use dhd_config::Pane;

    let mut h = Harness::new();
    let wide = h.app.list_width();
    assert_eq!(
        h.app.config.layout.panes,
        [Pane::Sidebar, Pane::Files, Pane::Preview]
    );
    h.keys(", p");
    assert_eq!(h.app.config.layout.panes, [Pane::Sidebar, Pane::Files]);
    assert!(h.app.list_width() > wide, "the list has the room");
    let _ = h.app.view();
    // Back where it was.
    h.keys(", p");
    assert_eq!(
        h.app.config.layout.panes,
        [Pane::Sidebar, Pane::Files, Pane::Preview]
    );
    assert_eq!(h.app.list_width(), wide);
}

#[test]
fn files_are_copied_to_and_pasted_from_other_file_managers() {
    use crate::clip::Files;

    let mut h = Harness::new();
    let root = h.root.clone();
    CLIPBOARD.with_borrow_mut(|held| *held = None);
    let held = || CLIPBOARD.with_borrow(Clone::clone);

    // What is copied here goes on the clipboard for others, and says
    // whether it was cut.
    h.cursor_to("one.txt");
    h.keys("y");
    assert_eq!(
        held(),
        Some(Files {
            paths: vec![root.join("one.txt")],
            cut: false
        })
    );
    h.keys("x");
    assert!(held().unwrap().cut);
    // Pasting it is as it always was, and once what was cut has moved the
    // clipboard no longer offers it.
    h.cursor_to("beta");
    h.keys("l p");
    assert!(root.join("beta/one.txt").exists() && !root.join("one.txt").exists());
    assert_eq!(held(), None);
    assert!(h.app.yanked.is_none());
    h.keys("p");
    assert_eq!(
        h.app.status.text,
        "Nothing to paste: copy or cut something first"
    );

    // Files copied in another file manager are pasted here.
    let elsewhere = root.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("theirs.txt"), "from another program").unwrap();
    let theirs = |cut: bool| {
        CLIPBOARD.with_borrow_mut(|held| {
            *held = Some(Files {
                paths: vec![elsewhere.join("theirs.txt")],
                cut,
            });
        });
    };
    theirs(false);
    h.keys("p");
    assert_eq!(h.app.status.text, "Copied 1 item");
    assert!(root.join("beta/theirs.txt").exists() && elsewhere.join("theirs.txt").exists());
    // And as links.
    h.keys("h P");
    assert!(root.join("theirs.txt").is_symlink());

    // What was copied elsewhere since is what a paste means, not what was
    // copied here before it.
    h.cursor_to("two.txt");
    h.keys("y");
    theirs(true);
    h.cursor_to("alpha");
    h.keys("l p");
    assert!(root.join("alpha/theirs.txt").exists() && !root.join("alpha/two.txt").exists());
    assert_eq!(h.app.status.text, "Moved 1 item");
    // It was cut there: it has moved, and the clipboard is emptied.
    assert!(!elsewhere.join("theirs.txt").exists());
    assert_eq!(held(), None);
    assert!(h.app.yanked.is_none());

    // Files that have gone since they were copied are not pasted.
    theirs(false);
    h.keys("p");
    assert_eq!(h.app.status.text, "What was copied is no longer there");

    // Text on the clipboard is not files: what was copied here still is.
    h.keys("h");
    h.cursor_to("two.txt");
    h.keys("y");
    CLIPBOARD.with_borrow_mut(|held| *held = None);
    h.cursor_to("beta");
    h.keys("l p");
    assert!(root.join("beta/two.txt").exists());

    // Turned off, the clipboard is neither written nor read.
    h.write_config("[general]\nclipboard = false\n");
    h.send(Message::Watch);
    h.keys("h");
    h.cursor_to("three.tar.gz");
    h.keys("y");
    assert_eq!(held(), None);
    fs::write(elsewhere.join("theirs.txt"), "again").unwrap();
    theirs(false);
    h.cursor_to("alpha");
    h.keys("l p");
    assert!(root.join("alpha/three.tar.gz").exists());
    CLIPBOARD.with_borrow_mut(|held| *held = None);
}

#[test]
fn text_is_searched_for_inside_the_files_under_a_folder() {
    let mut h = Harness::new();
    let root = h.root.clone();
    fs::write(
        root.join("alpha/notes.md"),
        "first line\nthe chevron is locked\n",
    )
    .unwrap();
    fs::write(root.join("two.txt"), "Chevron seven\n").unwrap();

    h.keys("g /");
    assert!(matches!(h.app.prompt, Some(Prompt::FindInFiles { .. })));
    let _ = h.app.view();
    h.send(Message::PromptInput("chevron".into()));
    h.send(Message::PromptSubmit);
    assert!(h.app.prompt.is_none());
    let picker = h.app.picker.as_ref().unwrap();
    assert_eq!(picker.kind, crate::picker::Kind::Lines);
    assert!(!picker.loading);
    let labels: Vec<&str> = picker
        .items
        .iter()
        .map(|item| item.label.as_str())
        .collect();
    // The nearest first, each with its file, its line and the line itself.
    assert_eq!(
        labels,
        [
            "two.txt:1  Chevron seven",
            "alpha/notes.md:2  the chevron is locked"
        ]
    );
    let _ = h.app.view();
    // Typing narrows them down; choosing one goes to its file.
    h.send(Message::PickerInput("locked".into()));
    assert_eq!(h.app.picker.as_ref().unwrap().matches.len(), 1);
    h.send(Message::PickerSubmit);
    assert!(h.app.picker.is_none());
    assert_eq!(h.app.browser().cwd, root.join("alpha"));
    assert_eq!(h.under_cursor(), "notes.md");

    // Capitals make it exact; and what is nowhere is said to be nowhere.
    h.keys("h g /");
    h.send(Message::PromptInput("Chevron".into()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.picker.as_ref().unwrap().items.len(), 1);
    h.keys("esc g /");
    h.send(Message::PromptInput("no such words".into()));
    h.send(Message::PromptSubmit);
    let picker = h.app.picker.as_ref().unwrap();
    assert!(picker.items.is_empty());
    assert_eq!(
        picker.empty_text(),
        "No file under this folder has that in it"
    );
    let _ = h.app.view();
}

#[test]
fn copying_is_called_yanking_only_in_the_vim_keymap() {
    let mut h = Harness::new();
    h.cursor_to("one.txt");
    h.keys("y");
    assert_eq!(h.app.status.text, "Yanked 1 item; paste with the paste key");

    let mut h = Harness::with_config("[keymap]\npreset = \"conventional\"\n");
    h.cursor_to("one.txt");
    h.keys("ctrl+c");
    assert_eq!(h.app.status.text, "Copied 1 item; paste with the paste key");
    let _ = h.app.view();
}

#[test]
fn panes_come_back_when_a_drive_will_not_let_go() {
    let mut h = Harness::new();
    let [stick, _, _] = pretend_drives(&mut h);
    fs::create_dir(h.root.join("alpha/deep")).unwrap();
    h.send(Message::GoTo(h.root.join("alpha/deep")));
    STUCK.lock().unwrap().push(stick.device.clone());

    h.keys("g e");
    // It said why, and the pane is where it was, not left outside a drive
    // that is still there.
    assert!(h.app.status.is_error);
    assert_eq!(h.app.status.text, "STICK is in use");
    assert_eq!(h.app.browser().cwd, h.root.join("alpha/deep"));
    assert!(!EJECTED.lock().unwrap().contains(&stick.device));
    // And going back does not pass through the place it stepped out to.
    assert_ne!(
        h.app.browser().back.last(),
        Some(&h.root.join("alpha/deep"))
    );

    STUCK
        .lock()
        .unwrap()
        .retain(|device| device != &stick.device);
    h.keys("g e");
    assert_eq!(h.app.status.text, "STICK can be unplugged");
    assert_eq!(h.app.browser().cwd, h.root);
}

#[test]
fn a_see_through_theme_opens_a_see_through_window() {
    let mut h = Harness::new();
    let dir = h.config.parent().unwrap().to_path_buf();
    let args = Args {
        start_dirs: vec![h.root.clone()],
        reveal: vec![None],
        config_path: Some(h.config.clone()),
        state_dir: Some(h.state.clone()),
        cache_dir: Some(dir.join("cache")),
        thumbs_dir: Some(dir.join("thumbnails")),
        recent: Some(dir.join("share/recently-used.xbel")),
        gtk_css: Some(dir.join("gtk-4.0/gtk.css")),
        apps: dhd_core::apps::Sources::default(),
        icons: dhd_core::icontheme::Sources::default(),
        desktop: Desktop::default(),
        rounded: false,
        see_through: false,
        restore: false,
        pick: None,
        print0: false,
        properties: false,
        check: false,
    };
    // Asked before the window opens, which is when it is settled.
    assert!(!crate::app::opens_see_through(&args));

    fs::create_dir_all(dir.join("themes")).unwrap();
    fs::write(
        dir.join("themes/thin.css"),
        ":root { --background: #10141880; --text: #e6e6e6; --accent: #ff8800; }\n",
    )
    .unwrap();
    fs::write(
        dir.join("themes/clear.css"),
        ":root { --background: #101418; --text: #e6e6e6; --accent: #ff8800; }\n\
         .window { background: transparent; }\n",
    )
    .unwrap();
    // The theme picked in an earlier run.
    fs::create_dir_all(&h.state).unwrap();
    fs::write(h.state.join("theme"), "thin\n").unwrap();
    assert!(crate::app::opens_see_through(&args));
    // The config's word wins over that, as it does in the window.
    h.write_config("[theme]\nname = \"nord\"\n");
    assert!(!crate::app::opens_see_through(&args));
    h.write_config("[theme]\nname = \"thin\"\n");
    assert!(crate::app::opens_see_through(&args));
    // A rule can do it as well as a colour.
    h.write_config("[theme]\nname = \"clear\"\n");
    assert!(crate::app::opens_see_through(&args));
    // So can any colour that fills a stretch of the window: each is as
    // solid as it says, whatever the background is.
    h.write_config("[theme]\nname = \"nord\"\nsurface = \"#20242880\"\n");
    assert!(crate::app::opens_see_through(&args));
    h.write_config("[theme]\nname = \"nord\"\nborder = \"#20242880\"\n");
    assert!(crate::app::opens_see_through(&args));
    // One that only colours things within those does not.
    h.write_config("[theme]\nname = \"nord\"\nselection = \"#20242880\"\n");
    assert!(!crate::app::opens_see_through(&args));

    // A window opened see-through is wiped with nothing: its background is
    // drawn over that, as thin as the theme has it.
    assert!(!h.app.is_see_through());
    assert_eq!(h.app.clear_colour(), iced::Color::TRANSPARENT);
    h.app.chosen_theme = Some("thin".to_string());
    assert_eq!(h.app.theme_edited(), None);
    assert!(h.app.is_see_through());
    assert_eq!(h.app.style.background.a, 128.0 / 255.0);
    assert_eq!(h.app.clear_colour(), iced::Color::TRANSPARENT);

    // What shows through is blurred, behind the window's own shape: round
    // corners where it rounds them, square once it fills the screen.
    assert_eq!(h.app.blur_wanted(), Some((1100, 700, 10)));
    h.send(Message::Resized(iced::Size::new(801.4, 600.0)));
    assert_eq!(h.app.blur_wanted(), Some((801, 600, 10)));
    h.app.maximized = true;
    assert_eq!(h.app.blur_wanted(), Some((801, 600, 0)));
    h.app.maximized = false;
    // Without a compositor to ask, nothing is said to be blurred.
    assert_eq!(h.app.blurred, None);
    assert!(h.app.blur.is_none());
    // A theme can ask for it not to be.
    fs::write(
        dir.join("themes/sharp.css"),
        ":root { --background: #10141880; --text: #e6e6e6; --accent: #ff8800; --blur: off; }\n",
    )
    .unwrap();
    h.app.chosen_theme = Some("sharp".to_string());
    assert_eq!(h.app.theme_edited(), None);
    assert!(h.app.is_see_through());
    assert_eq!(h.app.blur_wanted(), None);
    fs::write(
        dir.join("themes/odd.css"),
        ":root { --background: #101418; --text: #e6e6e6; --accent: #ff8800; --blur: some; }\n",
    )
    .unwrap();
    h.app.chosen_theme = Some("odd".to_string());
    let said = h.app.theme_edited().unwrap();
    assert!(
        said.ends_with("odd.css: --blur: expected on or off, found \"some\""),
        "{said}"
    );
    h.app.chosen_theme = Some("thin".to_string());
    assert_eq!(h.app.theme_edited(), None);

    // One that was not stays solid, and says why the theme looks as it does.
    h.app.see_through = false;
    let said = h.app.theme_edited().unwrap();
    assert_eq!(
        said,
        "thin is see-through, which this window was not opened to be: it shows in the next one"
    );
    assert_eq!(
        h.app.clear_colour(),
        iced::Color::from_rgb8(0x10, 0x14, 0x18)
    );
    // A solid window has nothing behind it to blur.
    assert_eq!(h.app.blur_wanted(), None);
    h.app.chosen_theme = Some("nord".to_string());
    assert_eq!(h.app.theme_edited(), None);
}

#[test]
fn everything_wrong_with_the_config_is_said_at_once() {
    let mut h = Harness::new();
    let dir = h.config.parent().unwrap().to_path_buf();
    let args = |h: &Harness| Args {
        start_dirs: vec![h.root.clone()],
        reveal: vec![None],
        config_path: Some(h.config.clone()),
        state_dir: Some(h.state.clone()),
        cache_dir: Some(dir.join("cache")),
        thumbs_dir: Some(dir.join("thumbnails")),
        recent: Some(dir.join("share/recently-used.xbel")),
        gtk_css: Some(dir.join("gtk-4.0/gtk.css")),
        apps: dhd_core::apps::Sources::default(),
        icons: dhd_core::icontheme::Sources::default(),
        desktop: Desktop::default(),
        rounded: false,
        see_through: false,
        restore: false,
        pick: None,
        print0: false,
        properties: false,
        check: true,
    };
    let (report, well) = crate::app::check(&args(&h));
    assert!(well, "{report}");
    assert!(report.ends_with("Nothing is wrong.\n"), "{report}");
    assert!(
        report.contains("plugins  0 commands, 0 previewers, 0 places"),
        "{report}"
    );

    // Two keys that cannot be, a theme rule for a part there is not, and a
    // plugin that does not run: the window would show one of them.
    h.write_config(
        "[keymap.bind]\n\"ctrl+nonsense\" = \"quit\"\n\"q\" = \"no_such_action\"\n\
         [theme]\nname = \"mine\"\n",
    );
    fs::create_dir_all(dir.join("themes")).unwrap();
    fs::write(
        dir.join("themes/mine.css"),
        ":root { --background: #000000; --text: #ffffff; --accent: #ff0000 }\n.no-such-part { color: red }\n.files .row { colour: red }\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("plugins")).unwrap();
    fs::write(dir.join("plugins/broken.lua"), "this is not lua").unwrap();

    let (report, well) = crate::app::check(&args(&h));
    assert!(!well);
    let problems: Vec<&str> = report
        .lines()
        .filter(|line| line.starts_with("- "))
        .collect();
    assert_eq!(problems.len(), 5, "{report}");
    assert!(
        report.contains("theme    mine (themes/mine.css)"),
        "{report}"
    );
    assert!(report.ends_with("5 things to mend.\n"), "{report}");
    for said in [
        "broken.lua",
        "nonsense",
        "no_such_action",
        "no-such-part",
        "colour",
    ] {
        assert!(report.contains(said), "{said}: {report}");
    }
}

#[test]
fn properties_are_asked_for_on_the_command_line() {
    let h = Harness::with_properties("one.txt");
    let props = h.app.props.as_ref().expect("the properties are showing");
    assert_eq!(props.paths, [h.root.join("one.txt")]);
    assert_eq!(h.app.browser().cwd, h.root);
    assert_eq!(h.under_cursor(), "one.txt");
    let _ = h.app.view();
}

#[test]
fn files_are_dropped_onto_a_place_in_the_sidebar() {
    use crate::dnd::Event;

    let mut h = Harness::new();
    let root = h.root.clone();
    DRAGGED.with_borrow_mut(Vec::clear);
    // A bookmark, so that the sidebar has a line for a folder of the test's.
    h.keys("l");
    assert_eq!(h.app.browser().cwd, root.join("alpha"));
    h.keys("b h");
    let _ = h.app.view();
    let line = |h: &Harness, folder: &Path| {
        let index = h
            .app
            .sidebar_lines()
            .iter()
            .position(|line| line.as_deref() == Some(folder))
            .expect("the sidebar has a line for it");
        let at = h.app.sidebar_line_at(index).unwrap();
        (
            (at.x + 30.0) as f64,
            (at.y + h.app.style.row_height / 2.0) as f64,
        )
    };
    let (x, y) = line(&h, &root.join("alpha"));

    // From another program: copied into the place.
    let elsewhere = root.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("dropped.txt"), "from outside").unwrap();
    h.send(Message::Dropped(Event::Over { x, y, own: false }));
    assert_eq!(h.app.drop_place, Some(root.join("alpha")));
    assert_eq!(h.app.drop_over, None);
    let _ = h.app.view();
    h.send(Message::Dropped(Event::Dropped {
        paths: vec![elsewhere.join("dropped.txt")],
        x,
        y,
        own: false,
    }));
    assert!(root.join("alpha/dropped.txt").exists() && !root.join("dropped.txt").exists());
    assert_eq!(h.app.drop_place, None);
    assert_eq!(h.app.browser().cwd, root, "the list stays where it was");

    // The real places a test's sidebar shows are never dropped into.
    let home = h.app.sidebar_line_at(0).unwrap();
    assert!(h.app.sidebar_lines()[0].is_some());
    h.send(Message::Dropped(Event::Over {
        x,
        y: (home.y + 4.0) as f64,
        own: false,
    }));
    assert_eq!((h.app.drop_place.clone(), h.app.drop_over), (None, None));

    // A heading, and the gap between two lines, take nothing for the
    // sidebar: over them it is the list in front that would.
    let heading = h
        .app
        .sidebar_lines()
        .iter()
        .position(Option::is_none)
        .unwrap();
    let at = h.app.sidebar_line_at(heading).unwrap();
    h.send(Message::Dropped(Event::Over {
        x,
        y: (at.y + 4.0) as f64,
        own: false,
    }));
    assert_eq!(h.app.drop_place, None);
    h.send(Message::Dropped(Event::Over {
        x,
        y: y + (h.app.style.row_height / 2.0 + 1.0) as f64,
        own: false,
    }));
    assert_eq!(h.app.drop_place, None);

    // One of the list's own files: asked whether to move or copy, by name.
    let id = h.app.browser().id;
    let index = h.names().iter().position(|n| *n == "two.txt").unwrap();
    h.send(Message::RowPressed { browser: id, index });
    h.send(Message::DragBegin(std::time::Instant::now()));
    h.send(Message::Dropped(Event::Over { x, y, own: true }));
    assert_eq!(h.app.drop_place, Some(root.join("alpha")));
    h.send(Message::Dropped(Event::Dropped {
        paths: vec![root.join("two.txt")],
        x,
        y,
        own: true,
    }));
    assert_eq!(
        menu_titles(&h),
        ["Move into alpha", "Copy into alpha", "-", "Cancel"]
    );
    pick_from_menu(&mut h, "Move into alpha");
    assert!(root.join("alpha/two.txt").exists() && !root.join("two.txt").exists());
    h.keys("u");
    assert!(root.join("two.txt").exists());

    // A folder is not dropped into itself by way of its bookmark, nor a
    // file into the folder it is already in.
    let index = h.names().iter().position(|n| *n == "alpha").unwrap();
    h.send(Message::RowPressed { browser: id, index });
    h.send(Message::DragBegin(std::time::Instant::now()));
    h.send(Message::Dropped(Event::Over { x, y, own: true }));
    assert_eq!(h.app.drop_place, None);
    h.send(Message::Dropped(Event::Left));
    h.keys("l");
    let inside = h.app.browser().id;
    h.send(Message::RowPressed {
        browser: inside,
        index: 0,
    });
    h.send(Message::DragBegin(std::time::Instant::now()));
    h.send(Message::Dropped(Event::Over { x, y, own: true }));
    assert_eq!(h.app.drop_place, None);
}

/// Where a place in the sidebar is, as worked out for a drop, against
/// where it is drawn: the bookmark should be lit.
#[test]
#[ignore = "writes images to target/screenshots"]
fn renders_screenshots_of_a_drop_onto_a_place() {
    let mut h = Harness::new();
    let root = h.root.clone();
    h.keys("l b h");
    let index = h
        .app
        .sidebar_lines()
        .iter()
        .position(|line| line.as_deref() == Some(&root.join("alpha")))
        .unwrap();
    let at = h.app.sidebar_line_at(index).unwrap();
    let over = |h: &mut Harness, at: iced::Point| {
        h.send(Message::Dropped(crate::dnd::Event::Over {
            x: (at.x + 30.0) as f64,
            y: (at.y + h.app.style.row_height / 2.0) as f64,
            own: false,
        }));
    };
    over(&mut h, at);
    shoot(&h, "drop-on-place");
    // With tabs there is more above the sidebar.
    h.keys("t");
    let at = h.app.sidebar_line_at(index).unwrap();
    over(&mut h, at);
    shoot(&h, "drop-on-place-tabs");
}

#[test]
fn only_the_names_that_fit_are_shown() {
    let mut h = Harness::new();
    let root = h.root.clone();
    fs::write(root.join("Notes.TXT"), "").unwrap();
    h.keys("ctrl+r");
    assert_eq!(h.names().len(), 6);

    // The list follows what is typed; case is ignored.
    h.keys(", f");
    assert!(matches!(h.app.prompt, Some(Prompt::Filter { .. })));
    let _ = h.app.view();
    h.send(Message::PromptInput("txt".into()));
    assert_eq!(h.names(), ["Notes.TXT", "one.txt", "two.txt"]);
    h.send(Message::PromptInput("o".into()));
    assert_eq!(h.names(), ["Notes.TXT", "one.txt", "two.txt"]);
    // With a wildcard it is the whole name.
    h.send(Message::PromptInput("*.txt".into()));
    assert_eq!(h.names(), ["Notes.TXT", "one.txt", "two.txt"]);
    h.send(Message::PromptInput("t*".into()));
    assert_eq!(h.names(), ["three.tar.gz", "two.txt"]);
    h.send(Message::PromptInput("NOTES".into()));
    assert_eq!(h.names(), ["Notes.TXT"]);
    h.send(Message::PromptInput("zzz".into()));
    assert!(h.names().is_empty());
    let _ = h.app.view();

    // Kept once entered, and said in the status bar; what is done is
    // done to what is shown.
    h.send(Message::PromptInput("two".into()));
    h.send(Message::PromptSubmit);
    assert!(h.app.prompt.is_none());
    assert_eq!(
        h.app.status.text,
        "Showing 1 name that fit; esc shows everything"
    );
    assert_eq!(h.names(), ["two.txt"]);
    let _ = h.app.view();
    h.keys("ctrl+a");
    assert_eq!(h.app.browser().marked.len(), 1);
    // It outlasts a change in the folder.
    fs::write(root.join("two-more.txt"), "").unwrap();
    h.send(Message::Watch);
    h.keys("ctrl+r");
    assert_eq!(h.names(), ["two-more.txt", "two.txt"]);

    // Asked for again, what was typed is there to change; esc while
    // typing shows everything.
    h.keys(", f");
    assert!(matches!(&h.app.prompt, Some(Prompt::Filter { input }) if input == "two"));
    h.keys("esc");
    assert_eq!(h.names().len(), 7);
    assert_eq!(h.app.browser().filter, None);

    // Esc with a filter in place takes it off before anything else; and
    // it goes when the folder is left.
    h.keys(", f");
    h.send(Message::PromptInput("alp".into()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.names(), ["alpha"]);
    h.keys("esc");
    assert_eq!(h.names().len(), 7);
    h.keys(", f");
    h.send(Message::PromptInput("alp".into()));
    h.send(Message::PromptSubmit);
    h.keys("l");
    assert_eq!(h.app.browser().cwd, root.join("alpha"));
    assert_eq!(h.names(), ["inner.txt"]);
    h.keys("h");
    assert_eq!(h.names().len(), 7);
}

#[test]
fn plugin_commands_are_offered_in_the_menu_of_what_they_are_for() {
    let mut h = Harness::new();
    h.write_plugin(
        "menus.lua",
        r#"
        dhd.command {
            name = "shout", title = "Shout its name", key = "g !", menu = true,
            run = function(ctx) dhd.notify(ctx.hovered:match("[^/]+$"):upper()) end,
        }
        dhd.command {
            name = "count-words", title = "Count the words", menu = { "txt" },
            run = function(ctx) dhd.notify(#ctx.selected .. " to count") end,
        }
        dhd.command { name = "quiet", title = "Not in menus", run = function() end }
        "#,
    );
    assert_eq!(h.app.status.text, "Plugins reloaded");
    let offered = |h: &Harness| -> Vec<String> {
        menu_titles(h)
            .into_iter()
            .filter(|title| {
                ["Shout its name", "Count the words", "Not in menus"].contains(&title.as_str())
            })
            .collect()
    };

    // On a text file both; on a folder only the one that is for anything.
    h.cursor_to("one.txt");
    h.keys("g m");
    assert_eq!(offered(&h), ["Shout its name", "Count the words"]);
    // In a group of their own, above the properties, with the key beside.
    let titles = menu_titles(&h);
    let at = titles
        .iter()
        .position(|title| title == "Shout its name")
        .unwrap();
    assert_eq!(titles[at - 1], "-");
    assert_eq!(&titles[at + 2..], ["-", "SHA-256…", "Properties"]);
    let menu = h.app.menu.as_ref().unwrap();
    assert!(
        matches!(&menu.items[at], MenuItem::Do { keys, .. } if keys == "g !"),
        "{:?}",
        menu.items[at]
    );
    let _ = h.app.view();
    pick_from_menu(&mut h, "Shout its name");
    assert_eq!(h.app.status.text, "ONE.TXT");

    h.cursor_to("alpha");
    h.keys("g m");
    assert_eq!(offered(&h), ["Shout its name"]);
    h.keys("esc");

    // With several marked, only what is for every one of them.
    h.cursor_to("one.txt");
    h.keys("space");
    h.cursor_to("two.txt");
    h.keys("space g m");
    assert_eq!(offered(&h), ["Shout its name", "Count the words"]);
    pick_from_menu(&mut h, "Count the words");
    assert_eq!(h.app.status.text, "2 to count");
    h.cursor_to("alpha");
    h.keys("space g m");
    assert_eq!(offered(&h), ["Shout its name"]);
    h.keys("esc");

    // Not on the empty part of a list.
    h.keys("esc l l");
    h.send(Message::GoTo(h.root.join("beta")));
    assert!(h.names().is_empty());
    h.keys("g m");
    assert!(offered(&h).is_empty());
}

#[test]
fn a_cut_called_off_is_not_pasted_from_the_clipboard() {
    use crate::clip::Files;

    let mut h = Harness::new();
    let root = h.root.clone();
    let held = || CLIPBOARD.with_borrow(Clone::clone);

    // Cut, then escape: the clipboard no longer offers it either, and a
    // paste elsewhere moves nothing.
    h.cursor_to("one.txt");
    h.keys("x");
    assert!(held().is_some_and(|files| files.cut));
    h.keys("esc");
    assert!(h.app.yanked.is_none());
    assert_eq!(held(), None);
    h.send(Message::GoTo(root.join("alpha")));
    h.keys("p");
    assert!(root.join("one.txt").exists() && !root.join("alpha/one.txt").exists());
    assert_eq!(
        h.app.status.text,
        "Nothing to paste: copy or cut something first"
    );

    // Where the clipboard could not be emptied and still says so, the
    // paste still does not take what was called off.
    CLIPBOARD.with_borrow_mut(|held| {
        *held = Some(Files {
            paths: vec![root.join("one.txt")],
            cut: true,
        });
    });
    h.keys("p");
    assert!(root.join("one.txt").exists() && !root.join("alpha/one.txt").exists());
    // Cut again, it is wanted again.
    h.send(Message::GoTo(root.clone()));
    h.cursor_to("one.txt");
    h.keys("x");
    h.send(Message::GoTo(root.join("alpha")));
    h.keys("p");
    assert!(!root.join("one.txt").exists() && root.join("alpha/one.txt").exists());
    assert_eq!(held(), None, "moved: no longer on the clipboard");

    // Escape does not empty a clipboard that holds something else by now.
    h.cursor_to("inner.txt");
    h.keys("y");
    let other = Files {
        paths: vec![root.join("two.txt")],
        cut: false,
    };
    CLIPBOARD.with_borrow_mut(|held| *held = Some(other.clone()));
    h.keys("esc");
    assert_eq!(held(), Some(other));
}

#[test]
fn a_move_by_dragging_leaves_what_was_cut_elsewhere() {
    use crate::clip::Files;
    use crate::dnd::Event;

    let mut h = Harness::new();
    let root = h.root.clone();
    let held = || CLIPBOARD.with_borrow(Clone::clone);

    // one.txt is cut and waiting; two.txt is then dragged onto a folder
    // and moved. The cut is still waiting, here and on the clipboard.
    h.cursor_to("one.txt");
    h.keys("x");
    let id = h.app.browser().id;
    let index = h.names().iter().position(|n| *n == "two.txt").unwrap();
    let onto = h.names().iter().position(|n| *n == "beta").unwrap();
    let x = (h.app.config.layout.sidebar_width + 40.0) as f64;
    let y = (h.app.list_top() + (onto as f32 + 0.5) * h.app.style.row_height) as f64;
    h.send(Message::RowPressed { browser: id, index });
    h.send(Message::DragBegin(std::time::Instant::now()));
    h.send(Message::Dropped(Event::Dropped {
        paths: vec![root.join("two.txt")],
        x,
        y,
        own: true,
    }));
    pick_from_menu(&mut h, "Move into beta");
    assert!(root.join("beta/two.txt").exists());
    assert_eq!(
        h.app.yanked.as_ref().map(|yank| yank.paths.clone()),
        Some(vec![root.join("one.txt")])
    );
    assert_eq!(
        held(),
        Some(Files {
            paths: vec![root.join("one.txt")],
            cut: true
        })
    );
    // And it still pastes.
    h.send(Message::GoTo(root.join("alpha")));
    h.keys("p");
    assert!(root.join("alpha/one.txt").exists() && !root.join("one.txt").exists());
    assert_eq!(held(), None);
}

#[test]
fn the_buttons_of_the_mouse_and_the_header_wait_for_a_menu_to_go() {
    let mut h = Harness::new();
    let root = h.root.clone();
    h.keys("l");
    assert_eq!(h.app.browser().cwd, root.join("alpha"));
    // A menu on a file, then the mouse's back button: the list stays, so
    // that what the menu says is still about what it was opened on.
    h.keys("g m");
    assert!(h.app.menu.is_some());
    h.send(Message::Run(Action::Back));
    assert_eq!(h.app.browser().cwd, root.join("alpha"));
    assert!(h.app.menu.is_some());
    h.keys("esc");
    // The same under the properties.
    h.keys("g i");
    assert!(h.app.props.is_some());
    h.send(Message::Run(Action::Back));
    assert_eq!(h.app.browser().cwd, root.join("alpha"));
    h.keys("esc");
    h.send(Message::Run(Action::Back));
    assert_eq!(h.app.browser().cwd, root);
}

#[test]
fn a_drop_on_the_parent_column_goes_into_the_folder_shown() {
    use crate::dnd::Event;

    let mut h = Harness::with_config("[layout]\nmode = \"miller\"\n");
    let root = h.root.clone();
    h.keys("l");
    fs::create_dir(root.join("alpha/deeper")).unwrap();
    h.keys("ctrl+r");
    assert_eq!(h.names(), ["deeper", "inner.txt"]);
    let elsewhere = root.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("dropped.txt"), "from outside").unwrap();

    // Level with the first row, which is a folder, but over the column
    // that shows the parent: not that folder's to take.
    let x = (h.app.config.layout.sidebar_width + 1.0 + 20.0) as f64;
    let y = (h.app.list_top() + 0.5 * h.app.style.row_height) as f64;
    assert!(h.app.pane_at(x as f32).is_none());
    h.send(Message::Dropped(Event::Over { x, y, own: false }));
    assert_eq!(h.app.drop_over, Some((h.app.browser().id, None)));
    h.send(Message::Dropped(Event::Dropped {
        paths: vec![elsewhere.join("dropped.txt")],
        x,
        y,
        own: false,
    }));
    assert!(root.join("alpha/dropped.txt").exists());
    assert!(!root.join("alpha/deeper/dropped.txt").exists());

    // Over the list itself, the folder's row takes it.
    let x = x + (h.app.config.layout.parent_width + 1.0) as f64;
    h.send(Message::Dropped(Event::Dropped {
        paths: vec![elsewhere.join("dropped.txt")],
        x,
        y,
        own: false,
    }));
    assert!(root.join("alpha/deeper/dropped.txt").exists());
}

#[test]
fn a_link_to_a_folder_says_what_the_folder_holds() {
    let mut h = Harness::new();
    let root = h.root.clone();
    fs::write(root.join("alpha/big.bin"), vec![0u8; 5000]).unwrap();
    std::os::unix::fs::symlink(root.join("alpha"), root.join("to-alpha")).unwrap();
    h.keys("ctrl+r");
    h.cursor_to("to-alpha");
    h.keys("g i");
    let props = h.app.props.as_ref().unwrap();
    let Holds::Known(tally) = &props.holds else {
        panic!("still adding up");
    };
    // The file of 5000 bytes and inner.txt, not the length of the link.
    assert_eq!((tally.files, tally.bytes), (2, 5005));
}

#[test]
fn servers_connected_to_are_remembered_without_their_passwords() {
    let mut h = Harness::new();
    let unique = h.root.display().to_string().len() + std::process::id() as usize;
    let first = format!("sftp://me:secret@first-{unique}/srv");
    let second = format!("smb://second-{unique}/films");
    for (address, folder) in [(&first, "alpha"), (&second, "beta")] {
        CONNECTABLE
            .lock()
            .unwrap()
            .insert(address.clone(), h.root.join(folder));
    }
    let kept_first = format!("sftp://me@first-{unique}/srv");

    // Nothing remembered: nothing said, and the keys do nothing.
    h.keys("g c");
    assert_eq!(h.app.status.text, "");
    h.keys("up");
    assert!(matches!(&h.app.prompt, Some(Prompt::Connect { input }) if input.is_empty()));
    h.send(Message::PromptInput(first.clone()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    h.keys("g c");
    h.send(Message::PromptInput(second.clone()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));
    // One that could not be reached is not kept.
    h.keys("g c");
    h.send(Message::PromptInput("ftp://nowhere/pub".into()));
    h.send(Message::PromptSubmit);

    // The latest first, and the password nowhere: not in memory, not on
    // disk.
    assert_eq!(h.app.servers, [second.clone(), kept_first.clone()]);
    let on_disk = fs::read_to_string(h.state.join("servers")).unwrap();
    assert_eq!(on_disk, format!("{second}\n{kept_first}\n"));
    assert!(!on_disk.contains("secret"));

    // Up and down in the prompt go through them.
    h.keys("g c");
    assert_eq!(
        h.app.status.text,
        "up and down go through the 2 servers connected to before"
    );
    let shown = |h: &Harness| match &h.app.prompt {
        Some(Prompt::Connect { input }) => input.clone(),
        other => panic!("{other:?}"),
    };
    h.keys("up");
    assert_eq!(shown(&h), second);
    h.keys("up up");
    assert_eq!(shown(&h), kept_first);
    h.keys("down");
    assert_eq!(shown(&h), second);
    h.keys("down");
    assert_eq!(shown(&h), "");
    h.keys("esc");

    // They are in the list of drives and servers, and outlast a restart.
    h.reopen();
    assert_eq!(h.app.servers, [second.clone(), kept_first.clone()]);
    h.keys("g d");
    assert_eq!(h.palette_titles(), [second.as_str(), kept_first.as_str()]);
    h.send(Message::PickerInput("films".into()));
    h.send(Message::PickerSubmit);
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));
    assert_eq!(h.app.status.text, format!("Connected to {second}"));
    // The one whose password was dropped is asked for again by whatever
    // connects; here the stand-in does not know it without, and says so.
    h.keys("g d");
    h.send(Message::PickerInput("first".into()));
    h.send(Message::PickerSubmit);
    assert_eq!(
        h.app.status.text,
        format!("Could not connect to {kept_first}")
    );
}

#[test]
fn bookmarks_are_renamed_and_put_in_order() {
    let mut h = Harness::new();
    let root = h.root.clone();
    for folder in ["alpha", "beta"] {
        h.send(Message::GoTo(root.join(folder)));
        h.keys("b");
    }
    h.send(Message::GoTo(root.clone()));
    let names = |h: &Harness| -> Vec<String> {
        h.app
            .bookmarks
            .iter()
            .map(|mark| mark.name.clone())
            .collect()
    };
    assert_eq!(names(&h), ["alpha", "beta"]);
    let on_disk = |h: &Harness| fs::read_to_string(h.state.join("bookmarks")).unwrap();

    // Called something else in the sidebar; the folder keeps its name.
    h.send(Message::MenuOpen(MenuOn::Place(root.join("alpha"))));
    pick_from_menu(&mut h, "Rename the bookmark…");
    assert!(matches!(&h.app.prompt, Some(Prompt::NameBookmark { input, .. }) if input == "alpha"));
    let _ = h.app.view();
    h.send(Message::PromptInput("  Work in hand ".into()));
    h.send(Message::PromptSubmit);
    assert_eq!(names(&h), ["Work in hand", "beta"]);
    assert!(root.join("alpha").is_dir());
    assert_eq!(
        on_disk(&h),
        format!(
            "{}\tWork in hand\n{}\n",
            root.join("alpha").display(),
            root.join("beta").display()
        )
    );
    let _ = h.app.view();

    // Moved down, and no further than the end.
    h.send(Message::MenuOpen(MenuOn::Place(root.join("alpha"))));
    assert!(!menu_titles(&h).contains(&"Move up".to_string()));
    pick_from_menu(&mut h, "Move down");
    assert_eq!(names(&h), ["beta", "Work in hand"]);
    h.send(Message::MenuOpen(MenuOn::Place(root.join("alpha"))));
    assert!(!menu_titles(&h).contains(&"Move down".to_string()));
    h.keys("esc");

    // Both outlast a restart.
    h.reopen();
    assert_eq!(names(&h), ["beta", "Work in hand"]);
    assert_eq!(h.app.bookmarks[1].path, root.join("alpha"));

    // With nothing typed it goes by its folder's name again.
    h.send(Message::MenuOpen(MenuOn::Place(root.join("alpha"))));
    pick_from_menu(&mut h, "Rename the bookmark…");
    h.send(Message::PromptInput(String::new()));
    h.send(Message::PromptSubmit);
    assert_eq!(names(&h), ["beta", "alpha"]);
    assert!(!on_disk(&h).contains('\t'));

    // The sidebar's menu shows a place's properties without going there.
    h.send(Message::MenuOpen(MenuOn::Place(root.join("beta"))));
    pick_from_menu(&mut h, "Properties");
    assert_eq!(h.app.props.as_ref().unwrap().paths, [root.join("beta")]);
    assert_eq!(h.app.browser().cwd, root);
}

#[test]
fn drives_and_servers_in_the_sidebar_have_menus() {
    use dhd_core::remote::{Remote, Via};

    let mut h = Harness::new();
    let root = h.root.clone();
    let [stick, camera, _windows] = pretend_drives(&mut h);
    let _ = h.app.view();

    // A mounted drive that unplugs.
    h.send(Message::MenuOpen(MenuOn::Volume(stick.device.clone())));
    assert_eq!(
        menu_titles(&h),
        ["Open", "Open in a new tab", "-", "Eject", "-", "Properties"]
    );
    let _ = h.app.view();
    pick_from_menu(&mut h, "Open in a new tab");
    assert_eq!(h.app.tabs.len(), 2);
    assert_eq!(h.app.browser().cwd, root.join("alpha"));
    h.send(Message::MenuOpen(MenuOn::Volume(stick.device.clone())));
    pick_from_menu(&mut h, "Properties");
    assert_eq!(h.app.props.as_ref().unwrap().paths, [root.join("alpha")]);
    h.keys("esc");
    // Ejected from the menu, the pane that showed it leaves first.
    h.send(Message::MenuOpen(MenuOn::Volume(stick.device.clone())));
    pick_from_menu(&mut h, "Eject");
    assert!(EJECTED.lock().unwrap().contains(&stick.device));
    assert!(!h.app.browser().cwd.starts_with(root.join("alpha")));

    // One that is not mounted can only be mounted.
    h.send(Message::MenuOpen(MenuOn::Volume(camera.device.clone())));
    assert_eq!(menu_titles(&h), ["Mount and open"]);
    pick_from_menu(&mut h, "Mount and open");
    assert_eq!(h.app.browser().cwd, root.join("beta"));
    assert_eq!(h.app.status.text, "Mounted CAMERA");

    // One that has gone since has no menu at all.
    h.send(Message::MenuOpen(MenuOn::Volume(root.join("dev/gone"))));
    assert!(h.app.menu.is_none());

    // Servers: only what DHD can take down offers to disconnect.
    let remote = |name: &str, folder: &str, via| Remote {
        name: name.to_string(),
        path: root.join(folder),
        via,
    };
    h.send(Message::Remotes(vec![
        remote("me@build (sftp)", "alpha", Via::Gvfs),
        remote("//nas/films", "beta", Via::System),
    ]));
    let _ = h.app.view();
    h.send(Message::MenuOpen(MenuOn::Remote(root.join("beta"))));
    assert_eq!(
        menu_titles(&h),
        ["Open", "Open in a new tab", "-", "Properties"]
    );
    h.keys("esc");
    h.send(Message::MenuOpen(MenuOn::Remote(root.join("alpha"))));
    assert_eq!(
        menu_titles(&h),
        [
            "Open",
            "Open in a new tab",
            "-",
            "Disconnect",
            "-",
            "Properties"
        ]
    );
    pick_from_menu(&mut h, "Disconnect");
    assert!(EJECTED.lock().unwrap().contains(&root.join("alpha")));
    assert_eq!(h.app.status.text, "Disconnected from me@build (sftp)");
}

/// The size of the window in the README's pictures.
const README_WINDOW: (f32, f32) = (1280.0, 780.0);

const README_CODE: &str = r#"//! Dialling: seven glyphs, then the gate.

use crate::address::Address;
use crate::chevron::Chevron;
use crate::ring::Ring;

/// How long a chevron takes to lock.
const LOCK: Duration = Duration::from_millis(900);

pub struct Dial {
    ring: Ring,
    locked: Vec<Chevron>,
}

impl Dial {
    pub fn new(ring: Ring) -> Self {
        let locked = Vec::with_capacity(7);
        Self { ring, locked }
    }

    /// Spins to each glyph in turn.
    pub fn dial(
        &mut self,
        to: &Address,
    ) -> Result<Wormhole> {
        for glyph in to.glyphs() {
            self.ring.spin_to(glyph)?;
            thread::sleep(LOCK);
            let chevron = Chevron::lock(glyph);
            self.locked.push(chevron);
        }
        match self.locked.len() {
            7 => Ok(Wormhole::open(to)),
            n => Err(Error::Incomplete(n)),
        }
    }
}
"#;

/// A home folder with a project in it, for the pictures in the README, so
/// that none of them shows a test's `alpha` and `beta` or a path under
/// `/tmp`. The window is in the project's `src`.
fn readme_scene(mode: &str) -> Harness {
    use dhd_core::devices::Volume;

    let mut h = Harness::new();
    let home = h.root.join("home");
    HOME.with_borrow_mut(|at| *at = Some(home.clone()));
    for folder in [
        "Desktop",
        "Documents/letters",
        "Downloads/fonts",
        "Music",
        "Pictures/screenshots",
        "Pictures/wallpapers",
        "Videos",
        "Projects/dhd",
        "Projects/dotfiles",
        "Projects/dialer/assets",
        "Projects/dialer/docs",
        "Projects/dialer/tests",
        "Projects/dialer/src/gate",
        "Projects/dialer/src/glyphs",
        "Projects/dialer/src/net",
    ] {
        fs::create_dir_all(home.join(folder)).unwrap();
    }
    // Files of a size, with nothing in them worth previewing.
    for (path, bytes) in [
        ("Projects/dialer/Cargo.lock", 18_412),
        ("Projects/dialer/Cargo.toml", 642),
        ("Projects/dialer/LICENSE", 35_149),
        ("Projects/dialer/README.md", 4_207),
        ("Projects/dialer/assets/ring.svg", 9_120),
        ("Projects/dialer/docs/addresses.md", 2_950),
        ("Projects/dialer/tests/dialling.rs", 3_304),
        ("Projects/dialer/src/address.rs", 2_318),
        ("Projects/dialer/src/chevron.rs", 1_764),
        ("Projects/dialer/src/config.rs", 3_087),
        ("Projects/dialer/src/error.rs", 911),
        ("Projects/dialer/src/lib.rs", 486),
        ("Projects/dialer/src/main.rs", 1_203),
        ("Projects/dialer/src/ring.rs", 5_672),
        ("Projects/dialer/src/wormhole.rs", 4_409),
        ("Projects/dialer/src/gate/mod.rs", 2_200),
        ("Projects/dialer/src/glyphs/table.rs", 7_015),
        ("Projects/dialer/src/net/mod.rs", 1_480),
        ("Downloads/archlinux-2026.12.01.iso", 1_342_177_280),
        ("Downloads/dialer-0.3.0.tar.gz", 2_462_310),
        ("Downloads/holiday-photos.zip", 418_204_672),
        ("Downloads/invoice-november.pdf", 184_320),
        ("Downloads/fonts/Inter.zip", 6_100_000),
        ("Documents/letters/landlord.odt", 21_000),
        ("Pictures/screenshots/desktop.png", 912_000),
    ] {
        fs::File::create(home.join(path))
            .unwrap()
            .set_len(bytes)
            .unwrap();
    }
    fs::write(home.join("Projects/dialer/src/dial.rs"), README_CODE).unwrap();
    fs::write(
        home.join("Downloads/meeting-notes.md"),
        "# Release 0.3\n\n\
         - Dialling works end to end; the ring no\n  longer overshoots the seventh glyph.\n\
         - Addresses are checked before the first\n  chevron locks, not after the last.\n\
         - Still to do: the iris, and a test for\n  an address that is one glyph short.\n\n\
         ## Next\n\n\
         Tag on Friday if the tests stay green.\n",
    )
    .unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/dhd.svg"),
        home.join("Pictures/dhd.svg"),
    )
    .unwrap();
    // Pictures drawn here: ripples, bands and a haze.
    let (wide, high) = (640u32, 400u32);
    let shade = |value: f32| (value.clamp(0.0, 1.0) * 255.0) as u8;
    image::RgbaImage::from_fn(wide, high, |x, y| {
        let (dx, dy) = (
            x as f32 / wide as f32 - 0.5,
            (y as f32 / high as f32 - 0.5) * 0.625,
        );
        let far = (dx * dx + dy * dy).sqrt();
        let ripple = (far * 90.0).sin() * 0.5 + 0.5;
        let glow = (1.0 - far * 3.2).max(0.0);
        let inside = if far < 0.29 { 1.0 } else { 0.0 };
        image::Rgba([
            shade(0.04 + inside * (glow * 0.5 + ripple * 0.12)),
            shade(0.07 + inside * (0.25 + glow * 0.55 + ripple * 0.2)),
            shade(0.12 + inside * (0.5 + glow * 0.45 + ripple * 0.25)),
            255,
        ])
    })
    .save(home.join("Pictures/event-horizon.png"))
    .unwrap();
    image::RgbaImage::from_fn(wide, high, |x, y| {
        let (across, down) = (x as f32 / wide as f32, y as f32 / high as f32);
        let ridge = ((across * 9.0 + (down * 6.0).sin()).sin() * 0.5 + 0.5) * down;
        image::Rgba([
            shade(0.95 - down * 0.25 + ridge * 0.1),
            shade(0.62 - down * 0.3 + ridge * 0.22),
            shade(0.38 - down * 0.25 + ridge * 0.1),
            255,
        ])
    })
    .save(home.join("Pictures/dunes.png"))
    .unwrap();
    image::RgbaImage::from_fn(wide, high, |x, y| {
        let (across, down) = (x as f32 / wide as f32, y as f32 / high as f32);
        let haze = ((across * 7.0).sin() * (down * 5.0).cos() + (across * 3.0 + down * 4.0).sin())
            * 0.25
            + 0.5;
        image::Rgba([
            shade(0.18 + haze * 0.55),
            shade(0.08 + haze * 0.2),
            shade(0.3 + haze * 0.5),
            255,
        ])
    })
    .save(home.join("Pictures/nebula.png"))
    .unwrap();

    // Not everything made in the same minute: an age from each name.
    fn age(folder: &Path) {
        for entry in fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                age(&path);
            }
            let sum: u64 = entry
                .file_name()
                .as_encoded_bytes()
                .iter()
                .map(|byte| u64::from(*byte))
                .sum();
            let minutes = sum * 7919 % (60 * 24 * 75);
            let when = std::time::SystemTime::now() - Duration::from_secs(minutes * 60);
            fs::File::open(&path).unwrap().set_modified(when).unwrap();
        }
    }
    age(&home);

    let place = |name: &str, path: &Path| {
        format!(
            "  {{ name = \"{name}\", path = \"{}\" }},\n",
            path.display()
        )
    };
    let mut places = place("Home", &home);
    for name in [
        "Desktop",
        "Documents",
        "Downloads",
        "Music",
        "Pictures",
        "Videos",
    ] {
        places += &place(name, &home.join(name));
    }
    places += &place("Root", Path::new("/"));
    places += &place("Recent", &h.app.recent_home.clone().unwrap());
    places += &place("Trash", &h.app.bin.home());
    h.write_config(&format!(
        "[layout]\nmode = \"{mode}\"\npreview_width = 420\n\n[sidebar]\nplaces = [\n{places}]\n"
    ));

    for bookmarked in ["Projects/dialer", "Pictures/wallpapers"] {
        h.send(Message::GoTo(home.join(bookmarked)));
        h.keys("b");
    }
    let volume = |name: &str, mount_point: Option<PathBuf>, size| Volume {
        device: home.join("dev").join(name),
        drive: home.join("dev").join(name),
        name: name.to_string(),
        mount_point,
        removable: true,
        size,
        filesystem: "exfat".to_string(),
    };
    let drives = vec![
        volume("Backup", Some(h.root.join("alpha")), 1_000_204_886_016),
        volume("SD card", None, 63_864_569_856),
    ];
    h.send(Message::Devices(Ok(drives)));
    h.send(Message::Resized(iced::Size::new(
        README_WINDOW.0,
        README_WINDOW.1,
    )));
    h.send(Message::GoTo(home.join("Projects/dialer/src")));
    h.app.status = Status::default();
    h.cursor_to("dial.rs");
    h
}

/// The pictures in the README. Run `dist/screenshots.sh`, which runs this
/// and puts them where the README looks for them.
#[test]
#[ignore = "writes images for a person to look at"]
fn renders_screenshots_for_the_readme() {
    let shoot = |h: &Harness, name: &str| shoot_sized(h, &format!("readme-{name}"), README_WINDOW);
    let home = |h: &Harness| h.root.join("home");

    // Tabs, marks, a preview of code.
    let mut h = readme_scene("single");
    for folder in ["Downloads", "Pictures"] {
        h.send(Message::Run(Action::NewTab));
        h.send(Message::GoTo(home(&h).join(folder)));
    }
    h.send(Message::Run(Action::NextTab));
    for marked in ["chevron.rs", "ring.rs"] {
        h.cursor_to(marked);
        h.keys("space");
    }
    h.cursor_to("dial.rs");
    shoot(&h, "hero");

    // The palette of everything there is to do. (Finding a file and the
    // keys that can follow one already pressed are moving pictures.)
    h.send(Message::GoTo(home(&h).join("Projects/dialer")));
    h.keys(":");
    h.send(Message::PickerInput("tab".into()));
    shoot(&h, "palette");
    h.keys("esc");

    // Two lists side by side.
    let mut h = readme_scene("single");
    h.keys("w");
    h.send(Message::GoTo(home(&h).join("Downloads")));
    h.cursor_to("meeting-notes.md");
    shoot(&h, "split");

    // A picture.
    let mut h = readme_scene("single");
    h.send(Message::GoTo(home(&h).join("Pictures")));
    h.cursor_to("dhd.svg");
    shoot(&h, "picture");

    // The parent folder in a column of its own.
    let h = readme_scene("miller");
    shoot(&h, "miller");

    // Some of the themes.
    for theme in [
        "catppuccin-latte",
        "catppuccin-mocha",
        "gruvbox-dark",
        "nord",
        "solarized-light",
        "tokyo-night",
    ] {
        let mut h = readme_scene("single");
        h.keys("T");
        h.send(Message::PickerInput(theme.to_string()));
        h.send(Message::PickerSubmit);
        h.app.status = Status::default();
        h.cursor_to("chevron.rs");
        h.keys("space");
        h.cursor_to("dial.rs");
        shoot(&h, &format!("theme-{theme}"));
    }
    HOME.with_borrow_mut(|at| *at = None);
}

/// The moving pictures in the README: frames, which `dist/screenshots.sh`
/// makes GIFs of. See [`crate::film`].
#[test]
#[ignore = "writes images for a person to look at"]
fn renders_moving_pictures_for_the_readme() {
    use crate::film::Film;

    let home = |h: &Harness| h.root.join("home");
    let shoot = |h: &Harness, film: &mut Film, hundredths: u32| {
        shoot_sized(h, &film.frame(hundredths), README_WINDOW);
    };

    // Finding a file: the list narrows as its name is typed.
    let mut h = readme_scene("single");
    h.send(Message::GoTo(home(&h).join("Projects/dialer")));
    let mut film = Film::new("find");
    shoot(&h, &mut film, 110);
    h.keys("f");
    shoot(&h, &mut film, 90);
    for typed in ["d", "di", "dia", "dial"] {
        h.send(Message::PickerInput(typed.into()));
        shoot(&h, &mut film, if typed == "dial" { 130 } else { 45 });
    }
    h.send(Message::PickerSubmit);
    h.app.status = Status::default();
    shoot(&h, &mut film, 260);
    film.finish();

    // Keys that say what can follow them: sorting, then going home.
    let mut h = readme_scene("single");
    h.cursor_to("dial.rs");
    let mut film = Film::new("keys");
    shoot(&h, &mut film, 110);
    h.keys(",");
    shoot(&h, &mut film, 220);
    h.keys("s");
    shoot(&h, &mut film, 170);
    h.keys("g");
    shoot(&h, &mut film, 220);
    h.keys("h");
    shoot(&h, &mut film, 260);
    film.finish();

    // Trying themes on: the window changes as the list is moved through.
    let mut h = readme_scene("single");
    h.cursor_to("chevron.rs");
    h.keys("space");
    h.cursor_to("dial.rs");
    let mut film = Film::new("themes");
    shoot(&h, &mut film, 110);
    h.keys("T");
    shoot(&h, &mut film, 100);
    for _ in 0..9 {
        h.keys("down");
        shoot(&h, &mut film, 95);
    }
    h.send(Message::PickerSubmit);
    h.app.status = Status::default();
    shoot(&h, &mut film, 240);
    film.finish();
    HOME.with_borrow_mut(|at| *at = None);
}

#[test]
fn an_archive_is_extracted_and_then_trashed() {
    let mut h = Harness::new();
    fs::remove_file(h.root.join("three.tar.gz")).unwrap();
    h.keys("ctrl+r");

    h.cursor_to("alpha");
    h.keys("space");
    h.cursor_to("one.txt");
    h.keys("space E");
    h.send(Message::PromptInput("pack.zip".into()));
    h.send(Message::PromptSubmit);
    assert!(h.root.join("pack.zip").is_file());

    // Not an archive: nothing happens.
    h.cursor_to("two.txt");
    h.keys("ctrl+e");
    assert!(h.app.status.is_error);
    assert!(h.root.join("two.txt").is_file());

    // The menu on an archive offers it, beside the other two.
    h.cursor_to("pack.zip");
    h.keys("g m");
    let titles = menu_titles(&h);
    assert!(
        titles.iter().any(|t| t == "Extract and trash the archive"),
        "{titles:?}"
    );
    pick_from_menu(&mut h, "Extract and trash the archive");
    assert_eq!(
        h.app.status.text,
        "Extracted 1 item; pack.zip is in the trash"
    );
    assert!(!h.app.status.is_error);
    assert!(!h.root.join("pack.zip").exists());
    assert_eq!(
        fs::read_to_string(h.root.join("pack/one.txt")).unwrap(),
        "1"
    );
    assert_eq!(h.under_cursor(), "pack");

    // Undo puts both as they were, and the cursor on the archive.
    h.keys("u");
    assert!(h.root.join("pack.zip").is_file(), "{}", h.app.status.text);
    assert!(!h.root.join("pack").exists());
    assert_eq!(h.under_cursor(), "pack.zip");

    // Redo does it again.
    h.keys("U");
    assert!(!h.root.join("pack.zip").exists(), "{}", h.app.status.text);
    assert!(h.root.join("pack/alpha/inner.txt").is_file());

    // An archive that will not unpack is left where it is.
    fs::write(h.root.join("broken.zip"), "not a zip").unwrap();
    h.keys("ctrl+r");
    h.cursor_to("broken.zip");
    h.keys("ctrl+e");
    assert!(h.app.status.is_error, "{}", h.app.status.text);
    assert!(h.root.join("broken.zip").is_file());
    assert!(!h.root.join("broken").exists());

    // And nothing of the kind is done in the trash.
    h.keys("g b ctrl+e");
    assert!(
        h.app
            .status
            .text
            .contains("Nothing is changed in the trash")
    );
}

#[test]
fn the_desktop_is_told_of_what_ends_out_of_sight() {
    let mut h = Harness::new();
    // Every operation counts as a long one.
    h.write_config("[general]\nnotify_after = 0\n");
    let sent = || NOTIFIED.with_borrow(Vec::clone);

    // In front: the status bar is enough.
    h.cursor_to("one.txt");
    h.keys("y p");
    assert!(h.root.join("one (1).txt").is_file());
    assert!(sent().is_empty());

    // Behind another window: the desktop says so, in the status bar's words.
    h.send(Message::InFront(false));
    h.keys("p");
    assert_eq!(
        sent(),
        [("Copying finished".to_string(), h.app.status.text.clone())]
    );
    assert_eq!(h.app.status.text, "Copied 1 item");

    // What went wrong is said too.
    NOTIFIED.with_borrow_mut(Vec::clear);
    fs::write(h.root.join("broken.zip"), "not a zip").unwrap();
    h.keys("ctrl+r");
    h.cursor_to("broken.zip");
    h.keys("e");
    let told = sent();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].0, "Extracting finished with problems");
    assert_eq!(told[0].1, h.app.status.text);

    // Back in front, nothing more is sent.
    NOTIFIED.with_borrow_mut(Vec::clear);
    h.send(Message::InFront(true));
    h.keys("p");
    assert!(sent().is_empty());

    // Something quick is not worth one, wherever the window is.
    h.write_config("[general]\nnotify_after = 5\n");
    h.send(Message::InFront(false));
    h.keys("p");
    assert!(sent().is_empty());

    // And they can be turned off altogether.
    h.write_config("[general]\nnotify = false\nnotify_after = 0\n");
    h.keys("p");
    assert!(sent().is_empty());
}

#[test]
fn folders_say_what_they_hold() {
    let mut h = Harness::new();
    fs::create_dir_all(h.root.join("beta/deep/er")).unwrap();
    fs::write(h.root.join("beta/deep/er/big.bin"), vec![0u8; 3000]).unwrap();
    std::os::unix::fs::symlink(h.root.join("beta"), h.root.join("link")).unwrap();
    h.keys("ctrl+r");
    let held = |h: &Harness, name: &str| {
        h.app
            .sizes
            .get(&h.root.join(name))
            .and_then(|known| known.bytes)
    };

    // Added up all the way down, in the background.
    assert_eq!(held(&h, "alpha"), Some(5));
    assert_eq!(held(&h, "beta"), Some(3000));
    // Not files, and not a link to a folder: that is not followed.
    assert!(!h.app.sizes.contains_key(&h.root.join("one.txt")));
    assert!(!h.app.sizes.contains_key(&h.root.join("link")));
    let _ = h.app.view();

    // In order of size, folders go by what they hold.
    h.keys(", s");
    assert_eq!(
        h.app.status.text,
        "Sorted by size, largest first, in this folder"
    );
    assert_eq!(h.names()[..2], ["beta", "alpha"]);
    h.keys(", n");

    // What an operation adds to is added up again.
    h.cursor_to("two.txt");
    h.keys("y");
    h.cursor_to("alpha");
    h.keys("l p");
    assert!(h.root.join("alpha/two.txt").is_file());
    h.keys("h");
    assert_eq!(held(&h, "alpha"), Some(6));
    assert_eq!(held(&h, "beta"), Some(3000));

    // What was done elsewhere, deep down, is seen on asking to look again.
    fs::write(h.root.join("beta/deep/more.bin"), vec![0u8; 500]).unwrap();
    h.send(Message::Watch);
    assert_eq!(held(&h, "beta"), Some(3000));
    h.keys("ctrl+r");
    assert_eq!(held(&h, "beta"), Some(3500));

    // Nothing in the trash is added up.
    h.cursor_to("beta");
    h.keys("d g b");
    let _ = h.app.view();
    assert!(h.app.sizes.keys().all(|folder| folder.starts_with(&h.root)));
    h.keys("H u");

    // Turned off, nothing new is added up.
    h.write_config("[general]\nfolder_sizes = false\n");
    fs::create_dir(h.root.join("gamma")).unwrap();
    fs::write(h.root.join("gamma/in.txt"), "four").unwrap();
    h.keys("ctrl+r");
    assert!(h.names().contains(&"gamma"));
    assert!(!h.app.sizes.contains_key(&h.root.join("gamma")));
    let _ = h.app.view();
}

#[test]
fn an_archive_is_gone_into_like_a_folder() {
    let mut h = Harness::new();
    // Not a real archive, for all its name.
    fs::remove_file(h.root.join("three.tar.gz")).unwrap();
    h.keys("ctrl+r");
    let root = h.root.clone();

    h.cursor_to("alpha");
    h.keys("space");
    h.cursor_to("one.txt");
    h.keys("space E");
    h.send(Message::PromptInput("pack.zip".into()));
    h.send(Message::PromptSubmit);
    assert!(root.join("pack.zip").is_file());

    // Opening it goes inside.
    h.cursor_to("pack.zip");
    h.keys("l");
    assert_eq!(h.app.browser().cwd, root.join("pack.zip"));
    assert_eq!(h.names(), ["alpha", "one.txt"]);
    assert_eq!(h.app.browser().within, Some(root.join("pack.zip")));
    let _ = h.app.view();
    // A file in it is previewed from a copy unpacked for the purpose.
    h.cursor_to("one.txt");
    assert_eq!(h.preview_text(), "1");
    // And a folder in it from the archive's own listing.
    h.cursor_to("alpha");
    assert!(
        matches!(
            h.preview(),
            Some(crate::previewer::Content::Directory { total: 1, .. })
        ),
        "{:?}",
        h.preview()
    );

    // Folders inside are gone into, and files opened as copies.
    h.keys("l");
    assert_eq!(h.app.browser().cwd, root.join("pack.zip/alpha"));
    assert_eq!(h.names(), ["inner.txt"]);
    OPENED.with_borrow_mut(Vec::clear);
    h.keys("l");
    let opened = OPENED.with_borrow(Vec::clone);
    assert_eq!(opened.len(), 1, "{}", h.app.status.text);
    assert!(opened[0].ends_with("alpha/inner.txt") && !opened[0].starts_with(&root));
    assert_eq!(fs::read_to_string(&opened[0]).unwrap(), "inner");
    assert!(h.app.status.text.starts_with("Opened a copy of inner.txt"));

    // Nothing is changed in there, and what needs real files says so.
    for keys in ["d", "D", "a", "A", "r", "x", "p", "e", "E", "O", "g i", "f"] {
        h.keys(keys);
        assert!(
            h.app.status.text.contains("archive"),
            "{keys}: {}",
            h.app.status.text
        );
        assert!(h.app.prompt.is_none() && h.app.picker.is_none(), "{keys}");
        assert!(h.app.jobs.is_empty() && h.app.props.is_none(), "{keys}");
    }
    assert_eq!(
        menu_titles_after(&mut h, "g m"),
        ["Open", "-", "Copy", "Copy the path to the clipboard"]
    );

    // Copied, it is pasted outside as a file. Other programs are offered
    // nothing: it is not a file yet.
    h.keys("y");
    assert!(CLIPBOARD.with_borrow(Option::is_none));
    h.keys("h");
    assert_eq!(h.under_cursor(), "alpha");
    h.keys("h");
    assert_eq!(h.app.browser().cwd, root);
    assert_eq!(h.under_cursor(), "pack.zip", "back on the archive");
    assert!(h.app.browser().within.is_none());
    h.cursor_to("beta");
    h.keys("l p");
    assert_eq!(h.app.status.text, "Copied 1 item");
    assert_eq!(
        fs::read_to_string(root.join("beta/inner.txt")).unwrap(),
        "inner"
    );
    h.keys("u");
    assert!(!root.join("beta/inner.txt").exists());
    h.keys("h");

    // A folder comes out whole; where its name is taken, that is asked.
    h.cursor_to("pack.zip");
    h.keys("l");
    h.cursor_to("alpha");
    h.keys("y h p");
    assert!(
        matches!(h.app.prompt, Some(Prompt::Clash { .. })),
        "{}",
        h.app.status.text
    );
    h.keys("enter");
    assert_eq!(
        fs::read_to_string(root.join("alpha (1)/inner.txt")).unwrap(),
        "inner"
    );
    assert!(root.join("pack.zip").is_file(), "the archive is as it was");

    // Nothing can be dropped or pasted into one either.
    h.send(Message::GoTo(root.join("pack.zip")));
    assert!(h.app.browser().within.is_some());
    let _ = h.app.view();
    h.keys("h");

    // A package is an archive too, but opening it is the desktop's
    // business. The menu still goes into it.
    fs::copy(root.join("pack.zip"), root.join("tool.deb")).unwrap();
    h.keys("ctrl+r");
    h.cursor_to("tool.deb");
    OPENED.with_borrow_mut(Vec::clear);
    h.keys("l");
    assert_eq!(OPENED.with_borrow(Vec::clone), [root.join("tool.deb")]);
    h.keys("g m");
    pick_from_menu(&mut h, "Look inside");
    assert_eq!(h.app.browser().cwd, root.join("tool.deb"));
    assert_eq!(h.names(), ["alpha", "one.txt"]);
    h.keys("h");

    // Told to open archives, it hands them to their application.
    h.write_config("[general]\narchives = \"open\"\n");
    h.cursor_to("pack.zip");
    OPENED.with_borrow_mut(Vec::clear);
    h.keys("l");
    assert_eq!(OPENED.with_borrow(Vec::clone), [root.join("pack.zip")]);
    assert_eq!(h.app.browser().cwd, root);

    // What was unpacked to be looked at goes when DHD does.
    let unpacked = h.config.parent().unwrap().join("cache/unpacked");
    assert!(fs::read_dir(&unpacked).unwrap().next().is_some());
    h.keys("q");
    assert!(fs::read_dir(&unpacked).unwrap().next().is_none());
}

/// The titles of the menu the keys bring up, without its dividing lines;
/// the menu is put away again.
fn menu_titles_after(h: &mut Harness, keys: &str) -> Vec<String> {
    h.keys(keys);
    let titles = menu_titles(h);
    h.keys("esc");
    titles
}

/// Makes a folder that may be read but not changed, as one of root's is
/// to everyone else.
fn lock(folder: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o555)).unwrap();
}

/// What was asked of the administrator about things under `root`.
fn asked_as_admin(root: &Path) -> Vec<String> {
    let root = root.display().to_string();
    ASKED_AS_ADMIN
        .lock()
        .unwrap()
        .iter()
        .filter(|asked| asked.contains(&root))
        .cloned()
        .collect()
}

#[test]
fn what_is_refused_is_offered_to_the_administrator() {
    let mut h = Harness::new();
    let root = h.root.clone();
    let locked = root.join("locked");
    fs::create_dir(&locked).unwrap();
    fs::write(locked.join("secret.txt"), "s").unwrap();
    lock(&locked);
    if fs::write(locked.join("probe"), "").is_ok() {
        // Run as root, nothing is ever refused, and there is nothing to
        // test.
        return;
    }
    h.keys("ctrl+r");

    // A paste into it is refused, and the question is asked.
    h.cursor_to("one.txt");
    h.keys("y");
    h.cursor_to("locked");
    h.keys("enter p");
    assert!(matches!(h.app.prompt, Some(Prompt::Admin { .. })));
    assert!(h.app.status.is_error);
    assert!(
        h.app.status.text.contains("1 failed"),
        "{}",
        h.app.status.text
    );
    let _ = h.app.view();
    // No: it stays refused, and no one was asked for a password.
    h.keys("n");
    assert!(h.app.prompt.is_none());
    assert!(h.app.status.is_error);
    assert!(asked_as_admin(&root).is_empty());
    assert_eq!(h.names(), ["secret.txt"]);

    // Yes, and the password is not given: said, and not asked again.
    h.keys("p enter");
    assert_eq!(
        asked_as_admin(&root),
        [format!(
            "Copy {} into {}",
            root.join("one.txt").display(),
            locked.display()
        )]
    );
    assert!(h.app.prompt.is_none());
    assert!(
        h.app
            .status
            .text
            .contains("Not done: the password was not given"),
        "{}",
        h.app.status.text
    );
    assert_eq!(h.names(), ["secret.txt"]);

    // Given, it is done; and taking it back is one more thing for the
    // administrator, kept with the rest of what can be undone.
    ADMIN_OVER.lock().unwrap().push(root.clone());
    let undoable = h.app.undo_stack.len();
    h.keys("p y");
    assert_eq!(h.app.status.text, "Copied 1 item, as administrator");
    assert!(!h.app.status.is_error);
    assert_eq!(h.names(), ["one.txt", "secret.txt"]);
    assert_eq!(h.under_cursor(), "one.txt");
    assert_eq!(h.app.undo_stack.len(), undoable + 1);

    // A new folder, a new name, and a deletion go the same way.
    lock(&locked);
    h.send(Message::Run(Action::NewDir));
    h.send(Message::PromptInput("made".into()));
    h.send(Message::PromptSubmit);
    assert!(matches!(h.app.prompt, Some(Prompt::Admin { .. })));
    assert!(!locked.join("made").exists());
    h.keys("enter");
    assert!(locked.join("made").is_dir());
    assert_eq!(h.app.status.text, "Created 1 item, as administrator");
    assert_eq!(h.under_cursor(), "made");

    lock(&locked);
    h.cursor_to("secret.txt");
    h.send(Message::Run(Action::Rename));
    h.send(Message::PromptInput("open.txt".into()));
    h.send(Message::PromptSubmit);
    assert!(matches!(h.app.prompt, Some(Prompt::Admin { .. })));
    h.keys("y");
    assert_eq!(h.app.status.text, "Renamed 1 item, as administrator");
    assert_eq!(h.names(), ["made", "one.txt", "open.txt"]);
    assert_eq!(h.under_cursor(), "open.txt");

    lock(&locked);
    h.send(Message::Run(Action::Delete));
    h.keys("y");
    assert!(matches!(h.app.prompt, Some(Prompt::Admin { .. })));
    assert!(locked.join("open.txt").exists());
    h.keys("y");
    assert_eq!(h.app.status.text, "Deleted 1 item, as administrator");
    assert_eq!(h.names(), ["made", "one.txt"]);

    // A cut that the administrator pasted is used up.
    lock(&locked);
    h.keys("h");
    h.cursor_to("two.txt");
    h.keys("x");
    h.cursor_to("locked");
    h.keys("enter p");
    assert!(matches!(h.app.prompt, Some(Prompt::Admin { .. })));
    assert!(h.app.yanked.is_some());
    h.keys("y");
    assert_eq!(h.app.status.text, "Moved 1 item, as administrator");
    assert!(h.app.yanked.is_none());
    assert!(!root.join("two.txt").exists());
    assert_eq!(h.names(), ["made", "one.txt", "two.txt"]);
    assert_eq!(asked_as_admin(&root).len(), 6);

    // What the administrator did, the administrator takes back: a move
    // goes back where it was, and can be done again.
    lock(&locked);
    h.keys("u");
    assert_eq!(
        h.app.status.text,
        "Undid the move: 1 item put back, as administrator"
    );
    assert!(root.join("two.txt").is_file());
    assert_eq!(h.names(), ["made", "one.txt"]);
    lock(&locked);
    h.keys("U");
    assert_eq!(
        h.app.status.text,
        "Redid the move: 1 item moved again, as administrator"
    );
    assert!(!root.join("two.txt").exists());
    assert_eq!(asked_as_admin(&root).len(), 8);
    assert!(asked_as_admin(&root)[6].starts_with("Put "));

    // Without the password nothing is taken back, and the step is still
    // there to try again.
    lock(&locked);
    ADMIN_OVER
        .lock()
        .unwrap()
        .retain(|granted| *granted != root);
    let steps = h.app.undo_stack.len();
    h.keys("u");
    assert_eq!(
        h.app.status.text,
        "Could not undo the move: Not done: the password was not given"
    );
    assert_eq!(h.app.undo_stack.len(), steps);
    assert!(locked.join("two.txt").is_file());
    ADMIN_OVER.lock().unwrap().push(root.clone());
    h.keys("u");
    assert!(root.join("two.txt").is_file());
    assert_eq!(h.app.undo_stack.len(), steps - 1);

    // A step that can no longer be taken back (what was renamed has since
    // been deleted) says so and is let go of, not left in the way of the
    // ones before it.
    h.keys("u");
    assert!(
        h.app.status.text.starts_with("Could not undo the rename"),
        "{}",
        h.app.status.text
    );
    assert_eq!(h.app.undo_stack.len(), steps - 2);
    // What was made is taken back by deleting it, for good.
    h.keys("u");
    assert_eq!(
        h.app.status.text,
        "Undid the creating: 1 item deleted for good, as administrator"
    );
    h.keys("u");
    assert_eq!(
        h.app.status.text,
        "Undid the copy: 1 item deleted for good, as administrator"
    );
    assert!(h.names().is_empty());
    let asked = asked_as_admin(&root).len();

    // Told not to offer, the refusal is only reported.
    lock(&locked);
    h.write_config("[general]\noffer_admin = false\n");
    h.keys("h");
    h.cursor_to("three.tar.gz");
    h.keys("y");
    h.cursor_to("locked");
    h.keys("enter p");
    assert!(h.app.prompt.is_none());
    assert!(h.app.status.is_error);
    assert_eq!(asked_as_admin(&root).len(), asked);

    // The folder is unlocked again, for the test's own tidying up.
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
#[ignore = "writes screenshots; run it by name"]
fn renders_screenshots_of_the_administrator_question() {
    let mut h = Harness::new();
    let locked = h.root.join("locked");
    fs::create_dir(&locked).unwrap();
    lock(&locked);
    h.keys("ctrl+r");
    h.cursor_to("one.txt");
    h.keys("y");
    h.cursor_to("locked");
    h.keys("enter p");
    shoot(&h, "admin-question");
    // And with something in the way that is to be replaced.
    use std::os::unix::fs::PermissionsExt;
    h.keys("n");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(locked.join("one.txt"), "the old one").unwrap();
    lock(&locked);
    h.keys("ctrl+r p r");
    assert!(matches!(h.app.prompt, Some(Prompt::Admin { .. })));
    shoot(&h, "admin-question-replace");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Writes a picture, for the grid to show small.
fn photo(at: &Path, width: u32, height: u32, tint: [u8; 3]) {
    let mut pixels = image::RgbaImage::new(width, height);
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        let shade = ((x + y) * 255 / (width + height)) as u8;
        *pixel = image::Rgba([
            tint[0].saturating_add(shade / 3),
            tint[1].saturating_add(shade / 3),
            tint[2].saturating_add(shade / 3),
            255,
        ]);
    }
    pixels.save(at).unwrap();
}

#[test]
fn a_folder_is_shown_as_a_grid_of_icons() {
    let mut h = Harness::new();
    for n in 0..40 {
        fs::write(h.root.join(format!("file-{n:02}.txt")), "").unwrap();
    }
    photo(&h.root.join("a-photo.png"), 400, 200, [40, 90, 160]);
    fs::write(h.root.join("a-wreck.png"), "not a picture").unwrap();
    h.keys("ctrl+r");
    assert!(h.app.grid(h.app.browser()).is_none());
    assert!(h.app.thumbs.is_empty(), "a list has no pictures to make");

    h.keys(", g");
    let grid = h.app.grid(h.app.browser()).expect("it is a grid now");
    let columns = grid.columns;
    let total = h.names().len();
    assert!(
        columns > 1 && total > 3 * columns,
        "{columns} across, {total} things"
    );

    // Left and right go along the row, and on to the next; up and down
    // keep to the column.
    h.keys("g g");
    assert_eq!(h.app.browser().cursor, 0);
    h.keys("k h");
    assert_eq!(h.app.browser().cursor, 0, "there is nowhere further to go");
    h.keys("l l");
    assert_eq!(h.app.browser().cursor, 2);
    h.keys("j");
    assert_eq!(h.app.browser().cursor, columns + 2);
    h.keys("h h h");
    assert_eq!(
        h.app.browser().cursor,
        columns - 1,
        "round the end of the row"
    );
    h.keys("down right left up");
    assert_eq!(h.app.browser().cursor, columns - 1);
    // Down from above a short last row lands on the last thing.
    h.keys("G");
    assert_eq!(h.app.browser().cursor, total - 1);
    let last_row = (total - 1) / columns;
    h.app.browser_mut().cursor = (last_row - 1) * columns + columns - 1;
    h.keys("j");
    assert_eq!(h.app.browser().cursor / columns, last_row);
    h.keys("j");
    assert_eq!(h.app.browser().cursor / columns, last_row);
    // A page is whole rows.
    h.keys("g g l ctrl+d");
    assert_eq!(h.app.browser().cursor % columns, 1);
    assert!(h.app.browser().cursor > columns);

    // Nothing was opened or gone into by going right; enter still does.
    assert!(OPENED.with_borrow(Vec::is_empty));
    assert_eq!(h.app.browser().cwd, h.root);
    h.cursor_to("alpha");
    h.keys("enter");
    assert_eq!(h.app.browser().cwd, h.root.join("alpha"));
    // This folder was not switched: here the keys go up and in.
    assert!(h.app.grid(h.app.browser()).is_none());
    h.keys("h");
    assert_eq!(h.app.browser().cwd, h.root);
    assert_eq!(h.under_cursor(), "alpha");
    h.keys("backspace");
    assert_eq!(h.app.browser().cwd, h.root.parent().unwrap());
    h.send(Message::GoTo(h.root.clone()));

    // What is where in the window: the middle of each cell is that cell.
    let grid = h.app.grid(h.app.browser()).unwrap();
    let left = h.app.pane_left(h.app.browser().id).unwrap();
    let top = h.app.list_top();
    for index in [0, 1, columns - 1, columns, columns + 2] {
        let at = Point::new(
            left + 6.0 + ((index % columns) as f32 + 0.5) * grid.cell_width,
            top + ((index / columns) as f32 + 0.5) * grid.cell_height - h.app.browser().scroll_y,
        );
        assert_eq!(h.app.entry_at(h.app.browser(), at), Some(index));
    }

    // The picture has a picture, kept where the desktop keeps them. What
    // only looks like one by its name has its icon, and is not tried
    // again.
    let photo_path = h.root.join("a-photo.png");
    assert!(h.app.thumbs[&photo_path].handle.is_some());
    assert!(h.app.thumbs[&h.root.join("a-wreck.png")].handle.is_none());
    assert!(!h.app.thumbs.contains_key(&h.root.join("file-00.txt")));
    let store = h.config.parent().unwrap().join("thumbnails");
    let kept = dhd_core::thumbs::place(&store, &photo_path, dhd_core::thumbs::Size::Large);
    assert!(kept.is_file(), "{}", kept.display());
    let _ = h.app.view();

    // Bigger icons, fewer across; and no bigger than the biggest.
    assert_eq!(h.app.grid_icon, 96);
    h.keys("+");
    assert_eq!(h.app.grid_icon, 128);
    assert!(h.app.grid(h.app.browser()).unwrap().columns < columns);
    h.keys("+ + + +");
    assert_eq!(h.app.grid_icon, 256);
    assert_eq!(h.app.status.text, "The icons are as big as they go");
    h.keys("- - - - - - -");
    assert_eq!(h.app.grid_icon, 48);
    assert_eq!(h.app.status.text, "The icons are as small as they go");
    let _ = h.app.view();

    // The folder is a grid the next time too, and its neighbours are not;
    // and the icons are the size they were left at.
    assert_eq!(
        fs::read_to_string(h.state.join("views")).unwrap(),
        format!("grid\t{}\nsize\t48\n", h.root.display())
    );
    h.reopen();
    assert!(h.app.grid(h.app.browser()).is_some());
    assert_eq!(h.app.grid_icon, 48, "the size is remembered");
    h.keys(", g");
    assert!(h.app.grid(h.app.browser()).is_none());
    assert_eq!(
        fs::read_to_string(h.state.join("views")).unwrap(),
        "size\t48\n"
    );
    h.keys("+");
    assert_eq!(
        h.app.status.text,
        "That is for the grid: , g shows this folder as one"
    );

    // Grids everywhere, by the config; this folder switched to a list.
    // A new size in the config is a new start: the one remembered goes.
    h.write_config("[layout]\nview = \"grid\"\ngrid_icon_size = 64\n");
    assert!(h.app.grid(h.app.browser()).is_some());
    assert_eq!(h.app.grid_icon, 64);
    assert_eq!(fs::read_to_string(h.state.join("views")).unwrap(), "");
    // Set back to the config's own size, there is nothing to remember;
    // and a size no grid could have is not believed.
    h.keys("+");
    assert_eq!(
        fs::read_to_string(h.state.join("views")).unwrap(),
        "size\t96\n"
    );
    h.keys("-");
    assert_eq!(fs::read_to_string(h.state.join("views")).unwrap(), "");
    assert_eq!(super::read_grid_icon(&h.state.join("views")), None);
    fs::write(h.state.join("views"), "size\t9000\n").unwrap();
    assert_eq!(super::read_grid_icon(&h.state.join("views")), None);
    fs::write(h.state.join("views"), "").unwrap();
    h.keys(", g");
    assert!(h.app.grid(h.app.browser()).is_none());
    assert_eq!(
        fs::read_to_string(h.state.join("views")).unwrap(),
        format!("list\t{}\n", h.root.display())
    );
    h.cursor_to("alpha");
    h.keys("l");
    assert!(h.app.grid(h.app.browser()).is_some());

    // Without pictures, none are made.
    h.write_config("[general]\nthumbnails = false\n[layout]\nview = \"grid\"\n");
    photo(&h.root.join("alpha/another.png"), 50, 50, [160, 60, 60]);
    h.keys("ctrl+r");
    assert_eq!(h.names(), ["another.png", "inner.txt"]);
    assert!(!h.app.thumbs.contains_key(&h.root.join("alpha/another.png")));
    let _ = h.app.view();
}

#[test]
fn the_arrows_go_along_a_grid_and_nowhere_in_a_list() {
    let mut h = Harness::new();
    h.write_config("[keymap]\npreset = \"conventional\"\n");
    h.cursor_to("alpha");
    h.keys("right");
    assert_eq!(h.app.browser().cwd, h.root, "right opens nothing in a list");
    h.keys("left");
    assert_eq!(h.app.browser().cwd, h.root);
    h.keys("ctrl+G");
    assert!(h.app.grid(h.app.browser()).is_some());
    h.keys("home right right left");
    assert_eq!(h.app.browser().cursor, 1);
    h.keys("ctrl+=");
    assert_eq!(h.app.grid_icon, 128);
    h.keys("ctrl+-");
    assert_eq!(h.app.grid_icon, 96);
    h.keys("enter");
    assert_eq!(h.app.browser().cwd, h.root.join("beta"));
}

#[test]
#[ignore = "writes screenshots; run it by name"]
fn renders_screenshots_of_the_grid() {
    let mut h = Harness::new();
    fs::remove_file(h.root.join("three.tar.gz")).unwrap();
    for (name, size, tint) in [
        ("harbour.png", (640, 400), [30, 80, 150]),
        ("orchard.png", (400, 640), [60, 130, 60]),
        ("sunset over the long sands.png", (600, 600), [170, 80, 40]),
        ("street.png", (800, 300), [110, 70, 140]),
    ] {
        photo(&h.root.join(name), size.0, size.1, tint);
    }
    fs::write(h.root.join("notes.md"), "# Notes\n").unwrap();
    fs::write(
        h.root
            .join("a-very-long-name-that-goes-on-and-on-for-lines.txt"),
        "",
    )
    .unwrap();
    h.keys("ctrl+r , g");
    h.cursor_to("orchard.png");
    h.keys("space");
    h.cursor_to("harbour.png");
    shoot(&h, "grid");
    h.keys("+");
    shoot(&h, "grid-bigger");
    h.keys("- -");
    h.keys("w");
    shoot(&h, "grid-split");
}

#[test]
#[ignore = "writes screenshots; run it by name"]
fn renders_screenshots_of_an_archive() {
    let mut h = Harness::new();
    fs::remove_file(h.root.join("three.tar.gz")).unwrap();
    fs::write(
        h.root.join("alpha/notes.md"),
        "# Notes\n\nInside the archive.\n",
    )
    .unwrap();
    h.keys("ctrl+r");
    h.cursor_to("alpha");
    h.keys("space");
    h.cursor_to("one.txt");
    h.keys("space E");
    h.send(Message::PromptInput("pack.zip".into()));
    h.send(Message::PromptSubmit);
    h.cursor_to("pack.zip");
    h.keys("l l");
    h.cursor_to("notes.md");
    shoot(&h, "archive-inside");
}

/// Ends an operation that [`Harness::fake_job`] began, as its thread would.
fn finish(h: &mut Harness, job: u64, message: &str, is_error: bool) {
    h.send(Message::OpDone(super::OpDone {
        job,
        message: message.to_string(),
        is_error,
        focus: None,
        consumed_cut: false,
        cut_sources: Vec::new(),
        undo: None,
        turn: super::Turn::Fresh,
        refused: None,
        rest: None,
        account: None,
        unfinished: None,
    }));
}

#[test]
fn the_panel_lists_what_has_run_a_while() {
    const MIB: u64 = 1024 * 1024;
    let mut h = Harness::new();
    let copying = h.fake_job("Copying", 12);
    // Just begun: most things are over before they are worth the room.
    assert!(h.app.jobs_on_show().is_empty());
    h.write_config("[general]\nprogress_after = 0\n");
    assert_eq!(h.app.jobs_on_show().len(), 1);

    // A copy knows how much there is to write, and so how far along it is.
    h.app.jobs[0].dest = Some(h.root.join("beta"));
    copying.set_items(2);
    copying.set_total(4 * MIB);
    copying.set_bytes(MIB);
    copying.set_doing(Path::new("/somewhere/holiday.mp4"));
    assert_eq!(h.app.jobs[0].title(), "Copying 3 of 12 to beta");
    assert_eq!(h.app.jobs[0].fraction(), Some(0.25));
    assert_eq!(h.app.jobs[0].figures(), "1.0 MiB of 4.0 MiB");
    // Its speed comes of how far it got over the last few seconds, and
    // how long it has left comes of its speed.
    let now = std::time::Instant::now();
    h.app.jobs[0].samples = [(now - Duration::from_secs(2), 0), (now, MIB)].into();
    assert_eq!(
        h.app.jobs[0].figures(),
        "1.0 MiB of 4.0 MiB  ·  512.0 KiB/s  ·  6 s left"
    );

    // Deleting counts items and nothing else; of one archive being
    // unpacked nothing can be said but that it is.
    let deleting = h.fake_job("Deleting", 4);
    deleting.set_items(1);
    assert_eq!(h.app.jobs[1].title(), "Deleting 2 of 4");
    assert_eq!(h.app.jobs[1].fraction(), Some(0.25));
    assert_eq!(h.app.jobs[1].figures(), "");
    let extracting = h.fake_job("Extracting", 1);
    assert_eq!(h.app.jobs[2].title(), "Extracting");
    assert_eq!(h.app.jobs[2].fraction(), None);
    let _ = h.app.view();

    // Each has a button of its own to stop it.
    let id = h.app.jobs[1].id;
    h.send(Message::StopJob(id));
    assert!(deleting.is_cancelled());
    assert!(!copying.is_cancelled() && !extracting.is_cancelled());
    assert_eq!(h.app.jobs[1].title(), "Stopping…");

    // Its key puts the panel away and brings it back.
    assert_eq!(
        h.app.jobs_keys(),
        "ctrl+c stops the newest  ·  ctrl+z pauses it  ·  , o hides this"
    );
    h.keys(", o");
    assert!(h.app.jobs_on_show().is_empty());
    let _ = h.app.view();
    h.keys(", o");
    assert_eq!(h.app.jobs_on_show().len(), 3);

    // Put away, it stays away until everything running has ended.
    h.keys(", o");
    for id in [1, 2] {
        finish(&mut h, id, "Done", false);
    }
    h.fake_job("Moving", 1);
    assert!(h.app.jobs_on_show().is_empty());
    for id in [3, 4] {
        finish(&mut h, id, "Done", false);
    }
    h.fake_job("Moving", 1);
    assert_eq!(h.app.jobs_on_show().len(), 1);

    // Switched off, it only comes when asked for; and with nothing
    // running there is nothing to ask for.
    h.write_config("[general]\nprogress_panel = false\n");
    assert!(h.app.jobs_on_show().is_empty());
    h.keys(", o");
    assert_eq!(h.app.jobs_on_show().len(), 1);
    finish(&mut h, 5, "Done", false);
    h.keys(", o");
    assert_eq!(h.app.status.text, "Nothing is running");
}

#[test]
fn speed_is_worked_out_over_the_last_few_seconds() {
    use std::collections::VecDeque;
    let now = std::time::Instant::now();
    let ago = |seconds: u64| now - Duration::from_secs(seconds);

    // Too little to go on, or nothing written.
    assert_eq!(super::rate(&VecDeque::new()), None);
    assert_eq!(super::rate(&[(now, 500)].into()), None);
    assert_eq!(super::rate(&[(ago(4), 500), (now, 500)].into()), None);
    assert_eq!(
        super::rate(&[(ago(4), 0), (ago(2), 300), (now, 1000)].into()),
        Some(250)
    );

    // Old moments are let go of, so a copy that slowed down says so.
    let mut h = Harness::new();
    let control = h.fake_job("Copying", 1);
    h.app.jobs[0].samples = [(ago(60), 0), (ago(30), 1_000_000)].into();
    control.set_bytes(1_000_100);
    h.app.jobs[0].sample(now);
    assert_eq!(h.app.jobs[0].samples.len(), 2);
    assert_eq!(h.app.jobs[0].speed(), Some(3));

    assert_eq!(crate::format::duration(0), "0 s");
    assert_eq!(crate::format::duration(59), "59 s");
    assert_eq!(crate::format::duration(61), "2 min");
    assert_eq!(crate::format::duration(3599), "60 min");
    assert_eq!(crate::format::duration(3900), "1 h 5 min");
}

#[test]
fn the_desktop_shows_what_runs_out_of_sight() {
    const MIB: u64 = 1024 * 1024;
    let mut h = Harness::new();
    h.write_config("[general]\nprogress_after = 0\nnotify_after = 0\n");
    let told = || TOLD_DESKTOP.with_borrow(Vec::clone);
    let notified = || NOTIFIED.with_borrow(Vec::len);

    let control = h.fake_job("Copying", 12);
    let id = h.app.jobs[0].id;
    h.app.jobs[0].dest = Some(h.root.join("beta"));
    control.set_items(2);
    control.set_total(4 * MIB);
    control.set_bytes(MIB);

    // In front: the panel is enough.
    h.send(Message::Progress);
    assert!(told().is_empty());

    // Behind another window, the desktop is given the figures.
    h.send(Message::InFront(false));
    h.send(Message::Progress);
    let lines = told();
    assert_eq!(lines.len(), 1);
    let fields: Vec<&str> = lines[0].split('\t').collect();
    assert_eq!(fields.len(), 12);
    assert_eq!(
        fields[..8],
        ["job", "1", "25", "1048576", "4194304", "0", "2", "12"]
    );
    assert_eq!(
        fields[9..11],
        ["Copying", "3 of 12 to beta  ·  1.0 MiB of 4.0 MiB"]
    );
    assert_eq!(Path::new(fields[11]), h.root.join("beta"));

    // About once a second, not at every redraw; and once the desktop
    // shows it, to the end, wherever the window is.
    h.send(Message::Progress);
    assert_eq!(told().len(), 1);
    h.send(Message::InFront(true));
    h.app.jobs[0].told = Some(std::time::Instant::now() - Duration::from_secs(2));
    control.set_bytes(2 * MIB);
    h.send(Message::Progress);
    assert_eq!(told().len(), 2);
    assert!(told()[1].starts_with("job\t1\t50\t"));

    // How it ended is said in the same place, and not a second time in
    // a notification.
    h.send(Message::InFront(false));
    finish(&mut h, id, "Copied 12 items", false);
    assert_eq!(told()[2], "end\t1\tdone\tCopying finished\tCopied 12 items");
    assert_eq!(notified(), 0);

    // One that went wrong, and one that was stopped.
    h.fake_job("Moving", 2);
    h.send(Message::Progress);
    finish(&mut h, 2, "Could not move a.txt: no room", true);
    assert_eq!(
        told().last().unwrap(),
        "end\t2\tfailed\tMoving finished with problems\tCould not move a.txt: no room"
    );
    let stopped = h.fake_job("Deleting", 1);
    h.send(Message::Progress);
    stopped.cancel();
    finish(&mut h, 3, "Stopped before anything was done", false);
    assert!(told().last().unwrap().starts_with("end\t3\tstopped\t"));
    assert_eq!(notified(), 0);

    // One that was never out of sight long enough is none of the
    // desktop's business.
    h.send(Message::InFront(true));
    h.fake_job("Copying", 1);
    h.send(Message::Progress);
    finish(&mut h, 4, "Copied 1 item", false);
    assert_eq!(told().len(), 7);

    // Where the program that shows them is missing, what ends out of
    // sight still gets its notification.
    DESKTOP_LISTENS.set(false);
    h.send(Message::InFront(false));
    h.fake_job("Copying", 1);
    h.send(Message::Progress);
    finish(&mut h, 5, "Copied 1 item", false);
    assert_eq!(told().len(), 7);
    assert_eq!(notified(), 1);
    DESKTOP_LISTENS.set(true);

    // And it can be switched off, which leaves the notification too.
    h.write_config("[general]\nprogress_after = 0\nnotify_after = 0\ndesktop_progress = false\n");
    h.fake_job("Copying", 1);
    h.send(Message::Progress);
    finish(&mut h, 6, "Copied 1 item", false);
    assert_eq!(told().len(), 7);
    assert_eq!(notified(), 2);
}

#[test]
#[ignore = "writes images for a person to look at"]
fn shot_of_the_panel_of_running_operations() {
    const MIB: u64 = 1024 * 1024;
    let mut h = Harness::new();
    h.write_config("[general]\nprogress_after = 0\n");
    let now = std::time::Instant::now();

    let copying = h.fake_job("Copying", 12);
    h.app.jobs[0].dest = Some(PathBuf::from("/run/media/ada/Backup"));
    copying.set_items(2);
    copying.set_total(3994 * MIB);
    copying.set_bytes(2150 * MIB);
    copying.set_doing(Path::new("holiday-2024-part-two.mp4"));
    h.app.jobs[0].samples = [
        (now - Duration::from_secs(4), 1814 * MIB),
        (now, 2150 * MIB),
    ]
    .into();

    let deleting = h.fake_job("Deleting", 40);
    deleting.set_items(9);
    deleting.set_doing(Path::new("node_modules"));

    h.fake_job("Extracting", 1)
        .set_doing(Path::new("photos-from-the-old-phone.zip"));
    shoot(&h, "progress-panel");

    // More than there is room to list, and one being stopped.
    for _ in 0..3 {
        h.fake_job("Moving", 3);
    }
    deleting.cancel();
    shoot(&h, "progress-panel-many");
}

#[test]
fn the_administrator_replaces_and_finishes_what_was_begun() {
    use std::os::unix::fs::PermissionsExt;
    let mut h = Harness::new();
    let root = h.root.clone();
    let locked = root.join("locked");
    fs::create_dir(&locked).unwrap();
    fs::write(locked.join("one.txt"), "the old one").unwrap();
    lock(&locked);
    if fs::write(locked.join("probe"), "").is_ok() {
        // Run as root, nothing is ever refused.
        return;
    }
    ADMIN_OVER.lock().unwrap().push(root.clone());
    let new_one = fs::read_to_string(root.join("one.txt")).unwrap();
    h.keys("ctrl+r");

    // Something of that name is in the way, in a folder that may not be
    // changed. Replacing it is the administrator's to do, and whoever is
    // asked is told that what goes does not go to the trash.
    h.cursor_to("one.txt");
    h.keys("y");
    h.cursor_to("locked");
    h.keys("enter p r");
    assert!(
        matches!(h.app.prompt, Some(Prompt::Admin { .. })),
        "{}",
        h.app.status.text
    );
    assert_eq!(
        fs::read_to_string(locked.join("one.txt")).unwrap(),
        "the old one"
    );
    let Some(Prompt::Admin { request, .. }) = &h.app.prompt else {
        unreachable!()
    };
    let said = crate::view::admin_warning(request);
    assert!(said.ends_with("it is gone for good."), "{said}");
    let _ = h.app.view();
    h.keys("enter");
    assert_eq!(
        h.app.status.text,
        "Copied 1 item, 1 item replaced and gone for good, as administrator"
    );
    assert_eq!(fs::read_to_string(locked.join("one.txt")).unwrap(), new_one);
    assert_eq!(
        asked_as_admin(&root),
        [format!(
            "Copy and replace: {} into {}",
            root.join("one.txt").display(),
            locked.display()
        )]
    );

    // A folder holding something that may not be read: the copy gets
    // part of the way and is left there.
    let thing = root.join("thing");
    fs::create_dir(&thing).unwrap();
    for name in ["a", "b", "c", "d"] {
        fs::write(thing.join(name), name.repeat(3)).unwrap();
    }
    fs::set_permissions(thing.join("b"), fs::Permissions::from_mode(0o000)).unwrap();
    h.keys("h ctrl+r");
    h.cursor_to("thing");
    h.keys("y");
    h.cursor_to("beta");
    h.keys("enter p");
    assert!(matches!(h.app.prompt, Some(Prompt::Admin { .. })));
    assert!(root.join("beta/thing").is_dir());
    assert!(!root.join("beta/thing/b").exists());

    // The administrator goes on with that one, and makes no second copy
    // beside it.
    h.keys("enter");
    assert_eq!(h.app.status.text, "Copied 1 item, as administrator");
    assert_eq!(h.names(), ["thing"]);
    for name in ["a", "b", "c", "d"] {
        assert_eq!(
            fs::read_to_string(root.join("beta/thing").join(name)).unwrap(),
            name.repeat(3)
        );
    }
    assert!(thing.join("a").is_file(), "a copy leaves the source");

    // Undone, the whole of it goes: the part the first try made too.
    h.keys("u");
    assert_eq!(
        h.app.status.text,
        "Undid the copy: 1 item deleted for good, as administrator"
    );
    assert!(!root.join("beta/thing").exists());

    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Whether a program with this number is still running.
fn still_running(pid: &str) -> bool {
    fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
        .is_ok_and(|stat| !stat.contains(") Z "))
}

fn has_gone(pid: &str) -> bool {
    let started = std::time::Instant::now();
    while still_running(pid) {
        if started.elapsed() > Duration::from_secs(10) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

#[test]
fn a_plugin_leaves_a_program_running_and_what_it_says_can_be_read() {
    use crate::errand::How;

    let mut h = Harness::new();
    h.write_config("[general]\nnotify_after = 0\n");
    h.write_plugin(
        "jobs.lua",
        r#"
        local last
        dhd.command { name = "quiet", key = "g 1", run = function()
            last = dhd.job { "sh", "-c", "echo $$; exec sleep 300", title = "Building" }
        end }
        dhd.command { name = "shown", key = "g 2", run = function()
            dhd.job { "sh", "-c", "echo one; echo two", title = "Listing", show = true,
                text = "Before. ",
                keys = {
                    { key = "x", title = "Shout", run = function() dhd.notify("shouted") end },
                    { key = "q", title = "Taken", run = function() end },
                } }
        end }
        dhd.command { name = "again", key = "g 3", run = function() dhd.show(last) end }
        dhd.command { name = "fails", key = "g 4", run = function()
            dhd.job { "sh", "-c", "exit 3", title = "Failing" }
        end }
        dhd.command { name = "gone", key = "g 5", run = function() dhd.show(99) end }
        "#,
    );
    assert_eq!(h.app.status.text, "Plugins reloaded");

    // Left running, it is listed with what else is running, and a click
    // on it there shows what it has had to say.
    h.keys("g 1");
    assert_eq!(h.app.reading, None);
    assert_eq!(h.app.errands_on_show().len(), 1);
    let _ = h.app.view();
    h.send(Message::ReadErrand(1));
    assert_eq!(h.app.reading, Some(1));
    assert!(h.app.errands_on_show().is_empty(), "it is on show already");
    let pid = h.until(1, |errand| !errand.text.is_empty()).text.clone();
    assert!(still_running(&pid));
    assert_eq!(h.errand(1).state().split('…').next(), Some("Working"));
    let _ = h.app.view();

    // While it is on show the keys are its own: the list under it does
    // not move, and ctrl+c stops what is being read.
    let cursor = h.app.browser().cursor;
    h.keys("j j k G g space d");
    assert_eq!(h.app.browser().cursor, cursor);
    assert!(h.app.prompt.is_none());
    h.keys("ctrl+c");
    assert!(h.errand(1).stopping);
    let _ = h.app.view();
    assert_eq!(h.until_ended(1).how, How::Stopped);
    assert!(has_gone(&pid));
    let _ = h.app.view();
    h.keys("esc");
    assert_eq!(h.app.reading, None);

    // One that asks to be shown is, from what the plugin gave it to begin
    // with. A key it may not have is said to be no good.
    h.keys("g 2");
    assert_eq!(h.app.reading, Some(2));
    assert_eq!(
        h.app.status.text,
        "Listing: its output cannot answer to the key \"q\""
    );
    let listing = h.until_ended(2);
    assert_eq!(listing.text, "Before. one\ntwo\n");
    assert_eq!(listing.how, How::Done);
    let keys: Vec<(usize, &str)> = listing
        .keys
        .iter()
        .map(|key| (key.index, key.title.as_str()))
        .collect();
    assert_eq!(keys, [(0, "Shout")]);
    let _ = h.app.view();
    h.keys("x");
    assert_eq!(h.app.status.text, "shouted");
    COPIED.with_borrow_mut(Vec::clear);
    h.keys("y");
    assert_eq!(COPIED.with_borrow(Vec::clone), ["Before. one\ntwo\n"]);
    assert_eq!(h.app.status.text, "Copied what it says");
    h.send(Message::OutputScrolled(false));
    assert!(!h.errand(2).follow);
    h.keys("q");
    assert_eq!(h.app.reading, None);

    // The plugin can bring one back, for as long as it is kept.
    h.keys("g 3");
    assert_eq!(h.app.reading, Some(1));
    h.send(Message::OutputClose);
    h.keys("g 5");
    assert_eq!(h.app.status.text, "dhd.show: that is no longer kept");

    // One that ends out of sight says so, and while the window is not the
    // one in front, to the desktop.
    NOTIFIED.with_borrow_mut(Vec::clear);
    h.keys("g 4");
    assert_eq!(h.until_ended(3).how, How::Failed(Some(3)));
    assert_eq!(h.app.status.text, "Failing: failed");
    assert!(h.app.status.is_error);
    assert!(NOTIFIED.with_borrow(Vec::is_empty));
    h.send(Message::InFront(false));
    h.keys("g 4");
    h.until_ended(4);
    assert_eq!(
        NOTIFIED.with_borrow(Vec::clone),
        [("Failing".to_string(), "Failed".to_string())]
    );
    h.send(Message::InFront(true));

    // With no file operation running, the key that stops the newest of
    // those stops the newest of these; and the panel's key hides them.
    h.keys("g 1");
    h.until(5, |errand| !errand.text.is_empty());
    h.keys(", o");
    assert!(h.app.errands_on_show().is_empty());
    h.keys(", o");
    assert_eq!(h.app.errands_on_show().len(), 1);
    h.keys("ctrl+c");
    assert_eq!(h.until_ended(5).how, How::Stopped);
    assert_eq!(h.app.status.text, "Building: stopped");
    h.keys("ctrl+c");
    assert_eq!(h.app.status.text, "Nothing is running");

    // Plugins that are loaded again take what they had running with them.
    // What it had said can still be read.
    h.keys("g 1");
    let pid = h.until(6, |errand| !errand.text.is_empty()).text.clone();
    h.write_plugin("other.lua", "");
    assert_eq!(h.errand(6).how, How::Stopped);
    assert!(has_gone(&pid));
    assert!(h.errand(2).keys.is_empty());
    h.send(Message::ReadErrand(2));
    h.keys("x");
    assert_eq!(h.app.status.text, "Plugins reloaded");
    h.keys("esc");

    // And nothing is left running when the window goes.
    h.keys("g 1");
    let pid = h.until(7, |errand| !errand.text.is_empty()).text.clone();
    h.keys("q");
    assert!(h.exited);
    assert!(has_gone(&pid));
}

/// The Claude plugin as it is given in the examples, with stand-ins in a
/// folder of the test's for Claude Code and for the terminal: nothing real
/// is started, and nothing leaves the test. Returns that folder.
fn claude_plugin(h: &mut Harness, claude: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let stand_ins = h.config.parent().unwrap().join("stand-ins");
    fs::create_dir_all(&stand_ins).unwrap();
    let script = |name: &str, text: &str| {
        let path = stand_ins.join(name);
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    // It notes how it was called, and answers as Claude Code does: a line
    // of JSON for each thing that happens.
    script(
        "claude",
        r#"#!/bin/sh
dir=$(dirname "$0")
question=$(cat)
{
    printf '%s\n' "$@"
    echo "cwd=$PWD"
    echo "question=$question"
    echo "config=$CLAUDE_CONFIG_DIR"
    echo "--"
} >> "$dir/called.txt"
case "$question" in
    fail) if [ ! -e "$dir/signed-in" ]; then
            echo "Not logged in" >&2; echo "Run claude to sign in" >&2; exit 1
        fi ;;
    refused) cat "$dir/refused.jsonl"; exit 1 ;;
    wait) cat "$dir/begun.jsonl"; exec sleep 300 ;;
    busy) sed "s|CWD|$PWD|g" "$dir/first.jsonl" | head -n "$(cat "$dir/so-far")"; exec sleep 300 ;;
    wide) sed "s|CWD|$PWD|g" "$dir/wide.jsonl" | head -n "$(cat "$dir/so-far")"; exec sleep 300 ;;
    names) sed "s|CWD|$PWD|g" "$dir/names.jsonl"; exit 0 ;;
esac
case "$*" in
    *--resume*) cat "$dir/second.jsonl" ;;
    *) sed "s|CWD|$PWD|g" "$dir/first.jsonl" ;;
esac
"#,
    );
    // What git would say, and a note of how it was asked.
    script(
        "git",
        r#"#!/bin/sh
dir=$(dirname "$0")
echo "$* cwd=$PWD" >> "$dir/git.txt"
[ -e "$dir/no-repository" ] && { echo "fatal: not a git repository" >&2; exit 128; }
case "$*" in
    *status*) echo '## main'; echo ' M one.txt' ;;
    *diff*) echo " one.txt | 2 +-" ;;
    *log*) echo "abc1234 The first of it" ;;
esac
"#,
    );
    script(
        "terminal",
        r#"#!/bin/sh
dir=$(dirname "$0")
case "$*" in *auth*) touch "$dir/signed-in" ;; esac
{ printf '%s\n' "$@"; echo "cwd=$PWD"; } > "$dir/terminal.txt.new"
mv "$dir/terminal.txt.new" "$dir/terminal.txt"
"#,
    );
    fs::write(
        stand_ins.join("first.jsonl"),
        r#"{"type":"system","subtype":"hook_started","hook_name":"SessionStart:startup","session_id":"s-1"}
{"type":"system","subtype":"init","cwd":"CWD","session_id":"s-1","tools":["Glob","Grep","Read"]}
{"type":"stream_event","event":{"type":"message_start","message":{"role":"assistant","content":[]}},"session_id":"s-1"}
{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"session_id":"s-1"}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Let me "}},"session_id":"s-1"}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"look."}},"session_id":"s-1"}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Let me look."}]},"session_id":"s-1"}
{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"Read","input":{}}},"session_id":"s-1"}
{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":""}},"session_id":"s-1"}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Read","input":{"file_path":"CWD/one.txt"}}]},"session_id":"s-1"}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Read","input":{"file_path":"CWD/one.txt"}},{"type":"tool_use","id":"toolu_2","name":"Grep","input":{"pattern":"TODO","path":"CWD/alpha"}}]},"session_id":"s-1"}
{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}
{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_1","type":"tool_result","content":"1"}]},"session_id":"s-1"}
{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"session_id":"s-1"}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"It holds a 1."}},"session_id":"s-1"}
this line is not JSON, and is passed over
{"type":"result","subtype":"success","is_error":false,"result":"It holds a 1.","session_id":"s-1"}
"#,
    )
    .unwrap();
    // Told without the pieces as they come, the answer is still shown.
    fs::write(
        stand_ins.join("second.jsonl"),
        r#"{"type":"system","subtype":"init","session_id":"s-1"}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"And a 2."}]},"session_id":"s-1"}
{"type":"result","subtype":"success","is_error":false,"result":"And a 2.","session_id":"s-1"}
"#,
    )
    .unwrap();
    fs::write(
        stand_ins.join("refused.jsonl"),
        r#"{"type":"system","subtype":"init","session_id":"s-2"}
{"type":"result","subtype":"error_during_execution","is_error":true,"result":"Credit balance is too low","session_id":"s-2"}
"#,
    )
    .unwrap();
    fs::write(
        stand_ins.join("begun.jsonl"),
        r#"{"type":"system","subtype":"init","session_id":"s-3"}
{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"session_id":"s-3"}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Thinking it over"}},"session_id":"s-3"}
"#,
    )
    .unwrap();

    // Names that are longer in bytes than in letters, and one too long for
    // the status bar.
    fs::write(
        stand_ins.join("wide.jsonl"),
        r#"{"type":"system","subtype":"init","session_id":"s-4"}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"Read","input":{"file_path":"CWD/ünïcödé-ünïcödé.txt"}}]},"session_id":"s-4"}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_2","name":"Grep","input":{"pattern":"ünïcödé-ünïcödé-ünïcödé-ünïcödé"}}]},"session_id":"s-4"}
"#,
    )
    .unwrap();
    // An answer that names things, some of them there.
    fs::write(
        stand_ins.join("names.jsonl"),
        r#"{"type":"system","subtype":"init","session_id":"s-5"}
{"type":"result","subtype":"success","is_error":false,"result":"See alpha/ and ./two.txt:12, also `~/kept`. (CWD/one.txt) has it. Not there: nowhere.txt, ~/gone, beta/none. A pipe: queue. Twice: two.txt.","session_id":"s-5"}
"#,
    )
    .unwrap();

    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    let source = fs::read_to_string(examples.join("claude.lua")).unwrap();
    // Every way the plugin has of starting something real is pointed at a
    // stand-in. If the plugin's text has changed so that one is not, the
    // test stops here, before anything is run.
    let swap = |source: String, from: &str, to: &str| {
        assert_eq!(source.matches(from).count(), 1, "{from}");
        source.replace(from, to)
    };
    let source = swap(
        source,
        "local claude = \"claude\"\n",
        &format!("local claude = {claude:?}\n"),
    );
    let source = swap(
        source,
        "local preferred = os.getenv(\"TERMINAL\")\n",
        "local preferred = nil\n",
    );
    // Whatever the test itself was started with, the stand-in is told
    // where its settings are by the plugin.
    let source = swap(
        source,
        "local config_dir = nil\n",
        "local config_dir = \"/no/such/settings\"\n",
    );
    // Nor is git run, or anyone's own folder looked into.
    let source = swap(
        source,
        "local git = \"git\"\n",
        &format!("local git = {:?}\n", stand_ins.join("git")),
    );
    fs::create_dir_all(stand_ins.join("home/kept")).unwrap();
    let source = swap(
        source,
        "local home = os.getenv(\"HOME\")\n",
        &format!("local home = {:?}\n", stand_ins.join("home")),
    );
    let (before, rest) = source.split_once("local terminals = {\n").unwrap();
    let (listed, after) = rest.split_once("\n}\n").unwrap();
    assert!(listed.contains("konsole") && !listed.contains("local "));
    let terminal = stand_ins.join("terminal");
    let source = format!("{before}local terminals = {{ {{ {terminal:?}, \"-e\" }} }}\n{after}");
    assert!(!source.contains("kitty") && !source.contains("os.getenv"));
    h.write_plugin("claude.lua", &source);
    assert_eq!(h.app.status.text, "Plugins reloaded");
    stand_ins
}

#[test]
fn claude_is_asked_about_the_folder_and_answers_as_it_writes() {
    use crate::errand::How;

    let mut h = Harness::new();
    let dir = h.config.parent().unwrap().to_path_buf();
    let stand_ins = claude_plugin(&mut h, dir.join("stand-ins/claude").to_str().unwrap());
    let called = || fs::read_to_string(stand_ins.join("called.txt")).unwrap_or_default();
    let root = h.root.canonicalize().unwrap();

    // The first time, where the question goes is said and has to be
    // agreed to. Declined, nothing is asked and nothing started.
    h.keys("g a");
    assert_eq!(h.palette_titles(), ["Go on", "Not now"]);
    assert_eq!(
        h.palette().placeholder(),
        "Your question and what Claude reads here go to Anthropic"
    );
    h.send(Message::PickerInput("not".to_string()));
    h.send(Message::PickerSubmit);
    assert!(h.app.picker.is_none() && h.app.prompt.is_none());
    h.keys("g a esc");
    assert!(h.app.picker.is_none() && h.app.prompt.is_none());
    assert!(!dir.join("plugins/.claude-agreed").exists());

    h.keys("g a");
    h.send(Message::PickerInput("go".to_string()));
    h.send(Message::PickerSubmit);
    let Some(Prompt::Plugin { title, .. }) = &h.app.prompt else {
        panic!("{:?}", h.app.prompt);
    };
    assert_eq!(title, "Ask Claude:");
    assert!(dir.join("plugins/.claude-agreed").is_file());
    assert!(h.app.errands.is_empty() && called().is_empty());

    // The question goes to Claude Code in the folder being shown, and the
    // answer is put on show: what was asked, what it wrote, and a line for
    // each thing it looked at, once.
    h.cursor_to("one.txt");
    h.send(Message::PromptInput("-what is in here?".to_string()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.reading, Some(1));
    let answer = h.until_ended(1);
    assert_eq!(answer.title, "Claude");
    assert_eq!(answer.how, How::Done);
    assert_eq!(answer.text, "› -what is in here?\n\nIt holds a 1.");
    let titles: Vec<&str> = answer.keys.iter().map(|key| key.title.as_str()).collect();
    // It read a file, so there is somewhere to go.
    assert_eq!(
        titles,
        [
            "Ask more",
            "Carry on in a terminal",
            "Go to a file it read or named"
        ]
    );
    // What it was doing is no longer said in the status bar.
    h.until_segment("claude", None);
    let _ = h.app.view();

    // It was given only what reads, none of the tools set up elsewhere,
    // and the question to read: not as an argument, where this one would
    // be taken for an option.
    let first = called();
    let words: Vec<&str> = first.lines().collect();
    assert_eq!(
        &words[..9],
        [
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--tools",
            "Read,Glob,Grep",
            "--strict-mcp-config",
            "--append-system-prompt",
        ]
    );
    assert!(words[9].contains("You cannot change them or run commands"));
    assert!(words[9].ends_with("Marked there, or under the cursor: one.txt."));
    assert_eq!(
        &words[10..],
        [
            format!("cwd={}", root.display()).as_str(),
            "question=-what is in here?",
            "config=/no/such/settings",
            "--"
        ]
    );

    // More can be asked in the same conversation: the answer goes on under
    // what has been said. Nothing is asked without a question.
    h.keys("a");
    let Some(Prompt::Plugin { title, .. }) = &h.app.prompt else {
        panic!("{:?}", h.app.prompt);
    };
    assert_eq!(title, "Ask more:");
    let _ = h.app.view();
    h.send(Message::PromptInput("  ".to_string()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.errands.len(), 1);
    h.keys("a");
    h.send(Message::PromptInput("And two.txt?".to_string()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.reading, Some(2));
    assert_eq!(
        h.until_ended(2).text,
        "› -what is in here?\n\nIt holds a 1.\n\n› And two.txt?\n\nAnd a 2."
    );
    let second = called();
    let second: Vec<&str> = second[first.len()..].lines().collect();
    assert_eq!(second[10..12], ["--resume", "s-1"]);
    assert_eq!(second[13], "question=And two.txt?");

    // Put away, the last answer can be had back; and the conversation
    // carried on in a terminal, where it is Claude Code itself.
    h.keys("esc");
    assert_eq!(h.app.reading, None);
    h.keys("g A");
    assert_eq!(h.app.reading, Some(2));
    // What the stand-in for the terminal was started with, once it has
    // been.
    let terminal = || {
        let started = std::time::Instant::now();
        loop {
            if let Ok(text) = fs::read_to_string(stand_ins.join("terminal.txt")) {
                fs::remove_file(stand_ins.join("terminal.txt")).unwrap();
                break text;
            }
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    h.keys("t");
    assert_eq!(
        terminal(),
        format!(
            "-e\n{}\n--resume\ns-1\ncwd={}\n",
            stand_ins.join("claude").display(),
            root.display()
        )
    );
    h.keys("esc");

    // It is not asked to agree twice. While it answers there is nothing
    // to ask more of; one that is stopped says so, and can be asked again.
    h.keys("g a");
    assert!(h.app.picker.is_none());
    h.send(Message::PromptInput("wait".to_string()));
    h.send(Message::PromptSubmit);
    assert!(
        h.until(3, |errand| errand.text.ends_with("over"))
            .keys
            .is_empty()
    );
    h.keys("a t r");
    assert!(h.app.prompt.is_none());
    assert_eq!(h.app.errands.len(), 3);
    assert!(!called().contains("s-3\n"));
    h.keys("ctrl+c");
    let stopped = h.until_ended(3);
    assert_eq!(stopped.how, How::Stopped);
    assert_eq!(stopped.text, "› wait\n\nThinking it over\n\n[Stopped]\n");
    let titles = |errand: &Errand| -> Vec<String> {
        errand.keys.iter().map(|key| key.title.clone()).collect()
    };
    assert_eq!(
        titles(stopped),
        ["Ask again", "Ask more", "Carry on in a terminal"]
    );
    h.keys("esc");

    // Not signed in, it says so and how to put that right: one key signs
    // in, in a terminal, and another asks the same again.
    h.keys("g a");
    h.send(Message::PromptInput("fail".to_string()));
    h.send(Message::PromptSubmit);
    let failed = h.until_ended(4);
    assert_eq!(failed.how, How::Failed(Some(1)));
    assert_eq!(
        failed.text,
        "› fail\n\n[Not logged in\nRun claude to sign in]\n\n\
         Claude Code is not signed in, or its login has run out. Press s to sign in, in a \
         terminal, and then r to ask again.\n"
    );
    assert_eq!(titles(failed), ["Sign in", "Ask again"]);
    assert_eq!(h.app.status.text, "Claude Code is not signed in");
    assert!(h.app.status.is_error);
    let _ = h.app.view();
    h.keys("a t");
    assert!(h.app.prompt.is_none());
    h.keys("s");
    assert_eq!(
        terminal(),
        format!(
            "-e\n{}\nauth\nlogin\ncwd={}\n",
            stand_ins.join("claude").display(),
            root.display()
        )
    );
    h.keys("r");
    assert_eq!(h.app.reading, Some(5));
    let answered = h.until_ended(5);
    assert_eq!(answered.text, "› fail\n\nIt holds a 1.");
    assert_eq!(
        titles(answered),
        [
            "Ask more",
            "Carry on in a terminal",
            "Go to a file it read or named"
        ]
    );

    // On the way to an answer, what it writes and then what it looks at
    // are shown while they last, and no longer: what it wrote goes when it
    // turns to look at something, and that when it writes again.
    // The status bar says the same in short, so that the answer can be
    // put away while it is waited for, and stops saying it at the end.
    for (so_far, showing, in_short) in [
        ("6", "› busy\n\nLet me look.", "Claude: writing…"),
        (
            "10",
            "› busy\n\nReading one.txt…",
            "Claude: Reading one.txt…",
        ),
        (
            "11",
            "› busy\n\nSearching for TODO in alpha…",
            "Claude: Searching for TODO in alpha…",
        ),
        ("15", "› busy\n\nIt holds a 1.", "Claude: writing…"),
    ] {
        fs::write(stand_ins.join("so-far"), so_far).unwrap();
        h.keys("esc g a");
        h.send(Message::PromptInput("busy".to_string()));
        h.send(Message::PromptSubmit);
        let id = h.app.reading.unwrap();
        h.until(id, |errand| errand.text == showing);
        h.until_segment("claude", Some(in_short));
        h.keys("ctrl+c");
        h.until_ended(id);
        h.until_segment("claude", None);
    }
    assert_eq!(
        h.app.errands.last().unwrap().text,
        "› busy\n\nIt holds a 1.\n\n[Stopped]\n"
    );
    let busy = h.app.errands.len() as u64;

    // Any other reason it would not answer is shown as it gave it.
    h.keys("esc g a");
    h.send(Message::PromptInput("refused".to_string()));
    h.send(Message::PromptSubmit);
    let refused = h.until_ended(busy + 1);
    assert_eq!(refused.text, "› refused\n\n[Credit balance is too low]\n");
    assert_eq!(titles(refused), ["Ask again"]);
    assert_eq!(h.app.status.text, "Claude: Credit balance is too low");
    h.keys("esc");

    // Without Claude Code there is nothing to ask, and that is said.
    claude_plugin(
        &mut h,
        dir.join("stand-ins/no-such-claude").to_str().unwrap(),
    );
    h.keys("g A");
    assert_eq!(h.app.status.text, "Claude has not been asked anything yet");
    h.keys("g a");
    h.send(Message::PromptInput("anyone?".to_string()));
    h.send(Message::PromptSubmit);
    assert_eq!(
        h.app.status.text,
        "Claude Code was not found: install it, or say where it is at the top of claude.lua"
    );
    assert_eq!(h.app.reading, None);
}

#[test]
fn claude_has_questions_ready_made_and_leads_to_what_it_names() {
    let mut h = Harness::new();
    let dir = h.config.parent().unwrap().to_path_buf();
    let stand_ins = claude_plugin(&mut h, dir.join("stand-ins/claude").to_str().unwrap());
    fs::write(dir.join("plugins/.claude-agreed"), "").unwrap();
    let called = || fs::read_to_string(stand_ins.join("called.txt")).unwrap_or_default();
    let asked_git = || fs::read_to_string(stand_ins.join("git.txt")).unwrap_or_default();
    let root = h.root.canonicalize().unwrap();
    let go = "Go to a file it read or named";
    let titles = |errand: &Errand| -> Vec<String> {
        errand.keys.iter().map(|key| key.title.clone()).collect()
    };

    // A question on a key of its own is asked without being typed, of
    // what is under the cursor.
    h.cursor_to("two.txt");
    h.keys("g E");
    assert!(h.app.prompt.is_none() && h.app.picker.is_none());
    assert_eq!(h.app.reading, Some(1));
    let explained = h.until_ended(1);
    assert_eq!(
        explained.text,
        "› Explain what is marked, or under the cursor: what it is, and what it is for.\n\n\
         It holds a 1."
    );
    let first = called();
    assert!(first.contains("Marked there, or under the cursor: two.txt.\n"));
    assert!(first.contains("\nquestion=Explain what is marked, or under the cursor: "));
    assert!(asked_git().is_empty());

    // Of the folder.
    h.keys("esc g F");
    h.until_ended(2);
    let second = called()[first.len()..].to_string();
    assert!(second.contains("\nquestion=What is this folder for, and how is it laid out?\n"));
    assert!(!second.contains("git"));
    assert!(asked_git().is_empty());

    // Of what has changed, with what git says: Claude cannot run git, so
    // it is run here, and only to look.
    h.keys("esc g C");
    h.until_ended(3);
    let so_far = first.len() + second.len();
    let third = called()[so_far..].to_string();
    assert!(third.contains(
        "What git said of this folder when this conversation began:\n\n\
         Status:\n## main\n M one.txt\n\n\
         Changes not yet committed, in short:\n one.txt | 2 +-\n\n\
         The last commits:\nabc1234 The first of it\n"
    ));
    assert!(third.contains("\nquestion=What has changed here lately, "));
    let here = root.display();
    assert_eq!(
        asked_git(),
        format!(
            "--no-optional-locks status --short --branch cwd={here}\n\
             --no-optional-locks diff HEAD --stat cwd={here}\n\
             log --oneline -15 cwd={here}\n"
        )
    );
    // Asked more, it is told the same again, and git is not asked twice.
    h.keys("a");
    h.send(Message::PromptInput("And before that?".to_string()));
    h.send(Message::PromptSubmit);
    h.until_ended(4);
    let fourth = called()[so_far + third.len()..].to_string();
    assert!(fourth.contains("--resume\ns-1\n") && fourth.contains("abc1234 The first of it\n"));
    assert_eq!(asked_git().lines().count(), 3);

    // Where there is no repository that is said, and nothing is asked.
    fs::write(stand_ins.join("no-repository"), "").unwrap();
    h.keys("esc g C");
    assert_eq!(h.app.status.text, "Not in a git repository");
    assert!(h.app.status.is_error);
    assert_eq!(h.app.errands.len(), 4);
    fs::remove_file(stand_ins.join("no-repository")).unwrap();
    // Nor where there is nothing to explain.
    h.cursor_to("beta");
    h.keys("l g E");
    assert_eq!(h.app.status.text, "Nothing is marked or under the cursor");
    assert_eq!(h.app.errands.len(), 4);
    h.keys("h");
    assert_eq!(h.app.browser().cwd, h.root);

    // What an answer names that is there can be gone to: a folder, a file
    // with a line number after it, one under `~`, one by its whole path.
    // A pipe is found by being listed, not by being opened, which would
    // wait for ever.
    let pipe = std::ffi::CString::new(root.join("queue").to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    h.keys("g a");
    h.send(Message::PromptInput("names".to_string()));
    h.send(Message::PromptSubmit);
    let named = h.until_ended(5);
    assert_eq!(titles(named), ["Ask more", "Carry on in a terminal", go]);
    h.cursor_to("one.txt");
    h.keys("o");
    assert_eq!(h.palette().placeholder(), "Go to");
    let kept = stand_ins.join("home/kept");
    assert_eq!(
        h.palette_titles(),
        [
            "alpha",
            "two.txt",
            kept.to_str().unwrap(),
            "one.txt",
            "queue"
        ]
    );
    h.send(Message::PickerInput("two".to_string()));
    h.send(Message::PickerSubmit);
    assert_eq!(h.under_cursor(), "two.txt");
    assert_eq!(h.app.browser().cwd, h.root);
    // One that is elsewhere is gone to where it is.
    h.keys("g A o");
    h.send(Message::PickerInput("kept".to_string()));
    h.send(Message::PickerSubmit);
    assert_eq!(h.app.browser().cwd, stand_ins.join("home"));
    assert_eq!(h.under_cursor(), "kept");

    // In the status bar a name is cut by its letters, not through one,
    // and one that fits is left whole however many bytes it takes.
    for (so_far, in_short) in [
        ("2", "Claude: Reading ünïcödé-ünïcödé.txt…"),
        ("3", "Claude: Searching for ünïcödé-ünïcödé-ün…"),
    ] {
        fs::write(stand_ins.join("so-far"), so_far).unwrap();
        h.keys("esc g a");
        h.send(Message::PromptInput("wide".to_string()));
        h.send(Message::PromptSubmit);
        let id = h.app.reading.unwrap();
        h.until_segment("claude", Some(in_short));
        h.keys("ctrl+c");
        h.until_ended(id);
        h.until_segment("claude", None);
    }
}

#[test]
fn two_lists_of_one_folder_read_at_different_times_do_not_have_it_added_up_for_ever() {
    let mut h = Harness::new();
    let root = h.root.clone();
    h.keys("w");
    assert_eq!(h.app.sizes[&root.join("alpha")].bytes, Some(5));

    // Something is put into a folder, which gives the folder a new date.
    // Asked to look again, both panes do, and have the same date for it.
    std::thread::sleep(Duration::from_millis(20));
    fs::write(root.join("alpha/more.txt"), "more").unwrap();
    h.keys("ctrl+r");
    let (front, back) = (h.app.tab().focus, 1 - h.app.tab().focus);
    let dated = |h: &Harness, pane: usize| {
        let entries = &h.app.tab().panes[pane].entries;
        let alpha = entries.iter().find(|entry| entry.name == "alpha");
        alpha.unwrap().modified
    };
    assert_eq!(dated(&h, front), dated(&h, back));
    assert_eq!(h.app.sizes[&root.join("alpha")].bytes, Some(9));

    // Should one pane fall behind all the same and have an older date for
    // it, the list in front has the say. Each wanting it added up as of
    // its own date, it was added up without end.
    let newer = dated(&h, front);
    let older = newer.map(|date| date - Duration::from_secs(60));
    let tab = h.app.active;
    for entry in &mut h.app.tabs[tab].panes[back].entries {
        if entry.name == "alpha" {
            entry.modified = older;
        }
    }
    h.send(Message::Watch);
    assert!(h.app.sizing.is_none());
    assert_eq!(h.app.sizes[&root.join("alpha")].modified, newer);

    // With the pane that is behind in front, it is added up once more, as
    // of that pane's date, and that is the end of it.
    h.keys("tab");
    h.send(Message::Watch);
    assert!(h.app.sizing.is_none());
    assert_eq!(h.app.sizes[&root.join("alpha")].bytes, Some(9));
    assert_eq!(h.app.sizes[&root.join("alpha")].modified, older);

    // A date that goes back is a change like any other: a folder put back
    // from a copy of it has the copy's date, and its own size.
    fs::remove_file(root.join("alpha/more.txt")).unwrap();
    let alpha = fs::File::open(root.join("alpha")).unwrap();
    alpha
        .set_modified(SystemTime::now() - Duration::from_secs(86_400))
        .unwrap();
    h.keys("ctrl+r");
    assert_eq!(h.app.sizes[&root.join("alpha")].bytes, Some(5));
}

/// Writes the desktop's list of recent files for a test: each a path and
/// how many seconds ago it was opened.
fn desktop_opened(h: &Harness, opened: &[(PathBuf, i64)]) -> PathBuf {
    let share = h.config.parent().unwrap().join("share");
    fs::create_dir_all(&share).unwrap();
    let mut text =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xbel version=\"1.0\">\n");
    for (path, ago) in opened {
        let then = chrono::Utc::now() - chrono::Duration::seconds(*ago);
        let then = then.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        text.push_str(&format!(
            "  <bookmark href=\"file://{}\" visited=\"{then}\"/>\n",
            path.display()
        ));
    }
    text.push_str("</xbel>\n");
    let file = share.join("recently-used.xbel");
    fs::write(&file, text).unwrap();
    file
}

#[test]
fn the_files_opened_lately_are_a_place_to_open_and_copy_from() {
    const INTO: &str = "Nothing is put among the files opened lately: it is a list, not a folder";
    const FROM: &str = "Nothing is changed from this list. Go to where the file is first";
    const FOLDER: &str = "That needs a folder, and this is a list. Go to where a file is first";

    let mut h = Harness::new();
    let root = h.root.clone();
    // A place in the sidebar, before the trash.
    let places: Vec<String> = h.app.places.iter().map(|p| p.name.clone()).collect();
    assert_eq!(places[places.len() - 2..], ["Recent", "Trash"]);

    // With nothing opened it is an empty list, and there is nowhere in it
    // to go from.
    h.keys("g L");
    assert!(h.app.in_recent());
    assert!(h.names().is_empty());
    h.keys("h");
    assert!(h.app.in_recent());
    let _ = h.app.view();

    // What the desktop's programs opened: two files of one name, another,
    // a folder, and one that has since gone.
    fs::write(root.join("beta/inner.txt"), "the other of the name").unwrap();
    let desktop = desktop_opened(
        &h,
        &[
            (root.join("two.txt"), 86_400),
            (root.join("alpha/inner.txt"), 3_600),
            (root.join("beta/inner.txt"), 7_200),
            (root.join("gone.txt"), 60),
            (root.join("alpha"), 3 * 86_400),
        ],
    );
    h.keys("ctrl+r");
    // Newest first, a folder where it comes, each under its own name.
    assert_eq!(h.names(), ["inner.txt", "inner.txt", "two.txt", "alpha"]);
    let paths = |h: &Harness| -> Vec<PathBuf> {
        let entries = &h.app.browser().entries;
        entries.iter().map(|entry| entry.path.clone()).collect()
    };
    assert_eq!(
        paths(&h)[..2],
        [root.join("alpha/inner.txt"), root.join("beta/inner.txt")]
    );
    // Dated by when it was opened, not by when it was changed.
    let opened = h.app.browser().entries[2].modified.unwrap();
    let ago = SystemTime::now().duration_since(opened).unwrap().as_secs();
    assert!((86_395..86_410).contains(&ago), "{ago}");
    let _ = h.app.view();
    assert!(h.app.browser().parent.is_none(), "it is in no folder");

    // Nothing is put here, and nothing is changed from here.
    for keys in ["a", "A", "p", "P"] {
        h.keys(keys);
        assert_eq!(h.app.status.text, INTO, "{keys}");
        assert!(h.app.prompt.is_none(), "{keys}");
    }
    for keys in ["r", "x"] {
        h.keys(keys);
        assert_eq!(h.app.status.text, FROM, "{keys}");
        assert!(h.app.prompt.is_none() && h.app.yanked.is_none(), "{keys}");
    }
    for keys in ["g s", "b", "m"] {
        h.keys(keys);
        assert_eq!(h.app.status.text, FOLDER, "{keys}");
        assert!(h.app.prompt.is_none(), "{keys}");
    }
    let state = h.app.recent_home.clone().unwrap();
    assert_eq!(fs::read_dir(&state).unwrap().count(), 0);

    // It is copied from: the file itself, from where it is.
    h.cursor_to("two.txt");
    h.keys("y H");
    assert_eq!(h.app.browser().cwd, root);
    h.cursor_to("beta");
    h.keys("l p");
    assert_eq!(fs::read_to_string(root.join("beta/two.txt")).unwrap(), "2");
    assert!(root.join("two.txt").exists());

    // Deleting here only leaves it out of the list. The file is not
    // touched, and nor is the desktop's list, which other programs read.
    h.keys("g L");
    h.cursor_to("two.txt");
    h.keys("d");
    assert_eq!(
        h.app.status.text,
        "two.txt is left out of this list. The file is where it was"
    );
    assert!(h.app.prompt.is_none(), "nothing is asked: nothing is lost");
    assert_eq!(h.names(), ["inner.txt", "inner.txt", "alpha"]);
    assert_eq!(fs::read_to_string(root.join("two.txt")).unwrap(), "2");
    assert!(fs::read_to_string(&desktop).unwrap().contains("two.txt"));
    // The list to pick from leaves it out too.
    h.keys("g R");
    assert!(
        !h.palette_titles()
            .iter()
            .any(|title| title.ends_with("two.txt"))
    );
    h.keys("esc");
    // Several at once, with the key for deleting for good as well.
    h.keys("ctrl+a D");
    assert_eq!(
        h.app.status.text,
        "3 items left out of this list. The files are where they were"
    );
    assert!(h.names().is_empty());
    assert!(root.join("alpha/inner.txt").exists() && root.join("alpha").is_dir());

    // Opened again, a file is back in the list, and the newest in it.
    h.keys("H");
    h.cursor_to("two.txt");
    h.keys("l");
    assert_eq!(h.app.status.text, "Opened two.txt");
    desktop_opened(&h, &[(root.join("beta/inner.txt"), -5)]);
    h.keys("g L");
    assert_eq!(h.names(), ["inner.txt", "two.txt"]);

    // Going up from a file goes to where it is.
    h.keys("h");
    assert_eq!(h.app.browser().cwd, root.join("beta"));
    assert_eq!(h.under_cursor(), "inner.txt");
    // And coming back, the list is where it was left.
    h.keys("H");
    assert!(h.app.in_recent());

    // It has an order of its own, which it keeps, and which is no other
    // folder's.
    h.keys(", n");
    assert_eq!(h.app.status.text, "Sorted by name, in this list");
    assert_eq!(h.names(), ["inner.txt", "two.txt"]);
    assert_eq!(h.app.sort_for(&root), (dhd_config::Sort::Name, false));
    h.keys(", r");
    assert_eq!(h.names(), ["two.txt", "inner.txt"]);
    // Back in its usual one, there is nothing to remember of it.
    h.keys(", m");
    assert!(!h.app.folder_sorts.contains_key(&state));
    assert_eq!(
        h.app.status.text,
        "Sorted by date, newest first, in this list"
    );
    assert_eq!(h.names(), ["inner.txt", "two.txt"]);

    // The menu on a row offers what can be done here, and no more.
    h.keys("g m");
    let titles: Vec<String> = h
        .app
        .menu
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|item| match item {
            MenuItem::Do { title, .. } => title.clone(),
            _ => "-".to_string(),
        })
        .collect();
    assert_eq!(
        titles,
        [
            "Open",
            "Open with…",
            "Go to where it is",
            "-",
            "Copy",
            "Copy the path to the clipboard",
            "-",
            "Leave out of this list",
            "-",
            "Properties"
        ]
    );
    h.keys("esc");

    // What was left out stays left out the next time, and the place is
    // come back to like any folder.
    h.reopen();
    h.keys("g L");
    assert_eq!(h.names(), ["inner.txt", "two.txt"]);
    assert_eq!(h.app.browser().entries[0].path, root.join("beta/inner.txt"));
}

#[test]
fn another_program_s_dialog_opens_from_the_files_opened_lately_and_saves_nowhere_in_them() {
    use crate::pick::{Kind, Pick};

    // A file to open is chosen from the list, as the file it is.
    let mut h = Harness::picking(Pick::new(Kind::File));
    let root = h.root.clone();
    desktop_opened(&h, &[(root.join("alpha/inner.txt"), 60)]);
    h.keys("g L");
    assert_eq!(h.names(), ["inner.txt"]);
    h.keys("enter");
    assert!(h.exited);
    assert_eq!(h.chosen(), Some(vec![root.join("alpha/inner.txt")]));

    // Nothing is saved into it: it is no folder.
    let mut h = Harness::picking(Pick::new(Kind::Save));
    desktop_opened(&h, &[(h.root.join("alpha/inner.txt"), 60)]);
    h.keys("g L");
    for keys in ["ctrl+enter", "enter"] {
        h.keys(keys);
        assert_eq!(
            h.app.status.text,
            "This is a list, not a folder: go to a folder to save in it"
        );
        assert!(h.app.prompt.is_none() && !h.exited);
    }

    // Nor is it chosen as a folder.
    let mut h = Harness::picking(Pick::new(Kind::Folder));
    h.keys("g L ctrl+enter");
    assert!(h.app.status.is_error && !h.exited, "{}", h.app.status.text);
}

#[test]
fn files_opened_lately_are_listed_newest_first_and_gone_to() {
    let mut h = Harness::new();
    let root = h.root.clone();
    // Nothing opened from here, and the desktop has no list.
    h.keys("g R");
    assert_eq!(h.palette().kind, picker::Kind::Recent);
    assert_eq!(h.palette().placeholder(), "Go to a file opened lately");
    assert!(h.palette_titles().is_empty());
    assert_eq!(h.palette().empty_text(), "Nothing has been opened lately");
    h.keys("esc");

    // What the desktop's programs say they opened: one file an hour ago,
    // one a day ago, one that has since gone, and one on a server.
    let ago = |seconds: i64| {
        let then = chrono::Utc::now() - chrono::Duration::seconds(seconds);
        then.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    };
    let share = h.config.parent().unwrap().join("share");
    fs::create_dir_all(&share).unwrap();
    fs::write(
        share.join("recently-used.xbel"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0">
  <bookmark href="file://{root}/two.txt" modified="{day}" visited="{day}"/>
  <bookmark href="file://{root}/alpha/inner.txt" modified="{hour}" visited="{hour}"/>
  <bookmark href="file://{root}/gone.txt" modified="{hour}"/>
  <bookmark href="sftp://server/home/report.txt" modified="{hour}"/>
</xbel>
"#,
            root = root.display(),
            day = ago(86_400),
            hour = ago(3_600),
        ),
    )
    .unwrap();
    h.keys("g R");
    let listed = |h: &Harness| -> Vec<String> {
        let titles = h.palette_titles();
        titles.iter().map(|title| title.to_string()).collect()
    };
    let shown = |name: &str| root.join(name).display().to_string();
    assert_eq!(listed(&h), [shown("alpha/inner.txt"), shown("two.txt")]);
    h.keys("esc");

    // What is opened from here is the newest, whether or not the program
    // it was opened in tells the desktop.
    h.cursor_to("one.txt");
    h.keys("l");
    assert_eq!(h.app.status.text, "Opened one.txt");
    h.keys("g R");
    assert_eq!(
        listed(&h),
        [shown("one.txt"), shown("alpha/inner.txt"), shown("two.txt")]
    );
    let _ = h.app.view();

    // Typing narrows it, and the one chosen is gone to: its folder, with
    // the cursor on it.
    h.send(Message::PickerInput("inner".into()));
    assert_eq!(listed(&h), [shown("alpha/inner.txt")]);
    h.send(Message::PickerSubmit);
    assert!(h.app.picker.is_none());
    assert_eq!(h.app.browser().cwd, root.join("alpha"));
    assert_eq!(h.under_cursor(), "inner.txt");

    // It is kept for the next run.
    h.reopen();
    h.keys("g R");
    assert_eq!(listed(&h)[0], shown("one.txt"));
    // The real desktop's list is never read: only the one given.
    assert_eq!(
        h.app.recent_desktop.as_deref(),
        Some(share.join("recently-used.xbel").as_path())
    );
}

#[test]
fn a_checksum_is_worked_out_or_checked_against_one_given() {
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let mut h = Harness::new();
    let root = h.root.clone();
    fs::write(root.join("one.txt"), "abc").unwrap();
    fs::write(root.join("two.txt"), "").unwrap();
    h.keys("ctrl+r");

    // Nothing given to check against: it is worked out, said, and put
    // where it can be read and copied.
    h.cursor_to("one.txt");
    h.keys("g #");
    assert!(matches!(h.app.prompt, Some(Prompt::Checksum { .. })));
    let _ = h.app.view();
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.status.text, format!("SHA-256 of one.txt: {ABC}"));
    assert!(!h.app.status.is_error);
    let id = h.app.reading.expect("the checksum is on show");
    assert_eq!(h.errand(id).title, "SHA-256");
    assert_eq!(h.errand(id).state(), "1 file");
    assert_eq!(h.errand(id).text, format!("{ABC}  one.txt\n"));
    let _ = h.app.view();
    h.keys("esc");
    assert_eq!(h.app.reading, None);
    assert!(h.app.jobs.is_empty());

    // Several, with a folder among them: a line each as `sha256sum`
    // writes them, and what has none said after.
    h.cursor_to("alpha");
    h.keys("space");
    h.cursor_to("one.txt");
    h.keys("space");
    h.cursor_to("two.txt");
    h.keys("space");
    h.keys("g #");
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.status.text, "SHA-256 of 2 files worked out");
    assert!(h.app.status.is_error, "the folder has none, which is said");
    let id = h.app.reading.unwrap();
    assert_eq!(h.errand(id).state(), "2 files, 1 not read");
    let text = h.errand(id).text.clone();
    assert!(
        text.starts_with(&format!(
            "{ABC}  one.txt\n{EMPTY}  two.txt\n\nCould not be read (1):\n"
        )),
        "{text}"
    );
    assert!(text.contains("a folder has no checksum"), "{text}");
    h.keys("esc");
    h.keys("esc");

    // Checked against the one a page gives, however it is pasted.
    h.cursor_to("one.txt");
    h.keys("g #");
    h.send(Message::PromptInput(format!(
        " {}  one.txt ",
        ABC.to_uppercase()
    )));
    h.send(Message::PromptSubmit);
    assert_eq!(h.app.status.text, "one.txt matches the checksum");
    assert!(!h.app.status.is_error);
    assert_eq!(h.app.reading, None, "the answer is all there is to say");

    // One that is not the file's is said plainly, with what the file's is.
    h.keys("g #");
    h.send(Message::PromptInput(EMPTY.into()));
    h.send(Message::PromptSubmit);
    assert_eq!(
        h.app.status.text,
        format!("one.txt does NOT match the checksum: its SHA-256 is {ABC}")
    );
    assert!(h.app.status.is_error);
    // It can be read afterwards all the same.
    h.keys("g r");
    let id = h.app.reading.unwrap();
    assert!(
        h.errand(id)
            .text
            .starts_with(&format!("Checked against:\n{EMPTY}\n"))
    );
    h.keys("esc");

    // Of several, the one that matches is named.
    h.keys("ctrl+a");
    h.keys("g #");
    h.send(Message::PromptInput(EMPTY.into()));
    h.send(Message::PromptSubmit);
    assert!(
        h.app
            .status
            .text
            .starts_with("two.txt matches the checksum; the other "),
        "{}",
        h.app.status.text
    );
    h.keys("esc");
    // Two that are the same both match, and it is not said that one does
    // not.
    fs::write(root.join("alpha/again.txt"), "inner").unwrap();
    let sums = dhd_core::checksum::of(
        &[
            root.join("alpha/inner.txt"),
            root.join("alpha/again.txt"),
            root.join("one.txt"),
        ],
        &Control::new(),
    );
    let inner = sums.done[0].1.clone();
    assert_eq!(
        summed(&sums, Some(&inner)).0,
        "2 of the 3 files match the checksum"
    );
    let twins = dhd_core::checksum::Sums {
        done: sums.done[..2].to_vec(),
        ..Default::default()
    };
    assert_eq!(
        summed(&twins, Some(&inner)).0,
        "All 2 files match the checksum"
    );
    let pair = dhd_core::checksum::Sums {
        done: sums.done[1..].to_vec(),
        ..Default::default()
    };
    assert_eq!(
        summed(&pair, Some(&inner)).0,
        "again.txt matches the checksum; the other does not"
    );

    // What is no checksum is not checked against.
    h.cursor_to("one.txt");
    h.keys("g #");
    h.send(Message::PromptInput("abc123".into()));
    h.send(Message::PromptSubmit);
    assert!(h.app.status.text.starts_with("That is not a SHA-256"));
    assert!(h.app.status.is_error && h.app.jobs.is_empty());
}

#[test]
fn the_two_panes_are_compared_and_what_differs_is_marked() {
    let mut h = Harness::new();
    let root = h.root.clone();
    // One pane only: there is nothing to compare with.
    h.keys("g =");
    assert_eq!(h.app.status.text, "Only one pane; split the view first");
    h.keys("w");
    h.keys("g =");
    assert_eq!(h.app.status.text, "Both panes show the same folder");

    // A copy of the folder that has gone its own way since.
    let other = root.join("beta");
    fs::write(other.join("one.txt"), "one").unwrap();
    fs::write(other.join("two.txt"), "a later two, and longer").unwrap();
    fs::write(other.join("extra.txt"), "only in the copy").unwrap();
    fs::create_dir(other.join("alpha")).unwrap();
    fs::write(root.join("one.txt"), "one").unwrap();
    let then = SystemTime::now() - Duration::from_secs(3600);
    for old in [
        root.join("one.txt"),
        other.join("one.txt"),
        root.join("two.txt"),
    ] {
        fs::File::options()
            .write(true)
            .open(old)
            .unwrap()
            .set_modified(then)
            .unwrap();
    }
    h.keys("ctrl+r");
    h.keys("tab");
    h.cursor_to("beta");
    h.keys("l");
    h.keys("tab");
    assert_ne!(h.app.tab().panes[0].cwd, h.app.tab().panes[1].cwd);

    // Something marked before goes: the marks are what was found.
    h.cursor_to("one.txt");
    h.keys("space");
    h.keys("g =");
    let marked = |h: &Harness, pane: usize| {
        let mut names: Vec<String> = h.app.tab().panes[pane]
            .marked
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    // Here alone: beta and the archive. There alone: extra.txt. In both
    // but not alike: two.txt, newer there. The folders named alpha are
    // alike by their name, and one.txt is the same in both.
    assert_eq!(marked(&h, h.app.tab().focus), ["beta", "three.tar.gz"]);
    assert_eq!(marked(&h, 1 - h.app.tab().focus), ["extra.txt", "two.txt"]);
    assert_eq!(
        h.app.status.text,
        "2 only here, 1 only there, 1 in both but not alike: marked 2 here and 2 there"
    );

    // From the other pane it is the same, the other way about.
    h.keys("tab");
    h.keys("g =");
    assert_eq!(marked(&h, h.app.tab().focus), ["extra.txt", "two.txt"]);
    assert_eq!(
        h.app.status.text,
        "1 only here, 2 only there, 1 in both but not alike: marked 2 here and 2 there"
    );

    // Two folders with the same in them have nothing marked.
    for name in ["one.txt", "two.txt", "extra.txt"] {
        fs::remove_file(other.join(name)).unwrap();
    }
    h.keys("ctrl+r");
    h.keys("tab");
    h.cursor_to("alpha");
    h.keys("l");
    fs::remove_file(root.join("alpha/inner.txt")).unwrap();
    fs::create_dir(root.join("alpha/alpha")).unwrap();
    h.keys("ctrl+r");
    h.keys("g =");
    assert_eq!(
        h.app.status.text,
        "Nothing differs: the same names, sizes and dates in both"
    );
    assert!(marked(&h, 0).is_empty() && marked(&h, 1).is_empty());
}

/// Puts `git-status.lua` among the plugins with a stand-in for git, which
/// says what the files beside it hold. Gives back where those are.
fn git_status_plugin(h: &mut Harness) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let dir = h.config.parent().unwrap().to_path_buf();
    let stand_ins = dir.join("stand-ins");
    fs::create_dir_all(&stand_ins).unwrap();
    let git = stand_ins.join("git");
    fs::write(
        &git,
        r#"#!/bin/sh
dir=$(dirname "$0")
echo "$* cwd=$PWD" >> "$dir/git.txt"
[ -e "$dir/no-repository" ] && { echo "fatal: not a git repository" >&2; exit 128; }
case "$*" in
    *rev-parse*) cat "$dir/prefix" ;;
    *status*) cat "$dir/status" ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(stand_ins.join("prefix"), "\n").unwrap();
    // As `git status --porcelain -z` gives it: each ends in a nought, and
    // after something renamed comes what it was called.
    fs::write(
        stand_ins.join("status"),
        " M one.txt\0?? two.txt\0A  alpha/new.txt\0 M alpha/inner.txt\0\
         R  beta/now.txt\0beta/was.txt\0UU three.tar.gz\0 T .hidden\0",
    )
    .unwrap();

    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
    let source = fs::read_to_string(examples.join("git-status.lua")).unwrap();
    // Git itself is never run: if the plugin's text has changed so that it
    // would be, the test stops here.
    let from = "local git = \"git\"\n";
    assert_eq!(source.matches(from).count(), 1);
    let source = source.replace(from, &format!("local git = {git:?}\n"));
    h.write_plugin("git-status.lua", &source);
    assert_eq!(h.app.status.text, "Plugins reloaded");
    stand_ins
}

#[test]
fn git_s_letters_are_shown_beside_the_entries() {
    let mut h = Harness::new();
    let stand_ins = git_status_plugin(&mut h);
    let root = h.root.clone();
    let tag = |h: &Harness, name: &str| h.app.tag_of(&root.join(name));

    // Loaded, it is told where the window is, and each entry gets the
    // letter of what git says of it: a folder, that of what is in it.
    assert_eq!(tag(&h, "one.txt").as_deref(), Some("M"));
    assert_eq!(tag(&h, "two.txt").as_deref(), Some("?"));
    assert_eq!(tag(&h, "alpha").as_deref(), Some("M"));
    assert_eq!(tag(&h, "beta").as_deref(), Some("R"));
    assert_eq!(tag(&h, "three.tar.gz").as_deref(), Some("U"));
    assert_eq!(tag(&h, ".hidden").as_deref(), Some("M"));
    let asked = fs::read_to_string(stand_ins.join("git.txt")).unwrap();
    assert!(
        asked.contains("--no-optional-locks status --porcelain=v1 -z"),
        "{asked}"
    );
    let _ = h.app.view();

    // In another folder the letters are that folder's, and no others.
    fs::write(stand_ins.join("prefix"), "alpha/\n").unwrap();
    h.cursor_to("alpha");
    h.keys("l");
    assert_eq!(tag(&h, "alpha/inner.txt").as_deref(), Some("M"));
    assert_eq!(tag(&h, "one.txt"), None);
    let _ = h.app.view();

    // Read again, the folder has what git says now.
    fs::write(stand_ins.join("status"), "?? alpha/inner.txt\0").unwrap();
    h.keys("ctrl+r");
    assert_eq!(tag(&h, "alpha/inner.txt").as_deref(), Some("?"));
    // What another plugin has to say of the same entry is beside it.
    h.app.tags.insert(
        "zz".to_string(),
        [(root.join("alpha/inner.txt"), "big".to_string())].into(),
    );
    assert_eq!(tag(&h, "alpha/inner.txt").as_deref(), Some("? big"));
    h.app.tags.remove("zz");

    // In a folder git knows nothing of, git names the folder and nothing
    // in it: everything here has the folder's letter.
    fs::write(stand_ins.join("status"), "?? alpha/\0").unwrap();
    h.keys("ctrl+r");
    assert_eq!(tag(&h, "alpha/inner.txt").as_deref(), Some("?"));
    fs::write(stand_ins.join("status"), "?? alpha/inner.txt\0").unwrap();
    h.keys("ctrl+r");

    // Read again and again while the plugin is still at the first, it is
    // asked once more when that is done, and not once for each.
    let asked = |stand_ins: &Path| {
        let said = fs::read_to_string(stand_ins.join("git.txt")).unwrap();
        said.lines().filter(|line| line.contains("status")).count()
    };
    let before = asked(&stand_ins);
    h.app.read_being_told = true;
    h.keys("ctrl+r");
    h.keys("ctrl+r");
    h.keys("ctrl+r");
    assert_eq!(asked(&stand_ins), before);
    let cwd = h.app.browser().cwd.clone();
    h.send(Message::PluginEvent(Told::Read(cwd), Ok(Vec::new())));
    assert_eq!(asked(&stand_ins), before + 1);
    assert!(!h.app.read_being_told && !h.app.read_again);

    // A file made here is something for git to have a letter for: the
    // plugin is asked again without the folder being read again by hand.
    let before = asked(&stand_ins);
    fs::write(
        stand_ins.join("status"),
        "?? alpha/inner.txt\0?? alpha/fresh.txt\0",
    )
    .unwrap();
    h.keys("a");
    h.send(Message::PromptInput("fresh.txt".into()));
    h.send(Message::PromptSubmit);
    assert_eq!(h.under_cursor(), "fresh.txt");
    assert_eq!(asked(&stand_ins), before + 1);
    assert_eq!(tag(&h, "alpha/fresh.txt").as_deref(), Some("?"));

    // Out of a repository there is nothing to show.
    fs::write(stand_ins.join("no-repository"), "").unwrap();
    h.keys("ctrl+r");
    assert_eq!(tag(&h, "alpha/inner.txt"), None);
    assert!(h.app.tags.is_empty());
    assert!(!h.app.status.is_error, "{}", h.app.status.text);
}

/// Draws the list of files opened lately, for looking at.
#[test]
#[ignore = "writes a picture to target/screenshots for looking at"]
fn renders_the_files_opened_lately() {
    let mut h = readme_scene("miller");
    let entries = h.app.browser().entries.clone();
    let share = h.config.parent().unwrap().join("share");
    fs::create_dir_all(&share).unwrap();
    let mut list = String::from("<xbel>\n");
    for (index, entry) in entries.iter().filter(|entry| !entry.is_dir).enumerate() {
        let then = chrono::Utc::now() - chrono::Duration::minutes(47 * (index as i64 + 1));
        list.push_str(&format!(
            "<bookmark href=\"file://{}\" visited=\"{}\"/>\n",
            entry.path.display(),
            then.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
        ));
    }
    list.push_str("</xbel>\n");
    fs::write(share.join("recently-used.xbel"), list).unwrap();
    h.keys("g R");
    shoot_sized(&h, "recent", README_WINDOW);
}

/// Draws the files opened lately as the place they are, for looking at.
#[test]
#[ignore = "writes a picture to target/screenshots for looking at"]
fn renders_the_place_of_the_files_opened_lately() {
    let mut h = readme_scene("miller");
    let entries = h.app.browser().entries.clone();
    let opened: Vec<(PathBuf, i64)> = entries
        .iter()
        .filter(|entry| !entry.is_dir)
        .enumerate()
        .map(|(index, entry)| (entry.path.clone(), 47 * 60 * (index as i64 + 1)))
        .collect();
    desktop_opened(&h, &opened);
    h.keys("g L j j");
    shoot_sized(&h, "recent-place", README_WINDOW);
}

/// Draws a list with its entries numbered from the cursor, for looking at.
#[test]
#[ignore = "writes a picture to target/screenshots for looking at"]
fn renders_rows_numbered_from_the_cursor() {
    let mut h = readme_scene("miller");
    h.keys(", # 4 j");
    shoot_sized(&h, "numbers", README_WINDOW);
    h.keys(", #");
    shoot_sized(&h, "numbers-from-the-top", README_WINDOW);
}

/// Draws a list with git's letters beside the entries, for looking at.
#[test]
#[ignore = "writes a picture to target/screenshots for looking at"]
fn renders_rows_with_letters_from_a_plugin() {
    let mut h = readme_scene("miller");
    git_status_plugin(&mut h);
    let entries = h.app.browser().entries.clone();
    let tags = h.app.tags.entry("git".to_string()).or_default();
    for (index, entry) in entries.iter().enumerate() {
        if index % 3 != 2 {
            let letter = ["M", "?", "A", "U"][index % 4];
            tags.insert(entry.path.clone(), letter.to_string());
        }
    }
    shoot_sized(&h, "tags", README_WINDOW);
}

/// Draws what a plugin's program has to say, without opening a window, for
/// looking at. Run with
///
/// ```text
/// ICED_TEST_BACKEND=tiny-skia cargo test -p dhd -- --ignored renders_the_output
/// ```
#[test]
#[ignore = "writes pictures to target/screenshots for looking at"]
fn renders_the_output_of_a_plugins_program() {
    let mut h = readme_scene("miller");
    let dir = h.config.parent().unwrap().to_path_buf();
    claude_plugin(&mut h, dir.join("stand-ins/claude").to_str().unwrap());
    fs::write(dir.join("plugins/.claude-agreed"), "").unwrap();

    // A short answer, as tall as it is.
    h.keys("g a");
    h.send(Message::PromptInput("What is in one.txt?".to_string()));
    h.send(Message::PromptSubmit);
    h.until_ended(1);
    shoot_sized(&h, "output-short", README_WINDOW);
    // In a window too narrow for its buttons in one line, they take two,
    // and the last of them is not squeezed out of sight.
    h.send(Message::Resized(iced::Size::new(520.0, 600.0)));
    shoot_sized(&h, "output-narrow", (520.0, 600.0));
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(520.0, 600.0),
        h.app.view(),
    );
    let first = ui.find("Ask more").unwrap().bounds();
    let last = ui.find("Close").unwrap().bounds();
    assert!(last.y > first.y + first.height, "{first:?} {last:?}");
    assert!(last.width > 30.0 && last.x + last.width < 520.0, "{last:?}");
    drop(ui);
    h.send(Message::Resized(iced::Size::new(
        README_WINDOW.0,
        README_WINDOW.1,
    )));

    // One still being written, and long enough to scroll.
    h.keys("esc g a");
    h.send(Message::PromptInput("wait".to_string()));
    h.send(Message::PromptSubmit);
    h.until(2, |errand| errand.text.ends_with("over"));
    if let Some(errand) = h.app.errands.last_mut() {
        for line in 1..=40 {
            errand.add(&format!(
                "\nLine {line} of an answer long enough to need scrolling, which goes on for \
                 a while so that it also has to wrap at the edge of the panel it is shown in."
            ));
        }
    }
    shoot_sized(&h, "output-long", README_WINDOW);

    // And listed with what else is running, once it is put away.
    h.keys("esc");
    shoot_sized(&h, "output-listed", README_WINDOW);
    h.keys("ctrl+c");
    h.until_ended(2);
}

#[test]
fn what_a_copy_left_out_is_said_with_what_it_did() {
    use dhd_core::Error;

    let unkept = |name: &str, what: &'static str| {
        (
            PathBuf::from("/home/me/photos").join(name),
            Error::Unkept {
                path: PathBuf::from("/run/media/me/STICK/photos").join(name),
                what,
            },
        )
    };
    let mut report = ops::Report::default();
    report
        .done
        .push(PathBuf::from("/run/media/me/STICK/photos"));
    assert_eq!(said_of("Copied", &report), "Copied 1 item");

    report.left_out.push(unkept("latest", "a link"));
    assert_eq!(
        said_of("Copied", &report),
        "Copied 1 item, leaving out 1 thing inside: \
         /run/media/me/STICK/photos/latest: a link cannot be kept there"
    );
    report
        .left_out
        .push(unkept("what?.jpg", "a name like this"));
    assert!(
        said_of("Copied", &report).starts_with("Copied 1 item, leaving out 2 things inside: "),
        "{}",
        said_of("Copied", &report)
    );
    // No administrator is offered for it: none would get it there.
    assert!(refused_of(&report).is_none());
    report.failed.push(unkept("alone", "a link"));
    assert!(refused_of(&report).is_none());
    assert!(
        said_of("Copied", &report)
            .ends_with(", 1 failed: /run/media/me/STICK/photos/alone: a link cannot be kept there")
    );
}

#[test]
fn all_that_an_operation_failed_on_or_left_out_can_be_read() {
    use dhd_core::Error;

    use std::os::unix::fs::PermissionsExt;

    // With nothing gone wrong there is nothing to read.
    let mut h = Harness::with_config("[general]\noffer_admin = false\n");
    let shut =
        |path: PathBuf| fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    h.keys("g r");
    assert_eq!(h.app.status.text, "Nothing has failed or been left out");
    assert_eq!(h.app.reading, None);

    // Two things that may not be read: the status bar has room for the
    // first, and says where both are.
    h.cursor_to("one.txt");
    h.keys("space");
    h.cursor_to("two.txt");
    h.keys("space y");
    shut(h.root.join("one.txt"));
    shut(h.root.join("two.txt"));
    h.cursor_to("alpha");
    h.keys("l p");
    assert!(h.app.status.is_error, "{}", h.app.status.text);
    let said = h.app.status.text.clone();
    assert!(said.starts_with("Copied 0 items, 2 failed: "), "{said}");
    assert!(said.ends_with(" (g r lists them all)"), "{said}");
    h.keys("g r");
    let id = h.app.reading.expect("the account is on show");
    let account = h.errand(id);
    assert_eq!(account.title, "Copied, but not all of it");
    assert_eq!(account.state(), "2 failed");
    assert!(!account.running() && account.is_account());
    let lines: Vec<&str> = account.text.lines().collect();
    assert_eq!(lines[0], said.trim_end_matches(" (g r lists them all)"));
    assert_eq!(lines[2], "Failed (2):");
    assert!(lines[3].ends_with("/one.txt") && lines[5].ends_with("/two.txt"));
    assert!(lines[4].starts_with("      ") && lines[4].contains("Permission denied"));
    let _ = h.app.view();
    // It is read as what a program said is, and put away the same.
    h.keys("esc");
    assert_eq!(h.app.reading, None);

    // The account of the next takes its place; one thing gone wrong is
    // all said in the status bar, and can be read all the same.
    h.cursor_to("inner.txt");
    h.keys("y");
    shut(h.root.join("alpha/inner.txt"));
    h.keys("p");
    assert!(!h.app.status.text.contains("lists them all"));
    assert_eq!(
        h.app
            .errands
            .iter()
            .filter(|errand| errand.is_account())
            .count(),
        1
    );
    h.keys("g r");
    assert_eq!(h.errand(h.app.reading.unwrap()).state(), "1 failed");
    h.keys("esc");

    // What was left out of a folder, and what was left part-made, are
    // listed with what failed.
    let mut report = ops::Report::default();
    assert_eq!(account_of("Copied", &report), None);
    report.done.push(PathBuf::from("/stick/photos"));
    for name in ["latest", "what?.jpg"] {
        report.left_out.push((
            PathBuf::from("/from/photos").join(name),
            Error::Unkept {
                path: PathBuf::from("/stick/photos").join(name),
                what: "a link",
            },
        ));
    }
    let account = account_of("Copied", &report).unwrap();
    assert_eq!(
        (account.note.as_str(), account.failed),
        ("2 left out", false)
    );
    report
        .failed
        .push((PathBuf::from("/from/big.bin"), Error::Cancelled));
    report
        .begun
        .push((PathBuf::from("/from/big"), PathBuf::from("/stick/big")));
    let account = account_of("Copied", &report).unwrap();
    assert_eq!(account.note, "1 failed, 2 left out");
    assert!(account.failed);
    assert_eq!(
        account.text,
        "Copied 1 item, leaving out 2 things inside: /stick/photos/latest: a link cannot be \
         kept there, 1 failed: cancelled\n\
         \n\
         Failed (1):\n  /from/big.bin\n      cancelled\n\
         \n\
         Left out, where the rest of the folder was done (2):\n  \
         /from/photos/latest\n      /stick/photos/latest: a link cannot be kept there\n  \
         /from/photos/what?.jpg\n      /stick/photos/what?.jpg: a link cannot be kept there\n\
         \n\
         Left part-made, to be looked at (1):\n  /stick/big\n"
    );
}

#[test]
fn a_copy_that_could_not_finish_can_be_gone_on_with() {
    use dhd_core::Error;
    use dhd_core::elevated::Request;

    let mut h = Harness::new();
    h.keys("g f");
    assert_eq!(
        h.app.status.text,
        "No copy or move is waiting to be gone on with"
    );

    // One of two things is not there when it comes to be copied, as it
    // would not be were its drive pulled out: the other goes, and the
    // status bar says how to go on.
    let task = h.app.spawn(Op::Copy {
        sources: vec![h.root.join("late.txt"), h.root.join("two.txt")],
        dest: h.root.join("beta"),
        clash: ops::Clash::KeepBoth,
        begun: Vec::new(),
    });
    h.pump(task);
    assert!(h.app.status.is_error, "{}", h.app.status.text);
    let said = h.app.status.text.clone();
    assert!(said.starts_with("Copied 1 item, 1 failed: "), "{said}");
    assert!(said.ends_with(" (g f goes on with it)"), "{said}");
    assert!(h.app.prompt.is_none(), "no administrator is offered for it");
    // Once it is back, the same key copies what did not go, and that
    // only.
    fs::write(h.root.join("late.txt"), "late").unwrap();
    h.keys("g f");
    assert_eq!(h.app.status.text, "Copied 1 item");
    assert_eq!(
        fs::read_to_string(h.root.join("beta/late.txt")).unwrap(),
        "late"
    );
    assert!(!h.root.join("beta/two (1).txt").exists());
    // And there is then nothing more to go on with.
    h.keys("g f");
    assert_eq!(
        h.app.status.text,
        "No copy or move is waiting to be gone on with"
    );
    // It is undone as the copy it is.
    h.keys("u");
    assert!(!h.root.join("beta/late.txt").exists());
    assert!(h.root.join("beta/two.txt").exists());

    // A folder left part-made is filled in where it is, and no second
    // copy is made beside it.
    let part = h.root.join("beta/alpha");
    fs::create_dir(&part).unwrap();
    fs::write(h.root.join("alpha/more.txt"), "more").unwrap();
    h.app.unfinished = Some(Request::Copy {
        sources: Vec::new(),
        dest: h.root.join("beta"),
        clash: ops::Clash::KeepBoth,
        begun: vec![(h.root.join("alpha"), part.clone())],
    });
    h.keys("g f");
    assert_eq!(h.app.status.text, "Copied 1 item");
    assert_eq!(fs::read_to_string(part.join("inner.txt")).unwrap(), "inner");
    assert_eq!(fs::read_to_string(part.join("more.txt")).unwrap(), "more");
    assert!(!h.root.join("beta/alpha (1)").exists());
    h.keys("u");
    assert!(!part.exists());

    // A going-on that was stopped has still what it had to go on with.
    let stopped = ops::Report {
        cancelled: true,
        begun: vec![(h.root.join("alpha"), part.clone())],
        ..Default::default()
    };
    assert_eq!(
        stopped_of(&stopped, &[h.root.join("two.txt")]),
        Some((vec![h.root.join("two.txt")], stopped.begun.clone()))
    );
    // A copy stopped the first time has not: stopped is stopped.
    let plain = ops::Report {
        cancelled: true,
        ..Default::default()
    };
    assert_eq!(stopped_of(&plain, &[h.root.join("two.txt")]), None);

    // A copy that was replacing what is there is gone on with too, and
    // then leaves be what it had replaced already: a folder of two, of
    // which one had gone across when the room ran out.
    let task = h.app.spawn(Op::Copy {
        sources: vec![h.root.join("never")],
        dest: h.root.join("beta"),
        clash: ops::Clash::Replace,
        begun: Vec::new(),
    });
    h.pump(task);
    assert!(h.app.status.is_error);
    let said = h.app.status.text.clone();
    assert!(said.ends_with(" (g f goes on with it)"), "{said}");
    let waiting = h.app.unfinished.clone();
    assert!(
        matches!(
            waiting,
            Some(Request::Copy {
                clash: ops::Clash::ReplaceUnlike,
                ..
            })
        ),
        "{waiting:?}"
    );
    let dated = |path: PathBuf, contents: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(86_400))
            .unwrap();
    };
    dated(h.root.join("never/went.txt"), "went");
    dated(h.root.join("beta/never/went.txt"), "went");
    dated(h.root.join("never/waits.txt"), "the new one");
    dated(h.root.join("beta/never/waits.txt"), "old");
    h.keys("g f");
    assert_eq!(
        h.app.status.text,
        "Copied 1 item, 1 item replaced and now in the trash"
    );
    let now = |name: &str| fs::read_to_string(h.root.join("beta/never").join(name)).unwrap();
    assert_eq!(
        (now("went.txt"), now("waits.txt")),
        ("went".into(), "the new one".into())
    );
    assert!(h.app.unfinished.is_none());

    // Another copy begun lets the one before go.
    h.app.unfinished = Some(Request::Copy {
        sources: vec![h.root.join("two.txt")],
        dest: h.root.join("beta"),
        clash: ops::Clash::KeepBoth,
        begun: Vec::new(),
    });
    h.cursor_to("three.tar.gz");
    h.keys("y p");
    assert!(h.app.unfinished.is_none());

    // What is worth going on with: what failed for a reason that may
    // pass. Not what was refused for want of permission, which is the
    // administrator's, nor what can never be.
    let io = |kind: std::io::ErrorKind| Error::Io {
        path: PathBuf::from("/to/it"),
        source: kind.into(),
    };
    let mut report = ops::Report::default();
    for (name, error) in [
        ("full", io(std::io::ErrorKind::StorageFull)),
        ("part", io(std::io::ErrorKind::StorageFull)),
        ("shut", io(std::io::ErrorKind::PermissionDenied)),
        (
            "link",
            Error::Unkept {
                path: PathBuf::from("/to/link"),
                what: "a link",
            },
        ),
        ("there", Error::AlreadyExists(PathBuf::from("/to/there"))),
    ] {
        report
            .failed
            .push((PathBuf::from("/from").join(name), error));
    }
    report
        .begun
        .push((PathBuf::from("/from/part"), PathBuf::from("/to/part")));
    assert_eq!(
        unfinished_of(&report),
        Some((
            vec![PathBuf::from("/from/full")],
            vec![(PathBuf::from("/from/part"), PathBuf::from("/to/part"))]
        ))
    );
    assert_eq!(
        refused_of(&report),
        Some((vec![PathBuf::from("/from/shut")], Vec::new()))
    );
    assert_eq!(unfinished_of(&ops::Report::default()), None);
}

#[test]
fn an_undo_that_is_stopped_keeps_the_rest_of_itself() {
    let mut h = Harness::new();
    // Two files moved into a folder.
    h.cursor_to("one.txt");
    h.keys("space");
    h.cursor_to("two.txt");
    h.keys("space x");
    h.cursor_to("alpha");
    h.keys("l p h");
    assert!(h.root.join("alpha/one.txt").exists() && h.root.join("alpha/two.txt").exists());

    // The undo is stopped before it has put anything back: it is as an
    // operation would hand it over, had ctrl+c come at once.
    let stopped = |h: &mut Harness, redo: bool| {
        let list = if redo {
            &mut h.app.redo_stack
        } else {
            &mut h.app.undo_stack
        };
        let (what, step) = list.pop().unwrap();
        let control = Control::new();
        control.cancel();
        let done = Op::Undo { what, step, redo }.run(&control, h.app.bin.clone().as_ref());
        h.send(Message::OpDone(OpDone {
            turn: if redo { Turn::Redone } else { Turn::Undone },
            ..done
        }));
    };
    stopped(&mut h, false);
    assert_eq!(
        h.app.status.text,
        "Stopped before any of the move was undone: it still can be"
    );
    assert!(!h.app.status.is_error);
    assert!(h.root.join("alpha/one.txt").exists());

    // So it can: nothing of it was forgotten.
    h.keys("u");
    assert_eq!(h.app.status.text, "Undid the move: 2 items put back");
    assert!(h.root.join("one.txt").exists() && h.root.join("two.txt").exists());

    // The same goes for doing it again.
    stopped(&mut h, true);
    assert_eq!(
        h.app.status.text,
        "Stopped before any of the move was redone: it still can be"
    );
    h.keys("U");
    assert!(h.root.join("alpha/one.txt").exists() && h.root.join("alpha/two.txt").exists());
}

/// Run with `cargo test -p dhd -- --ignored --nocapture a_hundred_thousand`
/// to see what a very full folder costs in the window.
#[test]
#[ignore = "timing check, not a correctness test"]
fn a_hundred_thousand_files_in_the_window() {
    const MANY: usize = 100_000;
    let mut h = Harness::new();
    let many = h.root.join("many");
    fs::create_dir(&many).unwrap();
    for n in 0..MANY {
        let name = format!(
            "{}-file {n}.{}",
            (n * 7919) % 1000,
            ["txt", "jpg", "rs"][n % 3]
        );
        fs::write(many.join(name), "x").unwrap();
    }
    h.keys("ctrl+r");
    h.cursor_to("many");

    let timed = |what: &str, h: &mut Harness, keys: &str| {
        let started = std::time::Instant::now();
        h.keys(keys);
        let acted = started.elapsed();
        let started = std::time::Instant::now();
        let _ = h.app.view();
        println!(
            "{what:<32} {acted:>10.1?}, and {:>9.1?} to build what is shown",
            started.elapsed()
        );
    };
    timed("going in", &mut h, "l");
    assert_eq!(h.names().len(), MANY);
    timed("to the last", &mut h, "G");
    timed("to the first", &mut h, "g g");
    timed("a page down", &mut h, "ctrl+d");
    timed("one down", &mut h, "j");
    timed("marking all", &mut h, "ctrl+a");
    assert_eq!(h.app.browser().marked.len(), MANY);
    timed("turning the marks about", &mut h, "v");
    timed("sorting by size", &mut h, ", s");
    timed("sorting by name", &mut h, ", n");
    timed("showing hidden files", &mut h, ".");
    timed("refreshing", &mut h, "ctrl+r");
    timed("opening the search", &mut h, "/");
    let started = std::time::Instant::now();
    h.send(Message::PromptInput("file 99999".to_string()));
    println!(
        "{:<32} {:>10.1?}",
        "searching as a letter is typed",
        started.elapsed()
    );
    h.send(Message::PromptSubmit);
    assert!(h.under_cursor().contains("file 99999."));
    timed("the next match", &mut h, "n");
    timed("out and in again", &mut h, "h l");
}
