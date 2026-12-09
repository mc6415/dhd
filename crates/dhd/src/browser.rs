//! The state of one file list, and of a tab holding one or two of them.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use dhd_core::{Entry, Name, search};

pub type BrowserId = u64;

/// A request to list a directory, echoed back with the result.
#[derive(Debug, Clone)]
pub struct Listing {
    pub browser: BrowserId,
    pub generation: u64,
    pub path: PathBuf,
    pub focus: Focus,
    pub history: History,
}

/// Where the cursor should land once a listing arrives.
#[derive(Debug, Clone)]
pub enum Focus {
    Top,
    /// On this entry if present, otherwise at the top.
    Path(PathBuf),
    /// On this entry if it still exists, otherwise at the same row.
    Keep {
        path: Option<PathBuf>,
        index: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum History {
    Push,
    Back,
    Forward,
    Unchanged,
}

/// The names in a neighbouring folder, such as the parent for the Miller
/// column.
#[derive(Debug, Clone)]
pub struct Peek {
    pub path: PathBuf,
    pub names: Vec<Name>,
}

/// One file list: a directory, its entries, and where the user is in it.
#[derive(Debug)]
pub struct Browser {
    pub id: BrowserId,
    pub cwd: PathBuf,
    pub cwd_stamp: Option<SystemTime>,
    pub entries: Vec<Entry>,
    pub cursor: usize,
    /// The cursor is at the top because arriving put it there, and has not
    /// been moved since. A list that is put in order again then keeps it
    /// at the top, where otherwise it stays on what it was on.
    pub untouched: bool,
    pub marked: HashSet<PathBuf>,
    pub back: Vec<PathBuf>,
    pub forward: Vec<PathBuf>,
    /// Counts listing requests, so a stale answer can be told apart.
    pub generation: u64,
    /// Set once the first listing has arrived.
    pub listed_once: bool,
    pub scroll_y: f32,
    /// Height of the list as last reported by its scrollable.
    pub viewport_height: Option<f32>,
    /// The parent folder's names, for the Miller column.
    pub parent: Option<Peek>,
    /// Only names that fit this are listed. It belongs to the folder it was
    /// typed in, and goes when the folder is left.
    pub filter: Option<String>,
    /// The archive this list is inside of, when it is inside one: nothing
    /// is changed there.
    pub within: Option<PathBuf>,
}

impl Browser {
    pub fn new(id: BrowserId, cwd: PathBuf) -> Self {
        Self {
            id,
            cwd,
            cwd_stamp: None,
            entries: Vec::new(),
            cursor: 0,
            untouched: true,
            marked: HashSet::new(),
            back: Vec::new(),
            forward: Vec::new(),
            generation: 0,
            listed_once: false,
            scroll_y: 0.0,
            viewport_height: None,
            parent: None,
            filter: None,
            within: None,
        }
    }

    /// A second view of the same directory, for a new tab or a split: same
    /// listing and cursor, its own history and marks. Nothing needs loading
    /// and it does not count as a visit.
    pub fn duplicate(&self, id: BrowserId) -> Self {
        Self {
            id,
            cwd: self.cwd.clone(),
            cwd_stamp: self.cwd_stamp,
            entries: self.entries.clone(),
            cursor: self.cursor,
            untouched: self.untouched,
            marked: HashSet::new(),
            back: Vec::new(),
            forward: Vec::new(),
            generation: 0,
            listed_once: true,
            scroll_y: self.scroll_y,
            viewport_height: None,
            parent: self.parent.clone(),
            filter: self.filter.clone(),
            within: self.within.clone(),
        }
    }

    /// Identifies this list's scrollable to the toolkit.
    pub fn scroll_id(&self) -> String {
        format!("files-{}", self.id)
    }

    /// The entry under the cursor.
    pub fn current(&self) -> Option<&Entry> {
        self.entries.get(self.cursor)
    }

    /// The folder's own name, for a tab label.
    pub fn title(&self) -> String {
        match self.cwd.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => self.cwd.display().to_string(),
        }
    }

    /// The marked entries, or the one under the cursor when nothing is
    /// marked, in listing order.
    pub fn targets(&self) -> Vec<PathBuf> {
        if self.marked.is_empty() {
            return self
                .current()
                .map(|entry| vec![entry.path.clone()])
                .unwrap_or_default();
        }
        self.entries
            .iter()
            .filter(|entry| self.marked.contains(&entry.path))
            .map(|entry| entry.path.clone())
            .collect()
    }

    /// A request to relist this directory with the cursor kept in place.
    pub fn keep_focus(&self) -> Focus {
        Focus::Keep {
            path: self.current().map(|entry| entry.path.clone()),
            index: self.cursor,
        }
    }

    /// Takes in the result of a listing. Returns true when this is a new
    /// arrival in the directory, as opposed to a refresh.
    pub fn apply(&mut self, listing: &Listing, entries: Vec<Entry>) -> bool {
        let moved = listing.path != self.cwd;
        let arrived = moved || !self.listed_once;
        self.listed_once = true;

        if moved {
            let previous = std::mem::replace(&mut self.cwd, listing.path.clone());
            match listing.history {
                History::Push => {
                    self.back.push(previous);
                    self.forward.clear();
                }
                History::Back => {
                    self.back.pop();
                    self.forward.push(previous);
                }
                History::Forward => {
                    self.forward.pop();
                    self.back.push(previous);
                }
                History::Unchanged => {}
            }
            self.marked.clear();
            self.parent = None;
            self.filter = None;
        } else {
            self.marked
                .retain(|path| entries.iter().any(|entry| &entry.path == path));
        }

        let position = |path: &Path| entries.iter().position(|entry| entry.path == path);
        match &listing.focus {
            Focus::Top => self.untouched = true,
            Focus::Path(path) => self.untouched = position(path).is_none(),
            // Brought up to date where it is: as it was.
            Focus::Keep { .. } => {}
        }
        self.cursor = match &listing.focus {
            Focus::Top => 0,
            Focus::Path(path) => position(path).unwrap_or(0),
            Focus::Keep { path, index } => path
                .as_deref()
                .and_then(position)
                .unwrap_or_else(|| (*index).min(entries.len().saturating_sub(1))),
        };
        self.entries = entries;
        self.cwd_stamp = modified(&self.cwd);
        arrived
    }

    /// Adjusts the scroll offset just far enough to show the cursor row.
    /// Returns the new offset when it changed.
    /// `columns` is how many things there are to a row: one, except in a
    /// grid.
    pub fn reveal_in(
        &mut self,
        row_height: f32,
        columns: usize,
        viewport_height: f32,
    ) -> Option<f32> {
        let columns = columns.max(1);
        let top = (self.cursor / columns) as f32 * row_height;
        let bottom = top + row_height;

        let mut y = self.scroll_y;
        if top < y {
            y = top;
        } else if bottom > y + viewport_height {
            y = bottom - viewport_height;
        }
        let rows = self.entries.len().div_ceil(columns);
        let max = (rows as f32 * row_height - viewport_height).max(0.0);
        y = y.clamp(0.0, max);

        if (y - self.scroll_y).abs() < 0.5 {
            return None;
        }
        self.scroll_y = y;
        Some(y)
    }

    pub fn match_count(&self, query: &str) -> usize {
        self.entries
            .iter()
            .filter(|entry| search::find(&entry.name, query).is_some())
            .count()
    }

    /// The nearest matching row in the given direction, wrapping around the
    /// list. `from` itself is tried first when `inclusive` is set, and last
    /// otherwise.
    pub fn find_match(
        &self,
        query: &str,
        from: usize,
        forward: bool,
        inclusive: bool,
    ) -> Option<usize> {
        let total = self.entries.len();
        let offsets = if inclusive { 0..total } else { 1..total + 1 };
        offsets
            .map(|offset| {
                if forward {
                    (from + offset) % total
                } else {
                    (from + total - offset % total) % total
                }
            })
            .find(|&index| search::find(&self.entries[index].name, query).is_some())
    }
}

/// A tab shows one file list, or two side by side when split.
#[derive(Debug)]
pub struct Tab {
    pub panes: Vec<Browser>,
    /// Which pane has the keyboard.
    pub focus: usize,
}

impl Tab {
    pub fn new(browser: Browser) -> Self {
        Self {
            panes: vec![browser],
            focus: 0,
        }
    }

    pub fn is_split(&self) -> bool {
        self.panes.len() > 1
    }

    pub fn browser(&self) -> &Browser {
        &self.panes[self.focus]
    }

    pub fn browser_mut(&mut self) -> &mut Browser {
        &mut self.panes[self.focus]
    }
}

pub fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}
