//! Application state and the update loop.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dhd_config::keymap::display_sequence;
use dhd_config::{
    Action, Chord, Config, Keymap, KeymapConfig, Lookup, Mode, Pane, PluginCommand, SortScope,
};
use dhd_core::archive;
use dhd_core::bulk::{self, Planned};
use dhd_core::devices::Volume;
use dhd_core::elevated::{self, Request};
use dhd_core::frecency::{self, Frecency};
use dhd_core::fuzzy::Fuzzy;
use dhd_core::goto;
use dhd_core::portable;
use dhd_core::preview;
use dhd_core::remote::{self, Remote};
use dhd_core::undo::{Bin, Undo};
use dhd_core::walk::{self, Walk};
use dhd_core::{Control, Entry, ListOptions, Name, Place, SortKey, ops, search};
use dhd_plugin::{Custom, Effect, Host, Update};
use iced::keyboard::{self, Key, Modifiers};
use iced::widget::operation::{self, AbsoluteOffset, RelativeOffset};
use iced::{Event, Point, Subscription, Task, Theme, event, mouse, window};

use crate::Args;
use crate::browser::{Browser, BrowserId, Focus, History, Listing, Peek, Tab, modified};
use crate::errand::{self, Errand, OUTPUT_ID};
use crate::format::{self, count};
use crate::keys::chord_from;
use crate::pick::{self, Pick};
use crate::picker::{self, Picker, Target};
use crate::previewer::{self, Previews};
use crate::style::Style;

pub const INITIAL_WINDOW: (f32, f32) = (1100.0, 700.0);
pub const PROMPT_ID: &str = "prompt";
pub const BULK_FIND_ID: &str = "bulk-find";
pub const BULK_REPLACE_ID: &str = "bulk-replace";

/// How often the config file and the directories on screen are checked for
/// changes made outside the app.
const WATCH_INTERVAL: Duration = Duration::from_millis(750);
/// How often the programs plugins have running are heard from: often
/// enough for what they say to be read as it comes.
const NEWS_INTERVAL: Duration = Duration::from_millis(80);
/// How often the progress of a running operation is redrawn.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
/// How often the desktop is told how an operation it shows is going.
const OUTSIDE_INTERVAL: Duration = Duration::from_secs(1);
/// The stretch of time an operation's speed is worked out over: long
/// enough to be steady, short enough to follow a change.
const SPEED_WINDOW: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub enum Message {
    Key {
        key: Key,
        modifiers: Modifiers,
        captured: bool,
        /// The key is being held down, and this is it repeating.
        repeat: bool,
    },
    Resized(iced::Size),
    /// The window became the one in front, or stopped being it.
    InFront(bool),
    /// The modifier keys that are down changed.
    Held(Modifiers),
    /// What the desktop's clipboard holds by way of files, read for a
    /// paste: of the files themselves, or with `link` of links to them.
    Clipboard {
        files: Option<crate::clip::Files>,
        link: bool,
        /// The folder that was in front when the paste was asked for.
        dest: PathBuf,
    },
    Watch,
    /// Time to redraw the progress of a running operation.
    Progress,
    /// The stop button of one operation in the panel was pressed.
    StopJob(u64),
    /// The window's close button was pressed.
    CloseRequested,
    Listed(Listing, Result<Vec<Entry>, String>),
    /// The names in a file list's parent folder, for the Miller column.
    Peeked {
        browser: BrowserId,
        path: PathBuf,
        names: Vec<Name>,
    },
    OpDone(OpDone),
    /// What the things properties are shown of hold has been added up, or
    /// the adding was stopped.
    Measured(u64, Option<dhd_core::props::Tally>),
    /// A click on one of the nine permission switches.
    PropsToggle(usize),
    PropsClose,
    Scrolled {
        browser: BrowserId,
        y: f32,
        height: f32,
    },
    RowPressed {
        browser: BrowserId,
        index: usize,
    },
    /// The window's Wayland display and surface, for drag and drop.
    #[cfg_attr(test, allow(dead_code))]
    Native(Option<(usize, usize)>),
    /// The same, for asking the desktop to blur what shows through.
    #[cfg_attr(test, allow(dead_code))]
    Surface(Option<(usize, usize)>),
    /// The mouse has moved far enough with the button down, which went
    /// down at this moment, to be dragging something.
    DragBegin(std::time::Instant),
    /// Files were dropped on the window.
    Dropped(crate::dnd::Event),
    /// A menu was asked for with the mouse.
    MenuOpen(MenuOn),
    /// An item of the menu was chosen.
    MenuPick(usize),
    MenuClose,
    /// An answer, from its dialog, to what becomes of pasted things whose
    /// names are taken; or that the paste is off.
    ClashAnswer(Option<ops::Clash>),
    /// An answer to "run this program?" from its dialog: how to run it, or
    /// not to.
    RunAnswer(Option<RunAs>),
    /// An answer to "do it as administrator?" from its dialog.
    AdminAnswer(bool),
    RowOpened {
        browser: BrowserId,
        index: usize,
    },
    GoTo(PathBuf),
    TabPressed(usize),
    TabClosed(usize),
    PromptInput(String),
    PromptSubmit,
    /// Typing in the bulk rename's "find" and "replace" fields.
    BulkFind(String),
    BulkReplace(String),
    PickerInput(String),
    PickerSubmit,
    /// Choose the picker row with this position among the current matches.
    PickerChoose(usize),
    PickerClose,
    /// The tree under this directory has been collected for the file finder.
    Walked(PathBuf, Arc<Walk>),
    /// The files opened lately have been read, newest first.
    RecentRead(Vec<crate::recent::Seen>),
    /// A search inside the files under a folder has finished.
    Grepped(PathBuf, u64, Arc<dhd_core::grep::Hits>),
    /// A preview has been worked out.
    Previewed(previewer::Key, Arc<previewer::Content>),
    /// Show this in the status bar.
    Said(Status),
    /// The drives were listed again.
    Devices(Result<Vec<Volume>, String>),
    /// A button that stands for a key.
    Run(Action),
    /// A column title was clicked.
    SortBy(dhd_config::Sort),
    /// The header's window controls, and the edges that resize.
    Window(Frame),
    /// Whether the window fills the screen, asked after each resize.
    Maximized(bool),
    /// How much room is left on the filesystem a folder is on.
    FreeSpace(PathBuf, Option<u64>),
    /// A file inside an archive has been unpacked to be opened, or could
    /// not be.
    Fetched {
        name: String,
        fetched: Result<PathBuf, String>,
    },
    /// A folder in a list has been added up: the folder, when it was last
    /// changed as the list had it, and what came of it.
    Sized(PathBuf, Option<SystemTime>, dhd_core::sizes::Outcome),
    /// A picture of a file for the grid was made, or could not be.
    Thumbed {
        path: PathBuf,
        modified: Option<SystemTime>,
        size: dhd_core::thumbs::Size,
        made: Thumbed,
    },
    /// The kind of file "Open with" was asked for, and the applications
    /// that can open it.
    Apps(String, Vec<dhd_core::apps::App>),
    /// The wait before key hints is over, for the prefix with this number.
    HintsDue(u64),
    /// The network locations were listed again.
    Remotes(Vec<Remote>),
    /// The eject button beside a network location; holds its folder.
    RemoteEject(PathBuf),
    Connected {
        address: String,
        result: Result<PathBuf, String>,
    },
    Disconnected {
        name: String,
        result: Result<(), String>,
        /// The panes that left it first, and where they were.
        left: Vec<(BrowserId, PathBuf)>,
    },
    /// A drive was chosen in the sidebar; holds its device.
    VolumePressed(PathBuf),
    /// The eject button beside a drive.
    VolumeEject(PathBuf),
    Mounted {
        name: String,
        device: PathBuf,
        result: Result<PathBuf, String>,
    },
    /// `Ok(true)` when the drive was powered off as well as unmounted.
    Ejected {
        name: String,
        result: Result<bool, String>,
        /// The panes that left the drive first, and where they were.
        left: Vec<(BrowserId, PathBuf)>,
    },
    /// A plugin command finished: what it asked for, or why it failed.
    PluginRan(Result<Vec<Effect>, String>),
    /// Time to hear from the programs plugins have running.
    PluginNews,
    /// Put what one of them has had to say on show.
    ReadErrand(u64),
    /// The stop button of one of them was pressed.
    StopErrand(u64),
    /// The output on show is put away.
    OutputClose,
    /// What the output on show says goes to the clipboard.
    OutputCopy,
    /// One of the keys the plugin gave the output on show, by its place
    /// among them.
    OutputKey(usize),
    /// The output on show was scrolled: whether its end is in sight.
    OutputScrolled(bool),
    /// What the plugins that listen asked for on being told something.
    PluginEvent(Told, Result<Vec<Effect>, String>),
    /// The mouse is over this row, or has left it.
    Hovered(Hover),
    Unhovered(Hover),
}

#[derive(Debug, Clone)]
pub struct Yank {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

/// Renaming several entries from a pattern, with the outcome shown as it is
/// typed.
#[derive(Debug, Clone)]
pub struct BulkRename {
    pub paths: Vec<PathBuf>,
    pub find: String,
    pub replace: String,
    /// The new names, or why the pattern cannot be used.
    pub plan: Result<Vec<Planned>, String>,
    /// The keyboard is in the "replace" field rather than "find".
    pub in_replace: bool,
}

impl BulkRename {
    fn new(paths: Vec<PathBuf>) -> Self {
        Self {
            plan: bulk::plan(&paths, "", ""),
            paths,
            find: String::new(),
            replace: String::new(),
            in_replace: false,
        }
    }

    fn replan(&mut self) {
        self.plan = bulk::plan(&self.paths, &self.find, &self.replace);
    }

    /// How many entries would get a new name, and how many cannot.
    pub fn counts(&self) -> (usize, usize) {
        match &self.plan {
            Ok(plan) => (
                plan.iter()
                    .filter(|item| item.changes() && item.problem.is_none())
                    .count(),
                plan.iter().filter(|item| item.problem.is_some()).count(),
            ),
            Err(_) => (0, 0),
        }
    }
}

/// What the header's window controls ask for.
#[derive(Debug, Clone, Copy)]
pub enum Frame {
    Drag,
    Resize(window::Direction),
    ToggleMaximize,
    Minimize,
    Close,
}

/// The kind of desktop, which decides how much of a frame the window gives
/// itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Desktop {
    /// Windows are tiled and shaped by the compositor (niri, sway, Hyprland).
    Tiling,
    Gnome,
    #[default]
    Other,
}

impl Desktop {
    /// From `XDG_CURRENT_DESKTOP` and whether niri's socket is there.
    pub fn detect(current: &str, niri: bool) -> Self {
        let current = current.to_lowercase();
        let tiling = ["niri", "sway", "hyprland", "river", "i3"];
        if niri || current.split(':').any(|name| tiling.contains(&name)) {
            Desktop::Tiling
        } else if current.split(':').any(|name| name == "gnome") {
            Desktop::Gnome
        } else {
            Desktop::Other
        }
    }
}

/// What comparing the two panes found, for the status bar.
fn compared(found: &dhd_core::compare::Differences) -> String {
    if found.is_none() {
        return "Nothing differs: the same names, sizes and dates in both".to_string();
    }
    let mut said = Vec::new();
    if found.only_first > 0 {
        said.push(format!("{} only here", found.only_first));
    }
    if found.only_second > 0 {
        said.push(format!("{} only there", found.only_second));
    }
    if found.unlike > 0 {
        said.push(format!("{} in both but not alike", found.unlike));
    }
    format!(
        "{}: marked {} here and {} there",
        said.join(", "),
        found.first.len(),
        found.second.len()
    )
}

/// What plugins were told of, as far as it decides whether what they then
/// asked for still applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    /// This folder came to the front.
    Arrived(PathBuf),
    /// The cursor came to rest on this entry.
    Hovered(Option<PathBuf>),
    /// This folder, in front, was read again.
    Read(PathBuf),
    /// Something that has happened and stays happened.
    Happened,
}

/// A row the mouse is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hover {
    /// An entry of a file list, by position.
    Row(BrowserId, usize),
    /// A row of the picker, by position among the matches.
    Pick(usize),
}

#[derive(Debug, Clone)]
pub enum Prompt {
    BulkRename(BulkRename),
    Rename {
        path: PathBuf,
        input: String,
    },
    NewDir {
        input: String,
    },
    NewFile {
        input: String,
    },
    /// A line of text a plugin's command asked for.
    Plugin {
        id: u64,
        title: String,
        input: String,
    },
    /// Naming the file to save, when picking for another program.
    SaveAs {
        input: String,
    },
    /// The name to save under is taken; asks before choosing it anyway.
    ConfirmOverwrite {
        path: PathBuf,
    },
    /// Typing the path of a folder to go to, such as `~/Dev/project`.
    GoTo {
        input: String,
    },
    /// Typing the address of a server, such as `sftp://host/folder`.
    Connect {
        input: String,
    },
    /// Typing the text to search for inside the files under this folder.
    FindInFiles {
        input: String,
    },
    /// Typing what a bookmark is to be called in the sidebar.
    NameBookmark {
        path: PathBuf,
        input: String,
    },
    /// Typing what the names shown must have in them.
    Filter {
        input: String,
    },
    /// Typing a pattern, such as `*.txt`, for the names to mark.
    MarkPattern {
        input: String,
    },
    /// Typing or pasting the SHA-256 that `paths` are to be checked
    /// against, or nothing, to be shown what theirs are.
    Checksum {
        paths: Vec<PathBuf>,
        input: String,
    },
    /// Typing the folder to unpack `archives` into.
    ExtractTo {
        archives: Vec<PathBuf>,
        input: String,
    },
    /// Naming the archive to pack `sources` into.
    Compress {
        sources: Vec<PathBuf>,
        input: String,
    },
    ConfirmDelete {
        paths: Vec<PathBuf>,
    },
    /// Asking what to do with pasted things whose names are taken.
    Clash {
        sources: Vec<PathBuf>,
        dest: PathBuf,
        cut: bool,
        /// The sources that something of the same name is in the way of.
        clashing: Vec<PathBuf>,
    },
    /// Asking whether to remove things from the trash for good, named by
    /// where the trash keeps them: some, or with `everything` all of it.
    ConfirmPurge {
        paths: Vec<PathBuf>,
        everything: bool,
    },
    /// Asking whether to do, as the administrator, what was refused.
    Admin {
        request: Request,
        /// What was said when it was refused.
        why: String,
    },
    /// Asking whether to run the program that was opened, and how.
    Run {
        path: PathBuf,
        runnable: dhd_core::run::Runnable,
    },
    /// Waiting for a letter: to go to the folder that has it (`jump`), or
    /// to give it to the folder being shown.
    Letter {
        jump: bool,
    },
    /// Searching as you type. `origin` is where the cursor was when the
    /// prompt opened, so Escape can put it back.
    Search {
        input: String,
        origin: usize,
    },
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub text: String,
    pub is_error: bool,
}

impl Status {
    pub(crate) fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
        }
    }

    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }
}

/// A file operation to run off the UI thread.
#[derive(Debug)]
enum Op {
    Copy {
        sources: Vec<PathBuf>,
        dest: PathBuf,
        /// What to do where a name is taken.
        clash: ops::Clash,
        /// Copies begun before and left part-made, to be gone on with
        /// where they are: none, but for going on.
        begun: Begun,
    },
    Move {
        sources: Vec<PathBuf>,
        dest: PathBuf,
        clash: ops::Clash,
        begun: Begun,
    },
    /// Makes links to `sources` in `dest`.
    Link {
        sources: Vec<PathBuf>,
        dest: PathBuf,
    },
    Trash(Vec<PathBuf>),
    /// Puts things in the trash back where they were, named by where the
    /// trash keeps them.
    PutBack(Vec<PathBuf>),
    /// Removes things from the trash for good.
    Purge(Vec<PathBuf>),
    Delete(Vec<PathBuf>),
    Rename {
        path: PathBuf,
        name: String,
    },
    BulkRename(Vec<Planned>),
    NewDir {
        parent: PathBuf,
        name: String,
    },
    NewFile {
        parent: PathBuf,
        name: String,
    },
    Extract(Vec<PathBuf>),
    /// Unpacks archives, and bins each one that came out whole.
    ExtractTrash(Vec<PathBuf>),
    /// Copies things from inside an archive into a folder.
    CopyOut {
        sources: Vec<PathBuf>,
        dest: PathBuf,
        clash: ops::Clash,
    },
    ExtractTo {
        archives: Vec<PathBuf>,
        folder: PathBuf,
    },
    Compress {
        sources: Vec<PathBuf>,
        archive: PathBuf,
    },
    /// Takes back an earlier operation, named by `what`; or, for `redo`,
    /// does again one that was taken back.
    Undo {
        what: &'static str,
        step: Undo,
        redo: bool,
    },
    /// Something that was refused, done as the administrator by the
    /// helper that polkit starts.
    AsAdmin(Request),
    /// Works out the SHA-256 of files, and checks them against the one
    /// given, if one is.
    Checksum {
        paths: Vec<PathBuf>,
        against: Option<String>,
    },
}

/// What came of an operation on several things, in a line.
fn said_of(verb: &str, report: &ops::Report) -> String {
    let mut message = match (report.done.len(), report.cancelled) {
        (0, true) => "Stopped before anything was done".to_string(),
        (0, false) if report.failed.is_empty() => "Nothing to do: already here".to_string(),
        (done, true) => format!("{verb} {}, then stopped", count(done, "item")),
        (done, false) => format!("{verb} {}", count(done, "item")),
    };
    // What a folder went without, where it went: the first is said, as
    // the first failure is.
    if let Some((_, error)) = report.left_out.first() {
        message.push_str(&format!(
            ", leaving out {} inside: {error}",
            count(report.left_out.len(), "thing")
        ));
    }
    if let Some((_, error)) = report.failed.first() {
        message.push_str(&format!(", {} failed: {error}", report.failed.len()));
    }
    message
}

/// All that an operation failed on or left out, each with why; nothing
/// where it did all it was asked.
fn account_of(verb: &str, report: &ops::Report) -> Option<Account> {
    let (failed, left) = (report.failed.len(), report.left_out.len());
    if failed + left == 0 {
        return None;
    }
    let home = home_dir();
    let mut text = said_of(verb, report);
    text.push('\n');
    let mut list = |heading: String, items: &[(PathBuf, dhd_core::Error)]| {
        if items.is_empty() {
            return;
        }
        text.push_str(&format!("\n{heading}\n"));
        for (path, error) in items {
            let path = format::tilde(path, home.as_deref());
            text.push_str(&format!("  {path}\n      {error}\n"));
        }
    };
    list(format!("Failed ({failed}):"), &report.failed);
    list(
        format!("Left out, where the rest of the folder was done ({left}):"),
        &report.left_out,
    );
    if !report.begun.is_empty() {
        text.push_str(&format!(
            "\nLeft part-made, to be looked at ({}):\n",
            report.begun.len()
        ));
        for (_, part) in &report.begun {
            text.push_str(&format!("  {}\n", format::tilde(part, home.as_deref())));
        }
    }
    let note = match (failed, left) {
        (failed, 0) => format!("{failed} failed"),
        (0, left) => format!("{left} left out"),
        (failed, left) => format!("{failed} failed, {left} left out"),
    };
    Some(Account {
        title: format!("{verb}, but not all of it"),
        note,
        text,
        failed: failed > 0,
        show: false,
    })
}

/// Sources and where the copy of each was begun.
type Begun = Vec<(PathBuf, PathBuf)>;

/// What of a copy or a move was refused for want of permission, as the
/// administrator would be asked to do it: the sources to begin on, and
/// those whose copy was begun and left part-made, to be gone on with
/// where they are.
fn refused_of(report: &ops::Report) -> Option<(Vec<PathBuf>, Begun)> {
    again_of(report, elevated::is_denied)
}

/// What of a copy or a move failed for a reason that may pass: no room
/// left, the drive pulled out, the server gone quiet. Not what was refused
/// for want of permission, which is the administrator's, nor what can
/// never be (a link on a drive with none, a name that is taken).
fn unfinished_of(report: &ops::Report) -> Option<(Vec<PathBuf>, Begun)> {
    again_of(report, |error| {
        matches!(error, dhd_core::Error::Io { .. }) && !elevated::is_denied(error)
    })
}

/// A going-on that was stopped: what it had still to go on with, it has
/// still. Nothing of `sources` was come to, since what was begun is gone
/// on with first.
fn stopped_of(report: &ops::Report, sources: &[PathBuf]) -> Option<(Vec<PathBuf>, Begun)> {
    (report.cancelled && report.failed.is_empty() && !report.begun.is_empty())
        .then(|| (sources.to_vec(), report.begun.clone()))
}

/// What failed in such a way, as what would be tried again: the sources
/// to begin on, and those whose copy was begun and left part-made, to be
/// gone on with where they are.
fn again_of(
    report: &ops::Report,
    such: impl Fn(&dhd_core::Error) -> bool,
) -> Option<(Vec<PathBuf>, Begun)> {
    let failed: Vec<&PathBuf> = report
        .failed
        .iter()
        .filter(|(_, error)| such(error))
        .map(|(path, _)| path)
        .collect();
    let begun: Begun = report
        .begun
        .iter()
        .filter(|(source, _)| failed.contains(&source))
        .cloned()
        .collect();
    let sources: Vec<PathBuf> = failed
        .into_iter()
        .filter(|source| !begun.iter().any(|(begun, _)| begun == *source))
        .cloned()
        .collect();
    (!sources.is_empty() || !begun.is_empty()).then_some((sources, begun))
}

/// The sources of an operation that failed for want of permission.
fn denied(report: &ops::Report) -> Vec<PathBuf> {
    report
        .failed
        .iter()
        .filter(|(_, error)| elevated::is_denied(error))
        .map(|(path, _)| path.clone())
        .collect()
}

/// What a request does, said to whoever is asked to allow it.
pub(crate) fn describe(request: &Request) -> String {
    let home = home_dir();
    let place = |path: &Path| format::tilde(path, home.as_deref());
    let things = |paths: &[PathBuf]| match paths {
        [one] => place(one),
        many => count(many.len(), "item"),
    };
    // What is to be begun, and what is to be gone on with.
    let all = |sources: &[PathBuf], begun: &[(PathBuf, PathBuf)]| -> Vec<PathBuf> {
        sources
            .iter()
            .chain(begun.iter().map(|(source, _)| source))
            .cloned()
            .collect()
    };
    // Said first: the end of a long line is the part that gets cut off.
    let replacing = |clash: &ops::Clash| match clash {
        ops::Clash::Replace | ops::Clash::ReplaceUnlike => " and replace:",
        _ => "",
    };
    match request {
        Request::Copy {
            sources,
            dest,
            clash,
            begun,
        } => format!(
            "Copy{} {} into {}",
            replacing(clash),
            things(&all(sources, begun)),
            place(dest)
        ),
        Request::Move {
            sources,
            dest,
            clash,
            begun,
        } => format!(
            "Move{} {} into {}",
            replacing(clash),
            things(&all(sources, begun)),
            place(dest)
        ),
        Request::MoveBack(pairs) => match pairs.as_slice() {
            [(now, before)] => format!("Put {} back as {}", place(now), place(before)),
            many => format!("Put {} back where they were", count(many.len(), "item")),
        },
        Request::Delete(paths) => format!("Delete {} for good", things(paths)),
        Request::Rename { path, name } => format!("Rename {} to {name}", place(path)),
        Request::Create {
            parent,
            name,
            folder,
        } => format!(
            "Make the {} {name} in {}",
            if *folder { "folder" } else { "file" },
            place(parent)
        ),
    }
}

/// An operation to list as running, which is not: see [`App::pretend_job`].
pub(crate) struct PretendJob {
    pub verb: &'static str,
    /// How many things it is over, and how many of them are done.
    pub total: usize,
    pub items_done: usize,
    /// Bytes done, bytes in all, and bytes a second; for a copy.
    pub bytes: Option<(u64, u64, u64)>,
    /// The name of what it is on now.
    pub doing: &'static str,
    pub dest: Option<PathBuf>,
}

/// An operation that is running in the background.
#[derive(Debug)]
pub struct Job {
    pub(crate) id: u64,
    /// What it is doing, as in "Copying".
    pub verb: &'static str,
    /// How many paths it was given.
    pub total: usize,
    pub control: Arc<Control>,
    /// When it began: one that ran long is worth a notification.
    started: std::time::Instant,
    /// What it may change the size of.
    touches: Touched,
    /// The folder things are going to, for those that go somewhere.
    dest: Option<PathBuf>,
    /// How many bytes had been written at moments lately, oldest first:
    /// what its speed is worked out from.
    samples: std::collections::VecDeque<(std::time::Instant, u64)>,
    /// When the desktop was last told how it is going, once it has been:
    /// from then on the desktop shows it too.
    told: Option<std::time::Instant>,
}

/// Bytes a second over the moments noted, once they span long enough to
/// say.
fn rate(samples: &std::collections::VecDeque<(std::time::Instant, u64)>) -> Option<u64> {
    let (first, last) = (samples.front()?, samples.back()?);
    let time = last.0.duration_since(first.0).as_secs_f64();
    (time >= 1.0 && last.1 > first.1).then(|| ((last.1 - first.1) as f64 / time) as u64)
}

impl Job {
    /// Notes how far it has got by now.
    fn sample(&mut self, now: std::time::Instant) {
        self.samples.push_back((now, self.control.bytes_done()));
        while self.samples.len() > 2
            && now.duration_since(self.samples[0].0) > SPEED_WINDOW
            && now.duration_since(self.samples[1].0) >= Duration::from_secs(1)
        {
            self.samples.pop_front();
        }
    }

    /// How far along it is, from nought to one: by what has been written
    /// where the whole is known, else by how many of its items are done.
    /// Nothing can be said of one item of unknown size.
    pub(crate) fn fraction(&self) -> Option<f32> {
        if let Some(total) = self.control.bytes_total() {
            return Some((self.control.bytes_done() as f64 / total as f64).min(1.0) as f32);
        }
        (self.total > 1).then(|| (self.control.items_done() as f32 / self.total as f32).min(1.0))
    }

    /// Bytes a second, lately.
    pub(crate) fn speed(&self) -> Option<u64> {
        rate(&self.samples)
    }

    /// How many seconds it has left at the speed it is going.
    fn seconds_left(&self) -> Option<u64> {
        let total = self.control.bytes_total()?;
        let speed = self.speed().filter(|speed| *speed > 0)?;
        Some(
            total
                .saturating_sub(self.control.bytes_done())
                .div_ceil(speed),
        )
    }

    /// Which of its items it is on and where they are going: "3 of 12 to
    /// Backup".
    fn count_and_dest(&self) -> String {
        let mut words = Vec::new();
        if self.total > 1 {
            let current = (self.control.items_done() + 1).min(self.total);
            words.push(format!("{current} of {}", self.total));
        }
        if let Some(dest) = &self.dest {
            let name = dest.file_name().map_or_else(
                || dest.to_string_lossy().into_owned(),
                |name| name.to_string_lossy().into_owned(),
            );
            words.push(format!("to {name}"));
        }
        words.join(" ")
    }

    /// What it is doing, in a line: "Copying 3 of 12 to Backup".
    pub(crate) fn title(&self) -> String {
        if self.control.is_cancelled() {
            return "Stopping…".to_string();
        }
        let rest = self.count_and_dest();
        let title = if rest.is_empty() {
            self.verb.to_string()
        } else {
            format!("{} {rest}", self.verb)
        };
        if self.control.is_paused() {
            format!("{title}, paused")
        } else {
            title
        }
    }

    /// How much is done, how fast, and how long is left, as far as each
    /// is known: "2.1 GiB of 3.9 GiB  ·  84.0 MiB/s  ·  21 s left".
    pub(crate) fn figures(&self) -> String {
        let mut figures = Vec::new();
        let done = self.control.bytes_done();
        match self.control.bytes_total() {
            Some(total) => figures.push(format!(
                "{} of {}",
                format::size(done.min(total)),
                format::size(total)
            )),
            None if done > 0 => figures.push(format::size(done)),
            None => {}
        }
        // Paused, it has no speed, and how long is left is up to you.
        if self.control.is_paused() {
            return figures.join("  ·  ");
        }
        if let Some(speed) = self.speed() {
            figures.push(format!("{}/s", format::size(speed)));
        }
        if let Some(left) = self.seconds_left() {
            figures.push(format!("{} left", format::duration(left)));
        }
        figures.join("  ·  ")
    }

    /// Where the moving piece of a bar is, from nought to one and back,
    /// for an operation of which no share can be shown.
    pub(crate) fn phase(&self) -> f32 {
        // Paused, nothing moves.
        if self.control.is_paused() {
            return 0.5;
        }
        let turn = self.started.elapsed().as_secs_f32() / 1.2 % 2.0;
        if turn < 1.0 { turn } else { 2.0 - turn }
    }

    /// How it is going, as the desktop is told it.
    fn line(&self) -> String {
        let mut info = vec![self.count_and_dest(), self.figures()];
        info.retain(|words| !words.is_empty());
        let info = info.join("  ·  ");
        crate::outside::job_line(&crate::outside::Figures {
            id: self.id,
            fraction: self.fraction(),
            bytes_done: self.control.bytes_done(),
            bytes_total: self.control.bytes_total(),
            speed: self.speed(),
            items_done: self.control.items_done(),
            items_total: self.total,
            elapsed: self.started.elapsed(),
            verb: self.verb,
            info: &info,
            dest: self.dest.as_deref(),
        })
    }
}

/// What an operation may add to or take from.
#[derive(Debug, Clone)]
pub(crate) enum Touched {
    /// These, and so every folder they are in.
    Paths(Vec<PathBuf>),
    /// There is no telling from here.
    Anything,
}

/// What came of making a picture of a file for the grid.
#[derive(Debug, Clone)]
pub enum Thumbed {
    Picture(preview::Picture),
    /// The file has no picture to show.
    Nothing,
    /// The file is somewhere slow, where pictures are not made.
    Slow,
}

/// The picture of a file in the grid.
#[derive(Debug, Clone)]
pub(crate) struct Thumb {
    /// Nothing for a file with no picture to show: it gets its icon.
    pub(crate) handle: Option<iced::widget::image::Handle>,
    /// When the file was last changed, as the list said when this was
    /// made, and how big it was made: another date or size means making
    /// it again.
    modified: Option<SystemTime>,
    size: dhd_core::thumbs::Size,
}

/// How many pictures for the grid are made at a time.
const THUMBS_AT_ONCE: usize = 3;

/// What a folder in a list holds, as last added up.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FolderSize {
    /// Nothing where the folder could not be looked into.
    pub(crate) bytes: Option<u64>,
    /// When the folder was last changed, as the list said then: a later
    /// date means it is worth adding up again.
    modified: Option<SystemTime>,
    /// Something done since may have changed it. What is known is shown
    /// until it has been added up again.
    stale: bool,
}

/// The result of an [`Op`], reduced to what the UI needs.
#[derive(Debug, Clone)]
pub struct OpDone {
    /// The [`Job`] this ends.
    job: u64,
    message: String,
    is_error: bool,
    /// Entry to put the cursor on after the refresh.
    focus: Option<PathBuf>,
    /// The yank buffer was a cut and every source has been moved.
    consumed_cut: bool,
    /// What was moved, when it was: so that only a cut of these very
    /// things is forgotten, here and on the desktop's clipboard.
    cut_sources: Vec<PathBuf>,
    /// How to take it back, and what to call it: "copy", "rename".
    undo: Option<(&'static str, Undo)>,
    /// Whether it was something new, or an undo or a redo of something.
    turn: Turn,
    /// What of it was refused for want of permission, as something the
    /// administrator could do: it is offered.
    refused: Option<Request>,
    /// For an undo or a redo that was stopped: the part it did not get to,
    /// which goes back on the list the step came off. Boxed, being rare
    /// and as large as all the rest of this.
    rest: Option<Box<(&'static str, Undo)>>,
    /// All that it failed on or left out, where there was anything: the
    /// status bar has room for the first only. Boxed, being rare.
    account: Option<Box<Account>>,
    /// What of a copy or a move failed for a reason that may pass (no
    /// room, the drive gone), as what would go on with it.
    unfinished: Option<Box<Request>>,
}

/// All that an operation failed on or left out, to be read at leisure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Account {
    /// What it was, as "Copied, but not all of it".
    title: String,
    /// How much went wrong, as "2 failed, 5 left out".
    note: String,
    text: String,
    failed: bool,
    /// Put on show as soon as it is there: it is what was asked for.
    show: bool,
}

/// What came of working out checksums: what the status bar says, whether
/// that is bad news, and all of it to be read.
fn summed(sums: &dhd_core::checksum::Sums, against: Option<&str>) -> (String, bool, Account) {
    let home = home_dir();
    let name = |path: &Path| bookmark_name(path);
    let mut text = String::new();
    for (path, sum) in &sums.done {
        // As `sha256sum` writes it, so that it can be kept and checked.
        text.push_str(&format!("{sum}  {}\n", name(path)));
    }
    if !sums.failed.is_empty() {
        text.push_str(&format!("\nCould not be read ({}):\n", sums.failed.len()));
        for (path, error) in &sums.failed {
            text.push_str(&format!(
                "  {}\n      {error}\n",
                format::tilde(path, home.as_deref())
            ));
        }
    }
    let count = |n: usize| {
        if n == 1 {
            "1 file".to_string()
        } else {
            format!("{n} files")
        }
    };
    let (said, bad) = match (against, sums.done.as_slice(), sums.failed.first()) {
        _ if sums.cancelled => (
            "Stopped before the checksums were worked out".to_string(),
            true,
        ),
        (_, [], Some((_, error))) => (format!("No checksum: {error}"), true),
        (_, [], None) => ("Nothing to work a checksum out of".to_string(), true),
        (Some(wanted), done, _) => {
            let matching: Vec<&Path> = done
                .iter()
                .filter(|(_, sum)| sum == wanted)
                .map(|(path, _)| path.as_path())
                .collect();
            match (matching.as_slice(), done.len()) {
                ([], 1) => (
                    format!(
                        "{} does NOT match the checksum: its SHA-256 is {}",
                        name(&done[0].0),
                        done[0].1
                    ),
                    true,
                ),
                ([], all) => (
                    format!("None of the {} matches the checksum", count(all)),
                    true,
                ),
                ([one], 1) => (format!("{} matches the checksum", name(one)), false),
                ([one], 2) => (
                    format!("{} matches the checksum; the other does not", name(one)),
                    false,
                ),
                ([one], all) => (
                    format!(
                        "{} matches the checksum; the other {} do not",
                        name(one),
                        all - 1
                    ),
                    false,
                ),
                (some, all) if some.len() == all => {
                    (format!("All {all} files match the checksum"), false)
                }
                (some, all) => (
                    format!("{} of the {all} files match the checksum", some.len()),
                    false,
                ),
            }
        }
        (None, [(path, sum)], _) => (format!("SHA-256 of {}: {sum}", name(path)), false),
        (None, done, _) => (
            format!("SHA-256 of {} worked out", count(done.len())),
            false,
        ),
    };
    let mut note = count(sums.done.len());
    if !sums.failed.is_empty() {
        note.push_str(&format!(", {} not read", sums.failed.len()));
    }
    if let Some(wanted) = against {
        text = format!("Checked against:\n{wanted}\n\n{said}\n\n{text}");
    }
    let account = Account {
        title: "SHA-256".to_string(),
        note,
        text,
        failed: bad,
        // Asked only whether it matches, the answer is in the status bar.
        show: against.is_none() && !sums.done.is_empty(),
    };
    (said, bad || !sums.failed.is_empty(), account)
}

/// What an operation was, which decides where its way back is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    /// Something new: it can be undone, and nothing is left to redo.
    Fresh,
    /// An undo: what it did can be redone.
    Undone,
    /// A redo: what it did can be undone again.
    Redone,
}

impl OpDone {
    /// Says what became of the things whose names were taken.
    fn with_clashes(mut self, clash: ops::Clash, replaced: usize, left: usize) -> Self {
        if replaced > 0 {
            self.message.push_str(&format!(
                ", {} replaced and now in the trash",
                count(replaced, "item")
            ));
        }
        if clash == ops::Clash::Skip && left > 0 {
            let as_was = if left == 1 { "it was" } else { "they were" };
            if self.message.starts_with("Nothing to do") {
                self.message =
                    format!("{} already there and left as {as_was}", count(left, "item"));
            } else {
                self.message.push_str(&format!(
                    ", {} already there and left as {as_was}",
                    count(left, "item")
                ));
            }
        }
        self
    }

    /// Notes what of the operation was refused for want of permission.
    fn refusing(mut self, refused: Option<Request>) -> Self {
        self.refused = refused;
        self
    }

    /// Notes what of the operation could be gone on with.
    fn unfinished(mut self, unfinished: Option<Request>) -> Self {
        self.unfinished = unfinished.map(Box::new);
        self
    }

    /// Notes how the operation can be taken back, if it did anything.
    fn undoable(mut self, what: &'static str, undo: Option<Undo>) -> Self {
        self.undo = undo
            .filter(|undo| !undo.is_empty())
            .map(|undo| (what, undo));
        self
    }
}

impl Op {
    /// What the operation is doing, for the progress display.
    fn verb(&self) -> &'static str {
        match self {
            Op::Copy { .. } | Op::CopyOut { .. } => "Copying",
            Op::Move { .. } => "Moving",
            Op::Link { .. } => "Linking",
            Op::Trash(_) => "Trashing",
            Op::PutBack(_) => "Putting back",
            Op::Delete(_) | Op::Purge(_) => "Deleting",
            Op::Rename { .. } | Op::BulkRename(_) => "Renaming",
            Op::NewDir { .. } | Op::NewFile { .. } => "Creating",
            Op::AsAdmin(Request::Copy { .. }) => "Copying",
            Op::AsAdmin(Request::Move { .. }) => "Moving",
            Op::AsAdmin(Request::Delete(_)) => "Deleting",
            Op::AsAdmin(Request::Rename { .. }) => "Renaming",
            Op::AsAdmin(Request::Create { .. }) => "Creating",
            Op::AsAdmin(Request::MoveBack(_)) => "Putting back",
            Op::Extract(_) | Op::ExtractTrash(_) | Op::ExtractTo { .. } => "Extracting",
            Op::Compress { .. } => "Compressing",
            Op::Undo { redo: false, .. } => "Undoing",
            Op::Undo { redo: true, .. } => "Redoing",
            Op::Checksum { .. } => "Checking",
        }
    }

    /// The folder things are going to, for what goes somewhere.
    fn target(&self) -> Option<&Path> {
        match self {
            Op::Copy { dest, .. }
            | Op::Move { dest, .. }
            | Op::Link { dest, .. }
            | Op::CopyOut { dest, .. }
            | Op::AsAdmin(Request::Copy { dest, .. })
            | Op::AsAdmin(Request::Move { dest, .. }) => Some(dest),
            Op::ExtractTo { folder, .. } => Some(folder),
            _ => None,
        }
    }

    /// What it may change the size of.
    fn touches(&self) -> Touched {
        Touched::Paths(match self {
            Op::Copy { sources, dest, .. }
            | Op::Move { sources, dest, .. }
            | Op::Link { sources, dest } => sources
                .iter()
                .chain(std::iter::once(dest))
                .cloned()
                .collect(),
            Op::CopyOut { dest, .. } => vec![dest.clone()],
            Op::Trash(paths)
            | Op::Delete(paths)
            | Op::Extract(paths)
            | Op::ExtractTrash(paths)
            | Op::Purge(paths) => paths.clone(),
            Op::ExtractTo { folder, .. } => vec![folder.clone()],
            Op::Compress { archive, .. } => vec![archive.clone()],
            Op::NewDir { parent, .. } | Op::NewFile { parent, .. } => vec![parent.clone()],
            // Names change, sizes do not; and reading changes nothing.
            Op::Rename { .. } | Op::BulkRename(_) | Op::Checksum { .. } => Vec::new(),
            Op::AsAdmin(Request::Copy { sources, dest, .. })
            | Op::AsAdmin(Request::Move { sources, dest, .. }) => sources
                .iter()
                .chain(std::iter::once(dest))
                .cloned()
                .collect(),
            Op::AsAdmin(Request::Delete(paths)) => paths.clone(),
            Op::AsAdmin(Request::Create { parent, .. }) => vec![parent.clone()],
            Op::AsAdmin(Request::Rename { .. }) => Vec::new(),
            Op::AsAdmin(Request::MoveBack(_)) => return Touched::Anything,
            // Where things go back to is known only to the bin.
            Op::PutBack(_) | Op::Undo { .. } => return Touched::Anything,
        })
    }

    /// How many paths it works through.
    fn total(&self) -> usize {
        match self {
            Op::Copy { sources, begun, .. } | Op::Move { sources, begun, .. } => {
                sources.len() + begun.len()
            }
            Op::Link { sources, .. } | Op::CopyOut { sources, .. } => sources.len(),
            Op::Trash(paths)
            | Op::Delete(paths)
            | Op::Extract(paths)
            | Op::ExtractTrash(paths)
            | Op::PutBack(paths)
            | Op::Purge(paths) => paths.len(),
            Op::ExtractTo { archives, .. } => archives.len(),
            Op::BulkRename(plan) => plan
                .iter()
                .filter(|item| item.changes() && item.problem.is_none())
                .count(),
            Op::Rename { .. } | Op::NewDir { .. } | Op::NewFile { .. } | Op::Compress { .. } => 1,
            Op::Undo { step, .. } => step.len(),
            Op::AsAdmin(request) => request.total(),
            Op::Checksum { paths, .. } => paths.len(),
        }
    }

    fn run(self, control: &Control, bin: &dyn Bin) -> OpDone {
        let batch = |verb: &str, report: ops::Report, is_cut: bool| {
            OpDone {
                job: 0,
                message: said_of(verb, &report),
                account: account_of(verb, &report).map(Box::new),
                unfinished: None,
                // What was left out is no failure of the copy, but it is
                // not to be missed either.
                is_error: !report.is_clean() || !report.left_out.is_empty(),
                focus: report.done.first().filter(|p| p.exists()).cloned(),
                consumed_cut: is_cut && report.is_clean() && !report.cancelled,
                cut_sources: Vec::new(),
                undo: None,
                turn: Turn::Fresh,
                refused: None,
                rest: None,
            }
        };
        let single = |result: dhd_core::Result<PathBuf>, verb: &str| match result {
            Ok(path) => OpDone {
                job: 0,
                message: format!(
                    "{verb} {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                is_error: false,
                focus: Some(path),
                consumed_cut: false,
                cut_sources: Vec::new(),
                undo: None,
                turn: Turn::Fresh,
                refused: None,
                rest: None,
                account: None,
                unfinished: None,
            },
            Err(error) => OpDone {
                job: 0,
                message: error.to_string(),
                is_error: true,
                focus: None,
                consumed_cut: false,
                cut_sources: Vec::new(),
                undo: None,
                turn: Turn::Fresh,
                refused: None,
                rest: None,
                account: None,
                unfinished: None,
            },
        };
        // What a single thing made is taken back by binning it.
        let made = |result: &dhd_core::Result<PathBuf>| {
            result
                .as_ref()
                .ok()
                .map(|path| Undo::Discard(vec![path.clone()]))
        };

        // A name, or a path of names: the folders on the way are made too.
        let create =
            |parent: &Path, name: &str, folder: bool| match ops::create(parent, name, folder) {
                Ok(created) => {
                    let shown = created.path.strip_prefix(parent).unwrap_or(&created.path);
                    let folder = created.path.is_dir();
                    OpDone {
                        job: 0,
                        message: format!(
                            "Created {}{}",
                            shown.display(),
                            if folder && shown.components().count() > 1 {
                                "/"
                            } else {
                                ""
                            }
                        ),
                        is_error: false,
                        // The part of it that is listed here.
                        focus: shown
                            .components()
                            .next()
                            .map(|first| parent.join(first.as_os_str())),
                        consumed_cut: false,
                        cut_sources: Vec::new(),
                        undo: None,
                        turn: Turn::Fresh,
                        refused: None,
                        rest: None,
                        account: None,
                        unfinished: None,
                    }
                    .undoable(
                        if folder { "new folder" } else { "new file" },
                        Some(Undo::Discard(vec![created.top])),
                    )
                }
                Err(error) => {
                    let refused = elevated::is_denied(&error).then(|| Request::Create {
                        parent: parent.to_path_buf(),
                        name: name.to_string(),
                        folder,
                    });
                    single(Err(error), "Created").refusing(refused)
                }
            };

        match self {
            Op::Copy {
                sources,
                dest,
                clash,
                begun,
            } => {
                // What was begun before is gone on with where it is, and
                // the rest is copied as for the first time.
                let mut report = ops::finish_copies(&begun, control);
                if !report.cancelled && !sources.is_empty() {
                    report.absorb(ops::copy_into_with(&sources, &dest, clash, bin, control));
                }
                // Only what the copy made: a folder it was merged into
                // was there before and stays.
                let undo = Undo::Discard(report.made.clone());
                let (replaced, left) = (report.replaced.len(), report.skipped.len());
                // Tried again, what it replaced already it leaves be.
                let request = |(sources, begun)| Request::Copy {
                    sources,
                    dest: dest.clone(),
                    clash: clash.going_on(),
                    begun,
                };
                let refused = refused_of(&report).map(request);
                let unfinished = unfinished_of(&report)
                    .or_else(|| stopped_of(&report, &sources))
                    .map(request);
                batch("Copied", report, false)
                    .with_clashes(clash, replaced, left)
                    .undoable("copy", Some(undo))
                    .refusing(refused)
                    .unfinished(unfinished)
            }
            Op::Move {
                mut sources,
                dest,
                clash,
                begun,
            } => {
                let mut report = ops::finish_moves(&begun, control);
                if !report.cancelled && !sources.is_empty() {
                    report.absorb(ops::move_into_with(&sources, &dest, clash, bin, control));
                }
                let undo = Undo::of_moves(&report);
                let (replaced, left) = (report.replaced.len(), report.skipped.len());
                let request = |(sources, begun)| Request::Move {
                    sources,
                    dest: dest.clone(),
                    clash: clash.going_on(),
                    begun,
                };
                let refused = refused_of(&report).map(request);
                let unfinished = unfinished_of(&report)
                    .or_else(|| stopped_of(&report, &sources))
                    .map(request);
                let mut done = batch("Moved", report, true)
                    .with_clashes(clash, replaced, left)
                    .undoable("move", undo)
                    .refusing(refused)
                    .unfinished(unfinished);
                if done.consumed_cut {
                    sources.extend(begun.into_iter().map(|(source, _)| source));
                    done.cut_sources = sources;
                }
                done
            }
            Op::CopyOut {
                sources,
                dest,
                clash,
            } => {
                let report = dhd_core::inside::copy_out(&sources, &dest, clash, bin, control);
                let undo = Undo::Discard(report.made.clone());
                let (replaced, left) = (report.replaced.len(), report.skipped.len());
                batch("Copied", report, false)
                    .with_clashes(clash, replaced, left)
                    .undoable("copy", Some(undo))
            }
            Op::Checksum { paths, against } => {
                let sums = dhd_core::checksum::of(&paths, control);
                let (message, is_error, account) = summed(&sums, against.as_deref());
                OpDone {
                    job: 0,
                    message,
                    is_error,
                    focus: None,
                    consumed_cut: false,
                    cut_sources: Vec::new(),
                    undo: None,
                    turn: Turn::Fresh,
                    refused: None,
                    rest: None,
                    account: (!sums.cancelled).then(|| Box::new(account)),
                    unfinished: None,
                }
            }
            Op::Link { sources, dest } => {
                let report = ops::link_into(&sources, &dest, control);
                let undo = Undo::Discard(report.made.clone());
                batch("Linked", report, false).undoable("linking", Some(undo))
            }
            Op::PutBack(kept) => {
                let report = dhd_core::undo::put_back(&kept, bin, control);
                let undo = Undo::Discard(report.done.clone());
                batch("Put back", report, false).undoable("putting back", Some(undo))
            }
            // Gone for good: there is nothing to take back.
            Op::Purge(kept) => batch("Deleted", dhd_core::undo::purge(&kept, bin, control), false),
            Op::Trash(paths) => {
                let report = ops::trash(&paths, bin, control);
                let undo = Undo::Restore(report.done.clone());
                batch("Trashed", report, false).undoable("trash", Some(undo))
            }
            // Gone for good: there is nothing to take back.
            Op::Delete(paths) => {
                let report = ops::delete(&paths, control);
                let refused = Some(denied(&report))
                    .filter(|paths| !paths.is_empty())
                    .map(Request::Delete);
                batch("Deleted", report, false).refusing(refused)
            }
            Op::Rename { path, name } => {
                let renamed = ops::rename(&path, &name);
                let undo = renamed
                    .as_ref()
                    .ok()
                    .filter(|now| **now != path)
                    .map(|now| Undo::MoveBack(vec![(now.clone(), path.clone())]));
                let refused = renamed
                    .as_ref()
                    .err()
                    .filter(|error| elevated::is_denied(error))
                    .map(|_| Request::Rename {
                        path: path.clone(),
                        name: name.clone(),
                    });
                single(renamed, "Renamed to")
                    .undoable("rename", undo)
                    .refusing(refused)
            }
            Op::AsAdmin(request) => {
                let report = as_administrator(&request, control);
                let (verb, is_cut) = match &request {
                    Request::Copy { .. } => ("Copied", false),
                    Request::Move { .. } => ("Moved", true),
                    Request::Delete(_) => ("Deleted", false),
                    Request::Rename { .. } => ("Renamed", false),
                    Request::Create { .. } => ("Created", false),
                    Request::MoveBack(_) => ("Put back", false),
                };
                // Taking it back is the administrator's to do as well: what
                // was made is deleted, what was moved goes back. What was
                // deleted, or replaced, is gone.
                let undo = match &request {
                    Request::Copy { .. } => {
                        Some(("copy", Undo::AsAdmin(Request::Delete(report.made.clone()))))
                    }
                    Request::Create { .. } => Some((
                        "creating",
                        Undo::AsAdmin(Request::Delete(report.made.clone())),
                    )),
                    Request::Move { .. } | Request::Rename { .. } | Request::MoveBack(_) => {
                        let what = match &request {
                            Request::Rename { .. } => "rename",
                            _ => "move",
                        };
                        match Undo::of_moves(&report) {
                            Some(Undo::MoveBack(pairs)) => {
                                Some((what, Undo::AsAdmin(Request::MoveBack(pairs))))
                            }
                            _ => None,
                        }
                    }
                    Request::Delete(_) => None,
                };
                let clean = report.is_clean() && !report.cancelled;
                let did = !report.done.is_empty();
                let left = report.skipped.len();
                let replaced = report.replaced.len();
                let mut done = batch(verb, report, is_cut);
                if let Some((what, undo)) = undo {
                    done = done.undoable(what, Some(undo));
                }
                if replaced > 0 {
                    done.message.push_str(&format!(
                        ", {} replaced and gone for good",
                        count(replaced, "item")
                    ));
                }
                if did {
                    done.message.push_str(if clean {
                        ", as administrator"
                    } else {
                        " (as administrator)"
                    });
                }
                if left > 0 {
                    done.message
                        .push_str(&format!(", {} already there", count(left, "item")));
                }
                if let (
                    true,
                    Request::Move {
                        mut sources, begun, ..
                    },
                ) = (done.consumed_cut, request)
                {
                    sources.extend(begun.into_iter().map(|(source, _)| source));
                    done.cut_sources = sources;
                }
                done
            }
            Op::BulkRename(plan) => {
                let report = bulk::apply(&plan, control);
                let undo = Undo::of_moves(&report);
                batch("Renamed", report, false).undoable("rename", undo)
            }
            Op::NewDir { parent, name } => create(&parent, &name, true),
            Op::NewFile { parent, name } => create(&parent, &name, false),
            Op::Extract(archives) => {
                let report = archive::extract_all(&archives, control);
                let undo = Undo::Discard(report.done.clone());
                batch("Extracted", report, false).undoable("extraction", Some(undo))
            }
            Op::ExtractTrash(archives) => {
                let (report, binned) = archive::extract_and_bin(&archives, bin, control);
                let undo = Undo::Swap {
                    discard: report.done.clone(),
                    restore: binned.clone(),
                };
                let mut done = batch("Extracted", report, false).undoable("extraction", Some(undo));
                match binned.as_slice() {
                    [] => {}
                    [one] => done.message.push_str(&format!(
                        "; {} is in the trash",
                        one.file_name().unwrap_or_default().to_string_lossy()
                    )),
                    several => done.message.push_str(&format!(
                        "; the {} are in the trash",
                        count(several.len(), "archive")
                    )),
                }
                done
            }
            // Not taken back: the folder may have held other things before,
            // and binning it would take those too.
            Op::ExtractTo { archives, folder } => {
                let report = archive::extract_to(&archives, &folder, control);
                let left_out = report.skipped.len();
                let mut done = batch("Extracted", report, false);
                if left_out > 0 {
                    // Nothing is replaced; say what that meant.
                    done.message.push_str(&format!(
                        ", {} already there and left as {}",
                        count(left_out, "item"),
                        if left_out == 1 { "it was" } else { "they were" }
                    ));
                    done.is_error = true;
                }
                done
            }
            Op::Compress { sources, archive } => {
                let created = archive::create(&sources, &archive, control);
                let undo = made(&created);
                single(created, "Created").undoable("archive", undo)
            }
            Op::Undo { what, step, redo } => {
                let how = match (&step, redo) {
                    (Undo::AsAdmin(Request::MoveBack(_)), false) => "put back, as administrator",
                    (Undo::AsAdmin(Request::MoveBack(_)), true) => "moved again, as administrator",
                    (Undo::AsAdmin(_), _) => "deleted for good, as administrator",
                    (Undo::Discard(_), _) => "moved to the trash",
                    (Undo::MoveBack(_), false) => "put back",
                    (Undo::MoveBack(_), true) => "moved again",
                    (Undo::Restore(_), false) => "restored from the trash",
                    (Undo::Restore(_), true) => "brought back",
                    (Undo::Swap { .. }, _) => "put as they were",
                };
                let (did, to) = if redo {
                    ("Redid", "redo")
                } else {
                    ("Undid", "undo")
                };
                // What the administrator did, the administrator takes back:
                // the desktop asks for the password again.
                let report = match &step {
                    Undo::AsAdmin(request) => as_administrator(request, control),
                    _ => step.apply(bin, control),
                };
                // Not taken back for want of the password: it can be tried
                // again, which a step that was used up could not be.
                let kept = match &step {
                    Undo::AsAdmin(_) if elevated::was_not_begun(&report) => Some(step.clone()),
                    _ => None,
                };
                // Stopped, it is not used up: the rest of it waits.
                let rest = match report.cancelled {
                    true => step.rest(&report),
                    false => None,
                };
                let message = match (report.done.len(), report.failed.first()) {
                    (0, Some((_, error))) => format!("Could not {to} the {what}: {error}"),
                    (0, None) if rest.is_some() => {
                        format!("Stopped before any of the {what} was {to}ne: it still can be")
                    }
                    (0, None) => format!("Nothing was left of the {what} to {to}"),
                    (done, None) if rest.is_some() => format!(
                        "{did} the {what}: {} {how}, then stopped: the rest still can be",
                        count(done, "item")
                    ),
                    (done, Some((_, error))) => format!(
                        "{did} the {what}: {} {how}, {} failed: {error}",
                        count(done, "item"),
                        report.failed.len()
                    ),
                    (done, None) => format!("{did} the {what}: {} {how}", count(done, "item")),
                };
                OpDone {
                    job: 0,
                    message,
                    is_error: !report.is_clean(),
                    focus: match &step {
                        Undo::Discard(_) => None,
                        // What came out of the bin, not what went in.
                        Undo::Swap { restore, .. } => restore
                            .iter()
                            .find(|path| report.done.contains(path))
                            .cloned(),
                        _ => report.done.first().cloned(),
                    },
                    consumed_cut: false,
                    cut_sources: Vec::new(),
                    // The way back from this, for the other list; or the
                    // step itself, for the list it came off, when nothing
                    // came of it.
                    undo: match &kept {
                        Some(step) => Some((what, step.clone())),
                        None => step.inverse(&report).map(|back| (what, back)),
                    },
                    turn: match (kept.is_some(), redo) {
                        (true, false) => Turn::Redone,
                        (true, true) => Turn::Undone,
                        (false, true) => Turn::Redone,
                        (false, false) => Turn::Undone,
                    },
                    refused: None,
                    rest: rest.map(|rest| Box::new((what, rest))),
                    account: account_of(&format!("{did} the {what}"), &report).map(Box::new),
                    unfinished: None,
                }
            }
        }
    }
}

pub struct App {
    pub(crate) config: Config,
    config_path: Option<PathBuf>,
    config_stamp: Option<SystemTime>,
    /// `colors.toml` beside the config file, and GTK's stylesheet: where
    /// colours from outside the config are looked for.
    /// The folder the config file is in, where theme files live too.
    config_dir: Option<PathBuf>,
    gtk_css: Option<PathBuf>,
    /// A theme picked while running, which stands in for the config's.
    chosen_theme: Option<String>,
    /// Where the pick is kept between runs.
    theme_file: Option<PathBuf>,
    /// The name of the theme in use: `auto` or a theme's.
    pub(crate) theme_name: String,
    /// What was chosen before the theme picker opened, to go back to.
    theme_before: Option<Option<String>>,
    /// The files the colours were last read from, and when each changed.
    palette_stamp: Stamp,
    keymap: Keymap,
    pub(crate) style: Style,
    theme: Theme,
    /// The Lua plugins: `plugins/` beside the config file.
    pub(crate) plugins: Host,
    plugin_dir: Option<PathBuf>,
    plugin_stamp: Vec<(PathBuf, Option<SystemTime>)>,

    pub(crate) tabs: Vec<Tab>,
    /// Which tab is on screen.
    pub(crate) active: usize,
    last_browser_id: BrowserId,
    /// Hidden files are shown or hidden everywhere at once.
    pub(crate) show_hidden: bool,
    /// How the lists are sorted now: the config's way until changed here.
    pub(crate) sort: dhd_config::Sort,
    pub(crate) sort_reverse: bool,
    /// Operations in progress, oldest first.
    pub(crate) jobs: Vec<Job>,
    /// Where trashed things go: the desktop's trash.
    /// The menu that is up, if one is.
    pub(crate) menu: Option<Menu>,
    /// The properties that are being shown, if any are.
    pub(crate) props: Option<Props>,
    /// Drag and drop, once the window is up and if the compositor has it.
    dnd: Option<crate::dnd::Dnd>,
    /// It has been asked for, whether or not it came.
    dnd_asked: bool,
    /// The compositor's ear for blurring what shows through the window,
    /// once it has been asked for and where there is one.
    blur: Option<crate::blur::Blur>,
    /// It has been asked for, whether or not it came.
    blur_asked: bool,
    /// What is blurred behind now: a window this wide, this high, with
    /// corners this round. `None` is nothing.
    blurred: Option<(i32, i32, i32)>,
    /// The window has been heard from, so there is one to ask things of.
    window_up: bool,
    drops: Drops,
    /// The file list that files being dragged over the window would land
    /// in, while they are over one.
    /// With a row, it is that folder in the list they would go into.
    pub(crate) drop_over: Option<(BrowserId, Option<usize>)>,
    /// The place in the sidebar that files being dragged are over, and
    /// would go into.
    pub(crate) drop_place: Option<PathBuf>,
    /// The drag out of this window, while it lasts: the folder it began
    /// in, and what is being dragged.
    dragging: Option<(PathBuf, Vec<PathBuf>)>,
    /// The modifier keys that are down, for a click that marks.
    held: Modifiers,
    /// The search inside files that is running, to stop it when its list
    /// is put away.
    grepping: Option<(u64, Arc<Control>)>,
    /// What was copied or cut here and then called off with escape. The
    /// desktop's clipboard may go on holding it for a moment, or for good
    /// where DHD cannot empty it; a paste does not take it from there.
    called_off: Option<Vec<PathBuf>>,
    /// How many messages to the desktop's clipboard are on their way.
    #[cfg_attr(test, allow(dead_code))]
    clip_busy: Arc<std::sync::atomic::AtomicUsize>,
    /// Where among the panes the preview was when it was hidden with a
    /// key, to put it back there.
    preview_slot: Option<usize>,
    /// The row the mouse last went down on, and when: what a drag that
    /// begins then is a drag of.
    pressed_row: Option<(BrowserId, usize, std::time::Instant)>,
    bin: Arc<dyn Bin>,
    /// What the trash held when it was last listed, by where each thing is
    /// kept: where it came from and when.
    binned: Arc<std::sync::Mutex<std::collections::HashMap<PathBuf, dhd_core::undo::Binned>>>,
    /// The operations that can be taken back, the newest last.
    undo_stack: Vec<(&'static str, Undo)>,
    /// What was taken back and can be done again, the newest last.
    redo_stack: Vec<(&'static str, Undo)>,
    /// Folders given a letter to come back by, and where that is kept.
    pub(crate) letters: std::collections::BTreeMap<char, PathBuf>,
    letters_file: Option<PathBuf>,
    last_job_id: u64,

    /// Shared by every tab and pane, so files can be carried between them.
    pub(crate) yanked: Option<Yank>,
    /// The last confirmed search; its matches stay highlighted until
    /// cancelled.
    pub(crate) search: Option<String>,
    pub(crate) pending: Vec<Chord>,
    /// A number typed before a key, as in vim: how far the key that comes
    /// next is to move.
    pub(crate) count: Option<usize>,
    /// Counts the prefixes begun, to tell a wait that is over from one for
    /// keys since abandoned.
    hint_round: u64,
    /// The wait is over: what can follow the pending keys may be shown.
    pub(crate) hints_due: bool,
    pub(crate) prompt: Option<Prompt>,
    pub(crate) picker: Option<Picker>,
    pub(crate) previews: Previews,
    fuzzy: Fuzzy,
    fuzzy_paths: Fuzzy,
    pub(crate) frecency: Frecency,
    /// Where the frecency store is kept; `None` keeps it in memory only.
    frecency_file: Option<PathBuf>,
    /// The folders sorted their own way, and how.
    folder_sorts: std::collections::HashMap<PathBuf, (dhd_config::Sort, bool)>,
    sorts_file: Option<PathBuf>,
    /// Folders switched to a grid or to a list with the keys, kept between
    /// runs. The others are shown as `layout.view` says.
    folder_views: std::collections::HashMap<PathBuf, dhd_config::View>,
    views_file: Option<PathBuf>,
    /// How many pixels across the icons of the grid are.
    pub(crate) grid_icon: u32,
    /// Pictures of the files in the grids on screen.
    pub(crate) thumbs: std::collections::HashMap<PathBuf, Thumb>,
    /// The files whose pictures are being made now.
    thumbing: std::collections::HashSet<PathBuf>,
    /// Folders where no pictures are made: on a server or a phone.
    unthumbed_in: std::collections::HashSet<PathBuf>,
    /// The desktop's store of thumbnails.
    thumbs_dir: Option<PathBuf>,
    /// The desktop's list of files opened lately, and the one kept here of
    /// what was opened from here.
    recent_desktop: Option<PathBuf>,
    recent_own: Option<PathBuf>,
    /// Where it is noted which of the files opened lately were asked to be
    /// left out.
    recent_forgotten: Option<PathBuf>,
    /// The folder that stands for the files opened lately, as a place to
    /// go to: one of DHD's own, empty, and never written to. What is
    /// listed there is read from the lists of what was opened.
    recent_home: Option<PathBuf>,
    /// Where the tabs open at the end of a run are kept for the next.
    session_file: Option<PathBuf>,
    pub(crate) status: Status,
    pub(crate) places: Vec<Place>,
    /// Folders plugins put in the sidebar under headings of their own.
    pub(crate) place_groups: Vec<(String, Vec<Place>)>,
    /// The list a plugin is asking the user to choose from, by its number.
    plugin_pick: Option<u64>,
    /// Folders bookmarked while running, listed under the places.
    pub(crate) bookmarks: Vec<Place>,
    /// The addresses of servers connected to before, the latest first,
    /// without any password that was written into them.
    pub(crate) servers: Vec<String>,
    servers_file: Option<PathBuf>,
    /// Which of them the connect prompt is showing, counting back from
    /// the latest, while the up and down keys go through them.
    server_at: Option<usize>,
    /// The row the mouse is over, if it was the last thing to move.
    pub(crate) hover: Option<Hover>,
    /// What plugins have put in the status bar, by the names they gave.
    pub(crate) segments: std::collections::BTreeMap<String, String>,
    /// The letters plugins have put beside entries, by the names they gave
    /// and then by the entry.
    pub(crate) tags: std::collections::BTreeMap<String, std::collections::HashMap<PathBuf, String>>,
    /// The programs plugins have running, and the last few that ended,
    /// oldest first.
    pub(crate) errands: Vec<Errand>,
    /// What the last copy or move to fail for a reason that may pass did
    /// not finish, as what would go on with it.
    pub(crate) unfinished: Option<Request>,
    /// The one whose output is on show, by the window's number for it.
    pub(crate) reading: Option<u64>,
    /// The number the last of them was given.
    errand_ids: u64,
    /// The folder plugins were last told is in front.
    event_cwd: Option<PathBuf>,
    /// The entry plugins were last told the cursor is on.
    event_hovered: Option<Option<PathBuf>>,
    /// They have not answered that yet.
    hover_being_told: bool,
    /// Plugins are being told of the folder in front having been read
    /// again, and whether it has been read once more since they were.
    read_being_told: bool,
    read_again: bool,
    /// Where the desktop lists its applications.
    apps: dhd_core::apps::Sources,
    /// Where the desktop keeps its icon themes.
    icon_sources: dhd_core::icontheme::Sources,
    /// The desktop's icons, when the config asks for them over DHD's own.
    pub(crate) desktop_icons: Option<crate::icons::Desktop>,
    /// The icons asked for, by the config or else by the theme: `dhd`,
    /// `desktop` or an icon theme's name.
    icons_setting: String,
    /// The files "Open with" is choosing an application for.
    open_with: Vec<PathBuf>,
    /// The kind of file they are, as a MIME type.
    open_with_kind: String,
    /// The applications chosen before for each kind of file, by the names
    /// of their `.desktop` files, the last used first.
    recent_apps: std::collections::HashMap<String, Vec<String>>,
    recent_apps_file: Option<PathBuf>,
    /// Room left on the filesystem of each folder on screen, in bytes.
    pub(crate) free_space: std::collections::HashMap<PathBuf, u64>,
    /// Where files from inside archives are unpacked to be looked at and
    /// opened: a folder of this run's own, emptied when it ends.
    unpacked: Option<PathBuf>,
    /// What the folders in the lists hold, as far as it has been added up.
    /// Kept for the run.
    pub(crate) sizes: std::collections::HashMap<PathBuf, FolderSize>,
    /// Folders whose own folders are not added up: on a server or a phone.
    unsized_in: std::collections::HashSet<PathBuf>,
    /// The folder being added up now, and the way to stop it.
    sizing: Option<(PathBuf, Arc<Control>)>,
    bookmarks_file: Option<PathBuf>,
    /// Drives that can be opened, removable ones first.
    pub(crate) devices: Vec<Volume>,
    device_stamp: u64,
    /// Network locations that are mounted.
    pub(crate) remotes: Vec<Remote>,
    /// A listing of them is under way.
    remote_scan_running: bool,
    /// The folder each phone or camera was opened as from here, by its
    /// device: how the one in "Drives" is known to be the one the desktop
    /// shows there.
    opened: std::collections::HashMap<PathBuf, PathBuf>,
    watch_ticks: u32,
    /// Set when choosing files for another program instead of managing them.
    pub(crate) pick: Option<Pick>,
    pub(crate) desktop: Desktop,
    /// The window's corners are rounded where the desktop leaves its shape
    /// to it.
    rounded: bool,
    /// The window was opened see-through where nothing is drawn: for round
    /// corners, or for a theme whose background lets the desktop show.
    see_through: bool,
    pub(crate) maximized: bool,

    pub(crate) window_width: f32,
    pub(crate) window_height: f32,
    /// Whether the window is the one in front. Nothing is said through
    /// the desktop about what happens in a window that is being looked at.
    in_front: bool,
    /// The panel of running operations as asked for by its key: shown
    /// from the start, or hidden. Neither, and it shows itself once
    /// something has run a while. Forgotten when nothing is running.
    progress_panel: Option<bool>,
    /// The program that shows operations to the desktop, once there has
    /// been something to show.
    outside: Option<crate::outside::Outside>,
    /// It has been looked for, whether or not it was there.
    outside_tried: bool,
}

impl App {
    pub fn new(args: Args) -> (Self, Task<Message>) {
        let (config, mut status) = match &args.config_path {
            Some(path) => match Config::load(path) {
                Ok(config) => (config, Status::default()),
                Err(error) => (Config::default(), Status::error(error.to_string())),
            },
            None => (Config::default(), Status::default()),
        };
        let plugin_dir = args
            .config_path
            .as_deref()
            .and_then(Path::parent)
            .map(|dir| dir.join("plugins"));
        let plugins = load_plugins(plugin_dir.as_deref());
        let (keymap, warnings) = build_keymap(&config.keymap, &plugins);
        if let (false, Some(warning)) = (status.is_error, warnings.first()) {
            status = Status::error(warning.clone());
        }
        let config_dir = args
            .config_path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        crate::icons::look_in(config_dir.as_ref().map(|dir| dir.join("icons")));
        // A theme picked in an earlier run is worn again, unless the config
        // file has since named one.
        let theme_file = args.state_dir.as_ref().map(|dir| dir.join("theme"));
        let chosen_theme = remembered_theme(args.state_dir.as_deref(), &config);
        let Styled {
            style,
            stamp: palette_stamp,
            complaint,
            name: theme_name,
            icons: icons_setting,
        } = styled(
            &config.theme,
            chosen_theme.as_deref(),
            config_dir.as_deref(),
            args.gtk_css.as_deref(),
        );
        if let (false, Some(complaint)) = (status.is_error, complaint) {
            status = Status::error(complaint);
        }
        if let (false, Some(error)) = (status.is_error, plugins.errors().first()) {
            status = Status::error(error.clone());
        }
        let (desktop_icons, complaint) = desktop_icons(&icons_setting, &args.icons, &args.apps);
        if let (false, Some(complaint)) = (status.is_error, complaint) {
            status = Status::error(complaint);
        }
        let frecency_file = args.state_dir.as_ref().map(|dir| dir.join("frecency.tsv"));
        let bookmarks_file = args.state_dir.as_ref().map(|dir| dir.join("bookmarks"));
        let servers_file = args.state_dir.as_ref().map(|dir| dir.join("servers"));
        let sorts_file = args.state_dir.as_ref().map(|dir| dir.join("sorts"));
        let views_file = args.state_dir.as_ref().map(|dir| dir.join("views"));
        // The size the grid's icons were last set to, if they were.
        let grid_icon = views_file
            .as_deref()
            .and_then(read_grid_icon)
            .unwrap_or(config.layout.grid_icon_size);
        let recent_apps_file = args.state_dir.as_ref().map(|dir| dir.join("open-with"));
        let letters_file = args.state_dir.as_ref().map(|dir| dir.join("letters"));
        let bin = the_bin(args.state_dir.as_deref());
        let recent_home = args.state_dir.as_ref().map(|dir| dir.join("recent"));
        if let Some(folder) = &recent_home {
            // There to be gone to and come back from, like any folder.
            let _ = std::fs::create_dir_all(folder);
        }
        let places = places_for(
            &config.sidebar,
            &plugins,
            &bin.home(),
            recent_home.as_deref(),
        );
        let place_groups = groups_for(&plugins);

        // One tab for each directory named on the command line.
        let mut last_browser_id = 0;
        let mut fresh_id = || {
            last_browser_id += 1;
            last_browser_id
        };
        let session_file = args.state_dir.as_ref().map(|dir| dir.join("session"));
        // A folder for this run, named by its number among the programs
        // running; what earlier runs left behind by crashing goes.
        let all_unpacked = args.cache_dir.as_ref().map(|dir| dir.join("unpacked"));
        let unpacked = all_unpacked
            .as_ref()
            .map(|dir| dir.join(std::process::id().to_string()));
        if let Some(dir) = all_unpacked {
            std::thread::spawn(move || clear_unpacked(&dir));
        }
        // Or, with no folder named and the config asking for it, the tabs
        // the last run closed with.
        let session = session_file
            .as_deref()
            .filter(|_| args.restore && config.general.restore_tabs)
            .map(read_session)
            .filter(|session| !session.tabs.is_empty());
        let (tabs, active): (Vec<Tab>, usize) = match session {
            Some(session) => {
                let tabs = session
                    .tabs
                    .into_iter()
                    .map(|(focus, folders)| {
                        let mut folders = folders.into_iter();
                        let first = folders.next().expect("a kept tab has a folder");
                        let mut tab = Tab::new(Browser::new(fresh_id(), first));
                        tab.panes
                            .extend(folders.map(|folder| Browser::new(fresh_id(), folder)));
                        tab.focus = focus.min(tab.panes.len() - 1);
                        tab
                    })
                    .collect();
                (tabs, session.active)
            }
            None => {
                let tabs = args
                    .start_dirs
                    .iter()
                    .map(|dir| {
                        let mut tab = Tab::new(Browser::new(fresh_id(), dir.clone()));
                        if config.layout.mode == Mode::Dual {
                            let mut second = Browser::new(fresh_id(), dir.clone());
                            // Starting in the same folder twice is one
                            // visit, not two.
                            second.listed_once = true;
                            tab.panes.push(second);
                        }
                        tab
                    })
                    .collect();
                (tabs, 0)
            }
        };

        let mut app = Self {
            theme: style.iced_theme(),
            style,
            keymap,
            plugin_stamp: plugin_dir
                .as_deref()
                .map(dhd_plugin::stamp)
                .unwrap_or_default(),
            plugins,
            plugin_dir,
            show_hidden: config.general.show_hidden,
            sort: config.general.sort,
            sort_reverse: config.general.sort_reverse,
            config_stamp: args.config_path.as_deref().and_then(modified),
            config_dir,
            gtk_css: args.gtk_css.clone(),
            chosen_theme,
            theme_file,
            theme_name,
            theme_before: None,
            palette_stamp,
            config_path: args.config_path,
            config,

            tabs,
            active,
            last_browser_id,
            jobs: Vec::new(),
            menu: None,
            props: None,
            dnd: None,
            dnd_asked: false,
            blur: None,
            blur_asked: false,
            blurred: None,
            window_up: false,
            drops: Drops::new(),
            drop_over: None,
            drop_place: None,
            dragging: None,
            held: Modifiers::default(),
            preview_slot: None,
            called_off: None,
            clip_busy: Arc::default(),
            grepping: None,
            pressed_row: None,
            bin,
            binned: Arc::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            letters: letters_file
                .as_deref()
                .map(read_letters)
                .unwrap_or_default(),
            letters_file,
            last_job_id: 0,

            yanked: None,
            search: None,
            pending: Vec::new(),
            count: None,
            hint_round: 0,
            hints_due: false,
            prompt: None,
            picker: None,
            previews: Previews::default(),
            fuzzy: Fuzzy::new(),
            fuzzy_paths: Fuzzy::for_paths(),
            frecency: frecency_file
                .as_deref()
                .map(Frecency::load)
                .unwrap_or_default(),
            frecency_file,
            folder_sorts: sorts_file.as_deref().map(read_sorts).unwrap_or_default(),
            sorts_file,
            folder_views: views_file.as_deref().map(read_views).unwrap_or_default(),
            views_file,
            grid_icon,
            thumbs: std::collections::HashMap::new(),
            thumbing: std::collections::HashSet::new(),
            unthumbed_in: std::collections::HashSet::new(),
            thumbs_dir: args.thumbs_dir.clone(),
            recent_desktop: args.recent.clone(),
            recent_own: args.state_dir.as_ref().map(|dir| dir.join("recent-files")),
            recent_forgotten: args
                .state_dir
                .as_ref()
                .map(|dir| dir.join("recent-forgotten")),
            recent_home,
            session_file,
            status,
            places,
            place_groups,
            plugin_pick: None,
            bookmarks: bookmarks_file
                .as_deref()
                .map(read_bookmarks)
                .unwrap_or_default(),
            bookmarks_file,
            servers: servers_file
                .as_deref()
                .map(read_servers)
                .unwrap_or_default(),
            servers_file,
            server_at: None,
            hover: None,
            segments: std::collections::BTreeMap::new(),
            tags: std::collections::BTreeMap::new(),
            errands: Vec::new(),
            unfinished: None,
            reading: None,
            errand_ids: 0,
            event_cwd: None,
            event_hovered: None,
            hover_being_told: false,
            read_being_told: false,
            read_again: false,
            free_space: std::collections::HashMap::new(),
            apps: args.apps.clone(),
            icon_sources: args.icons.clone(),
            icons_setting,
            desktop_icons,
            open_with: Vec::new(),
            open_with_kind: String::new(),
            recent_apps: recent_apps_file
                .as_deref()
                .map(read_recent_apps)
                .unwrap_or_default(),
            recent_apps_file,
            devices: Vec::new(),
            // The first watch tick lists the drives.
            device_stamp: 0,
            remotes: Vec::new(),
            remote_scan_running: false,
            opened: std::collections::HashMap::new(),
            watch_ticks: 0,
            pick: args.pick.clone(),
            desktop: args.desktop,
            rounded: args.rounded,
            see_through: args.see_through,
            maximized: false,

            window_width: INITIAL_WINDOW.0,
            window_height: INITIAL_WINDOW.1,
            in_front: true,
            progress_panel: None,
            outside: None,
            outside_tried: false,
            unpacked,
            sizes: std::collections::HashMap::new(),
            unsized_in: std::collections::HashSet::new(),
            sizing: None,
        };
        let mut tasks = vec![app.refresh_all()];
        // A file named on the command line: its folder is listed with the
        // cursor on it, and hidden files shown if it is one.
        for (tab, file) in args.reveal.iter().enumerate() {
            let (Some(file), Some(tab)) = (file, app.tabs.get(tab)) else {
                continue;
            };
            let (id, cwd) = (tab.panes[0].id, tab.panes[0].cwd.clone());
            if file
                .file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
            {
                app.show_hidden = true;
            }
            tasks.push(app.list_in(id, cwd, Focus::Path(file.clone()), History::Unchanged));
        }
        // Asked for by another program, as a rule: "Properties" in a
        // browser's list of downloads.
        if args.properties {
            let named = args
                .start_dirs
                .iter()
                .zip(&args.reveal)
                .map(|(folder, file)| file.clone().unwrap_or_else(|| folder.clone()))
                .collect();
            tasks.push(app.open_props(named));
        }
        (app, Task::batch(tasks))
    }

    pub fn title(&self) -> String {
        let cwd = self.browser().cwd.display();
        match &self.pick {
            Some(pick) => format!("{} — {cwd} — DHD", pick.title()),
            None => format!("{cwd} — DHD"),
        }
    }

    pub fn theme(&self) -> Theme {
        self.theme.clone()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            event::listen_with(on_event),
            window::close_requests().map(|_| Message::CloseRequested),
            iced::time::every(WATCH_INTERVAL).map(|_| Message::Watch),
        ];
        if !self.jobs.is_empty() {
            subscriptions.push(iced::time::every(PROGRESS_INTERVAL).map(|_| Message::Progress));
        }
        if self.errands.iter().any(Errand::running) {
            subscriptions.push(iced::time::every(NEWS_INTERVAL).map(|_| Message::PluginNews));
        }
        if self.config.general.drag_and_drop {
            subscriptions.push(Subscription::run_with(self.drops.clone(), dropped));
        }
        Subscription::batch(subscriptions)
    }

    // --- Tabs and panes ---------------------------------------------------

    /// The tab on screen.
    pub(crate) fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    /// The file list that has the keyboard.
    pub(crate) fn browser(&self) -> &Browser {
        self.tab().browser()
    }

    pub(crate) fn browser_mut(&mut self) -> &mut Browser {
        self.tabs[self.active].browser_mut()
    }

    /// Any file list, on screen or in a background tab.
    fn browser_by_id(&mut self, id: BrowserId) -> Option<&mut Browser> {
        self.tabs
            .iter_mut()
            .flat_map(|tab| tab.panes.iter_mut())
            .find(|browser| browser.id == id)
    }

    fn fresh_id(&mut self) -> BrowserId {
        self.last_browser_id += 1;
        self.last_browser_id
    }

    /// Gives a tab a second pane showing the same folder.
    fn split(&mut self, tab: usize) {
        let id = self.fresh_id();
        let tab = &mut self.tabs[tab];
        let twin = tab.browser().duplicate(id);
        tab.panes.push(twin);
    }

    /// Reduces a tab to the pane that has the keyboard.
    fn unsplit(&mut self, tab: usize) {
        let tab = &mut self.tabs[tab];
        let keep = tab.panes.swap_remove(tab.focus);
        tab.panes = vec![keep];
        tab.focus = 0;
    }

    fn new_tab(&mut self) -> Task<Message> {
        let id = self.fresh_id();
        let tab = Tab::new(self.browser().duplicate(id));
        self.active += 1;
        self.tabs.insert(self.active, tab);
        if self.config.layout.mode == Mode::Dual {
            self.split(self.active);
        }
        self.layout_changed()
    }

    fn close_tab(&mut self, index: usize) -> Task<Message> {
        if index >= self.tabs.len() {
            return Task::none();
        }
        // Closing the last tab closes the window, as in a browser.
        if self.tabs.len() == 1 {
            return self.quit();
        }
        self.tabs.remove(index);
        if index < self.active || self.active == self.tabs.len() {
            self.active -= 1;
        }
        self.layout_changed()
    }

    fn step_tab(&mut self, delta: isize) -> Task<Message> {
        let total = self.tabs.len() as isize;
        self.active = (self.active as isize + delta).rem_euclid(total) as usize;
        self.layout_changed()
    }

    /// Call after the set of lists on screen changes. Measured heights are
    /// dropped, because the lists may have a different amount of room, and
    /// each list on screen is scrolled back to where it was: the toolkit
    /// keeps scroll positions by place in the window, not by list.
    fn layout_changed(&mut self) -> Task<Message> {
        self.forget_keys();
        for browser in self.tabs.iter_mut().flat_map(|tab| tab.panes.iter_mut()) {
            browser.viewport_height = None;
        }
        Task::batch(self.tab().panes.iter().map(|browser| {
            operation::scroll_to(
                browser.scroll_id(),
                AbsoluteOffset {
                    x: 0.0,
                    y: browser.scroll_y,
                },
            )
        }))
    }

    // --- Update -----------------------------------------------------------

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        // Whatever happened, the entry under the cursor may be a different
        // one now, and so may the folder in front; and the window may have
        // another shape, or a theme that shows more or less through it.
        Task::batch([
            task,
            self.sync_preview(),
            self.announce(),
            self.blur_behind(),
        ])
    }

    /// What should be blurred behind the window now: a window this wide,
    /// this high, with corners this round. `None` for nothing: the theme
    /// is solid or does not want it, or the window cannot be seen through.
    pub(crate) fn blur_wanted(&self) -> Option<(i32, i32, i32)> {
        (self.see_through && self.style.blur && self.is_see_through()).then(|| {
            (
                self.window_width.round() as i32,
                self.window_height.round() as i32,
                self.window_radius().round() as i32,
            )
        })
    }

    /// Has the desktop blur what shows through the window, or stop, when
    /// what is wanted is not what there is.
    fn blur_behind(&mut self) -> Task<Message> {
        let wanted = self.blur_wanted();
        if wanted == self.blurred {
            return Task::none();
        }
        match (&self.blur, wanted) {
            (Some(blur), Some((width, height, radius))) => {
                blur.behind(width, height, radius as f32);
                self.blurred = wanted;
            }
            (Some(blur), None) => {
                blur.off();
                self.blurred = None;
            }
            // Asked for the first time it is wanted, and not before there
            // is a window to ask.
            (None, Some(_)) if self.window_up && !self.blur_asked => {
                self.blur_asked = true;
                return self.ask_for_surface();
            }
            (None, _) => {}
        }
        Task::none()
    }

    /// Asks the window for what blurring behind it needs of it.
    #[cfg(not(test))]
    fn ask_for_surface(&self) -> Task<Message> {
        with_window(|id| window::run(id, native)).map(Message::Surface)
    }

    /// Tests have no window, and must not reach the desktop.
    #[cfg(test)]
    fn ask_for_surface(&self) -> Task<Message> {
        Task::none()
    }

    /// Tells the plugins that listen for it that the folder in front has
    /// changed: by going somewhere, or by turning to another tab or pane.
    fn announce(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        let cwd = self.browser().cwd.clone();
        if self.plugins.listens("cd") && self.event_cwd.as_ref() != Some(&cwd) {
            self.event_cwd = Some(cwd.clone());
            tasks.push(self.tell("cd", Told::Arrived(cwd), Vec::new()));
        }
        // The cursor moving on is told one at a time: held down, a key
        // passes many entries, and only where it stops is worth the trip.
        let hovered = self.browser().current().map(|entry| entry.path.clone());
        if self.plugins.listens("hover")
            && !self.hover_being_told
            && self.event_hovered.as_ref() != Some(&hovered)
        {
            self.event_hovered = Some(hovered.clone());
            self.hover_being_told = true;
            tasks.push(self.tell("hover", Told::Hovered(hovered), Vec::new()));
        }
        Task::batch(tasks)
    }

    /// Tells the plugins that listen for an event that it has happened, in
    /// the background. What they ask for arrives as
    /// [`Message::PluginEvent`].
    fn tell(
        &self,
        event: &'static str,
        told: Told,
        detail: Vec<(&'static str, dhd_plugin::Detail)>,
    ) -> Task<Message> {
        if !self.plugins.listens(event) {
            return Task::none();
        }
        let context = dhd_plugin::Context {
            detail,
            ..self.plugin_context()
        };
        let plugins = self.plugins.clone();
        Task::perform(
            async move {
                let heard = tokio::task::spawn_blocking(move || plugins.emit(event, context))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()));
                (told, heard)
            },
            |(told, heard)| Message::PluginEvent(told, heard),
        )
    }

    /// Keeps the preview pane on the entry under the cursor, starting a load
    /// when its preview is not to hand.
    fn sync_preview(&mut self) -> Task<Message> {
        if !self.config.layout.panes.contains(&Pane::Preview) {
            return Task::none();
        }
        let current = self.tabs[self.active].browser().current();
        let Some(key) = self.previews.want(current) else {
            return Task::none();
        };

        let options = self.list_options(&key.path);
        let syntax_theme = self.style.syntax.clone();
        let plugins = self.plugins.clone();
        let within = self.browser().within.is_some();
        let unpacked = self.unpacked.clone();
        Task::perform(
            async move {
                let path = key.path.clone();
                let content = tokio::task::spawn_blocking(move || {
                    let limits = preview::Limits::default();
                    // Something inside an archive: a folder is read from
                    // the archive's listing, a file is unpacked to be read.
                    let place = within.then(|| dhd_core::inside::place(&path)).flatten();
                    let path = match (place, unpacked) {
                        (None, _) => path,
                        (Some(_), None) => {
                            return previewer::Content::Nothing(
                                "There is nowhere to unpack it to".into(),
                            );
                        }
                        (Some(place), Some(cache)) => {
                            use dhd_core::inside::Peek;
                            match dhd_core::inside::peek(&place, &cache, &options) {
                                Peek::File(unpacked) => unpacked,
                                Peek::Folder(mut names) => {
                                    let total = names.len();
                                    names.truncate(limits.names);
                                    return previewer::Content::Directory { names, total };
                                }
                                Peek::Nothing(why) => return previewer::Content::Nothing(why),
                            }
                        }
                    };
                    // A plugin's previewer goes first; it can decline.
                    let custom = plugins
                        .previewer_for(&path)
                        .filter(|_| !path.is_dir())
                        .and_then(|previewer| plugins.preview(previewer, &path).transpose());
                    match custom {
                        Some(Ok(Custom::Text { text, syntax })) => {
                            // Coloured as the kind of file the plugin names.
                            let name = syntax.map(|s| format!("preview.{s}")).unwrap_or_default();
                            let text = preview::text(&text, &limits);
                            previewer::Content::new(text, &name, &syntax_theme)
                        }
                        Some(Ok(Custom::Picture(picture))) => {
                            let loaded = preview::load(&picture, &options, &limits);
                            previewer::Content::new(loaded, "", &syntax_theme)
                        }
                        Some(Ok(Custom::Message(message))) | Some(Err(message)) => {
                            previewer::Content::Nothing(message)
                        }
                        None => {
                            let loaded = preview::load(&path, &options, &limits);
                            let name = path.file_name().unwrap_or_default().to_string_lossy();
                            previewer::Content::new(loaded, &name, &syntax_theme)
                        }
                    }
                })
                .await
                .unwrap_or_else(|error| previewer::Content::Nothing(error.to_string()));
                (key, Arc::new(content))
            },
            |(key, content)| Message::Previewed(key, content),
        )
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            // Enter held a moment too long on a program must not answer
            // the question it has just raised.
            Message::Key { repeat: true, .. }
                if matches!(
                    self.prompt,
                    Some(Prompt::Run { .. } | Prompt::Clash { .. } | Prompt::Admin { .. })
                ) =>
            {
                Task::none()
            }
            Message::Key {
                key,
                modifiers,
                captured,
                ..
            } => {
                // The keyboard has taken over from the mouse.
                self.hover = None;
                self.on_key(&key, modifiers, captured)
            }
            Message::Hovered(hover) => {
                self.hover = Some(hover);
                Task::none()
            }
            Message::Unhovered(hover) => {
                if self.hover == Some(hover) {
                    self.hover = None;
                }
                Task::none()
            }
            Message::PluginEvent(told, heard) => {
                // Somewhere else is in front by now, or the cursor has moved
                // on: what was asked for there no longer applies.
                let stale = match told {
                    Told::Arrived(cwd) => cwd != self.browser().cwd,
                    Told::Hovered(hovered) => {
                        self.hover_being_told = false;
                        hovered != self.browser().current().map(|entry| entry.path.clone())
                    }
                    Told::Read(cwd) => {
                        self.read_being_told = false;
                        cwd != self.browser().cwd
                    }
                    Told::Happened => false,
                };
                // Read once more while they were at it: what they made of
                // it may be out of date already.
                let again = if std::mem::take(&mut self.read_again) {
                    self.tell_of_reading()
                } else {
                    Task::none()
                };
                if stale {
                    return again;
                }
                let asked = match heard {
                    Ok(effects) => self.apply(effects),
                    Err(message) => {
                        self.status = Status::error(message);
                        Task::none()
                    }
                };
                Task::batch([asked, again])
            }
            Message::Resized(size) => {
                self.window_width = size.width;
                self.window_height = size.height;
                self.window_up = true;
                for browser in self.tabs.iter_mut().flat_map(|tab| tab.panes.iter_mut()) {
                    browser.viewport_height = None;
                }
                // A window that fills the screen has square corners.
                let maximized = with_window(window::is_maximized).map(Message::Maximized);
                // The window is up, so drag and drop can be asked for.
                Task::batch([maximized, self.want_dnd(), self.load_thumbs()])
            }
            Message::Maximized(maximized) => {
                self.maximized = maximized;
                Task::none()
            }
            Message::SortBy(sort) => self.sort_by(sort),
            Message::FreeSpace(folder, free) => {
                // Only the folders on screen are worth remembering.
                let shown: Vec<PathBuf> = self
                    .tabs
                    .iter()
                    .flat_map(|tab| tab.panes.iter().map(|browser| browser.cwd.clone()))
                    .collect();
                self.free_space.retain(|known, _| shown.contains(known));
                match free {
                    Some(free) => self.free_space.insert(folder, free),
                    None => self.free_space.remove(&folder),
                };
                Task::none()
            }
            Message::Apps(kind, mut apps) => {
                let Some(picker) = &mut self.picker else {
                    return Task::none();
                };
                if picker.kind != picker::Kind::Apps || !picker.loading {
                    return Task::none();
                }
                // The ones chosen before for this kind of file lead, the
                // last used first: asking again most likely means the same.
                let recent = self.recent_apps.get(&kind).cloned().unwrap_or_default();
                let used = |app: &dhd_core::apps::App| recent.iter().position(|id| *id == app.id);
                // The desktop's default leads; then the ones chosen before
                // for this kind of file, the last used first.
                apps.sort_by_key(|app| match (app.is_default, used(app)) {
                    (true, _) => 0,
                    (false, Some(position)) => 1 + position,
                    (false, None) => usize::MAX,
                });
                let items = apps
                    .into_iter()
                    .map(|app| picker::Item {
                        detail: match (used(&app), app.is_default, app.handles) {
                            (Some(0), true, _) => "default  ·  last used".to_string(),
                            (_, true, _) => "default".to_string(),
                            (Some(0), _, _) => "last used".to_string(),
                            (Some(_), _, _) => "used before".to_string(),
                            (None, false, true) => String::new(),
                            (None, false, false) => "other application".to_string(),
                        },
                        target: Target::App {
                            exec: app.exec,
                            name: app.name.clone(),
                            id: app.id,
                        },
                        label: app.name,
                    })
                    .collect();
                self.open_with_kind = kind;
                picker.set_items(items, false, &mut self.fuzzy);
                Task::none()
            }
            Message::HintsDue(round) => {
                if round == self.hint_round {
                    self.hints_due = true;
                }
                Task::none()
            }
            Message::Window(frame) => match frame {
                Frame::Drag => with_window(window::drag),
                Frame::Resize(direction) => {
                    with_window(move |id| window::drag_resize(id, direction))
                }
                Frame::ToggleMaximize => with_window(window::toggle_maximize),
                Frame::Minimize => with_window(|id| window::minimize(id, true)),
                Frame::Close => self.quit(),
            },
            Message::Watch => {
                let watched = self.watch();
                Task::batch([
                    watched,
                    self.want_dnd(),
                    self.measure_sizes(),
                    self.load_thumbs(),
                ])
            }
            // Nothing changes; the update makes the window redraw.
            Message::Progress => {
                self.tick_jobs();
                Task::none()
            }
            Message::StopJob(id) => {
                if let Some(job) = self.jobs.iter().find(|job| job.id == id) {
                    job.control.cancel();
                }
                Task::none()
            }
            Message::CloseRequested => self.quit(),
            Message::Listed(listing, result) => self.on_listed(listing, result),
            Message::Peeked {
                browser,
                path,
                names,
            } => {
                if let Some(browser) = self.browser_by_id(browser)
                    && browser.cwd.parent() == Some(path.as_path())
                {
                    browser.parent = Some(Peek { path, names });
                }
                Task::none()
            }
            Message::OpDone(done) => {
                let ended = self.jobs.iter().find(|job| job.id == done.job).map(|job| {
                    let heading = if done.is_error {
                        format!("{} finished with problems", job.verb)
                    } else {
                        format!("{} finished", job.verb)
                    };
                    let how = if job.control.is_cancelled() {
                        crate::outside::How::Stopped
                    } else if done.is_error {
                        crate::outside::How::Failed
                    } else {
                        crate::outside::How::Done
                    };
                    (job.told.is_some(), job.started.elapsed(), heading, how)
                });
                let mut notice = None;
                if let Some((told, ran, heading, how)) = ended {
                    // The desktop was showing it: how it ended is said in
                    // the same place.
                    let said = told
                        && self.tell_desktop(crate::outside::end_line(
                            done.job,
                            how,
                            &heading,
                            &done.message,
                        ));
                    if let Some(outside) = &self.outside {
                        outside.forget(done.job);
                    }
                    // Else something long that ended while the window was
                    // not being looked at gets a notification.
                    let general = &self.config.general;
                    if !said
                        && general.notify
                        && !self.in_front
                        && ran >= Duration::from_secs(general.notify_after)
                    {
                        notice = Some(notify(heading, done.message.clone()));
                    }
                }
                // What it added to or took from is worth adding up again.
                if let Some(job) = self.jobs.iter().find(|job| job.id == done.job) {
                    match &job.touches {
                        Touched::Anything => {
                            self.sizes.values_mut().for_each(|size| size.stale = true);
                        }
                        Touched::Paths(paths) => {
                            for (folder, size) in &mut self.sizes {
                                if paths.iter().any(|path| path.starts_with(folder)) {
                                    size.stale = true;
                                }
                            }
                        }
                    }
                }
                self.jobs.retain(|job| job.id != done.job);
                if self.jobs.is_empty() {
                    self.progress_panel = None;
                }
                if done.consumed_cut {
                    // Only a cut of these very things is used up: a move
                    // by dragging leaves what was cut elsewhere waiting.
                    let moved = &done.cut_sources;
                    if self.yanked.as_ref().is_some_and(|yank| {
                        yank.cut && moved.iter().all(|path| yank.paths.contains(path))
                    }) {
                        self.yanked = None;
                    }
                    // And they are no longer where the clipboard says.
                    self.forget_clipboard(moved.clone());
                }
                // Something new leaves nothing to redo: what was undone
                // may no longer fit what is there now.
                let list = match done.turn {
                    Turn::Fresh => {
                        self.redo_stack.clear();
                        &mut self.undo_stack
                    }
                    Turn::Redone => &mut self.undo_stack,
                    Turn::Undone => &mut self.redo_stack,
                };
                if let Some(undo) = done.undo {
                    list.push(undo);
                    if list.len() > UNDO_DEPTH {
                        list.remove(0);
                    }
                }
                // What a stopped undo did not get to is still to undo, and
                // a stopped redo's still to redo.
                if let Some(rest) = done.rest {
                    match done.turn {
                        Turn::Undone => self.undo_stack.push(*rest),
                        Turn::Redone => self.redo_stack.push(*rest),
                        Turn::Fresh => {}
                    }
                }
                let told = self.tell(
                    "done",
                    Told::Happened,
                    vec![
                        ("message", dhd_plugin::Detail::Text(done.message.clone())),
                        ("failed", dhd_plugin::Detail::Flag(done.is_error)),
                    ],
                );
                // Refused for want of permission: the administrator could do
                // it. Asked over the window, unless something else is being
                // asked there already.
                if let Some(request) = done.refused
                    && self.config.general.offer_admin
                    && self.prompt.is_none()
                    && self.picker.is_none()
                {
                    self.forget_keys();
                    self.prompt = Some(Prompt::Admin {
                        request,
                        why: done.message.clone(),
                    });
                }
                // All that it failed on or left out is kept to be read: the
                // status bar names the first, and says where the rest is
                // when there is more.
                let mut said = done.message;
                let mut keys = Vec::new();
                let mut shown = false;
                if let Some(account) = done.account {
                    let more = account
                        .text
                        .lines()
                        .filter(|line| line.starts_with("      "));
                    if more.count() > 1
                        && let Some(key) = self.keymap.keys_for(Action::Results).first()
                    {
                        keys.push(format!("{key} lists them all"));
                    }
                    shown = account.show;
                    self.keep_account(*account);
                }
                // What failed for a reason that may pass can be gone on
                // with, once it has.
                if let Some(request) = done.unfinished {
                    if let Some(key) = self.keymap.keys_for(Action::GoOn).first() {
                        keys.push(format!("{key} goes on with it"));
                    }
                    self.unfinished = Some(*request);
                }
                if !keys.is_empty() {
                    said.push_str(&format!(" ({})", keys.join(", ")));
                }
                self.status = Status {
                    text: said,
                    is_error: done.is_error,
                };
                // Bring every list on screen up to date, with the cursor on
                // the result where it is listed.
                let panes: Vec<(BrowserId, PathBuf)> = self
                    .tab()
                    .panes
                    .iter()
                    .map(|browser| (browser.id, browser.cwd.clone()))
                    .collect();
                let front = self.browser().id;
                let mut tasks: Vec<Task<Message>> = panes
                    .into_iter()
                    .map(|(id, cwd)| {
                        match done
                            .focus
                            .as_ref()
                            .filter(|path| path.parent() == Some(&cwd))
                        {
                            Some(path) => {
                                let listed = self.list_in(
                                    id,
                                    cwd,
                                    Focus::Path(path.clone()),
                                    History::Unchanged,
                                );
                                // Read again with the cursor put on what
                                // was made, it is read again all the same:
                                // the plugins hear of it as of any other.
                                if id == front {
                                    Task::batch([listed, self.tell_of_reading()])
                                } else {
                                    listed
                                }
                            }
                            None => self.refresh_in(id),
                        }
                    })
                    .collect();
                tasks.push(told);
                tasks.extend(notice);
                tasks.push(self.measure_sizes());
                // What was asked for to be read is put where it can be.
                if shown && self.prompt.is_none() && self.picker.is_none() {
                    tasks.push(self.read_account());
                }
                Task::batch(tasks)
            }
            Message::Fetched { name, fetched } => match fetched {
                Ok(path) => {
                    let opened = self.open_file(path);
                    if self.prompt.is_none() && !self.status.is_error {
                        self.status = Status::info(format!(
                            "Opened a copy of {name}: changes to it do not reach the archive"
                        ));
                    }
                    opened
                }
                Err(error) => {
                    self.status = Status::error(format!("Could not unpack {name}: {error}"));
                    Task::none()
                }
            },
            Message::Thumbed {
                path,
                modified,
                size,
                made,
            } => {
                self.thumbing.remove(&path);
                let handle = match made {
                    Thumbed::Picture(picture) => Some(iced::widget::image::Handle::from_rgba(
                        picture.width,
                        picture.height,
                        picture.rgba,
                    )),
                    Thumbed::Nothing => None,
                    Thumbed::Slow => {
                        if let Some(folder) = path.parent() {
                            self.unthumbed_in.insert(folder.to_path_buf());
                        }
                        return Task::none();
                    }
                };
                self.thumbs.insert(
                    path,
                    Thumb {
                        handle,
                        modified,
                        size,
                    },
                );
                self.load_thumbs()
            }
            Message::Sized(folder, modified, outcome) => {
                use dhd_core::sizes::Outcome;
                self.sizing = None;
                let known = |bytes| FolderSize {
                    bytes,
                    modified,
                    stale: false,
                };
                match outcome {
                    Outcome::Bytes(bytes) => {
                        self.sizes.insert(folder, known(Some(bytes)));
                    }
                    Outcome::Unreadable => {
                        self.sizes.insert(folder, known(None));
                    }
                    // Nor are the folders beside it worth asking about.
                    Outcome::Skipped => {
                        if let Some(parent) = folder.parent() {
                            self.unsized_in.insert(parent.to_path_buf());
                        }
                    }
                    Outcome::Stopped => {}
                }
                let next = self.measure_sizes();
                // With the last one known, a list in order of size can be
                // put in order.
                let sorted = match self.sizing {
                    None => self.sort_again_by_size(),
                    Some(_) => Task::none(),
                };
                Task::batch([next, sorted])
            }
            Message::InFront(in_front) => {
                self.in_front = in_front;
                Task::none()
            }
            Message::Scrolled { browser, y, height } => {
                // The rows have moved under the mouse.
                self.hover = None;
                if let Some(browser) = self.browser_by_id(browser) {
                    browser.scroll_y = y;
                    browser.viewport_height = Some(height);
                }
                self.load_thumbs()
            }
            Message::Held(held) => {
                self.held = held;
                Task::none()
            }
            Message::Clipboard { files, link, dest } => self.paste_from(files, link, dest),
            Message::RowPressed { browser, index } => {
                // Where the cursor was in that list: a shift click marks
                // from there to the row clicked.
                let from = self
                    .tab()
                    .panes
                    .iter()
                    .find(|pane| pane.id == browser)
                    .map(|pane| pane.cursor);
                if self.press_row(browser, index) {
                    self.pressed_row = Some((browser, index, std::time::Instant::now()));
                    let held = self.held;
                    let pane = self.browser_mut();
                    if held.shift() {
                        let from = from.unwrap_or(index).min(pane.entries.len() - 1);
                        let (first, last) = (from.min(index), from.max(index));
                        let between: Vec<PathBuf> = pane.entries[first..=last]
                            .iter()
                            .map(|entry| entry.path.clone())
                            .collect();
                        pane.marked.extend(between);
                    } else if held.control() {
                        let path = pane.entries[index].path.clone();
                        if !pane.marked.remove(&path) {
                            pane.marked.insert(path);
                        }
                    }
                }
                Task::none()
            }
            Message::Native(handles) => {
                self.start_dnd(handles);
                Task::none()
            }
            Message::Surface(handles) => {
                // Once only: the compositor takes a second asking for the
                // same window as an error, and ends the program for it.
                if let (None, Some((display, surface))) = (&self.blur, handles) {
                    // SAFETY: these are the live window's own display and
                    // surface, handed over by the window toolkit, and the
                    // window lasts as long as the program does.
                    self.blur = unsafe { crate::blur::Blur::start(display, surface) };
                }
                Task::none()
            }
            Message::DragBegin(pressed_at) => {
                self.drag_row(pressed_at);
                Task::none()
            }
            Message::Dropped(crate::dnd::Event::Over { x, y, own }) => {
                let landing = self.landing(Point::new(x as f32, y as f32), own);
                self.drop_over = landing
                    .as_ref()
                    .filter(|landing| !landing.place)
                    .map(|landing| (landing.browser, landing.row));
                self.drop_place = landing
                    .filter(|landing| landing.place)
                    .map(|landing| landing.folder);
                Task::none()
            }
            Message::Dropped(crate::dnd::Event::Left) => {
                self.drop_over = None;
                self.drop_place = None;
                Task::none()
            }
            Message::Dropped(crate::dnd::Event::Dropped { paths, x, y, own }) => {
                self.drop_in(paths, Point::new(x as f32, y as f32), own)
            }
            Message::RowOpened { browser, index } => {
                if self.press_row(browser, index) {
                    self.run(Action::Open)
                } else {
                    Task::none()
                }
            }
            Message::GoTo(path) => {
                if self.prompt.is_some() {
                    return Task::none();
                }
                self.list(path, Focus::Top, History::Push)
            }
            Message::TabPressed(index) => {
                if self.prompt.is_some() || index >= self.tabs.len() {
                    return Task::none();
                }
                self.active = index;
                self.layout_changed()
            }
            Message::TabClosed(index) => {
                if self.prompt.is_some() {
                    return Task::none();
                }
                self.close_tab(index)
            }
            Message::PromptInput(text) => match &mut self.prompt {
                Some(
                    Prompt::Rename { input, .. }
                    | Prompt::NewDir { input }
                    | Prompt::NewFile { input }
                    | Prompt::Plugin { input, .. }
                    | Prompt::Compress { input, .. }
                    | Prompt::Connect { input }
                    | Prompt::GoTo { input }
                    | Prompt::MarkPattern { input }
                    | Prompt::Checksum { input, .. }
                    | Prompt::NameBookmark { input, .. }
                    | Prompt::FindInFiles { input }
                    | Prompt::ExtractTo { input, .. }
                    | Prompt::SaveAs { input },
                ) => {
                    *input = text;
                    // A complaint about what was typed before has been read.
                    self.status = Status::default();
                    Task::none()
                }
                Some(Prompt::Filter { input }) => {
                    // The list follows what is typed.
                    *input = text.clone();
                    self.browser_mut().filter = Some(text).filter(|typed| !typed.trim().is_empty());
                    self.refresh()
                }
                Some(Prompt::Search { input, origin }) => {
                    *input = text;
                    // Jump to the first match at or after where the search
                    // began; with no match, wait there.
                    let origin = *origin;
                    let query = input.clone();
                    let target = self
                        .browser()
                        .find_match(&query, origin, true, true)
                        .unwrap_or(origin);
                    self.set_cursor(target)
                }
                Some(
                    Prompt::ConfirmDelete { .. }
                    | Prompt::ConfirmOverwrite { .. }
                    | Prompt::ConfirmPurge { .. }
                    | Prompt::Clash { .. }
                    | Prompt::Run { .. }
                    | Prompt::Admin { .. }
                    | Prompt::Letter { .. }
                    | Prompt::BulkRename(_),
                )
                | None => Task::none(),
            },
            Message::PromptSubmit => self.submit_prompt(),
            Message::BulkFind(text) => {
                if let Some(Prompt::BulkRename(bulk)) = &mut self.prompt {
                    bulk.find = text;
                    bulk.in_replace = false;
                    bulk.replan();
                }
                Task::none()
            }
            Message::BulkReplace(text) => {
                if let Some(Prompt::BulkRename(bulk)) = &mut self.prompt {
                    bulk.replace = text;
                    bulk.in_replace = true;
                    bulk.replan();
                }
                Task::none()
            }
            Message::PickerInput(text) => {
                if let Some(mut picker) = self.picker.take() {
                    picker.set_input(text, self.matcher(picker.kind));
                    self.picker = Some(picker);
                }
                self.try_on_theme();
                Task::none()
            }
            Message::PickerSubmit => match &self.picker {
                Some(picker) => self.choose_from_picker(picker.selected),
                None => Task::none(),
            },
            Message::PickerChoose(position) => self.choose_from_picker(position),
            Message::ClashAnswer(answer) => self.answer_clash(answer),
            Message::MenuOpen(on) => {
                let at = POINTER.lock().ok().map(|at| *at);
                self.open_menu(on, at)
            }
            Message::MenuPick(index) => self.pick_menu(index),
            Message::Measured(id, tally) => {
                if let Some(props) = &mut self.props
                    && props.id == id
                {
                    props.holds = match tally {
                        Some(tally) => Holds::Known(tally),
                        None => Holds::Unknown,
                    };
                }
                Task::none()
            }
            Message::PropsToggle(bit) => self.toggle_mode(bit),
            Message::PropsClose => {
                self.close_props();
                Task::none()
            }
            Message::MenuClose => {
                self.menu = None;
                Task::none()
            }
            Message::AdminAnswer(yes) => self.answer_admin(yes),
            // A button of the "run this?" dialog, or a click outside it,
            // which is a no.
            Message::RunAnswer(Some(how)) => self.answer_run(how),
            Message::RunAnswer(None) => {
                if let Some(Prompt::Run { .. }) = self.prompt {
                    self.prompt = None;
                    self.status = Status::default();
                }
                Task::none()
            }
            Message::PickerClose => self.dismiss_picker(),
            Message::RecentRead(seen) => {
                // Put away since, or something else asked for: let be.
                let waiting = self
                    .picker
                    .as_ref()
                    .is_some_and(|picker| picker.kind == picker::Kind::Recent && picker.loading);
                if !waiting {
                    return Task::none();
                }
                let home = home_dir();
                let items = seen
                    .into_iter()
                    .map(|one| picker::Item {
                        label: format::tilde(&one.path, home.as_deref()),
                        detail: format::date(
                            u64::try_from(one.when)
                                .ok()
                                .filter(|when| *when > 0)
                                .map(|when| UNIX_EPOCH + Duration::from_secs(when)),
                        ),
                        target: Target::Reveal(one.path),
                    })
                    .collect();
                if let Some(picker) = &mut self.picker {
                    // What was typed while it was read narrows it already.
                    picker.set_items(items, false, &mut self.fuzzy_paths);
                }
                Task::none()
            }
            Message::Walked(root, walked) => {
                self.on_walked(root, &walked);
                Task::none()
            }
            Message::Grepped(root, id, hits) => {
                self.on_grepped(root, id, &hits);
                Task::none()
            }
            Message::Previewed(key, content) => {
                self.previews.loaded(key, content);
                Task::none()
            }
            Message::Said(status) => {
                self.status = status;
                Task::none()
            }
            Message::Devices(Ok(devices)) => {
                self.devices = devices;
                Task::none()
            }
            Message::Devices(Err(error)) => {
                self.devices.clear();
                self.status = Status::error(format!("Could not list the drives: {error}"));
                Task::none()
            }
            Message::Run(action) => {
                let naming = matches!(
                    self.prompt,
                    Some(Prompt::SaveAs { .. } | Prompt::ConfirmOverwrite { .. })
                );
                match action {
                    // The buttons under the name being typed finish it.
                    Action::Choose if naming => self.submit_prompt(),
                    Action::Quit if naming => {
                        self.prompt = None;
                        self.quit()
                    }
                    // A button, on the window or on the mouse, does nothing
                    // under something that is up: the menu's items are
                    // about the list as it was when the menu opened.
                    _ if self.prompt.is_some()
                        || self.picker.is_some()
                        || self.menu.is_some()
                        || self.props.is_some()
                        || self.reading.is_some() =>
                    {
                        Task::none()
                    }
                    _ => self.run(action),
                }
            }
            Message::Remotes(remotes) => {
                self.remotes = remotes;
                self.remote_scan_running = false;
                Task::none()
            }
            Message::RemoteEject(path) => {
                if self.prompt.is_some() {
                    return Task::none();
                }
                self.disconnect_remote(&path)
            }
            Message::Connected { address, result } => match result {
                Ok(path) => {
                    self.remember_server(&address);
                    let address = remote::without_password(&address);
                    let said = Message::Said(Status::info(format!("Connected to {address}")));
                    Task::batch([
                        self.list(path, Focus::Top, History::Push)
                            .chain(Task::done(said)),
                        self.load_remotes(),
                    ])
                }
                Err(error) => {
                    self.status = Status::error(error);
                    Task::none()
                }
            },
            Message::Disconnected { name, result, left } => match result {
                Ok(()) => {
                    self.status = Status::info(format!("Disconnected from {name}"));
                    self.load_remotes()
                }
                Err(error) => {
                    let back = self.come_back(left);
                    Task::batch([back, self.load_remotes()])
                        .chain(Task::done(Message::Said(Status::error(error))))
                }
            },
            Message::VolumePressed(device) => {
                if self.prompt.is_some() {
                    return Task::none();
                }
                self.open_volume(&device)
            }
            Message::VolumeEject(device) => {
                if self.prompt.is_some() {
                    return Task::none();
                }
                self.eject_volume(&device)
            }
            Message::Mounted {
                name,
                device,
                result,
            } => match result {
                Ok(path) => {
                    // A phone is not mounted, to anyone's way of speaking.
                    let phone = self
                        .devices
                        .iter()
                        .any(|volume| volume.device == device && portable::is_portable(volume));
                    let said = Message::Said(Status::info(if phone {
                        format!("Opened {name}")
                    } else {
                        format!("Mounted {name}")
                    }));
                    // The folder the desktop shows a phone as is listed
                    // among the servers; knowing it for this phone's, it
                    // is shown once, with the phone.
                    let listed = if phone {
                        self.opened.insert(device, path.clone());
                        self.load_remotes()
                    } else {
                        Task::none()
                    };
                    Task::batch([
                        self.list(path, Focus::Top, History::Push)
                            .chain(Task::done(said)),
                        self.load_devices(),
                        listed,
                    ])
                }
                Err(error) => {
                    self.status = Status::error(error);
                    Task::none()
                }
            },
            Message::Ejected { name, result, left } => {
                let error = match result {
                    Ok(true) => {
                        self.status = Status::info(format!("{name} can be unplugged"));
                        return self.load_devices();
                    }
                    Ok(false) => {
                        self.status = Status::info(format!("Unmounted {name}"));
                        return self.load_devices();
                    }
                    Err(error) => error,
                };
                let back = self.come_back(left);
                Task::batch([back, self.load_devices()])
                    .chain(Task::done(Message::Said(Status::error(error))))
            }
            Message::PluginRan(Ok(effects)) => self.apply(effects),
            Message::PluginRan(Err(message)) => {
                self.status = Status::error(message);
                // It may have started something before it failed.
                self.plugin_news()
            }
            Message::PluginNews => self.plugin_news(),
            Message::ReadErrand(id) => self.read_errand(id),
            Message::StopErrand(id) => {
                self.stop_errand(id);
                Task::none()
            }
            Message::OutputClose => {
                self.reading = None;
                Task::none()
            }
            Message::OutputCopy => self.copy_output(),
            Message::OutputKey(index) => self.press_output_key(index),
            Message::OutputScrolled(at_end) => {
                if let Some(errand) = self.read() {
                    errand.follow = at_end;
                }
                Task::none()
            }
        }
    }

    // --- Drives -----------------------------------------------------------

    /// Puts panes back where they were before a drive or a server was let
    /// go of, when it turned out not to let go: it is still there, and the
    /// panes had only stepped out of its way.
    fn come_back(&mut self, left: Vec<(BrowserId, PathBuf)>) -> Task<Message> {
        let tasks: Vec<Task<Message>> = left
            .into_iter()
            .filter(|(_, was)| was.is_dir())
            .filter_map(|(id, was)| {
                let browser = self.tabs.iter().flat_map(|tab| tab.panes.iter());
                let stayed = browser
                    .filter(|browser| browser.id == id)
                    .any(|browser| browser.back.last() == Some(&was));
                // Only a pane that has not been taken elsewhere since.
                stayed.then(|| self.list_in(id, was, Focus::Top, History::Back))
            })
            .collect();
        Task::batch(tasks)
    }

    /// Tests set the drives themselves, with [`Message::Devices`].
    #[cfg(test)]
    fn load_devices(&self) -> Task<Message> {
        Task::none()
    }

    #[cfg(not(test))]
    fn load_devices(&self) -> Task<Message> {
        Task::perform(
            async {
                tokio::task::spawn_blocking(system::volumes)
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
            },
            Message::Devices,
        )
    }

    /// Goes to a drive, mounting it first when it is not.
    fn open_volume(&mut self, device: &Path) -> Task<Message> {
        let Some(volume) = self.devices.iter().find(|volume| volume.device == device) else {
            return Task::none();
        };
        let there = volume
            .mount_point
            .clone()
            .or_else(|| self.shown_as(volume).map(|remote| remote.path.clone()));
        if let Some(folder) = there {
            return self.list(folder, Focus::Top, History::Push);
        }
        let name = volume.name.clone();
        let volume = volume.clone();
        let device = volume.device.clone();
        self.status = Status::info(if portable::is_portable(&volume) {
            format!("Opening {name}: unlock it, and allow file transfer on its screen…")
        } else {
            format!("Mounting {name}…")
        });
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || system::mount(&volume))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
            },
            move |result| Message::Mounted {
                name: name.clone(),
                device: device.clone(),
                result,
            },
        )
    }

    /// The folder the desktop shows a phone or a camera as, when it is
    /// open: the one it was opened as from here; or, opened by something
    /// else, the only such folder there is, when this is the only such
    /// device. With two phones and no telling which folder is whose,
    /// neither is claimed.
    pub(crate) fn shown_as(&self, volume: &Volume) -> Option<&Remote> {
        if !portable::is_portable(volume) {
            return None;
        }
        let kind = volume.filesystem.as_str();
        let folders = || {
            self.remotes
                .iter()
                .filter(move |remote| remote.portable() == Some(kind))
        };
        if let Some(opened) = self.opened.get(&volume.device)
            && let Some(remote) = folders().find(|remote| opened.starts_with(&remote.path))
        {
            return Some(remote);
        }
        let alone = self
            .devices
            .iter()
            .filter(|other| other.filesystem == volume.filesystem)
            .count()
            == 1;
        let mut folders = folders();
        match (alone, folders.next(), folders.next()) {
            (true, Some(remote), None) => Some(remote),
            _ => None,
        }
    }

    /// What is listed under "Network": the servers, and not the folder of
    /// a phone or a camera that is listed with the drives.
    pub(crate) fn network(&self) -> Vec<&Remote> {
        let with_drives: Vec<&Path> = self
            .devices
            .iter()
            .filter_map(|volume| self.shown_as(volume))
            .map(|remote| remote.path.as_path())
            .collect();
        self.remotes
            .iter()
            .filter(|remote| !with_drives.contains(&remote.path.as_path()))
            .collect()
    }

    /// Unmounts a drive; a removable one is powered off too. Panes showing
    /// it are sent home first, since their folder is about to vanish.
    fn eject_volume(&mut self, device: &Path) -> Task<Message> {
        let Some(volume) = self
            .devices
            .iter()
            .find(|volume| volume.device == device)
            .cloned()
        else {
            return Task::none();
        };
        let Some(mount_point) = volume.mount_point.clone() else {
            self.status = Status::info(format!("{} is not mounted", volume.name));
            return Task::none();
        };

        let refuge = system::refuge(&mount_point);
        let left: Vec<(BrowserId, PathBuf)> = self
            .tabs
            .iter()
            .flat_map(|tab| tab.panes.iter())
            .filter(|browser| browser.cwd.starts_with(&mount_point))
            .map(|browser| (browser.id, browser.cwd.clone()))
            .collect();
        let leave: Vec<Task<Message>> = left
            .iter()
            .map(|(id, _)| self.list_in(*id, refuge.clone(), Focus::Top, History::Push))
            .collect();

        let name = volume.name.clone();
        self.status = Status::info(format!("Ejecting {name}…"));
        let eject = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || system::eject(&volume))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
            },
            move |result| Message::Ejected {
                name: name.clone(),
                result,
                left: left.clone(),
            },
        );
        // Leave the drive first, then let go of it.
        Task::batch(leave).chain(eject)
    }

    /// Tests set the network locations themselves, with
    /// [`Message::Remotes`].
    #[cfg(test)]
    fn load_remotes(&mut self) -> Task<Message> {
        Task::none()
    }

    /// Lists the network locations in the background; one listing at a
    /// time, since a server that has stopped answering can make it slow.
    #[cfg(not(test))]
    fn load_remotes(&mut self) -> Task<Message> {
        if self.remote_scan_running {
            return Task::none();
        }
        self.remote_scan_running = true;
        Task::perform(
            async {
                tokio::task::spawn_blocking(remote::list)
                    .await
                    .unwrap_or_default()
            },
            Message::Remotes,
        )
    }

    /// Keeps the address of a server that was connected to, for the next
    /// time: the latest first, a score of them at most, and never with a
    /// password.
    fn remember_server(&mut self, address: &str) {
        let kept = remote::without_password(address);
        self.servers.retain(|known| *known != kept);
        self.servers.insert(0, kept);
        self.servers.truncate(SERVERS_KEPT);
        let Some(file) = &self.servers_file else {
            return;
        };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text: String = self
            .servers
            .iter()
            .map(|server| format!("{server}\n"))
            .collect();
        // Not worth a complaint over the connection that was just made.
        let _ = std::fs::write(file, text);
    }

    fn connect(&mut self, address: String) -> Task<Message> {
        // Never with a password that was typed into it.
        self.status = Status::info(format!(
            "Connecting to {}…",
            remote::without_password(&address)
        ));
        let wanted = address.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || system::connect(&wanted))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
            },
            move |result| Message::Connected {
                address: address.clone(),
                result,
            },
        )
    }

    /// The network location the current folder is in, if any.
    fn remote_here(&self) -> Option<&Remote> {
        let cwd = &self.browser().cwd;
        self.remotes
            .iter()
            .filter(|remote| cwd.starts_with(&remote.path))
            .max_by_key(|remote| remote.path.as_os_str().len())
    }

    /// Takes a network location down, after sending the panes that show it
    /// home.
    fn disconnect_remote(&mut self, path: &Path) -> Task<Message> {
        let Some(remote) = self
            .remotes
            .iter()
            .find(|remote| remote.path == path)
            .cloned()
        else {
            return Task::none();
        };
        let refuge = system::refuge(&remote.path);
        let left: Vec<(BrowserId, PathBuf)> = self
            .tabs
            .iter()
            .flat_map(|tab| tab.panes.iter())
            .filter(|browser| browser.cwd.starts_with(&remote.path))
            .map(|browser| (browser.id, browser.cwd.clone()))
            .collect();
        let leave: Vec<Task<Message>> = left
            .iter()
            .map(|(id, _)| self.list_in(*id, refuge.clone(), Focus::Top, History::Push))
            .collect();

        // A phone goes by its own name, not the desktop's for its folder.
        let name = self
            .devices
            .iter()
            .find(|volume| {
                self.shown_as(volume)
                    .is_some_and(|shown| shown.path == remote.path)
            })
            .map(|volume| volume.name.clone())
            .unwrap_or_else(|| remote.name.clone());
        let disconnect = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || system::disconnect(&remote))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
            },
            move |result| Message::Disconnected {
                name: name.clone(),
                result,
                left: left.clone(),
            },
        );
        Task::batch(leave).chain(disconnect)
    }

    /// The drive the current folder is on, if it is one that can be ejected.
    fn volume_here(&self) -> Option<&Volume> {
        let cwd = &self.browser().cwd;
        self.devices
            .iter()
            .filter(|volume| {
                volume.ejectable()
                    && volume
                        .mount_point
                        .as_ref()
                        .is_some_and(|mount_point| cwd.starts_with(mount_point))
            })
            .max_by_key(|volume| {
                volume
                    .mount_point
                    .as_ref()
                    .map(|path| path.as_os_str().len())
            })
    }

    /// The places and bookmarks of the sidebar, to go to one by name.
    fn open_places(&mut self) -> Task<Message> {
        let items = self.place_items();
        let mut picker = Picker::new(picker::Kind::Devices, items, &mut self.fuzzy);
        picker.title = Some("Go to a place or bookmark".to_string());
        self.picker = Some(picker);
        operation::focus(picker::INPUT_ID)
    }

    fn place_items(&self) -> Vec<picker::Item> {
        let home = home_dir();
        let mut items: Vec<picker::Item> = self
            .places
            .iter()
            .map(|place| picker::Item {
                label: place.name.clone(),
                detail: format::tilde(&place.path, home.as_deref()),
                target: Target::GoTo(place.path.clone()),
            })
            .collect();
        items.extend(self.bookmarks.iter().map(|mark| picker::Item {
            label: mark.name.clone(),
            detail: format!(
                "bookmark  ·  {}",
                format::tilde(&mark.path, home.as_deref())
            ),
            target: Target::GoTo(mark.path.clone()),
        }));
        for (group, places) in &self.place_groups {
            items.extend(places.iter().map(|place| picker::Item {
                label: place.name.clone(),
                detail: format!(
                    "{group}  ·  {}",
                    format::tilde(&place.path, home.as_deref())
                ),
                target: Target::GoTo(place.path.clone()),
            }));
        }
        items
    }

    /// The drives and servers; with `everything`, the whole sidebar in its
    /// order: places, bookmarks, drives, servers.
    fn open_devices(&mut self, everything: bool) -> Task<Message> {
        let mut items = if everything {
            self.place_items()
        } else {
            Vec::new()
        };
        let volumes = self.devices.iter().map(|volume| picker::Item {
            label: volume.name.clone(),
            detail: if let Some(shown) = self.shown_as(volume) {
                let what = if volume.filesystem == portable::CAMERA {
                    "camera"
                } else {
                    "phone"
                };
                format!("{what}  ·  open  ·  {}", shown.path.display())
            } else if volume.filesystem == portable::CAMERA {
                "camera  ·  switch it on, and to sharing its pictures".to_string()
            } else if portable::is_portable(volume) {
                "phone  ·  unlock it, and allow file transfer on its screen".to_string()
            } else {
                format!(
                    "{}  ·  {}  ·  {}",
                    format::size(volume.size),
                    volume.filesystem,
                    match &volume.mount_point {
                        Some(mount_point) => mount_point.display().to_string(),
                        None => "not mounted".to_string(),
                    }
                )
            },
            target: Target::Volume(volume.device.clone()),
        });
        items.extend(volumes);
        items.extend(self.network().into_iter().map(|remote| picker::Item {
            label: remote.name.clone(),
            detail: format!("network  ·  {}", remote.path.display()),
            target: Target::GoTo(remote.path.clone()),
        }));
        // And the servers connected to before, to connect to again.
        items.extend(self.servers.iter().map(|server| picker::Item {
            label: server.clone(),
            detail: "connect again".to_string(),
            target: Target::Connect(server.clone()),
        }));
        let mut picker = Picker::new(picker::Kind::Devices, items, &mut self.fuzzy);
        if everything {
            picker.title = Some("Go to a place or drive".to_string());
        }
        self.picker = Some(picker);
        operation::focus(picker::INPUT_ID)
    }

    // --- Letters ----------------------------------------------------------

    /// Gives the folder being shown a letter to come back by; its own
    /// letter again takes the letter away. Kept for the next run.
    fn set_letter(&mut self, letter: char) {
        let cwd = self.browser().cwd.clone();
        let name = bookmark_name(&cwd);
        if self.letters.get(&letter) == Some(&cwd) {
            self.letters.remove(&letter);
            self.status = Status::info(format!("{name} no longer has the letter {letter}"));
        } else {
            self.letters.insert(letter, cwd);
            self.status = Status::info(format!("{name} is at {letter}"));
        }
        let Some(file) = &self.letters_file else {
            return;
        };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let lines: String = self
            .letters
            .iter()
            .map(|(letter, folder)| format!("{letter}\t{}\n", folder.display()))
            .collect();
        if let Err(error) = std::fs::write(file, lines) {
            self.status = Status::error(format!("Could not keep the letter: {error}"));
        }
    }

    fn go_to_letter(&mut self, letter: char) -> Task<Message> {
        match self.letters.get(&letter).cloned() {
            Some(folder) if folder.is_dir() => self.list(folder, Focus::Top, History::Push),
            Some(folder) => {
                self.status = Status::error(format!("{} is no longer there", folder.display()));
                Task::none()
            }
            None => {
                self.status = Status::info(format!("No folder has the letter {letter}"));
                Task::none()
            }
        }
    }

    // --- A terminal -------------------------------------------------------

    /// Starts a terminal in the folder being shown: the config's, or the
    /// first of the usual ones that is installed.
    fn open_terminal(&mut self) {
        let cwd = self.browser().cwd.clone();
        // Tests keep to the config: the environment is the machine's.
        let preferred = if cfg!(test) {
            None
        } else {
            std::env::var("TERMINAL").ok()
        };
        let started = terminals(&self.config.general.terminal, preferred.as_deref())
            .iter()
            .any(|command| launch_in(command, Some(&cwd)).is_ok());
        self.status = if started {
            Status::default()
        } else if self.config.general.terminal.trim().is_empty() {
            Status::error("No terminal was found; name one as terminal under [general]")
        } else {
            Status::error(format!(
                "Could not start the terminal {:?}",
                self.config.general.terminal
            ))
        };
    }

    /// Opens a file: with the desktop's application for it, unless it is a
    /// program, which is run, after asking unless the config says not to.
    fn open_file(&mut self, path: PathBuf) -> Task<Message> {
        use dhd_config::Programs;

        let found = match self.config.general.programs {
            Programs::Open => None,
            Programs::Ask | Programs::Run => dhd_core::run::runnable(&path),
        };
        match found {
            None => self.open_with_the_desktop(path),
            Some(runnable) if self.config.general.programs == Programs::Run && runnable.allowed => {
                self.start(path, runnable, false)
            }
            Some(runnable) => {
                self.status = Status::default();
                self.prompt = Some(Prompt::Run { path, runnable });
                Task::none()
            }
        }
    }

    /// Opens a file that is inside an archive: a copy of it is unpacked
    /// first, and that is what is opened.
    fn open_from_archive(&mut self, path: PathBuf) -> Task<Message> {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (Some(place), Some(cache)) = (dhd_core::inside::place(&path), self.unpacked.clone())
        else {
            self.status = Status::error(format!("There is nowhere to unpack {name} to"));
            return Task::none();
        };
        self.status = Status::info(format!("Unpacking {name}…"));
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    dhd_core::inside::fetch(&place, &cache, &Control::new())
                        .map_err(|error| error.to_string())
                })
                .await
                .unwrap_or_else(|error| Err(error.to_string()))
            },
            move |fetched| Message::Fetched {
                name: name.clone(),
                fetched,
            },
        )
    }

    fn open_with_the_desktop(&mut self, path: PathBuf) -> Task<Message> {
        let name = bookmark_name(&path);
        match open_externally(&path) {
            Ok(()) => {
                self.status = Status::info(format!("Opened {name}"));
                self.note_opened(&path);
                let opened = dhd_plugin::Detail::Path(path);
                self.tell("open", Told::Happened, vec![("opened", opened)])
            }
            Err(error) => {
                self.status = Status::error(format!("Could not open {name}: {error}"));
                Task::none()
            }
        }
    }

    // --- Drag and drop ---------------------------------------------------

    /// Whether to speak of yanking, as the vim keymap's users do, or of
    /// copying, as everyone else does.
    pub(crate) fn vim_words(&self) -> bool {
        self.config.keymap.preset == dhd_config::Preset::Vim
    }

    /// Puts files copied or cut here on the desktop's clipboard.
    #[cfg(not(test))]
    fn offer_files(&self, files: crate::clip::Files) {
        if self.config.general.clipboard {
            // Out of the way: it talks to the compositor. Counted, so
            // that a paste straight after waits for it to be there.
            let busy = self.clip_busy.clone();
            busy.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            std::thread::spawn(move || {
                let _ = crate::clip::offer(&files);
                busy.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            });
        }
    }

    /// Tests leave the real clipboard alone and note what would have gone
    /// there.
    #[cfg(test)]
    fn offer_files(&self, files: crate::clip::Files) {
        if self.config.general.clipboard {
            tests::CLIPBOARD.with_borrow_mut(|held| *held = Some(files));
        }
    }

    /// Takes whatever files the desktop's clipboard holds off it. Text
    /// there is left alone.
    #[cfg(not(test))]
    fn offer_no_files(&self) {
        if self.config.general.clipboard {
            let busy = self.clip_busy.clone();
            busy.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            std::thread::spawn(move || {
                if crate::clip::read().is_some() {
                    crate::clip::clear();
                }
                busy.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            });
        }
    }

    #[cfg(test)]
    fn offer_no_files(&self) {
        if self.config.general.clipboard {
            tests::CLIPBOARD.with_borrow_mut(|held| *held = None);
        }
    }

    /// Takes files off the desktop's clipboard, if they are still what it
    /// holds: they were cut and have moved, or the cut was called off.
    /// Anything else there, text or files copied since, is left alone.
    #[cfg(not(test))]
    fn forget_clipboard(&self, paths: Vec<PathBuf>) {
        if self.config.general.clipboard && !paths.is_empty() {
            let busy = self.clip_busy.clone();
            busy.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            std::thread::spawn(move || {
                if crate::clip::read().is_some_and(|held| holds_these(&held.paths, &paths)) {
                    crate::clip::clear();
                }
                busy.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            });
        }
    }

    #[cfg(test)]
    fn forget_clipboard(&self, paths: Vec<PathBuf>) {
        if self.config.general.clipboard && !paths.is_empty() {
            tests::CLIPBOARD.with_borrow_mut(|held| {
                if held
                    .as_ref()
                    .is_some_and(|held| holds_these(&held.paths, &paths))
                {
                    *held = None;
                }
            });
        }
    }

    /// Asks the desktop's clipboard what files it holds, for a paste into
    /// the folder in front now: the answer takes a moment, and the paste
    /// goes where it was asked for.
    #[cfg(not(test))]
    fn read_clipboard(&self, link: bool) -> Task<Message> {
        let dest = self.browser().cwd.clone();
        if !self.config.general.clipboard {
            return Task::done(Message::Clipboard {
                files: None,
                link,
                dest,
            });
        }
        let busy = self.clip_busy.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    // What was copied here a moment ago may still be on
                    // its way to the clipboard.
                    let patience = std::time::Instant::now();
                    while busy.load(std::sync::atomic::Ordering::SeqCst) > 0
                        && patience.elapsed() < CLIPBOARD_WAIT
                    {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    // The program that holds the clipboard is asked for
                    // what it holds. One that never answers must not
                    // swallow the paste: after a moment it is taken to
                    // hold nothing, and what was copied here is pasted.
                    let (answer, answered) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = answer.send(crate::clip::read());
                    });
                    answered.recv_timeout(CLIPBOARD_WAIT).ok().flatten()
                })
                .await
                .ok()
                .flatten()
            },
            move |files| Message::Clipboard {
                files,
                link,
                dest: dest.clone(),
            },
        )
    }

    #[cfg(test)]
    fn read_clipboard(&self, link: bool) -> Task<Message> {
        let files = tests::CLIPBOARD
            .with_borrow(Clone::clone)
            .filter(|_| self.config.general.clipboard);
        Task::done(Message::Clipboard {
            files,
            link,
            dest: self.browser().cwd.clone(),
        })
    }

    /// Pastes into `dest`: what the desktop's clipboard holds, or failing
    /// that what was last copied here. With `link`, links to them.
    fn paste_from(
        &mut self,
        held: Option<crate::clip::Files>,
        link: bool,
        dest: PathBuf,
    ) -> Task<Message> {
        // The answer comes a moment after the key: something may be being
        // asked by now.
        if self.prompt.is_some() || self.picker.is_some() || self.props.is_some() {
            return Task::none();
        }
        // A copy or cut that was called off here is not pasted because
        // the clipboard has yet to hear of it.
        let held = held.filter(|held| {
            !self
                .called_off
                .as_ref()
                .is_some_and(|gone| holds_these(&held.paths, gone))
        });
        let (paths, cut) = match (held, self.yanked.clone()) {
            // Still what was copied here.
            (Some(held), Some(yank)) if held.paths == yank.paths => (yank.paths, yank.cut),
            // Something copied elsewhere since: what was copied here is
            // no longer what a paste means.
            (Some(held), _) => {
                self.yanked = None;
                (held.paths, held.cut)
            }
            (None, Some(yank)) => (yank.paths, yank.cut),
            (None, None) => {
                self.status = Status::info("Nothing to paste: copy or cut something first");
                return Task::none();
            }
        };
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| path.symlink_metadata().is_ok() || in_archive(path))
            .collect();
        if paths.is_empty() {
            self.status = Status::info("What was copied is no longer there");
            return Task::none();
        }
        if link && paths.iter().any(|path| in_archive(path)) {
            self.status = Status::error("A link cannot lead into an archive: paste a copy instead");
            return Task::none();
        }
        if link {
            // What they lead to stays where it is; and stays copied, cut
            // or not, since nothing was done to it.
            return self.spawn(Op::Link {
                sources: paths,
                dest,
            });
        }
        self.paste_into(paths, dest, cut)
    }

    /// Puts files into a folder: copies, or with `cut` moves. Where a name
    /// is taken, what happens is asked first.
    fn paste_into(&mut self, paths: Vec<PathBuf>, dest: PathBuf, cut: bool) -> Task<Message> {
        if dhd_core::inside::place(&dest).is_some() {
            self.status = Status::error(INTO_ARCHIVE);
            return Task::none();
        }
        let clashing = ops::clashes(&paths, &dest);
        let asks = !clashing.is_empty();
        self.prompt = Some(Prompt::Clash {
            sources: paths,
            dest,
            cut,
            clashing,
        });
        if asks {
            self.status = Status::default();
            Task::none()
        } else {
            self.answer_clash(Some(ops::Clash::KeepBoth))
        }
    }

    /// Asks for drag and drop, the first time it is wanted and not before
    /// there is a window to ask.
    fn want_dnd(&mut self) -> Task<Message> {
        if self.dnd_asked || !self.config.general.drag_and_drop {
            return Task::none();
        }
        self.dnd_asked = true;
        self.ask_for_dnd()
    }

    /// Asks the window for what drag and drop needs of it.
    #[cfg(not(test))]
    fn ask_for_dnd(&self) -> Task<Message> {
        with_window(|id| window::run(id, native)).map(Message::Native)
    }

    /// Tests have no window, and must not reach the desktop.
    #[cfg(test)]
    fn ask_for_dnd(&self) -> Task<Message> {
        Task::none()
    }

    fn start_dnd(&mut self, handles: Option<(usize, usize)>) {
        let Some((display, surface)) = handles else {
            return;
        };
        let send = self.drops.send.clone();
        // SAFETY: these are the live window's own display and surface,
        // handed over by the window toolkit, and the window lasts as long
        // as the program does.
        self.dnd = unsafe {
            crate::dnd::Dnd::start(display, surface, move |event| {
                let _ = send.unbounded_send(event);
            })
        };
    }

    /// Makes a drag of the press that began at `pressed_at`, if it began
    /// on a row: of that row, or of everything marked if it is among them.
    fn drag_row(&mut self, pressed_at: std::time::Instant) {
        let Some((browser, index, row_at)) = self.pressed_row.take() else {
            return;
        };
        // The same press, heard of two ways.
        let apart = pressed_at
            .max(row_at)
            .duration_since(pressed_at.min(row_at));
        if apart > Duration::from_millis(400)
            || !self.config.general.drag_and_drop
            || self.prompt.is_some()
            || self.picker.is_some()
            || self.menu.is_some()
        {
            return;
        }
        let Some(pane) = self.tab().panes.iter().find(|pane| pane.id == browser) else {
            return;
        };
        let Some(entry) = pane.entries.get(index) else {
            return;
        };
        // What is inside an archive is not a file another program could
        // take: it is copied out with the keys.
        if pane.within.is_some() {
            return;
        }
        let paths = if pane.marked.contains(&entry.path) {
            pane.targets()
        } else {
            vec![entry.path.clone()]
        };
        // They may be dropped back on the window: on a folder in a list,
        // or on the other pane. Not from the trash, which is put back from.
        // Nor from the files opened lately, which are only copied from.
        let within = !pane.cwd.starts_with(self.bin.home()) && !self.is_recent(&pane.cwd);
        self.dragging = Some((pane.cwd.clone(), paths.clone()));
        self.begin_drag(paths, within);
    }

    #[cfg(not(test))]
    fn begin_drag(&self, paths: Vec<PathBuf>, within: bool) {
        if let Some(dnd) = &self.dnd {
            dnd.drag(paths, within);
        }
    }

    /// Tests have no compositor to drag across: what would be dragged is
    /// only written down.
    #[cfg(test)]
    fn begin_drag(&self, paths: Vec<PathBuf>, within: bool) {
        let _ = &self.dnd;
        tests::DRAGGED.with_borrow_mut(|dragged| dragged.push((paths, within)));
    }

    /// How far down the window the rows of the file lists begin: under
    /// the header, the tabs when there are any, a split pane's title and
    /// the column titles. Worked out as [`Self::estimated_viewport`] is: a
    /// list only says where it is once it is long enough to scroll.
    pub(crate) fn list_top(&self) -> f32 {
        let mut top = self.body_top() + self.style.row_height;
        if self.tab().is_split() {
            top += self.style.row_height;
        }
        top
    }

    /// How far down the window the panes begin: under the header, and the
    /// tabs when there are any.
    pub(crate) fn body_top(&self) -> f32 {
        let style = &self.style;
        let mut top = style.header_height() + 1.0;
        if self.framed() {
            top += 1.0;
        }
        if self.tabs.len() > 1 {
            top += style.bar_height() + 1.0;
        }
        top
    }

    /// Where files dragged to this place in the window would land: in the
    /// folder whose row they are over, or else in the list they are over.
    /// Off the lists it is the one in front. For a drag that began in this
    /// window, never the folder it began in, where a drop would change
    /// nothing, nor a folder that is itself being dragged.
    fn landing(&self, at: Point, own: bool) -> Option<Landing> {
        // A place in the sidebar takes what is dropped on it.
        if let Some(folder) = self.place_at(at) {
            // The sidebar of a test shows the real home's places. Nothing
            // of a test's is ever dropped into one: only into folders of
            // its own, which are temporary ones.
            #[cfg(test)]
            if !folder.starts_with(std::env::temp_dir()) {
                return None;
            }
            let dragging = self.dragging.as_ref().filter(|_| own);
            let refused = folder.starts_with(self.bin.home())
                || self.is_recent(&folder)
                || dragging.is_some_and(|(from, paths)| {
                    *from == folder || paths.iter().any(|path| folder.starts_with(path))
                });
            return (!refused).then(|| Landing {
                browser: self.browser().id,
                row: None,
                folder,
                place: true,
            });
        }
        let id = self.pane_at(at.x).unwrap_or(self.browser().id);
        let pane = self.tab().panes.iter().find(|pane| pane.id == id)?;
        if pane.cwd.starts_with(self.bin.home()) || self.is_recent(&pane.cwd) {
            return None;
        }
        let dragging = self.dragging.as_ref().filter(|_| own);
        let over_list = self.pane_at(at.x) == Some(id);
        let row = self
            .entry_at(pane, at)
            .filter(|_| over_list)
            .filter(|index| {
                let entry = &pane.entries[*index];
                entry.is_dir && dragging.is_none_or(|(_, paths)| !paths.contains(&entry.path))
            });
        let folder = match row {
            Some(index) => pane.entries[index].path.clone(),
            None => pane.cwd.clone(),
        };
        if dragging.is_some_and(|(from, _)| *from == folder) {
            return None;
        }
        Some(Landing {
            browser: id,
            row,
            folder,
            place: false,
        })
    }

    /// Takes files dropped on the window, at `at` in it. From somewhere
    /// else they are copied into the folder or list they were dropped on.
    /// Dragged from one of this window's own lists, what to do is asked
    /// where they were dropped: move or copy.
    fn drop_in(&mut self, paths: Vec<PathBuf>, at: Point, own: bool) -> Task<Message> {
        let landing = self.landing(at, own);
        let onto = self.pane_at(at.x).unwrap_or(self.browser().id);
        let into_trash = self
            .tab()
            .panes
            .iter()
            .any(|pane| pane.id == onto && pane.cwd.starts_with(self.bin.home()));
        let into_recent = self
            .tab()
            .panes
            .iter()
            .any(|pane| pane.id == onto && self.is_recent(&pane.cwd));
        self.drop_over = None;
        self.drop_place = None;
        if own {
            self.dragging = None;
        }
        if self.prompt.is_some() || self.picker.is_some() || self.props.is_some() {
            self.status = Status::info("Answer what is asked first, then drop again");
            return Task::none();
        }
        self.menu = None;
        let Some(landing) = landing else {
            if into_trash {
                self.status =
                    Status::info("Nothing is dropped into the trash. Use trash on it instead");
            } else if into_recent {
                self.status = Status::info(INTO_RECENT);
            }
            return Task::none();
        };
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| path.symlink_metadata().is_ok())
            .collect();
        if paths.is_empty() {
            return Task::none();
        }
        if !own {
            return self.land(paths, landing, false);
        }
        // Into a folder in a list or a place in the sidebar, the menu
        // says which.
        let (moving, copying) = if landing.row.is_some() || landing.place {
            let name = bookmark_name(&landing.folder);
            (format!("Move into {name}"), format!("Copy into {name}"))
        } else {
            ("Move here".to_string(), "Copy here".to_string())
        };
        let item = |title: &str, keys: &str, what: MenuDo| MenuItem::Do {
            title: title.to_string(),
            keys: keys.to_string(),
            what,
        };
        self.forget_keys();
        self.menu = Some(Menu {
            at: Some(at),
            items: vec![
                item(
                    &moving,
                    "enter",
                    MenuDo::Land {
                        paths: paths.clone(),
                        landing: landing.clone(),
                        cut: true,
                    },
                ),
                item(
                    &copying,
                    "",
                    MenuDo::Land {
                        paths,
                        landing,
                        cut: false,
                    },
                ),
                MenuItem::Line,
                item("Cancel", "esc", MenuDo::Nothing),
            ],
            cursor: 0,
        });
        Task::none()
    }

    /// Puts files where they were dropped: moves them there, or copies
    /// them. The list they were dropped on then has the keyboard.
    fn land(&mut self, paths: Vec<PathBuf>, landing: Landing, cut: bool) -> Task<Message> {
        let tab = &mut self.tabs[self.active];
        let Some(pane) = tab.panes.iter().position(|pane| pane.id == landing.browser) else {
            return Task::none();
        };
        tab.focus = pane;
        // What has gone elsewhere is no longer marked where it was.
        for pane in &mut tab.panes {
            pane.marked.retain(|marked| !paths.contains(marked));
        }
        self.paste_into(paths, landing.folder, cut)
    }

    // --- Menus -----------------------------------------------------------

    /// Puts up the menu for a row, a folder or a place.
    fn open_menu(&mut self, on: MenuOn, at: Option<Point>) -> Task<Message> {
        if self.prompt.is_some() || self.picker.is_some() {
            return Task::none();
        }
        let items = match on {
            MenuOn::Row { browser, index } => {
                if !self.press_row(browser, index) {
                    return Task::none();
                }
                // A click on something that is not marked is about that
                // thing alone; on one that is, about everything marked.
                let clicked = self.browser().current().map(|entry| entry.path.clone());
                if clicked.is_some_and(|path| !self.browser().marked.contains(&path)) {
                    self.browser_mut().marked.clear();
                }
                self.row_menu()
            }
            MenuOn::Folder(browser) => {
                let tab = &mut self.tabs[self.active];
                let Some(pane) = tab.panes.iter().position(|pane| pane.id == browser) else {
                    return Task::none();
                };
                tab.focus = pane;
                self.folder_menu()
            }
            MenuOn::Place(path) => self.place_menu(&path),
            MenuOn::Volume(device) => self.volume_menu(&device),
            MenuOn::Remote(path) => self.remote_menu(&path),
        };
        if items.is_empty() {
            return Task::none();
        }
        let first = items
            .iter()
            .position(|item| *item != MenuItem::Line)
            .unwrap_or(0);
        self.forget_keys();
        self.menu = Some(Menu {
            at,
            items,
            cursor: first,
        });
        Task::none()
    }

    /// A menu item that does what an action does, naming the action's key.
    fn menu_action(&self, action: Action) -> MenuItem {
        self.menu_item(action.title(), action)
    }

    /// The same under a title that fits the menu better than the action's.
    fn menu_item(&self, title: &str, action: Action) -> MenuItem {
        MenuItem::Do {
            title: title.to_string(),
            keys: self
                .keymap
                .keys_for(action)
                .into_iter()
                .next()
                .unwrap_or_default(),
            what: MenuDo::Action(action),
        }
    }

    /// What can be done with the entry the cursor is on, or with the
    /// marked ones.
    fn row_menu(&self) -> Vec<MenuItem> {
        let Some(entry) = self.browser().current() else {
            return self.folder_menu();
        };
        let several = self.browser().marked.len() > 1;
        if self.in_trash() {
            return vec![
                self.menu_item("Put back", Action::Restore),
                self.menu_item("Delete for good", Action::Delete),
                MenuItem::Line,
                self.menu_item("Copy", Action::Yank),
                self.menu_action(Action::CopyPath),
                MenuItem::Line,
                self.menu_action(Action::EmptyTrash),
            ];
        }
        if self.browser().within.is_some() {
            return vec![
                self.menu_action(Action::Open),
                MenuItem::Line,
                self.menu_item("Copy", Action::Yank),
                self.menu_action(Action::CopyPath),
            ];
        }
        if self.in_recent() {
            let mut items = vec![self.menu_action(Action::Open)];
            if !entry.is_dir && self.pick.is_none() {
                items.push(self.menu_item("Open with…", Action::OpenWith));
            }
            items.extend([
                self.menu_item("Go to where it is", Action::ParentDir),
                MenuItem::Line,
                self.menu_item("Copy", Action::Yank),
                self.menu_action(Action::CopyPath),
                MenuItem::Line,
                self.menu_item("Leave out of this list", Action::Trash),
            ]);
            if self.pick.is_none() {
                items.extend([
                    MenuItem::Line,
                    self.menu_item("Properties", Action::Properties),
                ]);
            }
            return items;
        }
        let picking = self.pick.is_some();
        let mut items = vec![self.menu_action(Action::Open)];
        if entry.is_dir && !several && !picking {
            items.push(MenuItem::Do {
                title: "Open in a new tab".to_string(),
                keys: String::new(),
                what: MenuDo::OpenInTab(entry.path.clone()),
            });
        }
        if !entry.is_dir && !picking {
            items.push(self.menu_item("Open with…", Action::OpenWith));
        }
        // Whatever opening it does: a package or a disc is an archive too.
        if !entry.is_dir && !several && !picking && archive::is_archive(&entry.name) {
            items.push(MenuItem::Do {
                title: "Look inside".to_string(),
                keys: String::new(),
                what: MenuDo::Open(entry.path.clone()),
            });
        }
        items.push(MenuItem::Line);
        items.push(self.menu_action(Action::Cut));
        items.push(self.menu_item("Copy", Action::Yank));
        // Always: what there is to paste may be in another program.
        items.push(self.menu_action(Action::Paste));
        items.push(self.menu_item("Copy the path", Action::CopyPath));
        items.push(MenuItem::Line);
        items.push(self.menu_item(
            if several {
                "Rename together…"
            } else {
                "Rename…"
            },
            Action::Rename,
        ));
        if archive::is_archive(&entry.name) {
            items.push(self.menu_item("Extract here", Action::Extract));
            items.push(self.menu_item("Extract to…", Action::ExtractTo));
            items.push(self.menu_item("Extract and trash the archive", Action::ExtractTrash));
        }
        items.push(self.menu_item("Compress…", Action::Compress));
        items.push(MenuItem::Line);
        items.push(self.menu_action(Action::Trash));
        items.push(self.menu_action(Action::Delete));
        // What plugins have to offer for this, or for all that is marked.
        let offered = self.plugin_menu_items();
        if !offered.is_empty() && !picking {
            items.push(MenuItem::Line);
            items.extend(offered);
        }
        items.push(MenuItem::Line);
        if !picking {
            items.push(self.menu_item("SHA-256…", Action::Checksum));
        }
        items.push(self.menu_item("Properties", Action::Properties));
        items
    }

    /// The plugin commands that asked to be in the menu of what the menu
    /// is about: the entry under the cursor, or every marked one.
    fn plugin_menu_items(&self) -> Vec<MenuItem> {
        let browser = self.browser();
        let about: Vec<&Entry> = if browser.marked.is_empty() {
            browser.current().into_iter().collect()
        } else {
            browser
                .entries
                .iter()
                .filter(|entry| browser.marked.contains(&entry.path))
                .collect()
        };
        if about.is_empty() {
            return Vec::new();
        }
        self.plugins
            .commands()
            .iter()
            .filter(|command| {
                about
                    .iter()
                    .all(|entry| command.menu.offers(&entry.name, entry.is_dir))
            })
            .map(|command| MenuItem::Do {
                title: command.title.clone(),
                keys: self
                    .keymap
                    .keys_for_command(&command.name)
                    .into_iter()
                    .next()
                    .unwrap_or_default(),
                what: MenuDo::Command(command.name.clone()),
            })
            .collect()
    }

    /// What can be done in the folder the list shows.
    fn folder_menu(&self) -> Vec<MenuItem> {
        if self.browser().cwd.starts_with(self.bin.home()) {
            return vec![
                self.menu_action(Action::EmptyTrash),
                MenuItem::Line,
                self.menu_action(Action::Refresh),
            ];
        }
        if self.in_recent() {
            return vec![self.menu_action(Action::Refresh)];
        }
        if self.browser().within.is_some() {
            return vec![
                self.menu_item("Leave the archive", Action::ParentDir),
                MenuItem::Line,
                self.menu_action(Action::Refresh),
            ];
        }
        let mut items = vec![
            self.menu_item("New folder…", Action::NewDir),
            self.menu_item("New file…", Action::NewFile),
            // Always: what there is to paste may be in another program.
            self.menu_action(Action::Paste),
        ];
        if self.yanked.is_some() {
            items.push(self.menu_action(Action::PasteLink));
        }
        items.push(MenuItem::Line);
        items.push(self.menu_action(Action::Terminal));
        items.push(self.menu_item("Open this folder with…", Action::OpenFolderWith));
        let cwd = &self.browser().cwd;
        let bookmarked = self.bookmarks.iter().any(|mark| mark.path == *cwd);
        if !self.places.iter().any(|place| place.path == *cwd) {
            items.push(self.menu_item(
                if bookmarked {
                    "Remove the bookmark"
                } else {
                    "Bookmark this folder"
                },
                Action::Bookmark,
            ));
        }
        items.push(MenuItem::Line);
        items.push(self.menu_action(Action::MarkAll));
        items.push(self.menu_item("Mark by a pattern…", Action::MarkPattern));
        items.push(self.menu_item(
            if self.show_hidden {
                "Hide hidden files"
            } else {
                "Show hidden files"
            },
            Action::ToggleHidden,
        ));
        items.push(self.menu_item(
            if self.grid(self.browser()).is_some() {
                "Show as a list"
            } else {
                "Show as a grid"
            },
            Action::ToggleGrid,
        ));
        items.push(self.menu_action(Action::Refresh));
        items.push(MenuItem::Line);
        // Of the folder being shown, not of the row the cursor is on.
        items.push(MenuItem::Do {
            title: "Properties of this folder".to_string(),
            keys: String::new(),
            what: MenuDo::Properties(cwd.clone()),
        });
        items
    }

    /// What can be done with a folder in the sidebar.
    fn place_menu(&self, path: &Path) -> Vec<MenuItem> {
        let plain = |title: &str, what: MenuDo| MenuItem::Do {
            title: title.to_string(),
            keys: String::new(),
            what,
        };
        let mut items = vec![
            plain("Open", MenuDo::Open(path.to_path_buf())),
            plain("Open in a new tab", MenuDo::OpenInTab(path.to_path_buf())),
        ];
        if let Some(at) = self.bookmarks.iter().position(|mark| mark.path == path) {
            items.push(MenuItem::Line);
            items.push(plain(
                "Rename the bookmark…",
                MenuDo::NameBookmark(path.to_path_buf()),
            ));
            if at > 0 {
                items.push(plain(
                    "Move up",
                    MenuDo::MoveBookmark(path.to_path_buf(), true),
                ));
            }
            if at + 1 < self.bookmarks.len() {
                items.push(plain(
                    "Move down",
                    MenuDo::MoveBookmark(path.to_path_buf(), false),
                ));
            }
            items.push(plain(
                "Remove the bookmark",
                MenuDo::RemoveBookmark(path.to_path_buf()),
            ));
        }
        if path == self.bin.home() {
            items.push(MenuItem::Line);
            items.push(self.menu_action(Action::EmptyTrash));
        } else if !self.is_recent(path) {
            items.push(MenuItem::Line);
            items.push(plain("Properties", MenuDo::Properties(path.to_path_buf())));
        }
        items
    }

    /// The menu of a drive in the sidebar. One that is not mounted can
    /// only be mounted; nothing else is known of it yet.
    fn volume_menu(&self, device: &Path) -> Vec<MenuItem> {
        let plain = |title: &str, what: MenuDo| MenuItem::Do {
            title: title.to_string(),
            keys: String::new(),
            what,
        };
        let Some(volume) = self.devices.iter().find(|volume| volume.device == device) else {
            return Vec::new();
        };
        // A phone that is open has the menu of the folder it is shown as:
        // it can be let go of where the desktop lets it be.
        if let Some(shown) = self.shown_as(volume) {
            return self.remote_menu(&shown.path);
        }
        let Some(mount_point) = &volume.mount_point else {
            let title = if portable::is_portable(volume) {
                "Open"
            } else {
                "Mount and open"
            };
            return vec![plain(title, MenuDo::Mount(device.to_path_buf()))];
        };
        let mut items = vec![
            plain("Open", MenuDo::Open(mount_point.clone())),
            plain("Open in a new tab", MenuDo::OpenInTab(mount_point.clone())),
        ];
        if volume.ejectable() {
            items.push(MenuItem::Line);
            // What the button beside it does: one that can be unplugged
            // is powered off as well.
            let title = if volume.removable { "Eject" } else { "Unmount" };
            items.push(plain(title, MenuDo::Eject(device.to_path_buf())));
        }
        items.push(MenuItem::Line);
        items.push(plain("Properties", MenuDo::Properties(mount_point.clone())));
        items
    }

    /// The menu of a server in the sidebar.
    fn remote_menu(&self, path: &Path) -> Vec<MenuItem> {
        let plain = |title: &str, what: MenuDo| MenuItem::Do {
            title: title.to_string(),
            keys: String::new(),
            what,
        };
        let Some(remote) = self.remotes.iter().find(|remote| remote.path == path) else {
            return Vec::new();
        };
        let mut items = vec![
            plain("Open", MenuDo::Open(path.to_path_buf())),
            plain("Open in a new tab", MenuDo::OpenInTab(path.to_path_buf())),
        ];
        // Only what DHD can take down, as with the button beside it.
        if remote.via == dhd_core::remote::Via::Gvfs {
            items.push(MenuItem::Line);
            items.push(plain("Disconnect", MenuDo::Disconnect(path.to_path_buf())));
        }
        items.push(MenuItem::Line);
        items.push(plain("Properties", MenuDo::Properties(path.to_path_buf())));
        items
    }

    /// Does what an item of the menu stands for, and puts the menu away.
    fn pick_menu(&mut self, index: usize) -> Task<Message> {
        let Some(menu) = self.menu.take() else {
            return Task::none();
        };
        match menu.items.get(index) {
            Some(MenuItem::Do { what, .. }) => match what.clone() {
                MenuDo::Action(action) => self.run(action),
                MenuDo::Open(path) => self.list(path, Focus::Top, History::Push),
                MenuDo::OpenInTab(path) => {
                    let opened = self.new_tab();
                    let listed = self.list(path, Focus::Top, History::Push);
                    Task::batch([opened, listed])
                }
                MenuDo::RemoveBookmark(path) => {
                    if self.bookmarks.iter().any(|mark| mark.path == path) {
                        self.toggle_bookmark_of(path);
                    }
                    Task::none()
                }
                MenuDo::Land {
                    paths,
                    landing,
                    cut,
                } => self.land(paths, landing, cut),
                MenuDo::Mount(device) => self.open_volume(&device),
                MenuDo::Eject(device) => self.eject_volume(&device),
                MenuDo::Disconnect(path) => self.disconnect_remote(&path),
                MenuDo::NameBookmark(path) => {
                    let Some(mark) = self.bookmarks.iter().find(|mark| mark.path == path) else {
                        return Task::none();
                    };
                    self.status = Status::default();
                    self.prompt = Some(Prompt::NameBookmark {
                        input: mark.name.clone(),
                        path,
                    });
                    operation::focus(PROMPT_ID)
                }
                MenuDo::MoveBookmark(path, up) => {
                    self.move_bookmark(&path, up);
                    Task::none()
                }
                MenuDo::Properties(path) => self.open_props(vec![path]),
                MenuDo::Command(name) => self.run_command(name),
                MenuDo::Nothing => Task::none(),
            },
            Some(MenuItem::Line) | None => Task::none(),
        }
    }

    /// Keys while a menu is up: along it, into it, or away from it.
    fn on_menu_key(&mut self, chord: Chord) -> Task<Message> {
        use dhd_config::KeyName;

        let Some(menu) = &mut self.menu else {
            return Task::none();
        };
        match chord.key {
            KeyName::Down | KeyName::Char('j') | KeyName::Tab => menu.step(1),
            KeyName::Up | KeyName::Char('k') => menu.step(-1),
            KeyName::Enter | KeyName::Char('l') | KeyName::Right | KeyName::Space => {
                let index = menu.cursor;
                return self.pick_menu(index);
            }
            // Any other key puts it away and does nothing more.
            _ => self.menu = None,
        }
        Task::none()
    }

    // --- Properties --------------------------------------------------------

    /// Shows what there is to know about these: one thing in full, or
    /// several added together.
    fn open_props(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        use dhd_core::props;

        if self.prompt.is_some() || self.picker.is_some() || paths.is_empty() {
            return Task::none();
        }
        self.close_props();
        let facts = match paths.as_slice() {
            [one] => match props::facts(one) {
                Ok(facts) => Some(facts),
                Err(error) => {
                    self.status = Status::error(error.to_string());
                    return Task::none();
                }
            },
            _ => None,
        };
        self.menu = None;
        self.forget_keys();
        self.last_job_id += 1;
        let id = self.last_job_id;
        let control = Arc::new(Control::new());
        // A file's size is known already; what folders hold, or several
        // things together, is added up out of the way.
        let plain = facts.as_ref().filter(|facts| !facts.is_dir);
        let (holds, measure) = match plain {
            Some(facts) => (
                Holds::Known(props::Tally {
                    bytes: facts.size,
                    files: 1,
                    ..props::Tally::default()
                }),
                Task::none(),
            ),
            None => {
                // A link to a folder: what the folder holds, as the label
                // says, and not the few bytes of the link.
                let paths: Vec<PathBuf> = match &facts {
                    Some(facts) if facts.kind == props::Kind::Link => {
                        vec![std::fs::canonicalize(&facts.path).unwrap_or(facts.path.clone())]
                    }
                    _ => paths.clone(),
                };
                let control = control.clone();
                let measure = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || props::measure(&paths, &control))
                            .await
                            .ok()
                            .flatten()
                    },
                    move |tally| Message::Measured(id, tally),
                );
                (Holds::Measuring, measure)
            }
        };
        self.status = Status::default();
        self.props = Some(Props {
            paths,
            facts,
            holds,
            cursor: 0,
            complaint: None,
            id,
            control,
        });
        measure
    }

    /// Puts the properties away, and stops any adding up still going on.
    fn close_props(&mut self) {
        if let Some(props) = self.props.take() {
            props.control.cancel();
        }
    }

    /// Turns one of the nine permissions on or off: 0 is the owner's
    /// reading, 8 is everyone else's running. It is done at once.
    fn toggle_mode(&mut self, bit: usize) -> Task<Message> {
        let in_trash = self.browser().cwd.starts_with(self.bin.home());
        let Some(props) = &mut self.props else {
            return Task::none();
        };
        let Some(facts) = props.facts.as_mut().filter(|_| bit < 9) else {
            return Task::none();
        };
        props.cursor = bit;
        if in_trash {
            props.complaint = Some("Nothing is changed in the trash. Put it back first".into());
            return Task::none();
        }
        let mode = facts.mode ^ (0o400 >> bit);
        match dhd_core::props::set_mode(&facts.path, mode) {
            Ok(()) => {
                facts.mode = mode;
                props.complaint = None;
                self.refresh()
            }
            Err(error) => {
                props.complaint = Some(error.to_string());
                Task::none()
            }
        }
    }

    fn on_props_key(&mut self, chord: Chord) -> Task<Message> {
        use dhd_config::KeyName;

        let Some(props) = &mut self.props else {
            return Task::none();
        };
        // The switches are three rows of three.
        let (row, column) = (props.cursor / 3, props.cursor % 3);
        let to = |row: usize, column: usize| row.min(2) * 3 + column.min(2);
        match chord.key {
            KeyName::Left | KeyName::Char('h') => props.cursor = to(row, column.saturating_sub(1)),
            KeyName::Right | KeyName::Char('l') => props.cursor = to(row, column + 1),
            KeyName::Up | KeyName::Char('k') => props.cursor = to(row.saturating_sub(1), column),
            KeyName::Down | KeyName::Char('j') => props.cursor = to(row + 1, column),
            KeyName::Tab => props.cursor = (props.cursor + 1) % 9,
            KeyName::Space | KeyName::Char('x') => {
                let bit = props.cursor;
                return self.toggle_mode(bit);
            }
            KeyName::Escape | KeyName::Enter | KeyName::Char('q' | 'n') => self.close_props(),
            _ => {}
        }
        Task::none()
    }

    /// Whether the list in front is the trash itself.
    pub(crate) fn in_trash(&self) -> bool {
        self.browser().cwd == self.bin.home()
    }

    /// Where the trash is listed from.
    pub(crate) fn trash_home(&self) -> PathBuf {
        self.bin.home()
    }

    /// Whether the list in front is that of the files opened lately.
    pub(crate) fn in_recent(&self) -> bool {
        self.is_recent(&self.browser().cwd)
    }

    /// Whether this is the folder that stands for the files opened lately.
    pub(crate) fn is_recent(&self, folder: &Path) -> bool {
        self.recent_home.as_deref() == Some(folder)
    }

    /// Leaves what is under the cursor, or what is marked, out of the
    /// files opened lately. The files themselves are not touched, and
    /// one that is opened again is listed again.
    fn forget_recent(&mut self) -> Task<Message> {
        let paths = self.browser().targets();
        let Some(file) = self.recent_forgotten.clone().filter(|_| !paths.is_empty()) else {
            return Task::none();
        };
        // As of now, or of when the last of them was opened should the
        // clock have been put back since.
        let opened = self
            .browser()
            .entries
            .iter()
            .filter(|entry| paths.contains(&entry.path))
            .filter_map(|entry| entry.modified?.duration_since(UNIX_EPOCH).ok())
            .map(|since| since.as_secs())
            .max();
        let at = now().max(opened.unwrap_or(0));
        self.browser_mut().marked.clear();
        self.status = match crate::recent::forget(&file, &paths, at as i64) {
            Ok(()) => Status::info(match paths.as_slice() {
                [one] => format!(
                    "{} is left out of this list. The file is where it was",
                    bookmark_name(one)
                ),
                many => format!(
                    "{} left out of this list. The files are where they were",
                    count(many.len(), "item")
                ),
            }),
            Err(error) => Status::error(format!("That could not be noted: {error}")),
        };
        self.refresh()
    }

    /// Goes to where the file under the cursor is, with the cursor on it.
    fn reveal_current(&mut self) -> Task<Message> {
        let Some(path) = self.browser().current().map(|entry| entry.path.clone()) else {
            return Task::none();
        };
        match path.parent() {
            Some(folder) => self.list(folder.to_path_buf(), Focus::Path(path), History::Push),
            None => Task::none(),
        }
    }

    /// Where something listed in the trash was, and when it went there.
    pub(crate) fn binned(&self, kept: &Path) -> Option<dhd_core::undo::Binned> {
        let known = self.binned.lock().ok()?;
        known.get(kept).cloned()
    }

    /// Pastes, now that it is known what to do where a name is taken; or
    /// with no answer, does not.
    fn answer_clash(&mut self, answer: Option<ops::Clash>) -> Task<Message> {
        let Some(Prompt::Clash {
            sources, dest, cut, ..
        }) = self.prompt.take()
        else {
            return Task::none();
        };
        let Some(clash) = answer else {
            self.status = Status::default();
            return Task::none();
        };
        // Out of an archive: unpacked into the folder, not copied.
        if sources.iter().any(|path| in_archive(path)) {
            return self.spawn(Op::CopyOut {
                sources,
                dest,
                clash,
            });
        }
        self.spawn(if cut {
            Op::Move {
                sources,
                dest,
                clash,
                begun: Vec::new(),
            }
        } else {
            Op::Copy {
                sources,
                dest,
                clash,
                begun: Vec::new(),
            }
        })
    }

    /// Acts on the answer to "run this?".
    fn answer_run(&mut self, how: RunAs) -> Task<Message> {
        let Some(Prompt::Run { path, runnable }) = self.prompt.take() else {
            return Task::none();
        };
        match how {
            RunAs::Itself => self.start(path, runnable, false),
            RunAs::InTerminal => self.start(path, runnable, true),
            RunAs::File => self.open_with_the_desktop(path),
        }
    }

    /// Starts a program, in a terminal if asked or if it asks for one, in
    /// its own folder. One not yet marked as runnable is marked first.
    fn start(
        &mut self,
        path: PathBuf,
        runnable: dhd_core::run::Runnable,
        in_terminal: bool,
    ) -> Task<Message> {
        use dhd_core::run::{self, Kind};

        let name = match &runnable.kind {
            Kind::Launcher { name, .. } => name.clone(),
            Kind::Program | Kind::Script => bookmark_name(&path),
        };
        if !runnable.allowed
            && let Err(error) = run::allow(&path)
        {
            self.status = Status::error(format!("Could not mark {name} as a program: {error}"));
            return Task::none();
        }
        let command = run::command(&runnable.kind, &path);
        let folder = run::folder(&runnable.kind, &path);
        let in_terminal =
            in_terminal || matches!(runnable.kind, Kind::Launcher { terminal: true, .. });
        let started = if in_terminal {
            self.launch_in_terminal(&command, folder.as_deref())
        } else {
            launch_in(&command, folder.as_deref())
        };
        // The list shows the file as it is now, marked or not.
        let refreshed = if runnable.allowed {
            Task::none()
        } else {
            self.refresh()
        };
        match started {
            Ok(()) => {
                self.status = Status::info(format!("Started {name}"));
                self.note_opened(&path);
                let opened = dhd_plugin::Detail::Path(path);
                let told = self.tell("open", Told::Happened, vec![("opened", opened)]);
                Task::batch([refreshed, told])
            }
            Err(error) => {
                self.status = Status::error(format!("Could not start {name}: {error}"));
                refreshed
            }
        }
    }

    /// Runs a command in a terminal, which stays up once the command ends
    /// so that what it wrote can be read.
    fn launch_in_terminal(
        &self,
        command: &[std::ffi::OsString],
        folder: Option<&Path>,
    ) -> std::io::Result<()> {
        // Tests keep to the config: the environment is the machine's.
        let preferred = if cfg!(test) {
            None
        } else {
            std::env::var("TERMINAL").ok()
        };
        let mut last = std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no terminal was found; name one as terminal under [general]",
        );
        for terminal in terminals(&self.config.general.terminal, preferred.as_deref()) {
            match launch_in(&in_terminal(&terminal, command), folder) {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    // --- Plugins ----------------------------------------------------------

    /// Runs a plugin's command in the background, telling it where the
    /// keyboard is. What it asks for arrives as [`Message::PluginRan`].
    fn run_command(&mut self, name: String) -> Task<Message> {
        let context = self.plugin_context();
        let plugins = self.plugins.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || plugins.run(&name, context))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
            },
            Message::PluginRan,
        )
    }

    // --- What plugins left running ---------------------------------------

    /// Hears from the programs plugins have running: which have started,
    /// what they have had to say since last time, what their plugins ask
    /// for, and which have ended.
    fn plugin_news(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for update in self.plugins.updates() {
            match update {
                Update::Started {
                    id,
                    title,
                    show,
                    text,
                    keys,
                } => {
                    let usable = self.usable_keys(&title, keys);
                    self.errand_ids += 1;
                    let own = self.errand_ids;
                    self.errands.push(Errand::new(own, id, title, text, usable));
                    if show {
                        tasks.push(self.read_errand(own));
                    }
                }
                Update::Output { id, text } => {
                    let reading = self.reading;
                    if let Some(errand) = self.errand_of(id) {
                        errand.add(&text);
                        if reading == Some(errand.id) && errand.follow {
                            tasks.push(operation::snap_to(OUTPUT_ID, RelativeOffset::END));
                        }
                    }
                }
                Update::Rewrite { id, text } => {
                    let reading = self.reading;
                    if let Some(errand) = self.errand_of(id) {
                        errand.rewrite(&text);
                        if reading == Some(errand.id) && errand.follow {
                            tasks.push(operation::snap_to(OUTPUT_ID, RelativeOffset::END));
                        }
                    }
                }
                Update::Keys { id, keys } => {
                    let title = self.errand_of(id).map(|errand| errand.title.clone());
                    let usable = self.usable_keys(&title.unwrap_or_default(), keys);
                    if let Some(errand) = self.errand_of(id) {
                        errand.keys = usable;
                    }
                }
                Update::Effects(effects) => tasks.push(self.apply_effects(effects)),
                Update::Ended { id, code, stopped } => {
                    tasks.push(self.errand_ended(id, code, stopped));
                }
            }
        }
        Task::batch(tasks)
    }

    /// The keys a plugin gave the output of one of its programs, as the
    /// window knows keys. One the output keeps for itself, or that is not
    /// a key at all, is left out and said to be no good.
    fn usable_keys(&mut self, title: &str, keys: Vec<dhd_plugin::JobKey>) -> Vec<errand::Key> {
        let mut usable = Vec::new();
        for (index, key) in keys.into_iter().enumerate() {
            match Chord::parse(&key.key) {
                Ok(chord) if !errand::own_key(&chord) => usable.push(errand::Key {
                    index,
                    chord,
                    title: key.title,
                }),
                _ => {
                    self.status = Status::error(format!(
                        "{title}: its output cannot answer to the key {:?}",
                        key.key
                    ));
                }
            }
        }
        usable
    }

    /// Notes that a program a plugin had running has ended, and says so
    /// where it would otherwise go unseen.
    fn errand_ended(&mut self, job: u64, code: Option<i32>, stopped: bool) -> Task<Message> {
        let reading = self.reading;
        let Some(errand) = self.errand_of(job) else {
            return Task::none();
        };
        let in_sight = reading == Some(errand.id);
        errand.end(code, stopped);
        let (title, ending, ran) = (errand.title.clone(), errand.ending(), errand.ran());
        let failed = matches!(errand.how, errand::How::Failed(_));

        // Only what the last few had to say is kept.
        let mut ended = self
            .errands
            .iter()
            .filter(|errand| !errand.running() && !errand.is_account())
            .count();
        let reading = self.reading;
        self.errands.retain(|errand| {
            let goes = ended > dhd_plugin::KEPT
                && !errand.running()
                && !errand.is_account()
                && reading != Some(errand.id);
            if goes {
                ended -= 1;
            }
            !goes
        });

        if !in_sight {
            let said = format!("{title}: {}", ending.to_lowercase());
            self.status = if failed {
                Status::error(said)
            } else {
                Status::info(said)
            };
        }
        let general = &self.config.general;
        if general.notify && !self.in_front && ran >= Duration::from_secs(general.notify_after) {
            notify(title, ending.to_string())
        } else {
            Task::none()
        }
    }

    /// Keeps the account of an operation in place of the one before, to
    /// be read when it is asked for.
    fn keep_account(&mut self, account: Account) {
        let reading = self.reading;
        self.errands
            .retain(|errand| !errand.is_account() || reading == Some(errand.id));
        self.errand_ids += 1;
        self.errands.push(Errand::account(
            self.errand_ids,
            account.title,
            account.note,
            &account.text,
            account.failed,
        ));
    }

    /// Goes on with what the last copy or move did not finish: what was
    /// begun is filled in where it is, and what never began is begun.
    fn go_on(&mut self) -> Task<Message> {
        match self.unfinished.take() {
            Some(Request::Copy {
                sources,
                dest,
                clash,
                begun,
            }) => self.spawn(Op::Copy {
                sources,
                dest,
                clash,
                begun,
            }),
            Some(Request::Move {
                sources,
                dest,
                clash,
                begun,
            }) => self.spawn(Op::Move {
                sources,
                dest,
                clash,
                begun,
            }),
            _ => {
                self.status = Status::info("No copy or move is waiting to be gone on with");
                Task::none()
            }
        }
    }

    /// Puts on show all that the last operation to leave anything undone
    /// failed on or left out.
    fn read_account(&mut self) -> Task<Message> {
        let newest = self.errands.iter().rev().find(|errand| errand.is_account());
        match newest.map(|errand| errand.id) {
            Some(id) => self.read_errand(id),
            None => {
                self.status = Status::info("Nothing has failed or been left out");
                Task::none()
            }
        }
    }

    /// The one the plugins know by this number.
    fn errand_of(&mut self, job: u64) -> Option<&mut Errand> {
        self.errands
            .iter_mut()
            .find(|errand| errand.job == Some(job))
    }

    /// The one whose output is on show.
    fn read(&mut self) -> Option<&mut Errand> {
        let id = self.reading?;
        self.errands.iter_mut().find(|errand| errand.id == id)
    }

    /// Puts what one of them has had to say on show: from the top when it
    /// has ended, and keeping up with it while it runs.
    fn read_errand(&mut self, id: u64) -> Task<Message> {
        let Some(errand) = self.errands.iter_mut().find(|errand| errand.id == id) else {
            return Task::none();
        };
        errand.follow = errand.running();
        let to = if errand.follow {
            RelativeOffset::END
        } else {
            RelativeOffset::START
        };
        self.reading = Some(id);
        self.menu = None;
        self.forget_keys();
        operation::snap_to(OUTPUT_ID, to)
    }

    /// Asks one of them to stop. How it ended comes with the news.
    fn stop_errand(&mut self, id: u64) {
        if let Some(errand) = self.errands.iter_mut().find(|errand| errand.id == id)
            && errand.running()
            && let Some(job) = errand.job
        {
            errand.stopping = true;
            self.plugins.stop(job);
        }
    }

    fn copy_output(&mut self) -> Task<Message> {
        let Some(errand) = self.read() else {
            return Task::none();
        };
        let text = errand.text.clone();
        self.status = Status::info("Copied what it says");
        copy_to_clipboard(text)
    }

    /// Runs what the plugin gave a key of the output on show to. What it
    /// asks for arrives as [`Message::PluginRan`].
    fn press_output_key(&mut self, index: usize) -> Task<Message> {
        let Some(id) = self.read().and_then(|errand| errand.job) else {
            return Task::none();
        };
        let context = self.plugin_context();
        let plugins = self.plugins.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || plugins.press(id, index, context))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
            },
            Message::PluginRan,
        )
    }

    /// A key while output is on show: it moves through the text, copies
    /// it, stops the program, puts the output away, or is one the plugin
    /// gave it.
    fn on_output_key(&mut self, chord: Chord) -> Task<Message> {
        use dhd_config::KeyName;

        let line = self.style.font_size * 1.4;
        let Some(errand) = self.read() else {
            self.reading = None;
            return Task::none();
        };
        let id = errand.id;
        if let Some(key) = errand.keys.iter().find(|key| key.chord == chord) {
            let index = key.index;
            return self.press_output_key(index);
        }
        if !errand::own_key(&chord) {
            return Task::none();
        }
        let by = |lines: f32| {
            operation::scroll_by(
                OUTPUT_ID,
                AbsoluteOffset {
                    x: 0.0,
                    y: lines * line,
                },
            )
        };
        match chord.key {
            KeyName::Char('c') if chord.ctrl => {
                self.stop_errand(id);
                Task::none()
            }
            KeyName::Escape | KeyName::Char('q') => {
                self.reading = None;
                Task::none()
            }
            KeyName::Char('y') => self.copy_output(),
            KeyName::Down | KeyName::Char('j') => by(3.0),
            KeyName::Up | KeyName::Char('k') => {
                errand.follow = false;
                by(-3.0)
            }
            KeyName::PageDown | KeyName::Space => by(18.0),
            KeyName::PageUp => {
                errand.follow = false;
                by(-18.0)
            }
            KeyName::Home | KeyName::Char('g') => {
                errand.follow = false;
                operation::snap_to(OUTPUT_ID, RelativeOffset::START)
            }
            KeyName::End | KeyName::Char('G') => {
                errand.follow = true;
                operation::snap_to(OUTPUT_ID, RelativeOffset::END)
            }
            _ => Task::none(),
        }
    }

    /// The programs plugins have running that the panel lists: all of
    /// them, but for the one whose output is on show anyway.
    pub(crate) fn errands_on_show(&self) -> Vec<&Errand> {
        let listed = match self.progress_panel {
            Some(listed) => listed,
            None => self.config.general.progress_panel,
        };
        self.errands
            .iter()
            .filter(|errand| listed && errand.running() && self.reading != Some(errand.id))
            .collect()
    }

    /// What a plugin's command is told about where the keyboard is.
    fn plugin_context(&self) -> dhd_plugin::Context {
        let browser = self.browser();
        dhd_plugin::Context {
            cwd: browser.cwd.clone(),
            hovered: browser.current().map(|entry| entry.path.clone()),
            selected: browser.targets(),
            show_hidden: self.show_hidden,
            detail: Vec::new(),
        }
    }

    /// Gives a plugin's command the answer to what it asked, in the
    /// background. What it asks for next arrives as [`Message::PluginRan`].
    fn answer_plugin(&mut self, id: u64, answer: dhd_plugin::Answer) -> Task<Message> {
        let context = self.plugin_context();
        let plugins = self.plugins.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || plugins.answer(id, answer, context))
                    .await
                    .unwrap_or_else(|error| Err(error.to_string()))
            },
            Message::PluginRan,
        )
    }

    /// Does what a plugin command asked for, in the order it asked, and
    /// hears of any program it started.
    fn apply(&mut self, effects: Vec<Effect>) -> Task<Message> {
        let asked = self.apply_effects(effects);
        Task::batch([asked, self.plugin_news()])
    }

    fn apply_effects(&mut self, effects: Vec<Effect>) -> Task<Message> {
        let mut tasks = Vec::new();
        let mut said = None;
        for effect in effects {
            match effect {
                Effect::Notify(text) => said = Some(Status::info(text)),
                Effect::Error(text) => said = Some(Status::error(text)),
                Effect::GoTo(path) => tasks.push(self.list(path, Focus::Top, History::Push)),
                Effect::Reveal(path) => {
                    if let Some(parent) = path.parent() {
                        let parent = parent.to_path_buf();
                        tasks.push(self.list(parent, Focus::Path(path), History::Push));
                    }
                }
                // A plugin opens a file as the user would: a program is
                // asked about, not started behind their back.
                Effect::Open(path) => {
                    tasks.push(self.open_file(path));
                    if self.status.is_error {
                        said = Some(self.status.clone());
                    }
                }
                Effect::Clipboard(text) => tasks.push(copy_to_clipboard(text)),
                Effect::Mark(paths) => {
                    let browser = self.browser_mut();
                    browser.marked = browser
                        .entries
                        .iter()
                        .filter(|entry| paths.contains(&entry.path))
                        .map(|entry| entry.path.clone())
                        .collect();
                }
                Effect::Segment { name, text } => {
                    match text {
                        Some(text) => self.segments.insert(name, text),
                        None => self.segments.remove(&name),
                    };
                }
                Effect::Tags { name, tags } => {
                    if tags.is_empty() {
                        self.tags.remove(&name);
                    } else {
                        self.tags.insert(name, tags.into_iter().collect());
                    }
                }
                Effect::Prompt { id, title, default } => {
                    self.picker = None;
                    self.prompt = Some(Prompt::Plugin {
                        id,
                        title,
                        input: default,
                    });
                    tasks.push(operation::focus(PROMPT_ID));
                }
                Effect::Pick { id, title, items } => {
                    self.plugin_pick = Some(id);
                    let items = items
                        .into_iter()
                        .enumerate()
                        .map(|(index, item)| picker::Item {
                            label: item.label,
                            detail: item.detail,
                            target: Target::Plugin { id, index },
                        })
                        .collect();
                    let mut picker = Picker::new(picker::Kind::Plugin, items, &mut self.fuzzy);
                    picker.title = Some(title).filter(|title| !title.is_empty());
                    self.prompt = None;
                    self.picker = Some(picker);
                    tasks.push(operation::focus(picker::INPUT_ID));
                }
                Effect::ShowJob(job) => match self.errand_of(job).map(|errand| errand.id) {
                    Some(id) => tasks.push(self.read_errand(id)),
                    None => said = Some(Status::error("dhd.show: that is no longer kept")),
                },
                Effect::Run(name) => match Action::from_name(&name) {
                    Some(action) => tasks.push(self.run(action)),
                    None => {
                        said = Some(Status::error(format!("dhd.run: no action called {name:?}")));
                    }
                },
            }
        }
        // What the command said is shown last, so that arriving in a folder
        // it asked for does not wipe the message.
        match said {
            Some(status) => {
                self.status = status.clone();
                Task::batch(tasks).chain(Task::done(Message::Said(status)))
            }
            None => Task::batch(tasks),
        }
    }

    /// Loads the plugins again after one was added, removed or saved.
    fn reload_plugins(&mut self) {
        self.plugins = load_plugins(self.plugin_dir.as_deref());
        // The programs the plugins as they were had running went with
        // them. What they had said by then can still be read, but their
        // keys have nothing left to answer.
        for errand in &mut self.errands {
            if errand.running() {
                errand.end(None, true);
            }
            errand.keys.clear();
            errand.job = None;
        }
        // What the plugins as they were put in the window goes with them,
        // and the ones there now are told where they are.
        self.places = places_for(
            &self.config.sidebar,
            &self.plugins,
            &self.bin.home(),
            self.recent_home.as_deref(),
        );
        self.place_groups = groups_for(&self.plugins);
        self.segments.clear();
        self.tags.clear();
        self.event_cwd = None;
        self.event_hovered = None;
        self.hover_being_told = false;
        self.read_being_told = false;
        self.read_again = false;
        // A question from the plugins as they were has no one to answer to.
        if matches!(self.prompt, Some(Prompt::Plugin { .. })) {
            self.prompt = None;
        }
        if self
            .picker
            .as_ref()
            .is_some_and(|picker| picker.kind == picker::Kind::Plugin)
        {
            self.picker = None;
        }
        let (keymap, warnings) = build_keymap(&self.config.keymap, &self.plugins);
        self.keymap = keymap;
        self.previews.clear();
        self.status = match self.plugins.errors().first().or(warnings.first()) {
            Some(problem) => Status::error(problem.clone()),
            None => Status::info("Plugins reloaded"),
        };
    }

    /// A click on a row: gives its pane the keyboard and moves the cursor
    /// there. Returns false when the click does not apply.
    fn press_row(&mut self, browser: BrowserId, index: usize) -> bool {
        if self.prompt.is_some() {
            return false;
        }
        let tab = &mut self.tabs[self.active];
        let Some(pane) = tab.panes.iter().position(|pane| pane.id == browser) else {
            return false;
        };
        if index >= tab.panes[pane].entries.len() {
            return false;
        }
        tab.focus = pane;
        tab.panes[pane].cursor = index;
        tab.panes[pane].untouched = false;
        self.forget_keys();
        true
    }

    // --- Keys -------------------------------------------------------------

    fn on_key(&mut self, key: &Key, modifiers: Modifiers, captured: bool) -> Task<Message> {
        let Some(chord) = chord_from(key, modifiers) else {
            return Task::none();
        };

        // A number begun is for the file list, and for nothing over it.
        if self.menu.is_some()
            || self.props.is_some()
            || self.picker.is_some()
            || self.prompt.is_some()
            || self.reading.is_some()
        {
            self.count = None;
        }
        if self.menu.is_some() {
            return self.on_menu_key(chord);
        }
        if self.props.is_some() {
            return self.on_props_key(chord);
        }
        if self.picker.is_some() {
            return self.on_picker_key(chord);
        }
        if self.prompt.is_some() {
            return self.on_prompt_key(chord);
        }
        if self.reading.is_some() {
            return self.on_output_key(chord);
        }
        // A focused widget (the prompt's text input) already used this key.
        if captured {
            return Task::none();
        }

        // A number typed first says how far, as in vim: `5 j` goes down
        // five. Only where the digit is bound to nothing itself, and a
        // nought begins no number.
        if self.pending.is_empty()
            && let Some(digit) = digit_of(&chord)
            && (self.count.is_some() || digit != 0)
            && matches!(self.keymap.lookup(&[chord]), Lookup::Unbound)
        {
            let so_far = self.count.unwrap_or(0);
            self.count = Some((so_far * 10 + digit).min(MOST_COUNTED));
            return Task::none();
        }

        self.pending.push(chord);
        match self.keymap.lookup(&self.pending) {
            Lookup::Action(action) => {
                self.pending.clear();
                match self.count.take() {
                    Some(count) => self.run_counted(action, count),
                    None => self.run(action),
                }
            }
            Lookup::Command(name) => {
                let name = name.to_string();
                self.forget_keys();
                self.run_command(name)
            }
            Lookup::Prefix => {
                if self.pending.len() > 1 && self.hints_due {
                    // Already showing: keep up with the keys.
                    return Task::none();
                }
                self.hint_round += 1;
                self.hints_due = false;
                let (round, wait) = (self.hint_round, self.config.general.key_hint_delay);
                if !self.config.general.key_hints {
                    Task::none()
                } else if wait == 0 || cfg!(test) {
                    self.hints_due = true;
                    Task::none()
                } else {
                    Task::perform(
                        tokio::time::sleep(std::time::Duration::from_millis(wait)),
                        move |()| Message::HintsDue(round),
                    )
                }
            }
            Lookup::Unbound => {
                self.forget_keys();
                Task::none()
            }
        }
    }

    /// Drops the keys of a binding begun and not finished, and a number
    /// typed before it.
    fn forget_keys(&mut self) {
        self.pending.clear();
        self.count = None;
    }

    /// Does what a key does after a number was typed before it. The keys
    /// that move the cursor go that far; the keys for the first and the
    /// last entry go to the entry of that number, as `5 G` goes to the
    /// fifth line in vim. Anything else is done once, as if no number had
    /// been typed: nothing is trashed five times over by a slip.
    fn run_counted(&mut self, action: Action, count: usize) -> Task<Message> {
        let in_grid = self.grid(self.browser()).is_some();
        let far = count as isize;
        match action {
            Action::CursorDown => self.move_rows(far),
            Action::CursorUp => self.move_rows(-far),
            Action::CursorLeft | Action::LeftOrParent if in_grid => self.move_cursor(-far),
            Action::CursorRight | Action::RightOrOpen if in_grid => self.move_cursor(far),
            Action::PageDown => self.move_rows(self.page_rows() * far),
            Action::PageUp => self.move_rows(-self.page_rows() * far),
            Action::CursorTop | Action::CursorBottom => self.set_cursor(count - 1),
            // Taking the number back is all the key for that does.
            Action::Cancel => Task::none(),
            other => self.run(other),
        }
    }

    // --- Open with --------------------------------------------------------

    /// Lists the applications that can open the marked entries, or the one
    /// under the cursor; or, for `folder`, the folder being shown itself, to
    /// open it in an editor, say. They are looked up off the main thread:
    /// the desktop's lists are files to read.
    fn open_with(&mut self, folder: bool) -> Task<Message> {
        let browser = self.browser();
        let (files, first, is_dir) = if folder {
            (vec![browser.cwd.clone()], browser.cwd.clone(), true)
        } else {
            let mut files: Vec<PathBuf> = browser
                .entries
                .iter()
                .filter(|entry| browser.marked.contains(&entry.path))
                .map(|entry| entry.path.clone())
                .collect();
            let Some(current) = browser.current().cloned() else {
                return Task::none();
            };
            // The kind of the first decides which applications are offered.
            let (first, is_dir) = match files.first() {
                Some(first) => (first.clone(), first.is_dir()),
                None => {
                    files.push(current.path.clone());
                    (current.path, current.is_dir)
                }
            };
            (files, first, is_dir)
        };
        self.open_with = files;
        let mut picker = Picker::loading(picker::Kind::Apps);
        if folder {
            picker.title = Some(format!(
                "Open the folder {} with which application?",
                bookmark_name(&first)
            ));
        }
        self.picker = Some(picker);
        let sources = self.apps.clone();
        let lookup = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let kind = dhd_core::apps::mime_type(&first, is_dir, &sources);
                    let mut apps = dhd_core::apps::for_file(&first, is_dir, &sources);
                    // This folder is open in DHD already.
                    if folder {
                        apps.retain(|app| app.id != "dhd.desktop");
                    }
                    (kind, apps)
                })
                .await
                .unwrap_or_default()
            },
            |(kind, apps)| Message::Apps(kind, apps),
        );
        Task::batch([operation::focus(picker::INPUT_ID), lookup])
    }

    /// Notes an application as the last one used for the kind of file in
    /// hand, and keeps the note for the next run: a line a kind.
    fn remember_app(&mut self, id: String) {
        let kind = std::mem::take(&mut self.open_with_kind);
        if kind.is_empty() {
            return;
        }
        let used = self.recent_apps.entry(kind).or_default();
        used.retain(|known| *known != id);
        used.insert(0, id);
        used.truncate(RECENT_APPS);

        let Some(file) = &self.recent_apps_file else {
            return;
        };
        let mut lines: Vec<String> = self
            .recent_apps
            .iter()
            .map(|(kind, used)| format!("{kind}\t{}\n", used.join("\t")))
            .collect();
        lines.sort();
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Not worth a complaint: the application did start.
        let _ = std::fs::write(file, lines.concat());
    }

    // --- Bookmarks --------------------------------------------------------

    /// Bookmarks the folder being shown, or takes its bookmark away, and
    /// keeps the list for the next run.
    fn toggle_bookmark(&mut self) {
        let cwd = self.browser().cwd.clone();
        self.toggle_bookmark_of(cwd);
    }

    fn toggle_bookmark_of(&mut self, cwd: PathBuf) {
        let name = bookmark_name(&cwd);
        if let Some(position) = self.bookmarks.iter().position(|mark| mark.path == cwd) {
            self.bookmarks.remove(position);
            self.status = Status::info(format!("Removed the bookmark for {name}"));
        } else if self.places.iter().any(|place| place.path == cwd) {
            self.status = Status::info(format!("{name} is in the sidebar already"));
            return;
        } else {
            self.status = Status::info(format!("Bookmarked {name}"));
            self.bookmarks.push(Place { name, path: cwd });
        }
        self.save_bookmarks();
    }

    /// Writes the bookmarks down for the next run: a path a line, in
    /// their order, with the name after a tab where one was given.
    fn save_bookmarks(&mut self) {
        let Some(file) = &self.bookmarks_file else {
            return;
        };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text: String = self
            .bookmarks
            .iter()
            .map(|mark| {
                if mark.name == bookmark_name(&mark.path) {
                    format!("{}\n", mark.path.display())
                } else {
                    format!("{}\t{}\n", mark.path.display(), mark.name)
                }
            })
            .collect();
        if let Err(error) = std::fs::write(file, text) {
            self.status = Status::error(format!("Could not save the bookmarks: {error}"));
        }
    }

    /// Calls a bookmark something else in the sidebar; with nothing typed,
    /// by its folder's name again. The folder itself is not renamed.
    fn name_bookmark(&mut self, path: &Path, name: &str) {
        let name = name.trim().replace(['\t', '\n'], " ");
        let Some(mark) = self.bookmarks.iter_mut().find(|mark| mark.path == path) else {
            return;
        };
        mark.name = if name.is_empty() {
            bookmark_name(path)
        } else {
            name
        };
        self.status = Status::default();
        self.save_bookmarks();
    }

    /// Moves a bookmark one place up the sidebar, or down.
    fn move_bookmark(&mut self, path: &Path, up: bool) {
        let Some(at) = self.bookmarks.iter().position(|mark| mark.path == path) else {
            return;
        };
        let to = if up { at.checked_sub(1) } else { Some(at + 1) };
        if let Some(to) = to.filter(|to| *to < self.bookmarks.len()) {
            self.bookmarks.swap(at, to);
            self.save_bookmarks();
        }
    }

    // --- Sorting ----------------------------------------------------------

    /// Sorts by a column. Names start from A; sizes and dates start from the
    /// largest and the newest, which is what one usually sorts by them to
    /// find. Asking for the column already sorted by turns it round.
    fn sort_by(&mut self, sort: dhd_config::Sort) -> Task<Message> {
        let (now, reversed) = self.sort_for(&self.browser().cwd);
        if now == sort {
            self.set_sort(sort, !reversed)
        } else {
            self.set_sort(sort, sort != dhd_config::Sort::Name)
        }
    }

    /// How a folder's list is sorted: by what, and whether turned round.
    /// Its own order where it has been given one, else the one for all.
    pub(crate) fn sort_for(&self, folder: &Path) -> (dhd_config::Sort, bool) {
        let everywhere = (self.sort, self.sort_reverse);
        // The files opened lately have an order of their own, the newest
        // first, whatever the folders are in; and keep one given them.
        if self.is_recent(folder) {
            return self.folder_sorts.get(folder).copied().unwrap_or(LATELY);
        }
        match self.config.general.sort_scope {
            SortScope::Folder => self.folder_sorts.get(folder).copied().unwrap_or(everywhere),
            SortScope::Everywhere => everywhere,
        }
    }

    /// Sorts the folder in front, or every folder, as the config has it.
    fn set_sort(&mut self, sort: dhd_config::Sort, reverse: bool) -> Task<Message> {
        let lately = self.in_recent();
        match self.config.general.sort_scope {
            SortScope::Everywhere if !lately => {
                self.sort = sort;
                self.sort_reverse = reverse;
            }
            _ => {
                let cwd = self.browser().cwd.clone();
                let usual = if lately {
                    LATELY
                } else {
                    (self.sort, self.sort_reverse)
                };
                // Back to the usual order, a folder needs no remembering.
                if (sort, reverse) == usual {
                    self.folder_sorts.remove(&cwd);
                } else {
                    self.folder_sorts.insert(cwd, (sort, reverse));
                }
                self.save_sorts();
            }
        }
        self.sorted()
    }

    /// Takes the answer to "do it as administrator?": has the helper do
    /// it, or leaves it refused.
    fn answer_admin(&mut self, yes: bool) -> Task<Message> {
        let Some(Prompt::Admin { request, why }) = self.prompt.take() else {
            return Task::none();
        };
        if !yes {
            // What was refused stays said.
            self.status = Status::error(why);
            return Task::none();
        }
        self.status = Status::info("Waiting for the administrator's password…");
        self.spawn(Op::AsAdmin(request))
    }

    /// How a folder is shown: as it was switched to with the keys, else as
    /// the config has folders shown.
    pub(crate) fn view_for(&self, folder: &Path) -> dhd_config::View {
        self.folder_views
            .get(folder)
            .copied()
            .unwrap_or(self.config.layout.view)
    }

    /// Shows the folder in front the other way, a grid or a list, and
    /// remembers it so.
    fn toggle_grid(&mut self) -> Task<Message> {
        use dhd_config::View;
        let cwd = self.browser().cwd.clone();
        let now = match self.view_for(&cwd) {
            View::List => View::Grid,
            View::Grid => View::List,
        };
        // Back to the usual view, a folder needs no remembering.
        if now == self.config.layout.view {
            self.folder_views.remove(&cwd);
        } else {
            self.folder_views.insert(cwd, now);
        }
        self.save_views();
        self.laid_out_again()
    }

    /// Writes down, for the next run, which folders are shown the other
    /// way from the usual, and the size the grid's icons were set to.
    fn save_views(&mut self) {
        use dhd_config::View;
        let Some(file) = &self.views_file else {
            return;
        };
        let mut lines: Vec<String> = self
            .folder_views
            .iter()
            .map(|(folder, view)| {
                let view = match view {
                    View::List => "list",
                    View::Grid => "grid",
                };
                format!("{view}\t{}\n", folder.display())
            })
            .collect();
        lines.sort();
        // Only a size that was chosen with the keys. Left as the config
        // has it, the config goes on being followed.
        if self.grid_icon != self.config.layout.grid_icon_size {
            lines.push(format!("size\t{}\n", self.grid_icon));
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(error) = std::fs::write(file, lines.concat()) {
            self.status = Status::error(format!("Could not save the view: {error}"));
        }
    }

    /// Makes the icons of the grid bigger or smaller, a step at a time.
    fn resize_grid(&mut self, bigger: bool) -> Task<Message> {
        if self.grid(self.browser()).is_none() {
            let keys = self.keymap.keys_for(Action::ToggleGrid);
            self.status = Status::info(match keys.first() {
                Some(key) => format!("That is for the grid: {key} shows this folder as one"),
                None => "That is for the grid".to_string(),
            });
            return Task::none();
        }
        let sizes = dhd_config::GRID_ICON_SIZES;
        let now = self.grid_icon;
        let next = if bigger {
            sizes.iter().copied().find(|size| *size > now)
        } else {
            sizes.iter().rev().copied().find(|size| *size < now)
        };
        let Some(next) = next else {
            self.status = Status::info(if bigger {
                "The icons are as big as they go"
            } else {
                "The icons are as small as they go"
            });
            return Task::none();
        };
        self.grid_icon = next;
        self.save_views();
        self.laid_out_again()
    }

    /// After the lists on screen have changed shape: scrolls each to where
    /// its cursor now is, and asks for the pictures now in sight.
    fn laid_out_again(&mut self) -> Task<Message> {
        self.hover = None;
        let estimate = self.estimated_viewport();
        let mut tasks = Vec::new();
        for index in 0..self.tab().panes.len() {
            let pane = &self.tab().panes[index];
            let (pitch, columns) = self.pitch(pane);
            let height = pane.viewport_height.unwrap_or(estimate);
            let rows = pane.entries.len().div_ceil(columns);
            let most = (rows as f32 * pitch - height).max(0.0);
            // The cursor's row in the middle, where there is room.
            let y =
                ((pane.cursor / columns) as f32 * pitch - (height - pitch) / 2.0).clamp(0.0, most);
            let active = self.active;
            let pane = &mut self.tabs[active].panes[index];
            pane.scroll_y = y;
            tasks.push(operation::scroll_to(
                pane.scroll_id(),
                AbsoluteOffset { x: 0.0, y },
            ));
        }
        tasks.push(self.load_thumbs());
        Task::batch(tasks)
    }

    /// How far apart the rows of a list are, and how many things are in a
    /// row: one, except in a grid.
    fn pitch(&self, browser: &Browser) -> (f32, usize) {
        match self.grid(browser) {
            Some(grid) => (grid.cell_height, grid.columns),
            None => (self.style.row_height, 1),
        }
    }

    /// Whether pictures are made of the files in this list.
    fn thumbs_wanted_in(&self, browser: &Browser) -> bool {
        self.config.general.thumbnails
            // What is inside an archive is not a file to make a picture of.
            && browser.within.is_none()
            && !self.unthumbed_in.contains(&browser.cwd)
    }

    /// Makes the pictures the grids on screen are missing, a few at a
    /// time and in the background: those in sight, the list with the
    /// keyboard first.
    fn load_thumbs(&mut self) -> Task<Message> {
        let room = THUMBS_AT_ONCE.saturating_sub(self.thumbing.len());
        if room == 0 {
            return Task::none();
        }
        let tab = self.tab();
        let front = tab.browser();
        let mut wanted = Vec::new();
        for browser in
            std::iter::once(front).chain(tab.panes.iter().filter(|browser| browser.id != front.id))
        {
            let Some(grid) = self
                .grid(browser)
                .filter(|_| self.thumbs_wanted_in(browser))
            else {
                continue;
            };
            let size = dhd_core::thumbs::Size::for_side(grid.icon as u32);
            let total = browser.entries.len();
            let first = ((browser.scroll_y / grid.cell_height) as usize * grid.columns).min(total);
            let rows = (self.viewport_height(browser) / grid.cell_height).ceil() as usize + 1;
            let last = (first + rows * grid.columns).min(total);
            for entry in &browser.entries[first..last] {
                let known = self
                    .thumbs
                    .get(&entry.path)
                    .is_some_and(|thumb| thumb.modified == entry.modified && thumb.size == size);
                if !entry.is_dir
                    && !known
                    && preview::has_thumbnail(&entry.name)
                    && !self.thumbing.contains(&entry.path)
                {
                    wanted.push((entry.path.clone(), entry.modified, size));
                }
            }
        }
        wanted.truncate(room);
        let mut tasks = Vec::new();
        for (path, modified, size) in wanted {
            self.thumbing.insert(path.clone());
            let store = self.thumbs_dir.clone();
            tasks.push(Task::perform(
                async move {
                    let asked = path.clone();
                    let made = tokio::task::spawn_blocking(move || {
                        if asked.parent().is_some_and(dhd_core::sizes::is_slow) {
                            return Thumbed::Slow;
                        }
                        match dhd_core::thumbs::of(store.as_deref(), &asked, size) {
                            Some(picture) => Thumbed::Picture(picture),
                            None => Thumbed::Nothing,
                        }
                    })
                    .await
                    .unwrap_or(Thumbed::Nothing);
                    (path, made)
                },
                move |(path, made)| Message::Thumbed {
                    path,
                    modified,
                    size,
                    made,
                },
            ));
        }
        Task::batch(tasks)
    }

    /// Moves the cursor by rows: in a grid, to the same place in another
    /// row, or to the last thing where the last row is short.
    fn move_rows(&mut self, rows: isize) -> Task<Message> {
        let browser = self.browser();
        let (_, columns) = self.pitch(browser);
        let total = browser.entries.len();
        if columns == 1 || total == 0 {
            return self.move_cursor(rows);
        }
        let last_row = ((total - 1) / columns) as isize;
        let row = ((browser.cursor / columns) as isize + rows).clamp(0, last_row) as usize;
        let to = (row * columns + browser.cursor % columns).min(total - 1);
        self.set_cursor(to)
    }

    /// Keeps the folders' own orders for the next run: a line a folder.
    fn save_sorts(&mut self) {
        let Some(file) = &self.sorts_file else {
            return;
        };
        let mut lines: Vec<String> = self
            .folder_sorts
            .iter()
            .map(|(folder, (sort, reverse))| {
                let by = match sort {
                    dhd_config::Sort::Name => "name",
                    dhd_config::Sort::Size => "size",
                    dhd_config::Sort::Modified => "modified",
                };
                format!("{by}\t{}\t{}\n", u8::from(*reverse), folder.display())
            })
            .collect();
        lines.sort();
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(error) = std::fs::write(file, lines.concat()) {
            self.status = Status::error(format!("Could not save the sort order: {error}"));
        }
    }

    /// Says how the lists are sorted now and lists them again.
    fn sorted(&mut self) -> Task<Message> {
        use dhd_config::Sort;

        let how = match self.sort_for(&self.browser().cwd) {
            (Sort::Name, false) => "Sorted by name",
            (Sort::Name, true) => "Sorted by name, Z first",
            (Sort::Size, true) => "Sorted by size, largest first",
            (Sort::Size, false) => "Sorted by size, smallest first",
            (Sort::Modified, true) => "Sorted by date, newest first",
            (Sort::Modified, false) => "Sorted by date, oldest first",
        };
        self.status = Status::info(match self.config.general.sort_scope {
            _ if self.in_recent() => format!("{how}, in this list"),
            SortScope::Folder => format!("{how}, in this folder"),
            SortScope::Everywhere => how.to_string(),
        });
        self.previews.clear();
        self.refresh_all()
    }

    /// What can follow the keys pressed so far, once the wait is over: the
    /// keys and what they do.
    pub(crate) fn key_hints(&self) -> Vec<(String, String)> {
        // Waiting for a letter: the letters there are, and whose they are.
        if let Some(Prompt::Letter { .. }) = &self.prompt {
            let home = home_dir();
            return self
                .letters
                .iter()
                .map(|(letter, folder)| {
                    (letter.to_string(), format::tilde(folder, home.as_deref()))
                })
                .collect();
        }
        if self.pending.is_empty() || !self.hints_due || !self.config.general.key_hints {
            return Vec::new();
        }
        self.keymap
            .continuations(&self.pending)
            .into_iter()
            .filter_map(|(keys, bound)| {
                let title = match bound {
                    Lookup::Action(action) => action.title().to_string(),
                    Lookup::Command(name) => self
                        .plugins
                        .commands()
                        .iter()
                        .find(|command| command.name == name)
                        .map_or_else(|| name.to_string(), |command| command.title.clone()),
                    Lookup::Prefix | Lookup::Unbound => return None,
                };
                Some((keys, title))
            })
            .collect()
    }

    fn on_prompt_key(&mut self, chord: Chord) -> Task<Message> {
        use dhd_config::KeyName;

        let plain = !chord.ctrl && !chord.alt;
        match (&self.prompt, chord.key) {
            (_, KeyName::Escape) => {
                self.status = Status::default();
                match self.prompt.take() {
                    Some(Prompt::Search { origin, .. }) => self.set_cursor(origin),
                    // Everything is shown again.
                    Some(Prompt::Filter { .. }) => {
                        self.browser_mut().filter = None;
                        self.refresh()
                    }
                    // The plugin that asked is told nothing was given.
                    Some(Prompt::Plugin { id, .. }) => {
                        self.answer_plugin(id, dhd_plugin::Answer::Cancelled)
                    }
                    _ => Task::none(),
                }
            }
            (Some(Prompt::GoTo { .. } | Prompt::ExtractTo { .. }), KeyName::Tab) => {
                let cwd = self.browser().cwd.clone();
                let Some(Prompt::GoTo { input } | Prompt::ExtractTo { input, .. }) =
                    &mut self.prompt
                else {
                    return Task::none();
                };
                let completion = goto::complete(input, &cwd, home_dir().as_deref());
                *input = completion.text;
                self.status = match completion.candidates.as_slice() {
                    [] => Status::error("No folder there starts like that"),
                    [_] => Status::default(),
                    several => Status::info(several.join("  ")),
                };
                operation::move_cursor_to_end(PROMPT_ID)
            }
            // Up and down go through the servers connected to before, as
            // a shell goes through what was typed before.
            (Some(Prompt::Connect { .. }), KeyName::Up | KeyName::Down)
                if !self.servers.is_empty() =>
            {
                let last = self.servers.len() - 1;
                self.server_at = match (self.server_at, chord.key) {
                    (None, KeyName::Up) => Some(0),
                    (Some(at), KeyName::Up) => Some((at + 1).min(last)),
                    (Some(0) | None, _) => None,
                    (Some(at), _) => Some(at - 1),
                };
                let shown = self
                    .server_at
                    .map(|at| self.servers[at].clone())
                    .unwrap_or_default();
                self.prompt = Some(Prompt::Connect { input: shown });
                operation::move_cursor_to_end(PROMPT_ID)
            }
            (Some(Prompt::BulkRename(_)), KeyName::Tab) => {
                let Some(Prompt::BulkRename(bulk)) = &mut self.prompt else {
                    return Task::none();
                };
                bulk.in_replace = !bulk.in_replace;
                operation::focus(if bulk.in_replace {
                    BULK_REPLACE_ID
                } else {
                    BULK_FIND_ID
                })
            }
            (Some(Prompt::Run { .. }), KeyName::Char('y' | 'Y') | KeyName::Enter) if plain => {
                self.answer_run(RunAs::Itself)
            }
            (Some(Prompt::Admin { .. }), KeyName::Char('y' | 'Y') | KeyName::Enter) if plain => {
                self.answer_admin(true)
            }
            (Some(Prompt::Admin { .. }), KeyName::Char('n' | 'N')) if plain => {
                self.answer_admin(false)
            }
            (Some(Prompt::Clash { .. }), KeyName::Char('k' | 'K') | KeyName::Enter) if plain => {
                self.answer_clash(Some(ops::Clash::KeepBoth))
            }
            (Some(Prompt::Clash { .. }), KeyName::Char('r' | 'R')) if plain => {
                self.answer_clash(Some(ops::Clash::Replace))
            }
            (Some(Prompt::Clash { .. }), KeyName::Char('s' | 'S')) if plain => {
                self.answer_clash(Some(ops::Clash::Skip))
            }
            (Some(Prompt::Run { .. }), KeyName::Char('t' | 'T')) if plain => {
                self.answer_run(RunAs::InTerminal)
            }
            (Some(Prompt::Run { runnable, .. }), KeyName::Char('o' | 'O'))
                if plain && runnable.kind == dhd_core::run::Kind::Script =>
            {
                self.answer_run(RunAs::File)
            }
            (
                Some(
                    Prompt::ConfirmDelete { .. }
                    | Prompt::ConfirmOverwrite { .. }
                    | Prompt::ConfirmPurge { .. }
                    | Prompt::Clash { .. }
                    | Prompt::Run { .. },
                ),
                KeyName::Char('n' | 'N'),
            ) if plain => {
                self.prompt = None;
                self.status = Status::default();
                Task::none()
            }
            (
                Some(
                    Prompt::ConfirmDelete { .. }
                    | Prompt::ConfirmOverwrite { .. }
                    | Prompt::ConfirmPurge { .. },
                ),
                KeyName::Char('y' | 'Y') | KeyName::Enter,
            ) if plain => self.submit_prompt(),
            (Some(Prompt::Letter { jump }), KeyName::Char(letter))
                if plain && letter.is_alphanumeric() =>
            {
                let jump = *jump;
                self.prompt = None;
                if jump {
                    self.go_to_letter(letter)
                } else {
                    self.set_letter(letter);
                    Task::none()
                }
            }
            // Text prompts get their keys through the focused text input.
            _ => Task::none(),
        }
    }

    /// Keys that steer the picker. Everything else is typing, which the
    /// picker's text input handles.
    fn on_picker_key(&mut self, chord: Chord) -> Task<Message> {
        use dhd_config::KeyName;

        let step: isize = match (chord.key, chord.ctrl, chord.shift) {
            (KeyName::Escape, _, _) => return self.dismiss_picker(),
            (KeyName::Down, false, _) | (KeyName::Char('n'), true, _) => 1,
            (KeyName::Tab, false, false) => 1,
            (KeyName::Up, false, _) | (KeyName::Char('p'), true, _) => -1,
            (KeyName::Tab, false, true) => -1,
            _ => return Task::none(),
        };
        if let Some(picker) = &mut self.picker {
            picker.step(step);
        }
        self.try_on_theme();
        Task::none()
    }

    /// Closes the picker without choosing. A theme tried on is taken off.
    /// Puts the picker away unanswered. A plugin that asked is told so.
    fn dismiss_picker(&mut self) -> Task<Message> {
        let asked = self
            .picker
            .as_ref()
            .filter(|picker| picker.kind == picker::Kind::Plugin)
            .and(self.plugin_pick.take());
        self.close_picker();
        match asked {
            Some(id) => self.answer_plugin(id, dhd_plugin::Answer::Cancelled),
            None => Task::none(),
        }
    }

    fn close_picker(&mut self) {
        // A search that nobody is waiting for any more stops.
        if let Some((_, searching)) = self.grepping.take() {
            searching.cancel();
        }
        self.picker = None;
        if let Some(before) = self.theme_before.take() {
            self.chosen_theme = before;
            let theme = self.config.theme.clone();
            self.restyle(&theme);
            self.previews.clear();
        }
    }

    // --- Themes -----------------------------------------------------------

    /// Lists the themes, with the one in use selected. Moving through the
    /// list tries each on; enter keeps it and escape goes back.
    fn open_themes(&mut self) -> Task<Message> {
        use dhd_config::themes;

        let mut items = vec![picker::Item {
            label: themes::AUTO.to_string(),
            detail: "follow the desktop's colours".to_string(),
            target: Target::Theme(themes::AUTO.to_string()),
        }];
        items.extend(
            themes::list(self.config_dir.as_deref())
                .into_iter()
                .map(|theme| picker::Item {
                    detail: if theme.builtin {
                        "built in".to_string()
                    } else {
                        format!("themes/{}.css", theme.name)
                    },
                    target: Target::Theme(theme.name.clone()),
                    label: theme.name,
                }),
        );
        let mut picker = Picker::new(picker::Kind::Themes, items, &mut self.fuzzy);
        picker.select_label(&self.theme_name);
        self.picker = Some(picker);
        self.theme_before = Some(self.chosen_theme.clone());
        operation::focus(picker::INPUT_ID)
    }

    /// Wears the theme the theme picker is on, to show what it looks like.
    fn try_on_theme(&mut self) {
        let Some(picker) = &self.picker else {
            return;
        };
        if picker.kind != picker::Kind::Themes {
            return;
        }
        let Some(Target::Theme(name)) = picker.item_at(picker.selected).map(|item| &item.target)
        else {
            return;
        };
        if self.theme_name == *name {
            return;
        }
        self.chosen_theme = Some(name.clone());
        let theme = self.config.theme.clone();
        self.restyle(&theme);
        self.previews.clear();
    }

    /// Keeps a theme: wears it and remembers it for the next run.
    fn choose_theme(&mut self, name: String) {
        self.theme_before = None;
        self.chosen_theme = Some(name.clone());
        let theme = self.config.theme.clone();
        let complaint = self.restyle(&theme);
        self.previews.clear();
        if let Some(file) = &self.theme_file {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(error) = std::fs::write(file, format!("{name}\n")) {
                self.status = Status::error(format!("Could not remember the theme: {error}"));
                return;
            }
        }
        self.status = match complaint {
            Some(complaint) => Status::error(complaint),
            // The config file's own choice comes back with the next run.
            None if self.config.theme.written.iter().any(|key| key == "name") => {
                Status::info(format!(
                    "Theme: {name}, until DHD is closed. The config file names {:?}; \
                     take that line out to keep this one",
                    self.config.theme.name
                ))
            }
            None => Status::info(format!("Theme: {name}")),
        };
    }

    // --- Pickers ----------------------------------------------------------

    /// The matcher that suits a kind of picker: paths get one that knows
    /// about `/`.
    fn matcher(&mut self, kind: picker::Kind) -> &mut Fuzzy {
        match kind {
            picker::Kind::Commands
            | picker::Kind::Devices
            | picker::Kind::Themes
            | picker::Kind::Apps
            | picker::Kind::Plugin => &mut self.fuzzy,
            picker::Kind::Files | picker::Kind::Jump | picker::Kind::Recent => {
                &mut self.fuzzy_paths
            }
            picker::Kind::Lines => &mut self.fuzzy,
        }
    }

    fn open_commands(&mut self) -> Task<Message> {
        let mut items: Vec<picker::Item> = Action::ALL
            .iter()
            .filter(|action| **action != Action::CommandPalette)
            .map(|action| picker::Item {
                label: action.title().to_string(),
                detail: self.keymap.keys_for(*action).join("  "),
                target: Target::Run(*action),
            })
            .collect();
        items.extend(self.plugins.commands().iter().map(|command| picker::Item {
            label: command.title.clone(),
            detail: self.keymap.keys_for_command(&command.name).join("  "),
            target: Target::Command(command.name.clone()),
        }));
        self.picker = Some(Picker::new(picker::Kind::Commands, items, &mut self.fuzzy));
        operation::focus(picker::INPUT_ID)
    }

    /// Opens the file finder and starts collecting the tree under the
    /// current directory in the background.
    fn open_files(&mut self) -> Task<Message> {
        self.picker = Some(Picker::loading(picker::Kind::Files));
        let root = self.browser().cwd.clone();
        let show_hidden = self.show_hidden;
        let walk = Task::perform(
            async move {
                let walked = {
                    let root = root.clone();
                    tokio::task::spawn_blocking(move || {
                        walk::walk(&root, show_hidden, picker::WALK_LIMIT)
                    })
                    .await
                    .unwrap_or_default()
                };
                (root, Arc::new(walked))
            },
            |(root, walked)| Message::Walked(root, walked),
        );
        Task::batch([operation::focus(picker::INPUT_ID), walk])
    }

    /// Searches inside the files under the folder in front, and lists the
    /// lines found for choosing among.
    fn find_in_files(&mut self, query: String) -> Task<Message> {
        self.close_picker();
        let mut picker = Picker::loading(picker::Kind::Lines);
        picker.title = Some(format!(
            "Lines with \u{201c}{query}\u{201d}: type to narrow them down"
        ));
        self.picker = Some(picker);
        let root = self.browser().cwd.clone();
        let show_hidden = self.show_hidden;
        let control = Arc::new(Control::new());
        self.last_job_id += 1;
        let id = self.last_job_id;
        self.grepping = Some((id, control.clone()));
        let search = Task::perform(
            async move {
                let hits = {
                    let root = root.clone();
                    tokio::task::spawn_blocking(move || {
                        dhd_core::grep::search(
                            &root,
                            &query,
                            show_hidden,
                            picker::LINES_LIMIT,
                            &control,
                        )
                    })
                    .await
                    .unwrap_or_default()
                };
                (root, Arc::new(hits))
            },
            move |(root, hits)| Message::Grepped(root, id, hits),
        );
        Task::batch([operation::focus(picker::INPUT_ID), search])
    }

    fn on_grepped(&mut self, root: PathBuf, id: u64, found: &dhd_core::grep::Hits) {
        // The picker may have been closed, or the folder left, since; or
        // this is what an earlier search, since given up, had found.
        if root != self.browser().cwd || self.grepping.as_ref().map(|(mine, _)| *mine) != Some(id) {
            return;
        }
        let Some(picker) = &mut self.picker else {
            return;
        };
        if picker.kind != picker::Kind::Lines || !picker.loading {
            return;
        }
        self.grepping = None;
        let items = found
            .hits
            .iter()
            .map(|hit| picker::Item {
                label: format!("{}:{}  {}", hit.path.display(), hit.line, hit.text),
                detail: String::new(),
                target: Target::Reveal(root.join(&hit.path)),
            })
            .collect();
        picker.set_items(items, found.truncated, &mut self.fuzzy);
    }

    fn on_walked(&mut self, root: PathBuf, walked: &Walk) {
        // The picker may have been closed, or reopened elsewhere, since.
        if root != self.browser().cwd {
            return;
        }
        let Some(picker) = &mut self.picker else {
            return;
        };
        if picker.kind != picker::Kind::Files || !picker.loading {
            return;
        }
        let items = walked
            .entries
            .iter()
            .map(|found| {
                let mut label = found.path.to_string_lossy().into_owned();
                if found.is_dir {
                    label.push('/');
                }
                picker::Item {
                    label,
                    detail: String::new(),
                    target: Target::Reveal(root.join(&found.path)),
                }
            })
            .collect();
        picker.set_items(items, walked.truncated, &mut self.fuzzy_paths);
    }

    /// Opens the folder jumper: every folder visited before, most frecent
    /// first, other than the current one.
    fn open_jump(&mut self) -> Task<Message> {
        let home = home_dir();
        let cwd = &self.browser().cwd;
        let items = self
            .frecency
            .ranked(now())
            .into_iter()
            .filter(|path| path != cwd)
            .map(|path| picker::Item {
                label: format::tilde(path, home.as_deref()),
                detail: String::new(),
                target: Target::GoTo(path.to_path_buf()),
            })
            .collect();
        self.picker = Some(Picker::new(
            picker::Kind::Jump,
            items,
            &mut self.fuzzy_paths,
        ));
        operation::focus(picker::INPUT_ID)
    }

    /// Opens the list of files opened lately, newest first: those opened
    /// from here and those the desktop's programs say they opened, less
    /// what is no longer there. Read in the background, since finding out
    /// what is still there can take a slow drive a while.
    fn open_recent(&mut self) -> Task<Message> {
        // On show at once, empty, so that what is typed meanwhile is typed
        // into it and not taken for keys of the file list.
        self.picker = Some(Picker::loading(picker::Kind::Recent));
        let (desktop, own) = (self.recent_desktop.clone(), self.recent_own.clone());
        let forgotten = self.recent_forgotten.clone();
        let read = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    crate::recent::read(
                        desktop.as_deref(),
                        own.as_deref(),
                        forgotten.as_deref(),
                        RECENT_FILES,
                    )
                })
                .await
                .unwrap_or_default()
            },
            Message::RecentRead,
        );
        Task::batch([operation::focus(picker::INPUT_ID), read])
    }

    /// Notes that a file was opened from here, for the list of files opened
    /// lately. Not every program tells the desktop what it opens.
    fn note_opened(&self, path: &Path) {
        if let Some(file) = &self.recent_own {
            let _ = crate::recent::note(file, path, now() as i64);
        }
        // Asked to be left out before, it is wanted again.
        if let Some(file) = &self.recent_forgotten {
            let _ = crate::recent::recall(file, path);
        }
    }

    /// Closes the picker and acts on the given row of matches.
    fn choose_from_picker(&mut self, position: usize) -> Task<Message> {
        let Some(picker) = self.picker.take() else {
            return Task::none();
        };
        match picker.item_at(position).map(|item| item.target.clone()) {
            Some(Target::Run(action)) => self.run(action),
            Some(Target::Command(name)) => self.run_command(name),
            Some(Target::Volume(device)) => self.open_volume(&device),
            Some(Target::Reveal(path)) => match path.parent() {
                Some(parent) => self.list(parent.to_path_buf(), Focus::Path(path), History::Push),
                None => Task::none(),
            },
            Some(Target::GoTo(path)) => self.list(path, Focus::Top, History::Push),
            Some(Target::Connect(address)) => self.connect(address),
            Some(Target::Theme(name)) => {
                self.choose_theme(name);
                Task::none()
            }
            Some(Target::Plugin { id, index }) => {
                self.answer_plugin(id, dhd_plugin::Answer::Choice(index))
            }
            Some(Target::App { exec, name, id }) => {
                let files = std::mem::take(&mut self.open_with);
                let commands = dhd_core::apps::commands(&exec, &files);
                let failed = commands.iter().find_map(|command| launch(command).err());
                let mut told = Task::none();
                if failed.is_none() {
                    self.remember_app(id);
                    for file in &files {
                        self.note_opened(file);
                    }
                    if let Some(first) = files.first() {
                        told = self.tell(
                            "open",
                            Told::Happened,
                            vec![
                                ("opened", dhd_plugin::Detail::Path(first.clone())),
                                ("with", dhd_plugin::Detail::Text(name.clone())),
                            ],
                        );
                    }
                }
                self.status = match (failed, files.as_slice()) {
                    (Some(error), _) => Status::error(format!("Could not start {name}: {error}")),
                    (None, [file]) => {
                        Status::info(format!("Opened {} with {name}", bookmark_name(file)))
                    }
                    (None, files) => {
                        Status::info(format!("Opened {} items with {name}", files.len()))
                    }
                };
                told
            }
            None => {
                // Nothing matched: as good as closing it.
                self.picker = Some(picker);
                self.close_picker();
                Task::none()
            }
        }
    }

    // --- Frecency ---------------------------------------------------------

    /// Counts a visit to a directory and saves the store in the background.
    fn record_visit(&mut self, dir: &Path) -> Task<Message> {
        self.frecency.visit(dir, now());
        self.save_frecency()
    }

    fn save_frecency(&self) -> Task<Message> {
        let Some(file) = self.frecency_file.clone() else {
            return Task::none();
        };
        let contents = self.frecency.serialize();
        Task::future(async move {
            // Losing a visit count is harmless, so a failed write is ignored.
            let _ =
                tokio::task::spawn_blocking(move || frecency::write_atomically(&file, &contents))
                    .await;
        })
        .discard()
    }

    // --- Actions ----------------------------------------------------------

    fn run(&mut self, action: Action) -> Task<Message> {
        // The keys that go left and right in a grid go up and in, in a list.
        let in_grid = self.grid(self.browser()).is_some();
        let action = match action {
            Action::LeftOrParent if !in_grid => Action::ParentDir,
            Action::RightOrOpen if !in_grid => Action::Open,
            other => other,
        };
        // The trash is looked into, not worked in: things are put back or
        // deleted from it, and that is all.
        let home = self.bin.home();
        if self.browser().cwd.starts_with(&home) {
            let inside = self.browser().cwd != home;
            let refused = match action {
                Action::Paste
                | Action::PasteLink
                | Action::NewDir
                | Action::NewFile
                | Action::Rename
                | Action::Cut
                | Action::Extract
                | Action::ExtractTo
                | Action::ExtractTrash
                | Action::Compress => Some("Nothing is changed in the trash. Put it back first"),
                Action::Trash | Action::Delete | Action::Restore if inside => {
                    Some("Go back to the trash itself to put this back or delete it")
                }
                _ => None,
            };
            if let Some(why) = refused {
                self.status = Status::info(why);
                return Task::none();
            }
        }
        // The files opened lately are a list to open from, copy from and go
        // from. The files are where they are: nothing is put here, and
        // nothing is renamed, moved or deleted from here.
        if self.in_recent() {
            let refused = match action {
                Action::Paste
                | Action::PasteLink
                | Action::NewDir
                | Action::NewFile
                | Action::Extract
                | Action::ExtractTo
                | Action::ExtractTrash
                | Action::Compress => Some(INTO_RECENT),
                Action::Rename | Action::Cut => {
                    Some("Nothing is changed from this list. Go to where the file is first")
                }
                Action::OpenFolderWith
                | Action::Terminal
                | Action::FindFile
                | Action::FindInFiles
                | Action::Bookmark
                | Action::SetLetter => {
                    Some("That needs a folder, and this is a list. Go to where a file is first")
                }
                _ => None,
            };
            if let Some(why) = refused {
                self.status = Status::info(why);
                return Task::none();
            }
            match action {
                // Leaving the list out of it is all that deleting means.
                Action::Trash | Action::Delete => return self.forget_recent(),
                // What a file here is in, is where it is.
                Action::ParentDir => return self.reveal_current(),
                _ => {}
            }
        }
        // An archive is looked into and copied out of; nothing in it is
        // changed, and what needs a real folder has none.
        if self.browser().within.is_some() {
            let refused = match action {
                Action::Paste
                | Action::PasteLink
                | Action::NewDir
                | Action::NewFile
                | Action::Rename
                | Action::Cut
                | Action::Trash
                | Action::Delete
                | Action::Extract
                | Action::ExtractTo
                | Action::ExtractTrash
                | Action::Compress => Some(INTO_ARCHIVE),
                Action::OpenWith
                | Action::OpenFolderWith
                | Action::Terminal
                | Action::Properties
                | Action::FindFile
                | Action::FindInFiles => {
                    Some("That needs real files: copy this out of the archive, or unpack it")
                }
                _ => None,
            };
            if let Some(why) = refused {
                self.status = Status::info(why);
                return Task::none();
            }
        }
        match action {
            Action::CursorDown => self.move_rows(1),
            Action::CursorUp => self.move_rows(-1),
            Action::CursorLeft | Action::LeftOrParent if in_grid => self.move_cursor(-1),
            Action::CursorRight | Action::RightOrOpen if in_grid => self.move_cursor(1),
            // In a list there is no left or right to go.
            Action::CursorLeft
            | Action::CursorRight
            | Action::LeftOrParent
            | Action::RightOrOpen => Task::none(),
            Action::ToggleGrid => self.toggle_grid(),
            // For this run, as the preview pane is: the config says how
            // it starts.
            Action::ToggleNumbers => {
                use dhd_config::Numbers;
                let numbers = self.config.layout.numbers.next();
                self.config.layout.numbers = numbers;
                self.status = Status::info(match numbers {
                    Numbers::Relative => "Entries are numbered from the cursor",
                    Numbers::Absolute => "Entries are numbered from the top",
                    Numbers::Off => "Entries are not numbered",
                });
                Task::none()
            }
            Action::Results => self.read_account(),
            Action::GoOn => self.go_on(),
            Action::ToggleProgress => {
                if self.jobs.is_empty() && !self.errands.iter().any(Errand::running) {
                    self.status = Status::info("Nothing is running");
                } else {
                    self.progress_panel =
                        Some(self.jobs_on_show().is_empty() && self.errands_on_show().is_empty());
                }
                Task::none()
            }
            Action::GridBigger => self.resize_grid(true),
            Action::GridSmaller => self.resize_grid(false),
            Action::CursorTop => self.set_cursor(0),
            Action::CursorBottom => {
                let last = self.browser().entries.len().saturating_sub(1);
                self.set_cursor(last)
            }
            Action::PageDown => self.move_rows(self.page_rows()),
            Action::PageUp => self.move_rows(-self.page_rows()),

            Action::Open => {
                let Some(entry) = self.browser().current().cloned() else {
                    return Task::none();
                };
                if entry.is_dir {
                    return self.list(entry.path, Focus::Top, History::Push);
                }
                // An archive is gone into like a folder. Not one inside
                // another, and not when a file is being picked: then the
                // archive is the file.
                if self.pick.is_none()
                    && self.config.general.archives == dhd_config::Archives::Browse
                    && self.browser().within.is_none()
                    && archive::opens_as_folder(&entry.name)
                {
                    return self.list(entry.path, Focus::Top, History::Push);
                }
                if self.browser().within.is_some() {
                    return self.open_from_archive(entry.path);
                }
                // Another program is waiting for a file: it gets this one
                // instead of the file being opened.
                match self.pick.as_ref().map(|pick| pick.kind) {
                    Some(pick::Kind::Save) => return self.ask_save_name(Some(entry.name)),
                    Some(_) => return self.choose_here(),
                    None => {}
                }
                self.open_file(entry.path)
            }
            Action::ParentDir => {
                let cwd = self.browser().cwd.clone();
                match cwd.parent() {
                    Some(parent) => self.list(
                        parent.to_path_buf(),
                        Focus::Path(cwd.clone()),
                        History::Push,
                    ),
                    None => Task::none(),
                }
            }
            Action::Devices => self.open_devices(self.config.general.all_destinations),
            Action::Places => self.open_places(),
            Action::OpenWith => self.open_with(false),
            Action::OpenFolderWith => self.open_with(true),
            Action::Bookmark => {
                self.toggle_bookmark();
                Task::none()
            }
            Action::Themes => self.open_themes(),
            Action::Eject => {
                let drive = self.volume_here().map(|volume| volume.device.clone());
                let network = self.remote_here().map(|remote| remote.path.clone());
                match (drive, network) {
                    // A network location inside a drive's folder is the
                    // nearer of the two.
                    (_, Some(path)) => self.disconnect_remote(&path),
                    (Some(device), None) => self.eject_volume(&device),
                    (None, None) => {
                        self.status =
                            Status::error("This folder is not on a drive or server to eject");
                        Task::none()
                    }
                }
            }
            Action::Choose => self.choose_here(),
            Action::NextFilter => self.next_filter(),
            Action::GoTo => {
                // Starts from where one is: typing replaces it, an arrow
                // key keeps it to add to.
                let mut input = self.browser().cwd.display().to_string();
                if !input.ends_with('/') {
                    input.push('/');
                }
                self.status = Status::default();
                self.prompt = Some(Prompt::GoTo { input });
                operation::focus(PROMPT_ID).chain(operation::select_all(PROMPT_ID))
            }
            Action::Connect => {
                self.prompt = Some(Prompt::Connect {
                    input: String::new(),
                });
                self.server_at = None;
                self.status = match self.servers.len() {
                    0 => Status::default(),
                    known => Status::info(format!(
                        "up and down go through the {} connected to before",
                        count(known, "server")
                    )),
                };
                operation::focus(PROMPT_ID)
            }
            Action::GoHome => match home_dir() {
                Some(home) => self.list(home, Focus::Top, History::Push),
                None => Task::none(),
            },
            Action::Back => {
                let cwd = self.browser().cwd.clone();
                match self.browser().back.last().cloned() {
                    Some(path) => self.list(path, Focus::Path(cwd), History::Back),
                    None => Task::none(),
                }
            }
            Action::Forward => {
                let cwd = self.browser().cwd.clone();
                match self.browser().forward.last().cloned() {
                    Some(path) => self.list(path, Focus::Path(cwd), History::Forward),
                    None => Task::none(),
                }
            }

            Action::ToggleMark => {
                let browser = self.browser_mut();
                if let Some(path) = browser.current().map(|entry| entry.path.clone())
                    && !browser.marked.remove(&path)
                {
                    browser.marked.insert(path);
                }
                self.move_cursor(1)
            }
            Action::MarkAll => {
                let browser = self.browser_mut();
                if browser.marked.len() == browser.entries.len() {
                    browser.marked.clear();
                } else {
                    browser.marked = browser.entries.iter().map(|e| e.path.clone()).collect();
                }
                Task::none()
            }

            Action::Yank | Action::Cut => {
                let paths = self.browser().targets();
                if paths.is_empty() {
                    return Task::none();
                }
                let cut = action == Action::Cut;
                self.status = Status::info(format!(
                    "{} {}; paste with the paste key",
                    if cut {
                        "Cut"
                    } else if self.vim_words() {
                        "Yanked"
                    } else {
                        "Copied"
                    },
                    count(paths.len(), "item"),
                ));
                self.yanked = Some(Yank {
                    paths: paths.clone(),
                    cut,
                });
                self.called_off = None;
                self.browser_mut().marked.clear();
                if self.browser().within.is_some() {
                    // Another program could not paste these: they are not
                    // files until they are copied out. Files it holds from
                    // before are no longer what a paste means.
                    self.offer_no_files();
                } else {
                    // For other file managers to paste, too.
                    self.offer_files(crate::clip::Files { paths, cut });
                }
                Task::none()
            }
            // What is pasted is what was copied last: here, or in another
            // file manager, which the desktop's clipboard knows.
            Action::Paste => self.read_clipboard(false),
            Action::PasteLink => self.read_clipboard(true),
            Action::InvertMarks => {
                let browser = self.browser_mut();
                browser.marked = browser
                    .entries
                    .iter()
                    .filter(|entry| !browser.marked.contains(&entry.path))
                    .map(|entry| entry.path.clone())
                    .collect();
                Task::none()
            }
            Action::MarkPattern => {
                self.status = Status::default();
                self.prompt = Some(Prompt::MarkPattern {
                    input: String::new(),
                });
                operation::focus(PROMPT_ID)
            }
            Action::CopyName => {
                // As for the path: what is marked, or under the cursor; in
                // an empty folder, the folder itself.
                let mut paths = self.browser().targets();
                if paths.is_empty() {
                    paths.push(self.browser().cwd.clone());
                }
                let names: Vec<String> = paths.iter().map(|path| bookmark_name(path)).collect();
                self.status = Status::info(match names.as_slice() {
                    [one] => format!("Copied the name {one}"),
                    several => format!("Copied {}", count(several.len(), "name")),
                });
                copy_to_clipboard(names.join("\n"))
            }
            Action::Undo => match self.undo_stack.pop() {
                Some((what, step)) => self.spawn(Op::Undo {
                    what,
                    step,
                    redo: false,
                }),
                None => {
                    self.status = Status::info("Nothing to undo");
                    Task::none()
                }
            },
            Action::Redo => match self.redo_stack.pop() {
                Some((what, step)) => self.spawn(Op::Undo {
                    what,
                    step,
                    redo: true,
                }),
                None => {
                    self.status = Status::info("Nothing to redo");
                    Task::none()
                }
            },
            Action::CopyPath => {
                // What is marked, or under the cursor; in an empty folder,
                // the folder itself.
                let mut paths = self.browser().targets();
                if paths.is_empty() {
                    paths.push(self.browser().cwd.clone());
                }
                self.status = Status::info(match paths.as_slice() {
                    [one] => format!("Copied the path {}", one.display()),
                    several => format!("Copied {}", count(several.len(), "path")),
                });
                let text: Vec<String> = paths
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect();
                copy_to_clipboard(text.join("\n"))
            }
            Action::Terminal => {
                self.open_terminal();
                Task::none()
            }
            Action::SetLetter => {
                self.status = Status::default();
                self.prompt = Some(Prompt::Letter { jump: false });
                Task::none()
            }
            Action::GoToLetter => {
                if self.letters.is_empty() {
                    self.status = Status::info("No folder has a letter yet");
                } else {
                    self.status = Status::default();
                    self.prompt = Some(Prompt::Letter { jump: true });
                }
                Task::none()
            }
            // In the trash both mean the same: gone for good, after asking.
            Action::Trash | Action::Delete if self.in_trash() => {
                let paths = self.browser().targets();
                if !paths.is_empty() {
                    self.prompt = Some(Prompt::ConfirmPurge {
                        paths,
                        everything: false,
                    });
                }
                Task::none()
            }
            Action::Trash => {
                let paths = self.browser().targets();
                if paths.is_empty() {
                    return Task::none();
                }
                self.browser_mut().marked.clear();
                self.spawn(Op::Trash(paths))
            }
            Action::Delete => {
                let paths = self.browser().targets();
                if !paths.is_empty() {
                    self.prompt = Some(Prompt::ConfirmDelete { paths });
                }
                Task::none()
            }
            Action::GoTrash => self.list(self.bin.home(), Focus::Top, History::Push),
            Action::GoRecent => match self.recent_home.clone() {
                Some(home) => self.list(home, Focus::Top, History::Push),
                None => {
                    self.status = Status::info("No list of the files opened lately is kept");
                    Task::none()
                }
            },
            Action::Restore => {
                if !self.in_trash() {
                    self.status = Status::info("Only what is in the trash can be put back");
                    return Task::none();
                }
                let paths = self.browser().targets();
                if paths.is_empty() {
                    return Task::none();
                }
                self.browser_mut().marked.clear();
                self.spawn(Op::PutBack(paths))
            }
            Action::EmptyTrash => {
                match self.bin.list() {
                    Ok(items) if items.is_empty() => {
                        self.status = Status::info("The trash is empty");
                    }
                    Ok(items) => {
                        self.status = Status::default();
                        self.prompt = Some(Prompt::ConfirmPurge {
                            paths: items.into_iter().map(|item| item.kept).collect(),
                            everything: true,
                        });
                    }
                    Err(error) => {
                        self.status =
                            Status::error(format!("Could not look in the trash: {error}"));
                    }
                }
                Task::none()
            }
            // With a key the menu is for what the cursor is on.
            Action::Menu => {
                let browser = self.browser();
                let on = if browser.current().is_some() {
                    MenuOn::Row {
                        browser: browser.id,
                        index: browser.cursor,
                    }
                } else {
                    MenuOn::Folder(browser.id)
                };
                self.open_menu(on, None)
            }
            // With several entries marked, rename them together.
            Action::Rename if self.browser().marked.len() > 1 => {
                let paths = self.browser().targets();
                self.prompt = Some(Prompt::BulkRename(BulkRename::new(paths)));
                operation::focus(BULK_FIND_ID)
            }
            Action::Rename => {
                let Some(entry) = self.browser().current().cloned() else {
                    return Task::none();
                };
                // Preselect the stem so typing replaces the name but keeps
                // the extension.
                let stem_chars = match entry.name.rfind('.') {
                    Some(dot) if dot > 0 && !entry.is_dir => entry.name[..dot].chars().count(),
                    _ => entry.name.chars().count(),
                };
                self.prompt = Some(Prompt::Rename {
                    path: entry.path,
                    input: entry.name,
                });
                operation::focus(PROMPT_ID).chain(operation::select_range(PROMPT_ID, 0, stem_chars))
            }
            Action::NewDir => {
                self.prompt = Some(Prompt::NewDir {
                    input: String::new(),
                });
                operation::focus(PROMPT_ID)
            }
            Action::NewFile => {
                self.prompt = Some(Prompt::NewFile {
                    input: String::new(),
                });
                operation::focus(PROMPT_ID)
            }
            Action::SortName => self.sort_by(dhd_config::Sort::Name),
            Action::SortSize => self.sort_by(dhd_config::Sort::Size),
            Action::SortModified => self.sort_by(dhd_config::Sort::Modified),
            Action::SortReverse => {
                let (sort, reversed) = self.sort_for(&self.browser().cwd);
                self.set_sort(sort, !reversed)
            }
            Action::ExtractTo => {
                let archives = self.archives_here();
                let Some(first) = archives.first() else {
                    self.status = Status::error("Nothing here is an archive");
                    return Task::none();
                };
                // Offered: the other pane's folder when there is one, as
                // file managers with two panes do; else this folder. One
                // archive gets a folder named after it there.
                let tab = &self.tabs[self.active];
                let base = match tab.panes.get(1 - tab.focus.min(1)) {
                    Some(other) if tab.is_split() => other.cwd.clone(),
                    _ => tab.browser().cwd.clone(),
                };
                let mut input = base.display().to_string();
                if !input.ends_with('/') {
                    input.push('/');
                }
                if archives.len() == 1 {
                    let name = first.file_name().unwrap_or_default().to_string_lossy();
                    input.push_str(archive::stem(&name).unwrap_or_default());
                    input.push('/');
                }
                self.status = Status::default();
                self.prompt = Some(Prompt::ExtractTo { archives, input });
                operation::focus(PROMPT_ID).chain(operation::move_cursor_to_end(PROMPT_ID))
            }
            Action::Extract => {
                let archives = self.archives_here();
                if archives.is_empty() {
                    self.status = Status::error("Nothing here is an archive");
                    return Task::none();
                }
                self.browser_mut().marked.clear();
                self.spawn(Op::Extract(archives))
            }
            Action::ExtractTrash => {
                let archives = self.archives_here();
                if archives.is_empty() {
                    self.status = Status::error("Nothing here is an archive");
                    return Task::none();
                }
                self.browser_mut().marked.clear();
                self.spawn(Op::ExtractTrash(archives))
            }
            Action::Compress => {
                let browser = self.browser();
                let sources = browser.targets();
                let Some(first) = sources.first() else {
                    return Task::none();
                };
                // One thing gives the archive its name; several take the
                // folder's.
                let named_after = if sources.len() == 1 {
                    first
                } else {
                    &browser.cwd
                };
                let name = named_after
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                let base = match name.rfind('.') {
                    Some(dot) if dot > 0 && sources.len() == 1 && !first.is_dir() => &name[..dot],
                    _ => &name[..],
                };
                let base = if base.is_empty() { "archive" } else { base };
                let base_chars = base.chars().count();
                let input = format!("{base}.{}", self.config.general.archive_format);
                self.prompt = Some(Prompt::Compress { sources, input });
                // Typing replaces the name and keeps the ending.
                operation::focus(PROMPT_ID).chain(operation::select_range(PROMPT_ID, 0, base_chars))
            }

            Action::ToggleHidden => {
                self.show_hidden = !self.show_hidden;
                self.status = Status::info(if self.show_hidden {
                    "Showing hidden files"
                } else {
                    "Hiding hidden files"
                });
                // Folder previews list different names now.
                self.previews.clear();
                self.refresh_all()
            }
            Action::Refresh => {
                // Asked to look again: what the folders here hold as well.
                let cwd = self.browser().cwd.clone();
                self.unsized_in.remove(&cwd);
                for (folder, size) in &mut self.sizes {
                    if folder.parent() == Some(cwd.as_path()) {
                        size.stale = true;
                    }
                }
                // The other pane too: showing the same folder, it would
                // otherwise go on showing it as it was.
                let ids: Vec<BrowserId> = self.tab().panes.iter().map(|pane| pane.id).collect();
                Task::batch(ids.into_iter().map(|id| self.refresh_in(id)))
            }
            // For this run: the config's list of panes is what it starts
            // with, and what saving the config goes back to.
            Action::TogglePreview => {
                let panes = &mut self.config.layout.panes;
                match panes.iter().position(|pane| *pane == Pane::Preview) {
                    Some(at) => {
                        panes.remove(at);
                        self.preview_slot = Some(at);
                    }
                    None => {
                        let at = self.preview_slot.take().unwrap_or(panes.len());
                        panes.insert(at.min(panes.len()), Pane::Preview);
                    }
                }
                Task::batch([self.layout_changed(), self.sync_preview()])
            }
            Action::Checksum => {
                let paths = self.browser().targets();
                if paths.is_empty() {
                    self.status = Status::info("Nothing here to work a checksum out of");
                    return Task::none();
                }
                self.status = Status::default();
                self.prompt = Some(Prompt::Checksum {
                    paths,
                    input: String::new(),
                });
                operation::focus(PROMPT_ID)
            }
            Action::Properties => {
                // What is marked, or under the cursor; in an empty folder,
                // the folder itself.
                let mut paths = self.browser().targets();
                if paths.is_empty() {
                    paths.push(self.browser().cwd.clone());
                }
                self.open_props(paths)
            }

            Action::Search => {
                self.prompt = Some(Prompt::Search {
                    input: String::new(),
                    origin: self.browser().cursor,
                });
                operation::focus(PROMPT_ID)
            }
            Action::Filter => {
                self.status = Status::default();
                self.prompt = Some(Prompt::Filter {
                    input: self.browser().filter.clone().unwrap_or_default(),
                });
                operation::focus(PROMPT_ID)
            }
            Action::SearchNext => self.step_search(true),
            Action::SearchPrev => self.step_search(false),

            Action::NewTab => self.new_tab(),
            Action::CloseTab => self.close_tab(self.active),
            Action::NextTab => self.step_tab(1),
            Action::PrevTab => self.step_tab(-1),
            Action::ToggleSplit => {
                if self.tab().is_split() {
                    self.unsplit(self.active);
                } else {
                    self.split(self.active);
                }
                self.layout_changed()
            }
            Action::SwitchPane => {
                let tab = &mut self.tabs[self.active];
                if tab.is_split() {
                    tab.focus = 1 - tab.focus;
                } else {
                    self.status = Status::info("Only one pane; split the view first");
                }
                Task::none()
            }

            Action::Compare => {
                self.compare_panes();
                Task::none()
            }

            Action::FindFile => self.open_files(),
            Action::FindInFiles => {
                self.status = Status::default();
                self.prompt = Some(Prompt::FindInFiles {
                    input: String::new(),
                });
                operation::focus(PROMPT_ID)
            }
            Action::Jump => self.open_jump(),
            Action::Recent => self.open_recent(),
            Action::CommandPalette => self.open_commands(),

            Action::Cancel => {
                if self.search.is_some() {
                    self.search = None;
                } else if self.browser().filter.is_some() {
                    self.browser_mut().filter = None;
                    self.status = Status::default();
                    return self.refresh();
                } else if !self.browser().marked.is_empty() {
                    self.browser_mut().marked.clear();
                } else if self.yanked.is_some() || self.pick.is_none() {
                    // Called off everywhere: other programs are not left
                    // to paste, or move, what was let go of here.
                    if let Some(yank) = self.yanked.take() {
                        self.forget_clipboard(yank.paths.clone());
                        self.called_off = Some(yank.paths);
                    }
                } else {
                    // Nothing left to back out of but the choosing itself.
                    return self.quit();
                }
                self.status = Status::default();
                Task::none()
            }
            Action::Pause => {
                // One that is paused goes on, whatever has been started
                // since: it is not left out of reach behind a newer one.
                // Else the newest is paused, as the newest is stopped.
                let paused = self.jobs.iter().rev().find(|job| job.control.is_paused());
                self.status = match paused.or(self.jobs.last()) {
                    Some(job) if job.control.is_cancelled() => {
                        Status::info("It is stopping, and cannot be paused")
                    }
                    Some(job) if job.control.is_paused() => {
                        job.control.resume();
                        Status::info(format!("{} goes on", job.verb))
                    }
                    Some(job) => {
                        job.control.pause();
                        let again = match self.keymap.keys_for(Action::Pause).first() {
                            Some(key) => format!(" ({key} lets it go on)"),
                            None => String::new(),
                        };
                        Status::info(format!("{} is paused{again}", job.verb))
                    }
                    None => Status::info("Nothing is running"),
                };
                Task::none()
            }
            Action::Stop => {
                let errand = self.errands.iter().rev().find(|errand| errand.running());
                self.status = match (self.jobs.last(), errand.map(|errand| errand.id)) {
                    (Some(job), _) => {
                        job.control.cancel();
                        Status::default()
                    }
                    (None, Some(id)) => {
                        self.stop_errand(id);
                        Status::default()
                    }
                    (None, None) => Status::info("Nothing is running"),
                };
                Task::none()
            }
            Action::Quit => self.quit(),
        }
    }

    fn submit_prompt(&mut self) -> Task<Message> {
        match self.prompt.take() {
            // Answered by a key, not by enter: still waiting.
            Some(Prompt::Letter { jump }) => {
                self.prompt = Some(Prompt::Letter { jump });
                Task::none()
            }
            Some(asked @ Prompt::Run { .. }) => {
                self.prompt = Some(asked);
                self.answer_run(RunAs::Itself)
            }
            Some(asked @ Prompt::Admin { .. }) => {
                self.prompt = Some(asked);
                self.answer_admin(true)
            }
            Some(Prompt::Rename { path, input }) => self.spawn(Op::Rename { path, name: input }),
            Some(Prompt::BulkRename(bulk)) => {
                let (changing, problems) = bulk.counts();
                // Anything wrong keeps the prompt open so it can be put right.
                let complaint = match &bulk.plan {
                    Err(error) => Some(format!("Find: {error}")),
                    Ok(_) if problems > 0 => Some(format!(
                        "{} cannot be renamed like this",
                        count(problems, "item")
                    )),
                    Ok(_) => None,
                };
                if let Some(complaint) = complaint {
                    self.status = Status::error(complaint);
                    self.prompt = Some(Prompt::BulkRename(bulk));
                    return Task::none();
                }
                if changing == 0 {
                    self.status = Status::info("Nothing to rename");
                    return Task::none();
                }
                self.browser_mut().marked.clear();
                self.spawn(Op::BulkRename(bulk.plan.unwrap_or_default()))
            }
            Some(Prompt::FindInFiles { input }) => {
                let query = input.trim().to_string();
                if query.is_empty() {
                    return Task::none();
                }
                self.find_in_files(query)
            }
            Some(Prompt::NameBookmark { path, input }) => {
                self.name_bookmark(&path, &input);
                Task::none()
            }
            // The list already shows what fits; the filter stays until it
            // is cancelled or the folder is left.
            Some(Prompt::Filter { .. }) => {
                let shown = self.browser().entries.len();
                if self.browser().filter.is_some() {
                    self.status = Status::info(format!(
                        "Showing {} that fit; esc shows everything",
                        count(shown, "name")
                    ));
                }
                Task::none()
            }
            Some(Prompt::Checksum { paths, input }) => {
                // Nothing typed: shown what they are. Something: checked
                // against it, if it is a checksum at all.
                let against = match input.trim() {
                    "" => None,
                    typed => match dhd_core::checksum::wanted(typed) {
                        Some(wanted) => Some(wanted),
                        None => {
                            self.status = Status::error(
                                "That is not a SHA-256: one is 64 letters and digits, 0 to 9 and a to f",
                            );
                            return Task::none();
                        }
                    },
                };
                self.spawn(Op::Checksum { paths, against })
            }
            Some(Prompt::MarkPattern { input }) => {
                let typed = input.trim();
                if typed.is_empty() {
                    return Task::none();
                }
                // Plain text is a part of the name; with a wildcard, the
                // pattern is the whole name.
                let pattern = if typed.contains(['*', '?', '[']) {
                    typed.to_string()
                } else {
                    format!("*{typed}*")
                };
                let browser = self.browser_mut();
                let named: Vec<PathBuf> = browser
                    .entries
                    .iter()
                    .filter(|entry| dhd_core::glob::matches(&pattern, &entry.name))
                    .map(|entry| entry.path.clone())
                    .collect();
                let found = named.len();
                browser.marked.extend(named);
                self.status = if found == 0 {
                    Status::info(format!("Nothing here is named like {typed}"))
                } else {
                    Status::info(format!("Marked {}", count(found, "item")))
                };
                Task::none()
            }
            Some(Prompt::NewDir { input }) => self.spawn(Op::NewDir {
                parent: self.browser().cwd.clone(),
                name: input,
            }),
            Some(Prompt::NewFile { input }) => self.spawn(Op::NewFile {
                parent: self.browser().cwd.clone(),
                name: input,
            }),
            Some(Prompt::Plugin { id, input, .. }) => {
                self.answer_plugin(id, dhd_plugin::Answer::Text(input))
            }
            Some(Prompt::SaveAs { input }) => self.save_as(input),
            Some(Prompt::ConfirmOverwrite { path }) => self.choose(vec![path]),
            Some(Prompt::ExtractTo { archives, input }) => {
                let cwd = self.browser().cwd.clone();
                let folder = goto::resolve(&input, &cwd, home_dir().as_deref());
                let complaint = if input.trim().is_empty() {
                    Some("Type the folder to extract to".to_string())
                } else if folder.exists() && !folder.is_dir() {
                    Some(format!("{} is not a folder", folder.display()))
                } else {
                    None
                };
                if let Some(complaint) = complaint {
                    // Left open so the folder can be put right.
                    self.status = Status::error(complaint);
                    self.prompt = Some(Prompt::ExtractTo { archives, input });
                    return Task::none();
                }
                self.browser_mut().marked.clear();
                self.spawn(Op::ExtractTo { archives, folder })
            }
            Some(Prompt::GoTo { input }) => {
                let cwd = self.browser().cwd.clone();
                let path = goto::resolve(&input, &cwd, home_dir().as_deref());
                if path.is_dir() {
                    self.list(path, Focus::Top, History::Push)
                } else if let (true, Some(parent)) = (path.exists(), path.parent()) {
                    // A file: go to where it is and stand on it.
                    self.list(parent.to_path_buf(), Focus::Path(path), History::Push)
                } else {
                    // Left open so the path can be put right.
                    self.status = Status::error(format!("{} is not there", path.display()));
                    self.prompt = Some(Prompt::GoTo { input });
                    Task::none()
                }
            }
            Some(Prompt::Connect { input }) => match remote::check(&input) {
                Ok(address) => self.connect(address),
                Err(error) => {
                    // Left open so the address can be put right.
                    self.status = Status::error(error);
                    self.prompt = Some(Prompt::Connect { input });
                    Task::none()
                }
            },
            Some(Prompt::Compress { sources, input }) => {
                let archive = self.browser().cwd.join(input);
                self.browser_mut().marked.clear();
                self.spawn(Op::Compress { sources, archive })
            }
            Some(Prompt::ConfirmDelete { paths }) => {
                self.browser_mut().marked.clear();
                self.spawn(Op::Delete(paths))
            }
            Some(Prompt::ConfirmPurge { paths, .. }) => {
                self.browser_mut().marked.clear();
                self.spawn(Op::Purge(paths))
            }
            Some(asked @ Prompt::Clash { .. }) => {
                self.prompt = Some(asked);
                self.answer_clash(Some(ops::Clash::KeepBoth))
            }
            Some(Prompt::Search { input, origin }) => {
                if input.is_empty() {
                    // Nothing typed: same as cancelling.
                    return self.set_cursor(origin);
                }
                let matches = self.browser().match_count(&input);
                self.status = if matches == 0 {
                    Status::error(format!("No match for {input:?}"))
                } else {
                    Status::info(format!(
                        "{matches} {} for {input:?}",
                        if matches == 1 { "match" } else { "matches" }
                    ))
                };
                self.search = Some(input);
                Task::none()
            }
            None => Task::none(),
        }
    }

    // --- Picking for another program -------------------------------------

    /// Ends the picking with these paths as the answer.
    fn choose(&mut self, paths: Vec<PathBuf>) -> Task<Message> {
        let Some(pick) = &self.pick else {
            return Task::none();
        };
        if self.jobs.is_empty() {
            *pick.outcome.lock().unwrap() = Some(paths);
        }
        // Says what is still running instead of leaving, if anything is.
        self.quit()
    }

    /// Chooses what is marked; without marks, the file under the cursor or,
    /// when folders are wanted, the folder being shown.
    fn choose_here(&mut self) -> Task<Message> {
        let Some(kind) = self.pick.as_ref().map(|pick| pick.kind) else {
            self.status = Status::error("No other program is waiting for a choice");
            return Task::none();
        };
        if kind == pick::Kind::Save {
            return self.ask_save_name(None);
        }
        let folders = kind.folders();
        if folders && self.in_recent() && self.browser().marked.is_empty() {
            self.status =
                Status::error("This is a list, not a folder: go into a folder to choose it");
            return Task::none();
        }
        let (one, many) = if folders {
            ("folder", "folders")
        } else {
            ("file", "files")
        };

        let browser = self.browser();
        let marked: Vec<&Entry> = browser
            .entries
            .iter()
            .filter(|entry| browser.marked.contains(&entry.path))
            .collect();
        let paths: Vec<PathBuf> = if marked.iter().any(|entry| entry.is_dir != folders) {
            self.status = Status::error(format!("Only {many} can be chosen: unmark the rest"));
            return Task::none();
        } else if !marked.is_empty() {
            marked.iter().map(|entry| entry.path.clone()).collect()
        } else if folders {
            vec![browser.cwd.clone()]
        } else {
            match browser.current() {
                Some(entry) if !entry.is_dir => vec![entry.path.clone()],
                _ => {
                    self.status = Status::error("Choose a file, or open a folder to look inside");
                    return Task::none();
                }
            }
        };
        if paths.len() > 1 && !kind.multiple() {
            self.status = Status::error(format!("Only one {one} can be chosen"));
            return Task::none();
        }
        self.choose(paths)
    }

    /// Asks for the name to save under, offering `name` or the one from
    /// before.
    fn ask_save_name(&mut self, name: Option<String>) -> Task<Message> {
        if self.in_recent() {
            self.status =
                Status::error("This is a list, not a folder: go to a folder to save in it");
            return Task::none();
        }
        let Some(pick) = &mut self.pick else {
            return Task::none();
        };
        if let Some(name) = name {
            pick.name = name;
        }
        let input = pick.name.clone();
        // Preselect the stem so typing keeps the extension.
        let stem_chars = match input.rfind('.') {
            Some(dot) if dot > 0 => input[..dot].chars().count(),
            _ => input.chars().count(),
        };
        self.prompt = Some(Prompt::SaveAs { input });
        operation::focus(PROMPT_ID).chain(operation::select_range(PROMPT_ID, 0, stem_chars))
    }

    fn save_as(&mut self, input: String) -> Task<Message> {
        let name = input.trim().to_string();
        let path = self.browser().cwd.join(&name);
        let complaint = if name.is_empty() {
            Some("Type a name to save under".to_string())
        } else if name.contains('/') || name == "." || name == ".." {
            Some("A name cannot contain /: go to the folder first".to_string())
        } else if path.is_dir() {
            Some(format!("{name} is a folder"))
        } else {
            None
        };
        if let Some(complaint) = complaint {
            // Left open so the name can be put right.
            self.status = Status::error(complaint);
            self.prompt = Some(Prompt::SaveAs { input });
            return Task::none();
        }
        if let Some(pick) = &mut self.pick {
            pick.name = name;
        }
        if path.symlink_metadata().is_ok() {
            self.prompt = Some(Prompt::ConfirmOverwrite { path });
            return Task::none();
        }
        self.choose(vec![path])
    }

    fn next_filter(&mut self) -> Task<Message> {
        let Some(pick) = &mut self.pick else {
            self.status = Status::error("No other program is waiting for a choice");
            return Task::none();
        };
        if pick.filters.len() < 2 {
            self.status = Status::info("There is no other file type to show");
            return Task::none();
        }
        pick.filter = (pick.filter + 1) % pick.filters.len();
        self.status = Status::info(format!("Showing {}", pick.filters[pick.filter].name));
        self.previews.clear();
        self.refresh_all()
    }

    /// The archives among the marked entries, or the one under the cursor.
    fn archives_here(&self) -> Vec<PathBuf> {
        self.browser()
            .targets()
            .into_iter()
            .filter(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                archive::stem(&name).is_some() && !path.is_dir()
            })
            .collect()
    }

    // --- The window's own frame ----------------------------------------

    /// DHD's header stands in for the desktop's title bar.
    pub(crate) fn own_frame(&self) -> bool {
        !self.config.window.decorations
    }

    /// A line is drawn around the window: it has no title bar to set it
    /// apart, and no compositor doing so.
    pub(crate) fn framed(&self) -> bool {
        self.own_frame() && !self.maximized && self.desktop != Desktop::Tiling
    }

    /// What the window is wiped with before anything is drawn. Opened
    /// see-through, nothing: the window's own background is drawn over it,
    /// as thin as the theme has it. Otherwise that background made solid,
    /// since nothing can show through.
    pub(crate) fn clear_colour(&self) -> iced::Color {
        if self.see_through {
            iced::Color::TRANSPARENT
        } else {
            iced::Color {
                a: 1.0,
                ..self.style.background
            }
        }
    }

    /// The theme leaves the window's own background see-through.
    pub(crate) fn is_see_through(&self) -> bool {
        see_through(&self.style)
    }

    /// How round the window's corners are right now.
    pub(crate) fn window_radius(&self) -> f32 {
        if self.rounded && self.framed() {
            self.config.window.corner_radius
        } else {
            0.0
        }
    }

    /// Which buttons the header shows: (minimise and maximise, close).
    pub(crate) fn window_buttons(&self) -> (bool, bool) {
        use dhd_config::Buttons;

        match self.config.window.buttons {
            Buttons::None => (false, false),
            Buttons::Close => (false, true),
            Buttons::All => (true, true),
            Buttons::Auto if !self.own_frame() => (false, false),
            Buttons::Auto => match self.desktop {
                Desktop::Tiling => (false, false),
                Desktop::Gnome => (false, true),
                Desktop::Other => (true, true),
            },
        }
    }

    /// The keys that accept, for the bar shown while picking.
    pub(crate) fn pick_hint(&self) -> String {
        self.keymap.keys_for(Action::Choose).join(" or ")
    }

    /// Closes the window, unless files are still being worked on: leaving
    /// then would abandon the operation half-way.
    fn quit(&mut self) -> Task<Message> {
        if self.jobs.is_empty() {
            self.save_session();
            // What plugins left running is not left behind.
            for job in self.errands.iter().filter_map(|errand| errand.job) {
                self.plugins.stop(job);
            }
            if let Some(dir) = &self.unpacked {
                let _ = std::fs::remove_dir_all(dir);
            }
            // Its thread shares the window's connection to the compositor,
            // and has to be off it before the window goes.
            self.dnd = None;
            return iced::exit();
        }
        let stop = self.keymap.keys_for(Action::Stop).join(" or ");
        self.status = Status::error(if stop.is_empty() {
            "Still working: wait for it to finish".to_string()
        } else {
            format!("Still working: wait, or stop it with {stop}")
        });
        Task::none()
    }

    /// Writes down the tabs and their panes for the next run, when the
    /// config asks for them back. A line a tab: `*` on the one in front, the
    /// pane with the keyboard, then each pane's folder, parted by tabs.
    fn save_session(&self) {
        let Some(file) = &self.session_file else {
            return;
        };
        if !self.config.general.restore_tabs || self.pick.is_some() {
            return;
        }
        let mut text = String::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            if index == self.active {
                text.push('*');
            }
            text.push_str(&tab.focus.to_string());
            for browser in &tab.panes {
                text.push('\t');
                text.push_str(&browser.cwd.to_string_lossy());
            }
            text.push('\n');
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Not worth holding the window open to complain about.
        let _ = std::fs::write(file, text);
    }

    /// What the newest running operation is up to, for the status bar.
    pub(crate) fn job_status(&self) -> Option<String> {
        let job = self.jobs.last()?;
        if job.control.is_cancelled() {
            return Some("Stopping…".to_string());
        }
        let mut text = job.verb.to_string();
        if job.total > 1 {
            let current = (job.control.items_done() + 1).min(job.total);
            text.push_str(&format!(" {current} of {}", job.total));
        }
        let bytes = job.control.bytes_done();
        if bytes > 0 {
            text.push_str(&format!(" ({})", format::size(bytes)));
        }
        let paused = job.control.is_paused();
        text.push_str(if paused { ", paused" } else { "…" });
        if self.jobs.len() > 1 {
            text.push_str(&format!(" +{} more", self.jobs.len() - 1));
        }
        // Paused, the key worth knowing is the one that lets it go on.
        let pause = self.keymap.keys_for(Action::Pause);
        if let (true, Some(key)) = (paused, pause.first()) {
            text.push_str(&format!("  ·  {key} to go on"));
        } else if let Some(key) = self.keymap.keys_for(Action::Stop).first() {
            text.push_str(&format!("  ·  {key} to stop"));
        }
        Some(text)
    }

    /// The operations the panel lists, oldest first: all of them when it
    /// was asked for, none when it was put away, and otherwise those that
    /// have run long enough to be worth the room.
    pub(crate) fn jobs_on_show(&self) -> Vec<&Job> {
        let general = &self.config.general;
        match self.progress_panel {
            Some(true) => self.jobs.iter().collect(),
            Some(false) => Vec::new(),
            None if !general.progress_panel => Vec::new(),
            None => {
                let after = Duration::from_secs(general.progress_after);
                self.jobs
                    .iter()
                    .filter(|job| job.started.elapsed() >= after)
                    .collect()
            }
        }
    }

    /// The keys that act on the panel, said under it.
    pub(crate) fn jobs_keys(&self) -> String {
        let mut keys = Vec::new();
        if let Some(key) = self.keymap.keys_for(Action::Stop).first() {
            keys.push(format!("{key} stops the newest"));
        }
        if let Some(key) = self.keymap.keys_for(Action::Pause).first() {
            let paused = self.jobs.iter().any(|job| job.control.is_paused());
            keys.push(format!(
                "{key} {}",
                if paused { "lets it go on" } else { "pauses it" }
            ));
        }
        if let Some(key) = self.keymap.keys_for(Action::ToggleProgress).first() {
            keys.push(format!("{key} hides this"));
        }
        keys.join("  ·  ")
    }

    /// Notes how far each operation has got, and keeps the desktop's view
    /// of them up to date. The desktop is first told of one that has run
    /// a while when the window is not the one in front; once it shows an
    /// operation it is told of it to the end, wherever the window is.
    fn tick_jobs(&mut self) {
        let now = std::time::Instant::now();
        for job in &mut self.jobs {
            job.sample(now);
        }
        let general = &self.config.general;
        if !general.desktop_progress {
            return;
        }
        let after = Duration::from_secs(general.progress_after);
        let in_front = self.in_front;
        let due: Vec<usize> = self
            .jobs
            .iter()
            .enumerate()
            .filter(|(_, job)| match job.told {
                Some(told) => now.duration_since(told) >= OUTSIDE_INTERVAL,
                None => !in_front && job.started.elapsed() >= after,
            })
            .map(|(index, _)| index)
            .collect();
        for index in due {
            let line = self.jobs[index].line();
            if !self.tell_desktop(line) {
                break;
            }
            let job = &mut self.jobs[index];
            job.told = Some(now);
            if let Some(outside) = &self.outside {
                outside.watch(job.id, job.control.clone());
            }
        }
    }

    /// Hands a line to the program that shows operations to the desktop,
    /// starting it the first time. False if it is not there to be told:
    /// not installed, or it has ended.
    #[cfg(not(test))]
    fn tell_desktop(&mut self, line: String) -> bool {
        use crate::outside::Outside;

        if !self.outside_tried {
            self.outside_tried = true;
            self.outside = Outside::program()
                .and_then(|program| Outside::start(&[program.into(), "--progress".into()]));
        }
        self.outside
            .as_ref()
            .is_some_and(|outside| outside.tell(line))
    }

    /// Tests must never put anything on the real desktop, so there what
    /// it would have been told is only written down.
    #[cfg(test)]
    fn tell_desktop(&mut self, line: String) -> bool {
        self.outside_tried = true;
        let listening = tests::DESKTOP_LISTENS.get();
        if listening {
            tests::TOLD_DESKTOP.with_borrow_mut(|told| told.push(line));
        }
        listening
    }

    fn spawn(&mut self, op: Op) -> Task<Message> {
        self.last_job_id += 1;
        let id = self.last_job_id;
        let control = Arc::new(Control::new());
        // A new copy or move is what there is to go on with from now: the
        // one before is let go.
        if matches!(op, Op::Copy { .. } | Op::Move { .. }) {
            self.unfinished = None;
        }
        self.jobs.push(Job {
            id,
            verb: op.verb(),
            total: op.total(),
            control: control.clone(),
            started: std::time::Instant::now(),
            touches: op.touches(),
            dest: op.target().map(Path::to_path_buf),
            samples: std::collections::VecDeque::new(),
            told: None,
        });
        self.status = Status::default();
        let bin = self.bin.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || OpDone {
                    job: id,
                    ..op.run(&control, bin.as_ref())
                })
                .await
                .unwrap_or_else(|error| OpDone {
                    job: id,
                    message: format!("Operation failed: {error}"),
                    is_error: true,
                    focus: None,
                    consumed_cut: false,
                    cut_sources: Vec::new(),
                    undo: None,
                    turn: Turn::Fresh,
                    refused: None,
                    rest: None,
                    account: None,
                    unfinished: None,
                })
            },
            Message::OpDone,
        )
    }

    // --- Search -----------------------------------------------------------

    /// The query whose matches are highlighted: what is being typed in the
    /// search prompt, or else the last confirmed search.
    pub(crate) fn active_query(&self) -> Option<&str> {
        match &self.prompt {
            Some(Prompt::Search { input, .. }) if !input.is_empty() => Some(input),
            Some(Prompt::Search { .. }) => None,
            _ => self.search.as_deref(),
        }
    }

    /// Moves to the next or previous match of the last search.
    fn step_search(&mut self, forward: bool) -> Task<Message> {
        let Some(query) = self.search.clone() else {
            self.status = Status::info("No search yet");
            return Task::none();
        };
        let browser = self.browser();
        let Some(target) = browser.find_match(&query, browser.cursor, forward, false) else {
            self.status = Status::error(format!("No match for {query:?}"));
            return Task::none();
        };

        let position = browser.entries[..=target]
            .iter()
            .filter(|entry| search::find(&entry.name, &query).is_some())
            .count();
        self.status = Status::info(format!(
            "Match {position} of {} for {query:?}",
            browser.match_count(&query)
        ));
        self.set_cursor(target)
    }

    // --- Listing ----------------------------------------------------------

    fn list_options(&self, folder: &Path) -> ListOptions {
        let (sort, reverse) = self.sort_for(folder);
        ListOptions {
            show_hidden: self.show_hidden,
            sort: match sort {
                dhd_config::Sort::Name => SortKey::Name,
                dhd_config::Sort::Size => SortKey::Size,
                dhd_config::Sort::Modified => SortKey::Modified,
            },
            reverse,
            // The files opened lately are in the order they were opened
            // in, a folder among them where it comes.
            dirs_first: self.config.general.dirs_first && !self.is_recent(folder),
        }
    }

    /// Lists a directory in the file list that has the keyboard.
    fn list(&mut self, path: PathBuf, focus: Focus, history: History) -> Task<Message> {
        self.list_in(self.browser().id, path, focus, history)
    }

    fn list_in(
        &mut self,
        id: BrowserId,
        path: PathBuf,
        focus: Focus,
        history: History,
    ) -> Task<Message> {
        let options = self.list_options(&path);
        let Some(browser) = self.browser_by_id(id) else {
            return Task::none();
        };
        browser.generation += 1;
        let listing = Listing {
            browser: id,
            generation: browser.generation,
            path: path.clone(),
            focus,
            history,
        };
        // The trash lists what is in every drive's trash, under the names
        // the things had.
        let (bin, binned) = (self.bin.clone(), self.binned.clone());
        // And the files opened lately are listed from where they are.
        let recent = self.is_recent(&path).then(|| {
            (
                self.recent_desktop.clone(),
                self.recent_own.clone(),
                self.recent_forgotten.clone(),
            )
        });
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    if path == bin.home() {
                        list_bin(bin.as_ref(), &options, &binned)
                    } else if let Some((desktop, own, forgotten)) = recent {
                        Ok(list_recent(
                            desktop.as_deref(),
                            own.as_deref(),
                            forgotten.as_deref(),
                            &options,
                        ))
                    } else {
                        dhd_core::list_dir(&path, &options)
                    }
                })
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result.map_err(|error| error.to_string()))
            },
            move |result| Message::Listed(listing.clone(), result),
        )
    }

    /// Relists the current directory, keeping the cursor where it is.
    fn refresh(&mut self) -> Task<Message> {
        self.refresh_in(self.browser().id)
    }

    fn refresh_in(&mut self, id: BrowserId) -> Task<Message> {
        let Some(browser) = self.browser_by_id(id) else {
            return Task::none();
        };
        let (cwd, focus) = (browser.cwd.clone(), browser.keep_focus());
        // The plugins hear of the folder in front being read again: what
        // they show of it may want working out again too.
        let told = if self.browser().id == id {
            self.tell_of_reading()
        } else {
            Task::none()
        };
        Task::batch([self.list_in(id, cwd, focus, History::Unchanged), told])
    }

    /// Tells the plugins that listen for it that the folder in front has
    /// been read again. One at a time: a folder that something is writing
    /// to is read again and again, and a plugin slower than that is told
    /// once more when it is done, not once for every time.
    fn tell_of_reading(&mut self) -> Task<Message> {
        if !self.plugins.listens("refresh") {
            return Task::none();
        }
        if self.read_being_told {
            self.read_again = true;
            return Task::none();
        }
        self.read_being_told = true;
        let cwd = self.browser().cwd.clone();
        self.tell("refresh", Told::Read(cwd), Vec::new())
    }

    /// Marks, in each of the two panes, what the other lacks or has older,
    /// going by the lists as they are shown.
    fn compare_panes(&mut self) {
        let tab = &mut self.tabs[self.active];
        if !tab.is_split() {
            self.status = Status::info("Only one pane; split the view first");
            return;
        }
        let (here, there) = (tab.focus, 1 - tab.focus);
        if tab.panes[here].cwd == tab.panes[there].cwd {
            self.status = Status::info("Both panes show the same folder");
            return;
        }
        let found = dhd_core::compare::between(&tab.panes[here].entries, &tab.panes[there].entries);
        self.status = Status::info(compared(&found));
        tab.panes[here].marked = found.first.into_iter().collect();
        tab.panes[there].marked = found.second.into_iter().collect();
    }

    /// The letters plugins have put beside this entry, those of each name
    /// in the order of the names.
    pub(crate) fn tag_of(&self, path: &Path) -> Option<String> {
        let mut letters = self.tags.values().filter_map(|tags| tags.get(path));
        let first = letters.next()?;
        Some(letters.fold(first.clone(), |all, more| format!("{all} {more}")))
    }

    /// Relists every file list, including those in background tabs.
    fn refresh_all(&mut self) -> Task<Message> {
        let ids: Vec<BrowserId> = self
            .tabs
            .iter()
            .flat_map(|tab| tab.panes.iter().map(|browser| browser.id))
            .collect();
        Task::batch(ids.into_iter().map(|id| self.refresh_in(id)))
    }

    fn on_listed(&mut self, listing: Listing, result: Result<Vec<Entry>, String>) -> Task<Message> {
        // In order of size, folders go by what they are known to hold.
        let result = result.map(|mut entries| {
            self.sort_by_known_sizes(&listing.path, &mut entries);
            entries
        });
        let focused = self.browser().id == listing.browser;
        let pick = self.pick.clone();
        // The list may have been closed since the request was sent.
        let Some(browser) = self.browser_by_id(listing.browser) else {
            return Task::none();
        };
        // A newer request has been made since this one was sent.
        if listing.generation != browser.generation {
            return Task::none();
        }
        let entries = match result {
            Ok(mut entries) => {
                // When picking, only what can be chosen or entered is shown.
                if let Some(pick) = &pick {
                    entries.retain(|entry| pick.shows(&entry.name, entry.is_dir));
                }
                // A filter is for the folder it was typed in.
                if let Some(filter) = browser
                    .filter
                    .as_ref()
                    .filter(|_| listing.path == browser.cwd)
                {
                    entries.retain(|entry| name_fits(filter, &entry.name));
                }
                entries
            }
            Err(error) => {
                self.status = Status::error(error);
                // Stop offering a folder that can no longer be opened.
                self.frecency.remove(&listing.path);
                return self.save_frecency();
            }
        };

        let moved = listing.path != browser.cwd;
        let arrived = browser.apply(&listing, entries);
        browser.within = dhd_core::inside::place(&listing.path).map(|place| place.archive);
        let within = browser.within.is_some();
        if within {
            // Folders in an archive are not added up.
            self.unsized_in.insert(listing.path.clone());
        }
        if moved && focused {
            self.forget_keys();
            if !self.status.is_error {
                self.status = Status::default();
            }
        }

        // The pictures of folders no longer on screen are let go.
        let shown: std::collections::HashSet<&Path> = self
            .tabs
            .iter()
            .flat_map(|tab| tab.panes.iter())
            .map(|pane| pane.cwd.as_path())
            .collect();
        self.thumbs
            .retain(|path, _| path.parent().is_some_and(|folder| shown.contains(folder)));

        let mut tasks = vec![self.reveal_cursor(listing.browser), self.load_thumbs()];
        // Somewhere inside an archive is not a folder to come back to
        // from the list of folders visited.
        // Nor are the files opened lately, which are a place already.
        if arrived && !within && !self.is_recent(&listing.path) {
            tasks.push(self.record_visit(&listing.path));
        }
        tasks.push(self.peek_parent(listing.browser));
        // Asked afresh with every listing, so it keeps up with what is
        // copied in and deleted.
        let folder = listing.path.clone();
        tasks.push(Task::perform(
            async move {
                let asked = folder.clone();
                let free = tokio::task::spawn_blocking(move || dhd_core::space::free(&asked))
                    .await
                    .ok()
                    .flatten();
                (folder, free)
            },
            |(folder, free)| Message::FreeSpace(folder, free),
        ));
        tasks.push(self.measure_sizes());
        Task::batch(tasks)
    }

    // --- Folder sizes -----------------------------------------------------

    /// Whether the folders listed in `folder` are added up at all.
    pub(crate) fn sizes_wanted_in(&self, folder: &Path) -> bool {
        self.config.general.folder_sizes
            // What is in the trash is listed from the trash's own notes.
            && !folder.starts_with(self.bin.home())
            // A folder among the files opened lately is there to be gone
            // to, and is added up once it is.
            && !self.is_recent(folder)
            && !self.unsized_in.contains(folder)
    }

    /// The next folder on screen that is worth adding up: the list with the
    /// keyboard first, from the top.
    fn next_to_size(&self) -> Option<(PathBuf, Option<SystemTime>)> {
        let tab = self.tab();
        let front = tab.browser();
        let mut listed = std::collections::HashSet::new();
        std::iter::once(front)
            .chain(tab.panes.iter().filter(|browser| browser.id != front.id))
            .filter(|browser| self.sizes_wanted_in(&browser.cwd))
            .flat_map(|browser| browser.entries.iter())
            // A link to a folder is not followed.
            .filter(|entry| entry.is_dir && !entry.is_symlink)
            // Two lists of one folder, one read before the other, give two
            // dates for what is in it. The list in front has the say:
            // were each to have its own, it would be added up as of the
            // one, then as of the other, and so on without end.
            .filter(|entry| listed.insert(entry.path.as_path()))
            .find(|entry| {
                self.sizes
                    .get(&entry.path)
                    .is_none_or(|known| known.stale || known.modified != entry.modified)
            })
            .map(|entry| (entry.path.clone(), entry.modified))
    }

    /// Adds up the next folder that wants it, one at a time, and stops
    /// adding up one that has gone from the screen. Nothing is begun while
    /// a file operation runs: the drive is busy enough.
    fn measure_sizes(&mut self) -> Task<Message> {
        if let Some((folder, control)) = &self.sizing {
            let shown = folder.parent().is_some_and(|parent| {
                self.sizes_wanted_in(parent)
                    && self.tab().panes.iter().any(|browser| browser.cwd == parent)
            });
            if !shown {
                control.cancel();
            }
            return Task::none();
        }
        if !self.jobs.is_empty() {
            return Task::none();
        }
        let Some((folder, modified)) = self.next_to_size() else {
            return Task::none();
        };
        let control = Arc::new(Control::new());
        self.sizing = Some((folder.clone(), control.clone()));
        Task::perform(
            async move {
                let asked = folder.clone();
                let outcome = tokio::task::spawn_blocking(move || {
                    dhd_core::sizes::of_folder(&asked, &control)
                })
                .await
                .unwrap_or(dhd_core::sizes::Outcome::Stopped);
                (folder, modified, outcome)
            },
            |(folder, modified, outcome)| Message::Sized(folder, modified, outcome),
        )
    }

    /// How big something is for sorting: a folder by what it is known to
    /// hold, and nothing until that is known.
    fn size_for_sorting(&self, entry: &Entry) -> u64 {
        if entry.is_dir {
            self.sizes
                .get(&entry.path)
                .and_then(|known| known.bytes)
                .unwrap_or(0)
        } else {
            entry.size
        }
    }

    /// Puts a listing of `folder` in order of size by what its folders are
    /// known to hold, where it is in order of size and folders are added up.
    fn sort_by_known_sizes(&self, folder: &Path, entries: &mut [Entry]) {
        if self.sizes_wanted_in(folder) && self.sort_for(folder).0 == dhd_config::Sort::Size {
            dhd_core::listing::sort_entries_by(entries, &self.list_options(folder), |entry| {
                self.size_for_sorting(entry)
            });
        }
    }

    /// Sorts the lists on screen that are in order of size again, with the
    /// cursor staying on what it was on.
    fn sort_again_by_size(&mut self) -> Task<Message> {
        let mut moved = Vec::new();
        for index in 0..self.tab().panes.len() {
            let browser = &self.tab().panes[index];
            let mut entries = browser.entries.clone();
            self.sort_by_known_sizes(&browser.cwd, &mut entries);
            if entries
                .iter()
                .zip(&browser.entries)
                .all(|(now, before)| now.path == before.path)
            {
                continue;
            }
            // Left at the top where arriving put it, the cursor stays at
            // the top; moved to something, it stays on that.
            let under = browser
                .entries
                .get(browser.cursor)
                .filter(|_| !browser.untouched)
                .map(|entry| entry.path.clone());
            let browser = &mut self.tabs[self.active].panes[index];
            browser.entries = entries;
            if let Some(at) =
                under.and_then(|under| browser.entries.iter().position(|e| e.path == under))
            {
                browser.cursor = at;
            }
            moved.push(browser.id);
        }
        Task::batch(moved.into_iter().map(|id| self.reveal_cursor(id)))
    }

    /// In the Miller layout, fetches the names in a file list's parent folder
    /// for the column beside it.
    fn peek_parent(&mut self, id: BrowserId) -> Task<Message> {
        if self.config.layout.mode != Mode::Miller {
            return Task::none();
        }
        let parent_of = self
            .browser_by_id(id)
            .and_then(|browser| browser.cwd.parent().map(Path::to_path_buf));
        let options = self.list_options(parent_of.as_deref().unwrap_or(Path::new("/")));
        let recent = self.recent_home.clone();
        let Some(browser) = self.browser_by_id(id) else {
            return Task::none();
        };
        // The files opened lately are in no folder: what holds the folder
        // that stands for them is DHD's own business.
        if recent.as_deref() == Some(browser.cwd.as_path()) {
            browser.parent = None;
            return Task::none();
        }
        let Some(parent) = browser.cwd.parent().map(Path::to_path_buf) else {
            browser.parent = None;
            return Task::none();
        };
        Task::perform(
            async move {
                let names = {
                    let parent = parent.clone();
                    tokio::task::spawn_blocking(move || dhd_core::list_names(&parent, &options))
                        .await
                };
                (parent, names.ok().and_then(Result::ok).unwrap_or_default())
            },
            move |(path, names)| Message::Peeked {
                browser: id,
                path,
                names,
            },
        )
    }

    /// Picks up config edits and changes made by other programs to the
    /// directories on screen. Background tabs are checked when they come to
    /// the front.
    fn watch(&mut self) -> Task<Message> {
        // Drives plugged in or taken out, and anything mounted or unmounted.
        let stamp = dhd_core::devices::fingerprint();
        // Mounts made by the desktop's own network layer do not show in the
        // kernel's tables, so those are looked at again every few seconds.
        self.watch_ticks = self.watch_ticks.wrapping_add(1);
        let system = if stamp != self.device_stamp {
            self.device_stamp = stamp;
            Task::batch([self.load_devices(), self.load_remotes()])
        } else if self.watch_ticks.is_multiple_of(8) {
            self.load_remotes()
        } else {
            Task::none()
        };
        Task::batch([system, self.watch_files()])
    }

    fn watch_files(&mut self) -> Task<Message> {
        if let Some(dir) = &self.plugin_dir {
            let stamp = dhd_plugin::stamp(dir);
            if stamp != self.plugin_stamp {
                self.plugin_stamp = stamp;
                self.reload_plugins();
            }
        }
        if let Some(path) = self.config_path.clone() {
            let stamp = modified(&path);
            if stamp != self.config_stamp {
                self.config_stamp = stamp;
                return self.reload_config(&path);
            }
        }
        // The desktop's colours changed: a new wallpaper, most likely.
        if self
            .palette_stamp
            .iter()
            .any(|(path, stamp)| modified(path) != *stamp)
        {
            let theme = self.config.theme.clone();
            if let Some(complaint) = self.restyle(&theme) {
                self.status = Status::error(complaint);
            }
            self.previews.clear();
            return self.sync_preview();
        }
        // Lists are brought up to date when an operation ends, not while it
        // is half-way.
        if !self.jobs.is_empty() {
            return Task::none();
        }

        let panes: Vec<(BrowserId, PathBuf, Option<SystemTime>)> = self
            .tab()
            .panes
            .iter()
            // Inside an archive there is no folder to watch, only the
            // archive: while that is there, so is the list.
            .filter(|browser| {
                !browser
                    .within
                    .as_ref()
                    .is_some_and(|archive| archive.is_file())
            })
            .map(|browser| (browser.id, browser.cwd.clone(), browser.cwd_stamp))
            .collect();
        Task::batch(panes.into_iter().map(|(id, cwd, stamp)| {
            if !cwd.is_dir() {
                // The directory was removed or unmounted: fall back to the
                // nearest ancestor that still exists.
                let ancestor = cwd
                    .ancestors()
                    .find(|path| path.is_dir())
                    .unwrap_or(Path::new("/"))
                    .to_path_buf();
                self.status = Status::error(format!("{} is gone", cwd.display()));
                self.list_in(id, ancestor, Focus::Top, History::Unchanged)
            } else if modified(&cwd) != stamp {
                self.refresh_in(id)
            } else {
                Task::none()
            }
        }))
    }

    /// Works the look out again from the theme and the desktop's colours,
    /// and the icons with it where the theme has a say in them. Returns
    /// what is wrong with any of it, if anything.
    fn restyle(&mut self, theme: &dhd_config::Theme) -> Option<String> {
        let Styled {
            style,
            stamp,
            mut complaint,
            name,
            icons,
        } = styled(
            theme,
            self.chosen_theme.as_deref(),
            self.config_dir.as_deref(),
            self.gtk_css.as_deref(),
        );
        self.theme = style.iced_theme();
        self.style = style;
        self.palette_stamp = stamp;
        self.theme_name = name;
        if icons != self.icons_setting {
            let (found, wrong) = desktop_icons(&icons, &self.icon_sources, &self.apps);
            self.desktop_icons = found;
            self.icons_setting = icons;
            complaint = complaint.or(wrong);
        }
        // Whether a window can be seen through is settled when it opens.
        if !self.see_through && see_through(&self.style) {
            complaint = complaint.or_else(|| {
                Some(format!(
                    "{} is see-through, which this window was not opened to be: \
                     it shows in the next one",
                    self.theme_name
                ))
            });
        }
        complaint
    }

    /// Works the look out again now. For the theme editor, which has just
    /// rewritten the theme this window wears and does not want to wait for
    /// the change to be noticed. Returns what is wrong with the theme.
    pub(crate) fn theme_edited(&mut self) -> Option<String> {
        let theme = self.config.theme.clone();
        self.restyle(&theme)
    }

    /// Lists an operation as running that is not, for the theme editor to
    /// show what one looks like. Nothing is done to any file.
    pub(crate) fn pretend_job(&mut self, pretend: PretendJob) {
        let now = std::time::Instant::now();
        let control = Arc::new(Control::new());
        control.set_items(pretend.items_done);
        control.set_doing(Path::new(pretend.doing));
        let mut samples = std::collections::VecDeque::new();
        if let Some((done, total, speed)) = pretend.bytes {
            control.set_total(total);
            control.set_bytes(done);
            // As if it had been going at that speed for a while.
            samples.push_back((
                now - SPEED_WINDOW,
                done.saturating_sub(speed * SPEED_WINDOW.as_secs()),
            ));
            samples.push_back((now, done));
        }
        self.last_job_id += 1;
        self.jobs.push(Job {
            id: self.last_job_id,
            verb: pretend.verb,
            total: pretend.total,
            control,
            started: now,
            touches: Touched::Paths(Vec::new()),
            dest: pretend.dest,
            samples,
            told: None,
        });
    }

    fn reload_config(&mut self, path: &Path) -> Task<Message> {
        let config = match Config::load(path) {
            Ok(config) => config,
            Err(error) => {
                // Keep running on the last good config.
                self.status = Status::error(error.to_string());
                return Task::none();
            }
        };

        let (keymap, warnings) = build_keymap(&config.keymap, &self.plugins);
        self.status = match warnings.first() {
            Some(warning) => Status::error(warning.clone()),
            None => Status::info("Config reloaded"),
        };
        self.keymap = keymap;
        // Naming another theme in the config file ends a pick made here.
        if config.theme.name != self.config.theme.name {
            self.chosen_theme = None;
        }
        let icons_before = self.icons_setting.clone();
        let complaint = self.restyle(&config.theme);
        if let (false, Some(complaint)) = (self.status.is_error, complaint) {
            self.status = Status::error(complaint);
        }
        // Says which theme "desktop" turned out to be.
        if let (false, true, Some(icons)) = (
            self.status.is_error,
            self.icons_setting != icons_before,
            &self.desktop_icons,
        ) {
            self.status = Status::info(format!("Icons from the {} theme", icons.name));
        }
        if config.general.show_hidden != self.config.general.show_hidden {
            self.show_hidden = config.general.show_hidden;
        }
        if config.sidebar != self.config.sidebar {
            self.places = places_for(
                &config.sidebar,
                &self.plugins,
                &self.bin.home(),
                self.recent_home.as_deref(),
            );
        }
        // So does a size of icon chosen for the grid: a new size in the
        // config is a new start, and the one remembered is let go of.
        let resized = config.layout.grid_icon_size != self.config.layout.grid_icon_size;
        if resized {
            self.grid_icon = config.layout.grid_icon_size;
        }
        // A sort order chosen while running holds until the config's changes.
        if (
            config.general.sort,
            config.general.sort_reverse,
            config.general.sort_scope,
        ) != (
            self.config.general.sort,
            self.config.general.sort_reverse,
            self.config.general.sort_scope,
        ) {
            self.sort = config.general.sort;
            self.sort_reverse = config.general.sort_reverse;
        }

        // Switching to or from the dual layout splits or unsplits the tabs
        // that are open.
        let mode_changed = config.layout.mode != self.config.layout.mode;
        self.config = config;
        if resized {
            self.save_views();
        }
        self.previews.clear();
        if mode_changed {
            for tab in 0..self.tabs.len() {
                match (self.config.layout.mode, self.tabs[tab].is_split()) {
                    (Mode::Dual, false) => self.split(tab),
                    (Mode::Single | Mode::Miller, true) => self.unsplit(tab),
                    _ => {}
                }
            }
        }

        // Sorting and hidden-file settings may have changed, and row sizes
        // with them.
        Task::batch([self.layout_changed(), self.refresh_all()])
    }

    // --- Cursor and scrolling ---------------------------------------------

    /// The height of the file lists as worked out from the window: its
    /// height minus the bars, the column header and the separators.
    fn estimated_viewport(&self) -> f32 {
        let style = &self.style;
        let mut chrome = style.header_height() + style.bar_height() + style.row_height + 2.0;
        if self.framed() {
            chrome += 2.0;
        }
        if self.pick.is_some() {
            chrome += style.bar_height() + 1.0;
        }
        if self.tabs.len() > 1 {
            chrome += style.bar_height() + 1.0;
        }
        if self.tab().is_split() {
            chrome += style.row_height;
        }
        (self.window_height - chrome).max(style.row_height)
    }

    /// The height of a file list: as measured by its scrollable, or else
    /// estimated.
    pub(crate) fn viewport_height(&self, browser: &Browser) -> f32 {
        browser
            .viewport_height
            .unwrap_or_else(|| self.estimated_viewport())
    }

    fn page_rows(&self) -> isize {
        let height = self.viewport_height(self.browser());
        let (pitch, _) = self.pitch(self.browser());
        ((height / pitch) as isize - 1).max(1)
    }

    fn move_cursor(&mut self, delta: isize) -> Task<Message> {
        let browser = self.browser();
        let last = browser.entries.len().saturating_sub(1) as isize;
        self.set_cursor((browser.cursor as isize + delta).clamp(0, last) as usize)
    }

    fn set_cursor(&mut self, index: usize) -> Task<Message> {
        let browser = self.browser_mut();
        browser.cursor = index.min(browser.entries.len().saturating_sub(1));
        browser.untouched = false;
        let id = browser.id;
        self.reveal_cursor(id)
    }

    /// Scrolls a file list just far enough to show its cursor row.
    fn reveal_cursor(&mut self, id: BrowserId) -> Task<Message> {
        let estimate = self.estimated_viewport();
        let pitch = self
            .tabs
            .iter()
            .flat_map(|tab| tab.panes.iter())
            .find(|browser| browser.id == id)
            .map(|browser| self.pitch(browser));
        let (Some((row_height, columns)), Some(browser)) = (pitch, self.browser_by_id(id)) else {
            return Task::none();
        };
        let height = browser.viewport_height.unwrap_or(estimate);
        match browser.reveal_in(row_height, columns, height) {
            Some(y) => operation::scroll_to(browser.scroll_id(), AbsoluteOffset { x: 0.0, y }),
            None => Task::none(),
        }
    }

    /// The keys of a binding begun, after the number typed before them.
    pub(crate) fn pending_keys(&self) -> String {
        let keys = display_sequence(&self.pending);
        match self.count {
            Some(count) if keys.is_empty() => count.to_string(),
            Some(count) => format!("{count} {keys}"),
            None => keys,
        }
    }

    /// What the panel of key hints is headed with.
    pub(crate) fn hint_heading(&self) -> String {
        match &self.prompt {
            Some(Prompt::Letter { .. }) => "Folders with a letter".to_string(),
            _ => format!("{} …", self.pending_keys()),
        }
    }
}

/// The parts of the drive handling that reach outside the program.
#[cfg(not(test))]
mod system {
    use std::path::{Path, PathBuf};

    use dhd_core::devices::{self, Volume};
    use dhd_core::remote::{self, Remote};

    pub fn connect(address: &str) -> Result<PathBuf, String> {
        remote::connect(address)
    }

    pub fn disconnect(remote: &Remote) -> Result<(), String> {
        remote::disconnect(remote)
    }

    /// The drives, and after them the phones and cameras plugged in.
    pub fn volumes() -> Result<Vec<Volume>, String> {
        let mut volumes = devices::list()?;
        volumes.extend(dhd_core::portable::list());
        Ok(volumes)
    }

    /// Mounts a drive; a phone or a camera is shown as a folder by the
    /// desktop.
    pub fn mount(volume: &Volume) -> Result<PathBuf, String> {
        if dhd_core::portable::is_portable(volume) {
            dhd_core::portable::open(volume)
        } else {
            devices::mount(&volume.device)
        }
    }

    /// Unmounts; a removable drive is powered off as well, which is what
    /// the result says.
    pub fn eject(volume: &Volume) -> Result<bool, String> {
        if volume.removable {
            devices::eject(volume)
        } else {
            devices::unmount(&volume.device).map(|()| false)
        }
    }

    /// Where a pane goes when the drive it shows is ejected.
    pub fn refuge(_mount_point: &Path) -> PathBuf {
        dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
    }
}

/// Tests never touch real drives: mounting and ejecting only happen to the
/// pretend devices a test sets up.
#[cfg(test)]
mod system {
    use std::path::{Path, PathBuf};

    use dhd_core::devices::Volume;
    use dhd_core::remote::{self, Remote, Via};

    use super::tests::{CONNECTABLE, EJECTED, MOUNTABLE, STUCK};

    pub fn connect(address: &str) -> Result<PathBuf, String> {
        CONNECTABLE
            .lock()
            .unwrap()
            .get(address)
            .cloned()
            .ok_or_else(|| format!("Could not connect to {address}"))
    }

    pub fn disconnect(remote: &Remote) -> Result<(), String> {
        if remote.via == Via::Gvfs {
            EJECTED.lock().unwrap().push(remote.path.clone());
            return Ok(());
        }
        // The refusals run no program.
        remote::disconnect(remote)
    }

    pub fn mount(volume: &Volume) -> Result<PathBuf, String> {
        let found = MOUNTABLE.lock().unwrap().get(&volume.device).cloned();
        found.ok_or_else(|| match dhd_core::portable::is_portable(volume) {
            // As a phone that is locked is answered for.
            true => format!(
                "Could not open {}: unlock it and choose file transfer on its screen, \
                 then try again",
                volume.name
            ),
            false => format!("mounting {}: Not authorized", volume.device.display()),
        })
    }

    pub fn eject(volume: &Volume) -> Result<bool, String> {
        if STUCK.lock().unwrap().contains(&volume.device) {
            return Err(format!("{} is in use", volume.name));
        }
        EJECTED.lock().unwrap().push(volume.device.clone());
        Ok(volume.removable)
    }

    pub fn refuge(mount_point: &Path) -> PathBuf {
        mount_point.parent().unwrap_or(Path::new("/")).to_path_buf()
    }
}

/// Puts text on the clipboard, through the window's own connection to the
/// compositor: no helper program is needed.
#[cfg(not(test))]
fn copy_to_clipboard(text: String) -> Task<Message> {
    iced::clipboard::write(text)
}

/// Tests leave the real clipboard alone and note what would have gone there.
#[cfg(test)]
fn copy_to_clipboard(text: String) -> Task<Message> {
    tests::COPIED.with_borrow_mut(|copied| copied.push(text));
    Task::none()
}

/// Reads what [`App::save_sorts`] wrote.
/// Reads the folders that were switched to a grid or a list: a line each.
/// The size the grid's icons were set to with the keys, kept in the same
/// file as the folders' views.
fn read_grid_icon(file: &Path) -> Option<u32> {
    std::fs::read_to_string(file)
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("size\t")?.parse::<u32>().ok())
        .filter(|size| (32..=512).contains(size))
}

fn read_views(file: &Path) -> std::collections::HashMap<PathBuf, dhd_config::View> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (view, folder) = line.split_once('\t')?;
            let view = match view {
                "list" => dhd_config::View::List,
                "grid" => dhd_config::View::Grid,
                _ => return None,
            };
            Some((PathBuf::from(folder), view))
        })
        .collect()
}

fn read_sorts(file: &Path) -> std::collections::HashMap<PathBuf, (dhd_config::Sort, bool)> {
    let mut sorts = std::collections::HashMap::new();
    for line in std::fs::read_to_string(file).unwrap_or_default().lines() {
        let mut fields = line.splitn(3, '\t');
        let (Some(by), Some(reverse), Some(folder)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let sort = match by {
            "name" => dhd_config::Sort::Name,
            "size" => dhd_config::Sort::Size,
            "modified" => dhd_config::Sort::Modified,
            _ => continue,
        };
        sorts.insert(PathBuf::from(folder), (sort, reverse == "1"));
    }
    sorts
}

/// The tabs a run closed with.
#[derive(Debug, Default, PartialEq, Eq)]
struct Session {
    /// For each tab, the pane that had the keyboard and the panes' folders.
    tabs: Vec<(usize, Vec<PathBuf>)>,
    /// The tab that was in front.
    active: usize,
}

/// Reads what [`App::save_session`] wrote. Folders that have gone since are
/// left out, and a tab with none left is too.
fn read_session(file: &Path) -> Session {
    let mut session = Session::default();
    for line in std::fs::read_to_string(file).unwrap_or_default().lines() {
        let (in_front, line) = match line.strip_prefix('*') {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let mut fields = line.split('\t');
        let focus: usize = fields
            .next()
            .and_then(|focus| focus.parse().ok())
            .unwrap_or(0);
        let folders: Vec<PathBuf> = fields
            .map(PathBuf::from)
            .filter(|folder| folder.is_absolute() && folder.is_dir())
            // A tab is one pane or two.
            .take(2)
            .collect();
        if folders.is_empty() {
            continue;
        }
        if in_front {
            session.active = session.tabs.len();
        }
        session.tabs.push((focus, folders));
    }
    session
}

/// The places the sidebar starts with: the config's or the usual ones, then
/// any that plugins add.
fn places_for(
    sidebar: &dhd_config::Sidebar,
    plugins: &dhd_plugin::Host,
    trash: &Path,
    recent: Option<&Path>,
) -> Vec<Place> {
    let mut places = config_places(sidebar);
    // The usual places end with the files opened lately and the trash. A
    // list written in the config is taken as written: these are places
    // like any other to add to it.
    if sidebar.places.is_none() {
        if let Some(recent) = recent {
            places.push(Place {
                name: "Recent".to_string(),
                path: recent.to_path_buf(),
            });
        }
        places.push(Place {
            name: "Trash".to_string(),
            path: trash.to_path_buf(),
        });
    }
    for added in plugins
        .places()
        .iter()
        .filter(|added| added.group.is_none())
    {
        if !places.iter().any(|place| place.path == added.path) {
            places.push(Place {
                name: added.name.clone(),
                path: added.path.clone(),
            });
        }
    }
    places
}

/// The folders plugins asked to have under headings of their own, in the
/// order the headings were first named.
fn groups_for(plugins: &dhd_plugin::Host) -> Vec<(String, Vec<Place>)> {
    let mut groups: Vec<(String, Vec<Place>)> = Vec::new();
    for added in plugins.places() {
        let Some(group) = &added.group else {
            continue;
        };
        let place = Place {
            name: added.name.clone(),
            path: added.path.clone(),
        };
        match groups.iter_mut().find(|(name, _)| name == group) {
            Some((_, places)) => places.push(place),
            None => groups.push((group.clone(), vec![place])),
        }
    }
    groups
}

fn config_places(sidebar: &dhd_config::Sidebar) -> Vec<Place> {
    let Some(places) = &sidebar.places else {
        return dhd_core::default_places();
    };
    let home = home_dir();
    places
        .iter()
        .map(|place| {
            let path = dhd_core::goto::resolve(
                &place.path,
                home.as_deref().unwrap_or(Path::new("/")),
                home.as_deref(),
            );
            Place {
                name: place.name.clone().unwrap_or_else(|| bookmark_name(&path)),
                path,
            }
        })
        .collect()
}

/// What a bookmarked folder is listed as: its own name.
pub(crate) fn bookmark_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// How many servers' addresses are kept.
const SERVERS_KEPT: usize = 20;

/// The servers connected to in earlier runs: an address a line.
fn read_servers(file: &Path) -> Vec<String> {
    let mut servers: Vec<String> = Vec::new();
    for line in std::fs::read_to_string(file).unwrap_or_default().lines() {
        // Tidied as a typed one is; what is not an address is passed over.
        if let Ok(address) = remote::check(line)
            && !servers.contains(&address)
        {
            servers.push(remote::without_password(&address));
        }
    }
    servers.truncate(SERVERS_KEPT);
    servers
}

/// The bookmarks kept from earlier runs: a path a line.
fn read_bookmarks(file: &Path) -> Vec<Place> {
    let mut bookmarks: Vec<Place> = Vec::new();
    for line in std::fs::read_to_string(file).unwrap_or_default().lines() {
        // A name the bookmark was given comes after a tab.
        let (path, name) = match line.rsplit_once('\t') {
            Some((path, name)) if !name.trim().is_empty() => (path, Some(name.trim())),
            _ => (line, None),
        };
        let path = PathBuf::from(path);
        if path.is_absolute() && !bookmarks.iter().any(|mark| mark.path == path) {
            bookmarks.push(Place {
                name: name.map_or_else(|| bookmark_name(&path), str::to_string),
                path,
            });
        }
    }
    bookmarks
}

/// The files the followed colours came from, each with when it last
/// changed, so a change to them is noticed.
type Stamp = Vec<(PathBuf, Option<SystemTime>)>;

/// A theme worked out.
/// The theme a window would wear that was picked while running, unless the
/// config file names one.
fn remembered_theme(state_dir: Option<&Path>, config: &Config) -> Option<String> {
    state_dir
        .map(|dir| dir.join("theme"))
        .filter(|_| !config.theme.written.iter().any(|key| key == "name"))
        .and_then(|file| std::fs::read_to_string(file).ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// Whether this look leaves any stretch of the window see-through, so
/// that what is behind the window shows there: one of the parts that cover
/// it, or the lines between them, filled with something that is not solid.
fn see_through(style: &Style) -> bool {
    crate::style::REGIONS
        .iter()
        .chain(&["separator"])
        .any(|name| {
            style
                .part(&[(name, &[])])
                .background
                .is_none_or(|colour| colour.a < 1.0)
        })
}

/// Whether the theme a window started like this would wear is see-through.
/// Asked before the window is opened, which is when it has to be known.
pub(crate) fn opens_see_through(args: &Args) -> bool {
    let config = args
        .config_path
        .as_deref()
        .and_then(|path| Config::load(path).ok())
        .unwrap_or_default();
    let chosen = remembered_theme(args.state_dir.as_deref(), &config);
    let look = styled(
        &config.theme,
        chosen.as_deref(),
        args.config_path.as_deref().and_then(Path::parent),
        args.gtk_css.as_deref(),
    );
    see_through(&look.style)
}

struct Styled {
    style: Style,
    /// The files the look came from, stamped, so a change to them is
    /// noticed.
    stamp: Stamp,
    /// What is wrong with the colours, the theme or its rules, if anything.
    complaint: Option<String>,
    /// The name asked for: `auto` or a theme's.
    name: String,
    /// The icons that go with it: the config's word, or else the theme's.
    icons: String,
}

/// The look for a theme, with the colours the desktop gives filled in.
fn styled(
    theme: &dhd_config::Theme,
    chosen: Option<&str>,
    config_dir: Option<&Path>,
    gtk_css: Option<&Path>,
) -> Styled {
    use dhd_config::themes;

    let found = themes::resolve(
        theme,
        chosen,
        themes::Sources {
            config_dir,
            gtk_css,
        },
    );
    let icons = found.theme.icons.clone();
    let style = Style::with_look(&found.theme, found.look);
    let stamp = found
        .files
        .into_iter()
        .map(|file| {
            let changed = modified(&file);
            (file, changed)
        })
        .collect();
    // A rule that is wrong leaves the rest of the theme standing: the
    // first is said, with how many more there are.
    let rules = found
        .warnings
        .first()
        .map(|first| match found.warnings.len() {
            1 => first.clone(),
            2 => format!("{first}  (and 1 more like it)"),
            many => format!("{first}  (and {} more like it)", many - 1),
        });
    let complaint = found
        .complaint
        .or(rules)
        .or_else(|| style.syntax_warning.clone());
    Styled {
        style,
        stamp,
        complaint,
        name: found.name,
        icons,
    }
}

/// Does something to the window. Tests have no window, and a task that
/// waits for one would never end, so there it does nothing.
#[cfg(not(test))]
fn with_window<T: Send + 'static>(act: impl Fn(window::Id) -> Task<T> + Send + 'static) -> Task<T> {
    window::latest().and_then(act)
}

#[cfg(test)]
fn with_window<T>(_act: impl Fn(window::Id) -> Task<T>) -> Task<T> {
    Task::none()
}

/// What `dhd --check` prints, and whether all is well: what was read, and
/// everything wrong with it. The window has room for the first problem
/// only, and a second cannot be seen until the first is mended.
pub fn check(args: &Args) -> (String, bool) {
    use dhd_config::themes;

    let mut read = Vec::new();
    let mut wrong = Vec::new();
    let config = match &args.config_path {
        Some(path) => {
            let absent = match path.exists() {
                true => "",
                false => "  (not there: the defaults are used)",
            };
            read.push(format!("config   {}{absent}", path.display()));
            Config::load(path).unwrap_or_else(|error| {
                wrong.push(error.to_string());
                Config::default()
            })
        }
        None => Config::default(),
    };
    let config_dir = args.config_path.as_deref().and_then(Path::parent);

    let plugins = load_plugins(config_dir.map(|dir| dir.join("plugins")).as_deref());
    read.push(format!(
        "plugins  {}, {}, {}",
        count(plugins.commands().len(), "command"),
        count(plugins.previewers().len(), "previewer"),
        count(plugins.places().len(), "place"),
    ));
    wrong.extend(plugins.errors().iter().cloned());
    let (_, warnings) = build_keymap(&config.keymap, &plugins);
    wrong.extend(warnings);

    // The theme the window would wear: one picked while running, unless
    // the config names one.
    let chosen = remembered_theme(args.state_dir.as_deref(), &config);
    let found = themes::resolve(
        &config.theme,
        chosen.as_deref(),
        themes::Sources {
            config_dir,
            gtk_css: args.gtk_css.as_deref(),
        },
    );
    read.push(format!("theme    {} ({})", found.name, found.from));
    wrong.extend(found.complaint.clone());
    wrong.extend(found.warnings.iter().cloned());
    wrong.extend(Style::with_look(&found.theme, found.look.clone()).syntax_warning);
    // The icons asked for, by the config or else by the theme.
    let (_, complaint) = desktop_icons(&found.theme.icons, &args.icons, &args.apps);
    wrong.extend(complaint);

    let mut report = read.join("\n");
    report.push_str("\n\n");
    if wrong.is_empty() {
        report.push_str("Nothing is wrong.\n");
    } else {
        for problem in &wrong {
            report.push_str(&format!("- {problem}\n"));
        }
        report.push_str(&format!("\n{} to mend.\n", count(wrong.len(), "thing")));
    }
    (report, wrong.is_empty())
}

/// Whether a name fits what was typed to filter by: it has the text in it,
/// or with a wildcard (`*.jpg`) it is the whole of the pattern. Case is
/// ignored, as it is when marking by a pattern.
pub(crate) fn name_fits(typed: &str, name: &str) -> bool {
    let typed = typed.trim();
    if typed.contains(['*', '?', '[']) {
        dhd_core::glob::matches(typed, name)
    } else {
        dhd_core::glob::matches(&format!("*{typed}*"), name)
    }
}

/// The home folder. Asked for here and nowhere else, so that a test can
/// stand a folder of its own in for it.
#[cfg(not(test))]
pub(crate) fn home_dir() -> Option<PathBuf> {
    PRETEND_HOME
        .lock()
        .ok()
        .and_then(|home| home.clone())
        .or_else(dirs::home_dir)
}

/// A folder to take for the home folder from now on, in this program: the
/// theme editor's, whose sample window shows a made-up home.
#[cfg(not(test))]
static PRETEND_HOME: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

#[cfg(not(test))]
pub(crate) fn pretend_home(home: PathBuf) {
    if let Ok(mut pretend) = PRETEND_HOME.lock() {
        *pretend = Some(home);
    }
}

#[cfg(test)]
pub(crate) fn pretend_home(home: PathBuf) {
    tests::HOME.set(Some(home));
}

#[cfg(test)]
pub(crate) fn home_dir() -> Option<PathBuf> {
    tests::HOME
        .with_borrow(Clone::clone)
        .or_else(dirs::home_dir)
}

/// Whether the files a clipboard holds are these: every one of these is
/// among them. What has since gone from disk may have been left out of
/// `these`, so the two need not be the same list.
fn holds_these(held: &[PathBuf], these: &[PathBuf]) -> bool {
    !these.is_empty() && these.iter().all(|path| held.contains(path))
}

/// Loads the plugins in a folder. Their commands may not take the name of a
/// built-in action, since both are bound by name in the config file.
fn load_plugins(dir: Option<&Path>) -> Host {
    let reserved: Vec<&str> = Action::ALL
        .iter()
        .map(|action| action.name())
        .chain(["none"])
        .collect();
    match dir {
        Some(dir) => Host::start(dir, &reserved),
        None => Host::default(),
    }
}

fn build_keymap(config: &KeymapConfig, plugins: &Host) -> (Keymap, Vec<String>) {
    let commands: Vec<PluginCommand> = plugins
        .commands()
        .iter()
        .map(|command| PluginCommand {
            name: &command.name,
            key: command.key.as_deref(),
        })
        .collect();
    Keymap::build_with(config, &commands)
}

fn on_event(event: Event, status: event::Status, _window: window::Id) -> Option<Message> {
    match event {
        Event::Keyboard(keyboard::Event::KeyPressed {
            modified_key,
            modifiers,
            repeat,
            ..
        }) => Some(Message::Key {
            key: modified_key,
            modifiers,
            captured: status == event::Status::Captured,
            repeat,
        }),
        Event::Keyboard(keyboard::Event::ModifiersChanged(held)) => Some(Message::Held(held)),
        Event::Window(window::Event::Resized(size)) => Some(Message::Resized(size)),
        Event::Window(window::Event::Focused) => Some(Message::InFront(true)),
        Event::Window(window::Event::Unfocused) => Some(Message::InFront(false)),
        // Remembered for the menu a right click asks for; no message,
        // unless the button is down and this is far enough to be a drag.
        Event::Mouse(mouse::Event::CursorMoved { position }) => {
            if let Ok(mut at) = POINTER.lock() {
                *at = position;
            }
            let mut pressed = PRESSED.lock().ok()?;
            let (from, when) = (*pressed)?;
            if from.distance(position) < DRAG_AFTER {
                return None;
            }
            *pressed = None;
            Some(Message::DragBegin(when))
        }
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
            let at = POINTER.lock().ok().map(|at| *at)?;
            *PRESSED.lock().ok()? = Some((at, std::time::Instant::now()));
            None
        }
        // The thumb buttons of a mouse, as in a browser.
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Back)) => {
            Some(Message::Run(Action::Back))
        }
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Forward)) => {
            Some(Message::Run(Action::Forward))
        }
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
            *PRESSED.lock().ok()? = None;
            None
        }
        _ => None,
    }
}

/// The desktop's icons, if the config's `[theme] icons` asks for any, and
/// what to say when the theme it asks for is not there.
fn desktop_icons(
    setting: &str,
    icons: &dhd_core::icontheme::Sources,
    apps: &dhd_core::apps::Sources,
) -> (Option<crate::icons::Desktop>, Option<String>) {
    if setting == "dhd" || setting.is_empty() {
        return (None, None);
    }
    match crate::icons::Desktop::load(setting, icons, apps) {
        Ok(found) => (Some(found), None),
        Err(complaint) => (None, Some(complaint)),
    }
}

/// How many applications are remembered for each kind of file.
const RECENT_APPS: usize = 3;
/// How many files opened lately are listed.
const RECENT_FILES: usize = 300;

/// Reads what [`App::remember_app`] wrote.
fn read_recent_apps(file: &Path) -> std::collections::HashMap<String, Vec<String>> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').map(str::to_string);
            let kind = fields.next().filter(|kind| !kind.is_empty())?;
            Some((kind, fields.take(RECENT_APPS).collect()))
        })
        .collect()
}

/// How many operations back undo reaches.
const UNDO_DEPTH: usize = 20;
/// How long the program that holds the desktop's clipboard has to say what
/// it holds, before a paste goes on without it.
#[cfg(not(test))]
const CLIPBOARD_WAIT: Duration = Duration::from_millis(1500);

/// Where trashed things go: the desktop's trash.
#[cfg(not(test))]
fn the_bin(_state_dir: Option<&Path>) -> Arc<dyn Bin> {
    Arc::new(dhd_core::undo::DesktopBin)
}

/// Tests must never touch the desktop's trash, so there it is a folder
/// beside the state folder.
#[cfg(test)]
fn the_bin(state_dir: Option<&Path>) -> Arc<dyn Bin> {
    let folder = state_dir
        .and_then(Path::parent)
        .map_or_else(std::env::temp_dir, Path::to_path_buf);
    Arc::new(dhd_core::undo::FolderBin::new(folder.join("bin")))
}

/// The commands to try for a terminal, the likeliest first. `setting` is
/// the config's and stands alone when given; `preferred` is `$TERMINAL`.
fn terminals(setting: &str, preferred: Option<&str>) -> Vec<Vec<std::ffi::OsString>> {
    let words = |command: &str| -> Vec<std::ffi::OsString> {
        command.split_whitespace().map(Into::into).collect()
    };
    if !setting.trim().is_empty() {
        return vec![words(setting)];
    }
    preferred
        .into_iter()
        .chain([
            "xdg-terminal-exec",
            "kitty",
            "foot",
            "ghostty",
            "alacritty",
            "wezterm",
            "konsole",
            "gnome-terminal",
        ])
        .map(words)
        .filter(|command| !command.is_empty())
        .collect()
}

/// What is in the trash, as a folder's entries: each where the trash keeps
/// it, under the name it had. `known` is told where each came from.
fn list_bin(
    bin: &dyn Bin,
    options: &ListOptions,
    known: &std::sync::Mutex<std::collections::HashMap<PathBuf, dhd_core::undo::Binned>>,
) -> dhd_core::Result<Vec<Entry>> {
    let items = bin.list()?;
    let mut entries: Vec<Entry> = items
        .iter()
        .filter_map(|item| {
            let mut entry = Entry::from_path(&item.kept).ok()?;
            if let Some(name) = item.from.file_name() {
                entry.name = name.to_string_lossy().into_owned();
            }
            // Hidden or not, it is in the trash and is shown there.
            entry.hidden = false;
            Some(entry)
        })
        .collect();
    dhd_core::listing::sort_entries(&mut entries, options);
    if let Ok(mut known) = known.lock() {
        *known = items
            .into_iter()
            .map(|item| (item.kept.clone(), item))
            .collect();
    }
    Ok(entries)
}

/// The files opened lately, as a list: each where it is, under its own
/// name, and dated by when it was last opened, which is what the list is
/// in order of. What the file itself is dated is in its properties.
fn list_recent(
    desktop: Option<&Path>,
    own: Option<&Path>,
    forgotten: Option<&Path>,
    options: &ListOptions,
) -> Vec<Entry> {
    let seen = crate::recent::read(desktop, own, forgotten, RECENT_FILES);
    let mut entries: Vec<Entry> = seen
        .into_iter()
        .filter_map(|seen| {
            let mut entry = Entry::from_path(&seen.path).ok()?;
            // Hidden or not, it was opened and is shown.
            entry.hidden = false;
            entry.modified = u64::try_from(seen.when)
                .ok()
                .filter(|when| *when > 0)
                .map(|when| UNIX_EPOCH + Duration::from_secs(when));
            Some(entry)
        })
        .collect();
    dhd_core::listing::sort_entries(&mut entries, options);
    entries
}

/// The order the files opened lately are in unless another is asked for:
/// by when, the newest first.
const LATELY: (dhd_config::Sort, bool) = (dhd_config::Sort::Modified, true);

/// What is said when something would be put among the files opened lately.
const INTO_RECENT: &str =
    "Nothing is put among the files opened lately: it is a list, not a folder";

/// The command that has a terminal run another, and wait for enter once
/// it ends: a program that prints and exits would otherwise be gone
/// before it could be read.
fn in_terminal(
    terminal: &[std::ffi::OsString],
    command: &[std::ffi::OsString],
) -> Vec<std::ffi::OsString> {
    const WAIT: &str = "\"$@\"; status=$?; \
         printf '\\n[%s ended with status %s. Press enter to close.]' \"$1\" \"$status\"; \
         read -r _";
    let program = terminal
        .first()
        .map(Path::new)
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    // How each takes the command to run: most as xterm does, with -e,
    // some as plain words after their own.
    let flag: &[&str] = match program.as_str() {
        "xdg-terminal-exec" | "kitty" | "foot" | "footclient" => &[],
        "gnome-terminal" | "ptyxis" | "kgx" => &["--"],
        _ => &["-e"],
    };
    terminal
        .iter()
        .cloned()
        .chain(flag.iter().map(Into::into))
        .chain(["sh", "-c", WAIT, "sh"].map(Into::into))
        .chain(command.iter().cloned())
        .collect()
}

/// Where the mouse last was. Kept beside the app and not in it, so that
/// moving the mouse sends no message and redraws nothing; it is read when
/// a menu is asked for.
static POINTER: std::sync::Mutex<Point> = std::sync::Mutex::new(Point::ORIGIN);

/// Where the left button went down and when, while it is down and until a
/// drag has been made of it. Kept beside the app for the same reason.
static PRESSED: std::sync::Mutex<Option<(Point, std::time::Instant)>> = std::sync::Mutex::new(None);

/// How far the mouse moves with the button down before it is a drag.
const DRAG_AFTER: f32 = 8.0;

/// What is dropped on the window, on its way from the thread that hears of
/// it to the app. The far end is taken once, by the subscription.
#[derive(Clone)]
struct Drops {
    send: iced::futures::channel::mpsc::UnboundedSender<crate::dnd::Event>,
    receive: Arc<
        std::sync::Mutex<
            Option<iced::futures::channel::mpsc::UnboundedReceiver<crate::dnd::Event>>,
        >,
    >,
}

impl Drops {
    fn new() -> Self {
        let (send, receive) = iced::futures::channel::mpsc::unbounded();
        Self {
            send,
            receive: Arc::new(std::sync::Mutex::new(Some(receive))),
        }
    }
}

impl std::hash::Hash for Drops {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        "drops".hash(state);
    }
}

/// The drops as messages, for as long as the window is up.
fn dropped(drops: &Drops) -> impl iced::futures::Stream<Item = Message> + use<> {
    use iced::futures::StreamExt;

    let receive = drops.receive.lock().ok().and_then(|mut far| far.take());
    iced::futures::stream::iter(receive)
        .flatten()
        .map(Message::Dropped)
}

/// The window's Wayland display and surface, as the numbers they are, for
/// the drag and drop that talks to the compositor itself.
#[cfg(not(test))]
fn native(window: &dyn window::Window) -> Option<(usize, usize)> {
    use window::raw_window_handle::{RawDisplayHandle, RawWindowHandle};

    let RawDisplayHandle::Wayland(display) = window.display_handle().ok()?.as_raw() else {
        return None;
    };
    let RawWindowHandle::Wayland(surface) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    Some((
        display.display.as_ptr() as usize,
        surface.surface.as_ptr() as usize,
    ))
}

/// The properties being shown: of one thing in full, or of several added
/// together.
pub struct Props {
    /// What they are the properties of.
    pub paths: Vec<PathBuf>,
    /// Of one thing, what is known of it. Several have only their sum.
    pub facts: Option<dhd_core::props::Facts>,
    pub holds: Holds,
    /// Which of the nine permission switches the keyboard is on.
    pub cursor: usize,
    /// Why the last change asked for was not made.
    pub complaint: Option<String>,
    /// Tells this showing's adding up from an earlier one's.
    id: u64,
    /// Stops the adding up when the properties are put away.
    control: Arc<Control>,
}

/// How much the things properties are shown of hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    Measuring,
    Known(dhd_core::props::Tally),
    /// The adding up did not finish.
    Unknown,
}

/// Where files that are dropped on the window go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landing {
    /// The list they were dropped on.
    pub browser: BrowserId,
    /// The folder's row in it, when they were dropped on a folder there.
    pub row: Option<usize>,
    /// The folder they go into.
    pub folder: PathBuf,
    /// They were dropped on a line of the sidebar, not on a list.
    pub place: bool,
}

/// What a menu was asked for on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuOn {
    /// A row of a file list.
    Row { browser: BrowserId, index: usize },
    /// The folder a list shows: the room under its rows.
    Folder(BrowserId),
    /// A place, bookmark or other folder in the sidebar.
    Place(PathBuf),
    /// A drive in the sidebar, by its device.
    Volume(PathBuf),
    /// A server in the sidebar, by the folder it is mounted at.
    Remote(PathBuf),
}

/// A menu over the window: what can be done with what was clicked.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    /// Where its corner goes. Asked for with a key, it has no place of
    /// its own and sits in the middle.
    pub at: Option<Point>,
    pub items: Vec<MenuItem>,
    /// The item the keyboard is on.
    pub cursor: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItem {
    /// A line between groups.
    Line,
    Do {
        title: String,
        /// The key that does the same, if one is bound.
        keys: String,
        what: MenuDo,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuDo {
    Action(Action),
    Open(PathBuf),
    OpenInTab(PathBuf),
    RemoveBookmark(PathBuf),
    /// Mounts the drive with this device and goes to it.
    Mount(PathBuf),
    /// Unmounts the drive with this device; one that unplugs is powered
    /// off too.
    Eject(PathBuf),
    /// Disconnects from the server mounted at this folder.
    Disconnect(PathBuf),
    /// Asks what to call the bookmark of this folder.
    NameBookmark(PathBuf),
    /// Moves the bookmark of this folder up the sidebar, or down.
    MoveBookmark(PathBuf, bool),
    /// Puts files that were dragged there into a file list: moves them,
    /// or copies them.
    Land {
        paths: Vec<PathBuf>,
        landing: Landing,
        cut: bool,
    },
    /// Shows the properties of this.
    Properties(PathBuf),
    /// Runs a plugin's command, by name.
    Command(String),
    /// Only puts the menu away.
    Nothing,
}

impl Menu {
    /// Moves the keyboard's place by one item, over the lines and round
    /// the ends.
    fn step(&mut self, by: isize) {
        let count = self.items.len() as isize;
        let mut at = self.cursor as isize;
        for _ in 0..count {
            at = (at + by).rem_euclid(count);
            if self.items[at as usize] != MenuItem::Line {
                self.cursor = at as usize;
                return;
            }
        }
    }
}

/// How the question "run this?" was answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunAs {
    Itself,
    InTerminal,
    /// Not run: opened like any other file.
    File,
}

/// Reads what [`App::set_letter`] wrote: a letter, a tab, a folder.
fn read_letters(file: &Path) -> std::collections::BTreeMap<char, PathBuf> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (letter, folder) = line.split_once('\t')?;
            let mut letters = letter.chars();
            let letter = letters.next().filter(|_| letters.next().is_none())?;
            let folder = PathBuf::from(folder);
            folder.is_absolute().then_some((letter, folder))
        })
        .collect()
}

/// Starts a program and leaves it running on its own.
fn launch(command: &[std::ffi::OsString]) -> std::io::Result<()> {
    launch_in(command, None)
}

/// Starts a program in a folder, or in DHD's own, and leaves it running.
#[cfg(not(test))]
fn launch_in(command: &[std::ffi::OsString], folder: Option<&Path>) -> std::io::Result<()> {
    use std::process::{Command, Stdio};

    let Some((program, arguments)) = command.split_first() else {
        return Ok(());
    };
    let mut starting = Command::new(program);
    if let Some(folder) = folder {
        starting.current_dir(folder);
    }
    let mut child = starting
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Waited for, so that it is not left a zombie when it ends.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Tests must never start real applications, so there the command is only
/// written down.
#[cfg(test)]
fn launch_in(command: &[std::ffi::OsString], folder: Option<&Path>) -> std::io::Result<()> {
    tests::LAUNCHED.with_borrow_mut(|launched| {
        launched.push(
            command
                .iter()
                .map(|word| word.to_string_lossy().into_owned())
                // The folder it would start in, where one was asked for.
                .chain(folder.map(|folder| format!("in {}", folder.display())))
                .collect(),
        )
    });
    Ok(())
}

/// What is said when something would change an archive.
const INTO_ARCHIVE: &str =
    "Nothing is changed inside an archive: copy things out of it, or unpack it";

/// Whether a path names something inside an archive.
fn in_archive(path: &Path) -> bool {
    dhd_core::inside::place(path).is_some_and(|place| !place.inner.as_os_str().is_empty())
}

/// Removes what earlier runs unpacked from archives and did not clear up:
/// the folders named after programs that are no longer running.
fn clear_unpacked(all: &Path) {
    let Ok(folders) = std::fs::read_dir(all) else {
        return;
    };
    for folder in folders.flatten() {
        let name = folder.file_name();
        let Some(id) = name.to_str().and_then(|name| name.parse::<u32>().ok()) else {
            continue;
        };
        if id != std::process::id() && !Path::new("/proc").join(id.to_string()).exists() {
            let _ = std::fs::remove_dir_all(folder.path());
        }
    }
}

/// Where the helper that works as the administrator is: beside this
/// program, as both are installed.
#[cfg(not(test))]
fn admin_helper() -> Option<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("dhd-root")));
    beside
        .into_iter()
        .chain([
            PathBuf::from("/usr/lib/dhd/dhd-root"),
            PathBuf::from("/usr/bin/dhd-root"),
        ])
        .find(|helper| helper.is_file())
}

/// Does something as the administrator: polkit asks for the password and
/// starts the helper, which does this one thing and ends.
#[cfg(not(test))]
fn as_administrator(request: &Request, control: &Control) -> ops::Report {
    let Some(helper) = admin_helper() else {
        let mut report = ops::Report::default();
        report.failed.push((
            request.first_path().to_path_buf(),
            dhd_core::Error::Tool(
                "dhd-root, which does things as administrator, is not installed beside dhd"
                    .to_string(),
            ),
        ));
        return report;
    };
    let mut command = std::process::Command::new("pkexec");
    // Without an agent to ask with, pkexec would ask on the terminal DHD
    // was started from, where no one is looking.
    command.arg("--disable-internal-agent").arg(helper);
    elevated::ask(command, request, control)
}

/// Tests must never run anything as root, nor ask anyone for a password.
/// There the request is written down, and done in the test's own process
/// if the test stands for an administrator who says yes.
#[cfg(test)]
fn as_administrator(request: &Request, control: &Control) -> ops::Report {
    tests::as_administrator(request, control)
}

/// Asks the desktop to show a notification.
#[cfg(not(test))]
fn notify(summary: String, body: String) -> Task<Message> {
    Task::future(async move {
        let _ = tokio::task::spawn_blocking(move || crate::notice::send(&summary, &body)).await;
    })
    .discard()
}

/// Tests must never put anything on the real desktop, so there the
/// notification is only written down.
#[cfg(test)]
fn notify(summary: String, body: String) -> Task<Message> {
    tests::NOTIFIED.with_borrow_mut(|sent| sent.push((summary, body)));
    Task::none()
}

/// Opens a file with the desktop's default application for it.
#[cfg(not(test))]
fn open_externally(path: &Path) -> std::io::Result<()> {
    open::that_detached(path)
}

/// Tests must never start real applications, so there the request is only
/// written down.
#[cfg(test)]
fn open_externally(path: &Path) -> std::io::Result<()> {
    tests::OPENED.with_borrow_mut(|opened| opened.push(path.to_path_buf()));
    Ok(())
}

/// The most a number typed before a key can come to: more than any folder
/// holds, and far from where sums with it could go wrong.
const MOST_COUNTED: usize = 999_999;

/// The digit a key stands for, when it is a digit and nothing is held
/// with it.
fn digit_of(chord: &Chord) -> Option<usize> {
    match chord.key {
        dhd_config::KeyName::Char(digit) if !chord.ctrl && !chord.alt => {
            digit.to_digit(10).map(|digit| digit as usize)
        }
        _ => None,
    }
}

/// Seconds since the Unix epoch.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(test)]
mod tests;
