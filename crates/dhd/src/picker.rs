//! The picker: a floating list narrowed by fuzzy matching as you type. The
//! command palette, the file finder and the folder jumper are all pickers
//! with different items.

use std::path::PathBuf;

use dhd_config::Action;
use dhd_core::fuzzy::{self, Fuzzy};

pub const INPUT_ID: &str = "picker";
/// Rows shown at once.
pub const ROWS: usize = 12;
/// The most entries the file finder collects from a directory tree.
pub const WALK_LIMIT: usize = 100_000;
/// How many lines a search inside files lists.
pub const LINES_LIMIT: usize = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Every action, with its key bindings.
    Commands,
    /// Files and folders under the current directory.
    Files,
    /// The lines found by a search inside the files under it.
    Lines,
    /// Folders visited before, most frecent first.
    Jump,
    /// Files opened lately, here or in the desktop's programs, newest first.
    Recent,
    /// Where there is to go: drives and servers, or the places and
    /// bookmarks, or all of them.
    Devices,
    /// The themes; moving through them tries each on.
    Themes,
    /// The applications that can open the files in hand.
    Apps,
    /// A list a plugin asked the user to choose from.
    Plugin,
}

/// What choosing an item does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Open a drive, mounting it first if need be. Holds its device.
    Volume(PathBuf),
    /// Run a plugin's command, by name.
    Command(String),
    Run(Action),
    /// Go to the entry's folder and put the cursor on it.
    Reveal(PathBuf),
    /// Enter the folder.
    GoTo(PathBuf),
    /// Connect to a server connected to before, by its address.
    Connect(String),
    /// Wear a theme, by name.
    Theme(String),
    /// Start an application on the files in hand. Holds how it is started
    /// and its name.
    App {
        exec: String,
        name: String,
        /// The name of its `.desktop` file, to remember the choice by.
        id: String,
    },
    /// Answer a plugin's question with the row at this position.
    Plugin {
        id: u64,
        index: usize,
    },
}

#[derive(Debug, Clone)]
pub struct Item {
    /// The text that is matched and shown.
    pub label: String,
    /// Shown dimmed at the right, such as key bindings.
    pub detail: String,
    pub target: Target,
}

#[derive(Debug, Clone)]
pub struct Picker {
    pub kind: Kind,
    /// What is being asked, where the kind does not say: a plugin's words.
    pub title: Option<String>,
    pub input: String,
    pub items: Vec<Item>,
    /// The items that match `input`, best first.
    pub matches: Vec<fuzzy::Match>,
    /// Position of the highlighted row in `matches`.
    pub selected: usize,
    /// Position in `matches` of the first row on screen.
    pub first: usize,
    /// Items are still being collected.
    pub loading: bool,
    /// The items are incomplete because the tree is larger than the limit.
    pub truncated: bool,
}

impl Picker {
    pub fn new(kind: Kind, items: Vec<Item>, fuzzy: &mut Fuzzy) -> Self {
        let mut picker = Self {
            kind,
            title: None,
            input: String::new(),
            items,
            matches: Vec::new(),
            selected: 0,
            first: 0,
            loading: false,
            truncated: false,
        };
        picker.filter(fuzzy);
        picker
    }

    /// A picker that opens empty and is filled once its items arrive.
    pub fn loading(kind: Kind) -> Self {
        Self {
            kind,
            title: None,
            input: String::new(),
            items: Vec::new(),
            matches: Vec::new(),
            selected: 0,
            first: 0,
            loading: true,
            truncated: false,
        }
    }

    pub fn placeholder(&self) -> &str {
        if let Some(title) = &self.title {
            return title;
        }
        match self.kind {
            Kind::Commands => "Type a command",
            Kind::Files => "Find a file under this folder",
            Kind::Lines => "Narrow down the lines found",
            Kind::Jump => "Jump to a folder you have visited",
            Kind::Recent => "Go to a file opened lately",
            Kind::Devices => "Go to a drive or server",
            Kind::Themes => "Choose a theme",
            Kind::Apps => "Open with which application?",
            Kind::Plugin => "Choose one",
        }
    }

    /// What to show in place of the rows when there are none.
    pub fn empty_text(&self) -> &'static str {
        match (self.kind, self.loading, self.items.is_empty()) {
            (_, true, _) => "Scanning…",
            (Kind::Commands, _, _) => "No matching command",
            (Kind::Files, _, true) => "This folder is empty",
            (Kind::Files, _, false) => "No matching file",
            (Kind::Lines, _, true) => "No file under this folder has that in it",
            (Kind::Lines, _, false) => "No matching line",
            (Kind::Jump, _, true) => "No folders visited yet",
            (Kind::Jump, _, false) => "No matching folder",
            (Kind::Recent, _, true) => "Nothing has been opened lately",
            (Kind::Recent, _, false) => "No matching file",
            (Kind::Devices, _, true) => "No places or drives",
            (Kind::Devices, _, false) => "No matching place or drive",
            (Kind::Themes, _, _) => "No matching theme",
            (Kind::Apps, _, true) => "No applications found",
            (Kind::Apps, _, false) => "No matching application",
            (Kind::Plugin, _, true) => "Nothing to choose from",
            (Kind::Plugin, _, false) => "Nothing matches",
        }
    }

    pub fn set_input(&mut self, input: String, fuzzy: &mut Fuzzy) {
        self.input = input;
        self.filter(fuzzy);
    }

    pub fn set_items(&mut self, items: Vec<Item>, truncated: bool, fuzzy: &mut Fuzzy) {
        self.items = items;
        self.truncated = truncated;
        self.loading = false;
        self.filter(fuzzy);
    }

    /// Re-ranks the items against the input and puts the selection back at
    /// the top.
    fn filter(&mut self, fuzzy: &mut Fuzzy) {
        let labels: Vec<&str> = self.items.iter().map(|item| item.label.as_str()).collect();
        self.matches = fuzzy.rank(&self.input, &labels);
        self.selected = 0;
        self.first = 0;
    }

    /// Moves the selection, wrapping at either end, and scrolls to keep it
    /// on screen.
    pub fn step(&mut self, delta: isize) {
        let total = self.matches.len() as isize;
        if total == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(total) as usize;
        if self.selected < self.first {
            self.first = self.selected;
        } else if self.selected >= self.first + ROWS {
            self.first = self.selected + 1 - ROWS;
        }
    }

    /// Puts the selection on the item with this label, if it is listed.
    pub fn select_label(&mut self, label: &str) {
        if let Some(position) = self
            .matches
            .iter()
            .position(|found| self.items[found.index].label == label)
        {
            self.selected = 0;
            self.first = 0;
            self.step(position as isize);
        }
    }

    /// The item on the given row of matches.
    pub fn item_at(&self, position: usize) -> Option<&Item> {
        self.matches
            .get(position)
            .map(|found| &self.items[found.index])
    }
}
