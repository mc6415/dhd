//! Key chords, actions and the keymap that ties them together.
//!
//! The types here know nothing about a UI toolkit: the front end converts its
//! own key events into [`Chord`]s and asks the [`Keymap`] what they mean.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use serde::Deserialize;

/// Declares [`Action`] from one table so the enum, its config names and its
/// human-readable titles cannot drift apart.
macro_rules! actions {
    ($($variant:ident, $name:literal, $title:literal;)*) => {
        /// Something the user can ask the file manager to do.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Action {
            $($variant,)*
        }

        impl Action {
            /// Every action, in the order the command palette lists them.
            pub const ALL: &'static [Action] = &[$(Action::$variant,)*];

            /// The name used in the config file, such as `cursor_down`.
            pub fn name(self) -> &'static str {
                match self {
                    $(Action::$variant => $name,)*
                }
            }

            /// A short description for people, such as "Move down".
            pub fn title(self) -> &'static str {
                match self {
                    $(Action::$variant => $title,)*
                }
            }

            pub fn from_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|action| action.name() == name)
            }
        }
    };
}

actions! {
    CursorDown, "cursor_down", "Move down";
    CursorUp, "cursor_up", "Move up";
    CursorTop, "cursor_top", "Go to first item";
    CursorBottom, "cursor_bottom", "Go to last item";
    PageDown, "page_down", "Page down";
    PageUp, "page_up", "Page up";
    CursorLeft, "cursor_left", "Move left, in a grid";
    CursorRight, "cursor_right", "Move right, in a grid";
    LeftOrParent, "left_or_parent", "Move left in a grid; in a list, go to parent folder";
    RightOrOpen, "right_or_open", "Move right in a grid; in a list, open";
    Open, "open", "Open";
    OpenWith, "open_with", "Open with another application";
    OpenFolderWith, "open_folder_with", "Open this folder with an application";
    ParentDir, "parent_dir", "Go to parent folder";
    GoHome, "go_home", "Go to home folder";
    Devices, "devices", "Go to a drive or server";
    Places, "places", "Go to a place or bookmark";
    SetLetter, "set_letter", "Give this folder a letter to come back by";
    GoToLetter, "go_to_letter", "Go to a folder by its letter";
    Terminal, "terminal", "Open a terminal here";
    CopyPath, "copy_path", "Copy the path to the clipboard";
    CopyName, "copy_name", "Copy the name to the clipboard";
    Bookmark, "bookmark", "Bookmark this folder, or remove its bookmark";
    Eject, "eject", "Unmount or eject this drive";
    GoTo, "go_to", "Go to a folder by typing its path";
    Connect, "connect", "Connect to a server";
    Choose, "choose", "Choose this (when picking for another app)";
    NextFilter, "next_filter", "Show the next file type (when picking)";
    Back, "back", "Go back";
    Forward, "forward", "Go forward";
    ToggleMark, "toggle_mark", "Mark or unmark item";
    MarkAll, "mark_all", "Mark all items";
    InvertMarks, "invert_marks", "Mark what is not marked, and unmark what is";
    MarkPattern, "mark_pattern", "Mark items by a pattern";
    Yank, "yank", "Copy (yank)";
    Cut, "cut", "Cut";
    Paste, "paste", "Paste";
    PasteLink, "paste_link", "Paste as links";
    Trash, "trash", "Move to trash";
    Delete, "delete", "Delete permanently";
    Undo, "undo", "Undo the last file operation";
    Redo, "redo", "Redo what was undone";
    Rename, "rename", "Rename";
    NewDir, "new_dir", "New folder";
    NewFile, "new_file", "New empty file";
    Extract, "extract", "Extract archive";
    ExtractTo, "extract_to", "Extract archive to a folder of your choosing";
    ExtractTrash, "extract_trash", "Extract archive, then move it to the trash";
    Compress, "compress", "Compress to archive";
    ToggleHidden, "toggle_hidden", "Show or hide hidden files";
    TogglePreview, "toggle_preview", "Show or hide the preview pane";
    ToggleGrid, "toggle_grid", "Show this folder as a grid of icons, or as a list";
    ToggleNumbers, "toggle_numbers", "Number the entries: from the cursor, from the top, or not";
    GridBigger, "grid_bigger", "Bigger icons in the grid";
    GridSmaller, "grid_smaller", "Smaller icons in the grid";
    SortName, "sort_name", "Sort by name";
    SortSize, "sort_size", "Sort by size";
    SortModified, "sort_modified", "Sort by date modified";
    SortReverse, "sort_reverse", "Reverse the sort order";
    Refresh, "refresh", "Refresh";
    Search, "search", "Search this folder";
    Filter, "filter", "Show only the names that match";
    SearchNext, "search_next", "Next search match";
    SearchPrev, "search_prev", "Previous search match";
    NewTab, "new_tab", "New tab";
    CloseTab, "close_tab", "Close tab";
    NextTab, "next_tab", "Next tab";
    PrevTab, "prev_tab", "Previous tab";
    ToggleSplit, "toggle_split", "Split or unsplit the view";
    SwitchPane, "switch_pane", "Switch to the other pane";
    Compare, "compare", "Mark what the two panes do not have alike";
    FindFile, "find_file", "Find file";
    FindInFiles, "find_in_files", "Search inside the files under this folder";
    Jump, "jump", "Jump to folder";
    Recent, "recent", "Go to a file opened lately";
    CommandPalette, "command_palette", "Command palette";
    Themes, "themes", "Choose a theme";
    GoTrash, "go_trash", "Go to the trash";
    GoRecent, "go_recent", "Go to the files opened lately";
    Restore, "restore", "Put back from the trash";
    EmptyTrash, "empty_trash", "Empty the trash";
    Menu, "menu", "Menu for this item";
    Properties, "properties", "Properties: size, dates, who may do what";
    Checksum, "checksum", "SHA-256: work it out, or check it against one you have";
    ToggleProgress, "toggle_progress", "Show or hide the panel of running operations";
    Results, "results", "Show all that the last operation failed on or left out";
    GoOn, "go_on", "Go on with what the last copy or move did not finish";
    Pause, "pause", "Pause the running operation, or let it go on";
    Stop, "stop", "Stop the running operation";
    Cancel, "cancel", "Cancel and clear";
    Quit, "quit", "Quit";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyName {
    /// A printable character, with Shift already applied (`G`, `?`).
    Char(char),
    Enter,
    Escape,
    Backspace,
    Delete,
    Tab,
    Space,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
}

/// One key press with its modifiers.
///
/// For [`KeyName::Char`] the Shift state lives in the character itself, so
/// `shift` is always false there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: KeyName,
}

impl Chord {
    pub fn new(key: KeyName) -> Self {
        Self {
            ctrl: false,
            alt: false,
            shift: false,
            key,
        }
        .normalized()
    }

    /// Folds Shift into character keys so `shift+g` and `G` are one chord.
    pub fn normalized(mut self) -> Self {
        if let KeyName::Char(c) = self.key {
            if self.shift {
                self.key = KeyName::Char(c.to_uppercase().next().unwrap_or(c));
            }
            self.shift = false;
        }
        self
    }

    /// Parses one chord such as `j`, `G`, `ctrl+d`, `shift+delete` or `f2`.
    pub fn parse(token: &str) -> Result<Self, String> {
        let mut chord = Chord::new(KeyName::Space);
        let mut rest = token;

        loop {
            let lower = rest.to_ascii_lowercase();
            let modifier = [("ctrl+", 0), ("alt+", 1), ("shift+", 2)]
                .into_iter()
                .find(|(prefix, _)| lower.starts_with(prefix) && rest.len() > prefix.len());
            let Some((prefix, which)) = modifier else {
                break;
            };
            match which {
                0 => chord.ctrl = true,
                1 => chord.alt = true,
                _ => chord.shift = true,
            }
            rest = &rest[prefix.len()..];
        }

        let mut chars = rest.chars();
        chord.key = match (chars.next(), chars.next()) {
            (None, _) => return Err(format!("empty key in {token:?}")),
            (Some(c), None) => KeyName::Char(c),
            _ => named_key(&rest.to_ascii_lowercase())
                .ok_or_else(|| format!("unknown key {rest:?} in {token:?}"))?,
        };
        Ok(chord.normalized())
    }
}

fn named_key(name: &str) -> Option<KeyName> {
    Some(match name {
        "enter" | "return" => KeyName::Enter,
        "esc" | "escape" => KeyName::Escape,
        "backspace" => KeyName::Backspace,
        "delete" | "del" => KeyName::Delete,
        "tab" => KeyName::Tab,
        "space" => KeyName::Space,
        "up" => KeyName::Up,
        "down" => KeyName::Down,
        "left" => KeyName::Left,
        "right" => KeyName::Right,
        "home" => KeyName::Home,
        "end" => KeyName::End,
        "pageup" | "pgup" => KeyName::PageUp,
        "pagedown" | "pgdn" => KeyName::PageDown,
        _ => {
            let number: u8 = name.strip_prefix('f')?.parse().ok()?;
            return (1..=24).contains(&number).then_some(KeyName::F(number));
        }
    })
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (held, name) in [
            (self.ctrl, "ctrl+"),
            (self.alt, "alt+"),
            (self.shift, "shift+"),
        ] {
            if held {
                f.write_str(name)?;
            }
        }
        match self.key {
            KeyName::Char(c) => write!(f, "{c}"),
            KeyName::F(n) => write!(f, "f{n}"),
            other => f.write_str(match other {
                KeyName::Enter => "enter",
                KeyName::Escape => "esc",
                KeyName::Backspace => "backspace",
                KeyName::Delete => "delete",
                KeyName::Tab => "tab",
                KeyName::Space => "space",
                KeyName::Up => "up",
                KeyName::Down => "down",
                KeyName::Left => "left",
                KeyName::Right => "right",
                KeyName::Home => "home",
                KeyName::End => "end",
                KeyName::PageUp => "pageup",
                KeyName::PageDown => "pagedown",
                KeyName::Char(_) | KeyName::F(_) => unreachable!(),
            }),
        }
    }
}

/// Parses a space-separated key sequence such as `g g` or `ctrl+d`.
pub fn parse_sequence(text: &str) -> Result<Vec<Chord>, String> {
    let chords: Vec<Chord> = text
        .split_whitespace()
        .map(Chord::parse)
        .collect::<Result<_, _>>()?;
    if chords.is_empty() {
        return Err("empty key sequence".to_string());
    }
    Ok(chords)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    #[default]
    Vim,
    Conventional,
}

impl Preset {
    fn bindings(self) -> &'static [(&'static str, Action)] {
        use Action::*;
        match self {
            Preset::Vim => &[
                ("j", CursorDown),
                ("down", CursorDown),
                ("k", CursorUp),
                ("up", CursorUp),
                ("g g", CursorTop),
                ("home", CursorTop),
                ("G", CursorBottom),
                ("end", CursorBottom),
                ("ctrl+d", PageDown),
                ("pagedown", PageDown),
                ("ctrl+u", PageUp),
                ("pageup", PageUp),
                ("l", RightOrOpen),
                ("right", RightOrOpen),
                ("enter", Open),
                ("h", LeftOrParent),
                ("left", LeftOrParent),
                ("backspace", ParentDir),
                ("g h", GoHome),
                ("g d", Devices),
                ("g p", Places),
                ("m", SetLetter),
                ("'", GoToLetter),
                ("g s", Terminal),
                ("c p", CopyPath),
                ("c n", CopyName),
                ("b", Bookmark),
                ("g e", Eject),
                ("g b", GoTrash),
                ("g L", GoRecent),
                ("R", Restore),
                ("g X", EmptyTrash),
                ("g m", Menu),
                ("g i", Properties),
                ("g l", GoTo),
                ("ctrl+l", GoTo),
                ("g c", Connect),
                ("O", OpenWith),
                ("g o", OpenFolderWith),
                ("T", Themes),
                ("ctrl+enter", Choose),
                ("alt+f", NextFilter),
                ("H", Back),
                ("L", Forward),
                ("space", ToggleMark),
                ("ctrl+a", MarkAll),
                ("v", InvertMarks),
                ("*", MarkPattern),
                ("y", Yank),
                ("x", Cut),
                ("p", Paste),
                ("P", PasteLink),
                ("d", Trash),
                ("u", Undo),
                ("U", Redo),
                ("D", Delete),
                ("r", Rename),
                ("a", NewDir),
                ("A", NewFile),
                (", n", SortName),
                (", s", SortSize),
                (", m", SortModified),
                (", r", SortReverse),
                ("e", Extract),
                ("alt+e", ExtractTo),
                ("ctrl+e", ExtractTrash),
                ("E", Compress),
                (".", ToggleHidden),
                (", p", TogglePreview),
                (", g", ToggleGrid),
                (", #", ToggleNumbers),
                (", o", ToggleProgress),
                ("g r", Results),
                ("g f", GoOn),
                ("+", GridBigger),
                ("=", GridBigger),
                ("-", GridSmaller),
                ("ctrl+r", Refresh),
                ("/", Search),
                (", f", Filter),
                ("n", SearchNext),
                ("N", SearchPrev),
                ("t", NewTab),
                ("ctrl+w", CloseTab),
                ("g t", NextTab),
                ("]", NextTab),
                ("g T", PrevTab),
                ("[", PrevTab),
                ("w", ToggleSplit),
                ("tab", SwitchPane),
                ("g =", Compare),
                ("g #", Checksum),
                ("ctrl+c", Stop),
                ("ctrl+z", Pause),
                ("f", FindFile),
                ("g /", FindInFiles),
                ("z", Jump),
                ("g R", Recent),
                (":", CommandPalette),
                ("esc", Cancel),
                ("q", Quit),
            ],
            Preset::Conventional => &[
                ("down", CursorDown),
                ("up", CursorUp),
                ("left", CursorLeft),
                ("right", CursorRight),
                ("home", CursorTop),
                ("end", CursorBottom),
                ("pagedown", PageDown),
                ("pageup", PageUp),
                ("enter", Open),
                ("backspace", ParentDir),
                ("alt+up", ParentDir),
                ("alt+home", GoHome),
                ("ctrl+shift+d", Devices),
                ("ctrl+b", Places),
                ("ctrl+shift+m", SetLetter),
                ("ctrl+m", GoToLetter),
                ("shift+f4", Terminal),
                ("ctrl+shift+c", CopyPath),
                ("ctrl+alt+c", CopyName),
                ("ctrl+d", Bookmark),
                ("ctrl+shift+u", Eject),
                ("ctrl+shift+b", GoTrash),
                ("ctrl+shift+h", GoRecent),
                ("ctrl+shift+r", Restore),
                ("ctrl+shift+delete", EmptyTrash),
                ("shift+f10", Menu),
                ("alt+enter", Properties),
                ("ctrl+l", GoTo),
                ("ctrl+k", Connect),
                ("ctrl+shift+o", OpenWith),
                ("ctrl+alt+o", OpenFolderWith),
                ("ctrl+alt+t", Themes),
                ("ctrl+enter", Choose),
                ("alt+f", NextFilter),
                ("alt+left", Back),
                ("alt+right", Forward),
                ("space", ToggleMark),
                ("ctrl+a", MarkAll),
                ("ctrl+c", Yank),
                ("ctrl+x", Cut),
                ("ctrl+v", Paste),
                ("ctrl+shift+v", PasteLink),
                ("ctrl+shift+a", InvertMarks),
                ("ctrl+s", MarkPattern),
                ("delete", Trash),
                ("ctrl+z", Undo),
                ("ctrl+shift+z", Redo),
                ("ctrl+y", Redo),
                ("shift+delete", Delete),
                ("f2", Rename),
                ("ctrl+shift+n", NewDir),
                ("ctrl+alt+n", NewFile),
                ("ctrl+1", SortName),
                ("ctrl+2", SortSize),
                ("ctrl+3", SortModified),
                ("ctrl+0", SortReverse),
                ("ctrl+e", Extract),
                ("ctrl+alt+e", ExtractTo),
                ("alt+shift+e", ExtractTrash),
                ("ctrl+shift+e", Compress),
                ("ctrl+h", ToggleHidden),
                ("f11", TogglePreview),
                ("ctrl+shift+g", ToggleGrid),
                ("ctrl+alt+l", ToggleNumbers),
                ("ctrl+shift+j", ToggleProgress),
                ("ctrl+shift+l", Results),
                ("ctrl+alt+g", GoOn),
                ("ctrl++", GridBigger),
                ("ctrl+=", GridBigger),
                ("ctrl+-", GridSmaller),
                ("f5", Refresh),
                ("ctrl+f", Search),
                ("ctrl+i", Filter),
                ("f3", SearchNext),
                ("shift+f3", SearchPrev),
                ("ctrl+t", NewTab),
                ("ctrl+w", CloseTab),
                ("ctrl+tab", NextTab),
                ("ctrl+shift+tab", PrevTab),
                ("f6", ToggleSplit),
                ("tab", SwitchPane),
                ("ctrl+alt+m", Compare),
                ("ctrl+alt+h", Checksum),
                ("shift+esc", Stop),
                ("ctrl+alt+p", Pause),
                ("ctrl+p", FindFile),
                ("ctrl+shift+f", FindInFiles),
                ("ctrl+g", Jump),
                ("ctrl+alt+r", Recent),
                ("ctrl+shift+p", CommandPalette),
                ("esc", Cancel),
                ("ctrl+q", Quit),
            ],
        }
    }
}

/// The `[keymap]` table of the config file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KeymapConfig {
    pub preset: Preset,
    /// Key sequence → action name. `"none"` removes a preset binding.
    pub bind: BTreeMap<String, String>,
}

/// A command that a plugin adds, as the keymap needs to know it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginCommand<'a> {
    /// The name it is bound by in the config file.
    pub name: &'a str,
    /// The key the plugin would like if it is free.
    pub key: Option<&'a str>,
}

/// What a key sequence is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Bound {
    Action(Action),
    /// A plugin's command, by name.
    Command(String),
}

/// What a sequence of chords means so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup<'a> {
    /// The sequence is bound to this action.
    Action(Action),
    /// The sequence is bound to this plugin command.
    Command(&'a str),
    /// The sequence is the start of at least one longer binding.
    Prefix,
    /// Nothing is bound to, or starts with, this sequence.
    Unbound,
}

#[derive(Debug, Clone, Default)]
pub struct Keymap {
    bindings: HashMap<Vec<Chord>, Bound>,
}

impl Keymap {
    /// Builds the keymap from a preset plus the user's overrides. Problems
    /// with individual bindings are returned as warnings; the rest still
    /// apply.
    pub fn build(config: &KeymapConfig) -> (Self, Vec<String>) {
        Self::build_with(config, &[])
    }

    /// As [`Keymap::build`], with the commands that plugins add. They can be
    /// bound by name like actions. A plugin's own choice of key is used only
    /// where it gets in the way of nothing: the preset and the user's
    /// bindings come first.
    pub fn build_with(config: &KeymapConfig, commands: &[PluginCommand]) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let mut bindings: HashMap<Vec<Chord>, Bound> = config
            .preset
            .bindings()
            .iter()
            .map(|(keys, action)| {
                let sequence = parse_sequence(keys).expect("preset bindings parse");
                (sequence, Bound::Action(*action))
            })
            .collect();

        // The user's bindings, kept apart for now so that plugin keys can
        // give way to them.
        let mut chosen: Vec<(Vec<Chord>, Option<Bound>)> = Vec::new();

        for (keys, action_name) in &config.bind {
            let sequence = match parse_sequence(keys) {
                Ok(sequence) => sequence,
                Err(error) => {
                    warnings.push(format!("keymap: {error}"));
                    continue;
                }
            };
            if action_name == "none" {
                chosen.push((sequence, None));
            } else if let Some(action) = Action::from_name(action_name) {
                chosen.push((sequence, Some(Bound::Action(action))));
            } else if commands.iter().any(|command| command.name == action_name) {
                chosen.push((sequence, Some(Bound::Command(action_name.clone()))));
            } else {
                warnings.push(format!(
                    "keymap: unknown action {action_name:?} for {keys:?}"
                ));
            }
        }
        for (sequence, bound) in &chosen {
            match bound {
                Some(bound) => bindings.insert(sequence.clone(), bound.clone()),
                None => bindings.remove(sequence),
            };
        }

        // A plugin's key applies when the sequence is free: not bound, not
        // unbound by the user, and neither the start of another binding nor
        // an extension of one.
        for command in commands {
            let Some(keys) = command.key else { continue };
            let sequence = match parse_sequence(keys) {
                Ok(sequence) => sequence,
                Err(error) => {
                    warnings.push(format!("plugin command {:?}: {error}", command.name));
                    continue;
                }
            };
            let overlaps =
                |other: &Vec<Chord>| other.starts_with(&sequence) || sequence.starts_with(other);
            let taken =
                bindings.keys().any(overlaps) || chosen.iter().any(|(other, _)| overlaps(other));
            if !taken {
                bindings.insert(sequence, Bound::Command(command.name.to_string()));
            }
        }

        // A binding that is also the start of a longer one would fire before
        // the longer one could ever be typed.
        for sequence in bindings.keys() {
            let shadowed_by = (1..sequence.len()).find(|n| bindings.contains_key(&sequence[..*n]));
            if let Some(n) = shadowed_by {
                warnings.push(format!(
                    "keymap: {:?} can never fire because {:?} is bound",
                    display_sequence(sequence),
                    display_sequence(&sequence[..n]),
                ));
            }
        }
        warnings.sort();

        (Self { bindings }, warnings)
    }

    /// The key sequences bound to `action`, shortest first, as text.
    pub fn keys_for(&self, action: Action) -> Vec<String> {
        self.keys_bound_to(&Bound::Action(action))
    }

    /// The key sequences bound to a plugin command, shortest first, as text.
    pub fn keys_for_command(&self, name: &str) -> Vec<String> {
        self.keys_bound_to(&Bound::Command(name.to_string()))
    }

    fn keys_bound_to(&self, wanted: &Bound) -> Vec<String> {
        let mut keys: Vec<String> = self
            .bindings
            .iter()
            .filter(|(_, bound)| *bound == wanted)
            .map(|(sequence, _)| display_sequence(sequence))
            .collect();
        keys.sort_by(|a, b| a.chars().count().cmp(&b.chars().count()).then(a.cmp(b)));
        keys
    }

    /// What can follow the keys pressed so far: the keys still to press, as
    /// text, and what they lead to. In the order of the keys.
    pub fn continuations(&self, prefix: &[Chord]) -> Vec<(String, Lookup<'_>)> {
        let mut found: Vec<(String, Lookup<'_>)> = self
            .bindings
            .iter()
            .filter(|(sequence, _)| sequence.len() > prefix.len() && sequence.starts_with(prefix))
            .map(|(sequence, bound)| {
                (
                    display_sequence(&sequence[prefix.len()..]),
                    match bound {
                        Bound::Action(action) => Lookup::Action(*action),
                        Bound::Command(name) => Lookup::Command(name),
                    },
                )
            })
            .collect();
        // Lower case before upper, as on the keyboard: g before G.
        found.sort_by(|(a, _), (b, _)| {
            a.to_lowercase()
                .cmp(&b.to_lowercase())
                .then_with(|| b.cmp(a))
        });
        found
    }

    pub fn lookup(&self, sequence: &[Chord]) -> Lookup<'_> {
        match self.bindings.get(sequence) {
            Some(Bound::Action(action)) => return Lookup::Action(*action),
            Some(Bound::Command(name)) => return Lookup::Command(name),
            None => {}
        }
        let is_prefix = self
            .bindings
            .keys()
            .any(|bound| bound.len() > sequence.len() && bound.starts_with(sequence));
        if is_prefix {
            Lookup::Prefix
        } else {
            Lookup::Unbound
        }
    }
}

pub fn display_sequence(sequence: &[Chord]) -> String {
    sequence
        .iter()
        .map(Chord::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seq(text: &str) -> Vec<Chord> {
        parse_sequence(text).unwrap()
    }

    #[test]
    fn what_can_follow_a_prefix_is_listed() {
        let (keymap, _) = Keymap::build(&KeymapConfig::default());
        let after_g = keymap.continuations(&seq("g"));
        let keys: Vec<&str> = after_g.iter().map(|(keys, _)| keys.as_str()).collect();
        assert_eq!(
            keys,
            [
                "#", "/", "=", "b", "c", "d", "e", "f", "g", "h", "i", "l", "L", "m", "o", "p",
                "r", "R", "s", "t", "T", "X"
            ]
        );
        assert_eq!(after_g[8].1, Lookup::Action(Action::CursorTop));
        assert!(keymap.continuations(&seq("g g")).is_empty());
        assert!(keymap.continuations(&seq("j")).is_empty());
        // With nothing pressed, everything can follow.
        assert!(keymap.continuations(&[]).len() > 40);
    }

    #[test]
    fn parses_modifiers_and_named_keys() {
        assert_eq!(
            Chord::parse("ctrl+d").unwrap(),
            Chord {
                ctrl: true,
                alt: false,
                shift: false,
                key: KeyName::Char('d')
            }
        );
        assert_eq!(
            Chord::parse("Shift+Delete").unwrap(),
            Chord {
                ctrl: false,
                alt: false,
                shift: true,
                key: KeyName::Delete
            }
        );
        assert_eq!(Chord::parse("f2").unwrap().key, KeyName::F(2));
        assert_eq!(Chord::parse("+").unwrap().key, KeyName::Char('+'));
        assert_eq!(Chord::parse("ctrl++").unwrap().key, KeyName::Char('+'));
        assert!(Chord::parse("ctrl+nonsense").is_err());
        assert!(Chord::parse("f99").is_err());
    }

    #[test]
    fn shift_folds_into_characters() {
        assert_eq!(Chord::parse("shift+g").unwrap(), Chord::parse("G").unwrap());
        assert_eq!(
            Chord::parse("ctrl+shift+n").unwrap(),
            Chord::parse("ctrl+N").unwrap()
        );
    }

    #[test]
    fn display_round_trips() {
        for text in [
            "ctrl+d",
            "G",
            "shift+delete",
            "alt+left",
            "f5",
            "space",
            ".",
        ] {
            assert_eq!(Chord::parse(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn vim_preset_has_sequences() {
        let (keymap, warnings) = Keymap::build(&KeymapConfig::default());
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(keymap.lookup(&seq("j")), Lookup::Action(Action::CursorDown));
        assert_eq!(keymap.lookup(&seq("g")), Lookup::Prefix);
        assert_eq!(
            keymap.lookup(&seq("g g")),
            Lookup::Action(Action::CursorTop)
        );
        assert_eq!(keymap.lookup(&seq("g z")), Lookup::Unbound);
        assert_eq!(keymap.lookup(&seq("ctrl+f12")), Lookup::Unbound);
    }

    #[test]
    fn conventional_preset_builds_cleanly() {
        let config = KeymapConfig {
            preset: Preset::Conventional,
            ..KeymapConfig::default()
        };
        let (keymap, warnings) = Keymap::build(&config);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(keymap.lookup(&seq("ctrl+c")), Lookup::Action(Action::Yank));
        assert_eq!(
            keymap.lookup(&seq("ctrl+shift+n")),
            Lookup::Action(Action::NewDir)
        );
        assert_eq!(keymap.lookup(&seq("j")), Lookup::Unbound);
    }

    #[test]
    fn action_names_are_unique_and_round_trip() {
        for action in Action::ALL {
            assert_eq!(Action::from_name(action.name()), Some(*action));
            assert!(!action.title().is_empty());
        }
        let mut names: Vec<_> = Action::ALL.iter().map(|a| a.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Action::ALL.len());
        assert_eq!(Action::from_name("Cursor_Down"), None);
    }

    #[test]
    fn lists_the_keys_bound_to_an_action() {
        let (keymap, _) = Keymap::build(&KeymapConfig::default());
        assert_eq!(keymap.keys_for(Action::CursorDown), ["j", "down"]);
        assert_eq!(keymap.keys_for(Action::CursorTop), ["g g", "home"]);
        assert_eq!(keymap.keys_for(Action::CommandPalette), [":"]);

        let mut config = KeymapConfig::default();
        config.bind.insert("q".into(), "none".into());
        let (keymap, _) = Keymap::build(&config);
        assert!(keymap.keys_for(Action::Quit).is_empty());
    }

    #[test]
    fn overrides_rebind_unbind_and_warn() {
        let mut config = KeymapConfig::default();
        config.bind.insert("q".into(), "none".into());
        config.bind.insert("ctrl+q".into(), "quit".into());
        config.bind.insert("s s".into(), "go_home".into());
        config.bind.insert("y".into(), "no_such_action".into());
        config.bind.insert("ctrl+wat".into(), "quit".into());
        // "g" would shadow the preset's "g g" and "g h".
        config.bind.insert("g".into(), "cursor_top".into());

        let (keymap, warnings) = Keymap::build(&config);

        assert_eq!(keymap.lookup(&seq("q")), Lookup::Unbound);
        assert_eq!(keymap.lookup(&seq("ctrl+q")), Lookup::Action(Action::Quit));
        assert_eq!(keymap.lookup(&seq("s s")), Lookup::Action(Action::GoHome));
        assert_eq!(keymap.lookup(&seq("y")), Lookup::Action(Action::Yank));
        // Every preset sequence that starts with "g" is reported, plus the
        // two bad overrides.
        let shadowed = warnings.iter().filter(|w| w.contains("can never fire"));
        assert_eq!(shadowed.count(), warnings.len() - 2, "{warnings:?}");
        assert!(warnings.iter().any(|w| w.contains("no_such_action")));
        assert!(warnings.iter().any(|w| w.contains("wat")));
        assert!(warnings.iter().any(|w| w.contains("\"g g\"")));
        assert!(warnings.iter().any(|w| w.contains("\"g h\"")));
    }

    #[test]
    fn plugin_commands_are_bound_by_name_and_by_their_own_key() {
        let commands = [
            PluginCommand {
                name: "git-status",
                key: Some("g x"),
            },
            PluginCommand {
                name: "greedy",
                key: Some("j"),
            },
            PluginCommand {
                name: "prefix",
                key: Some("g"),
            },
            PluginCommand {
                name: "longer",
                key: Some("j j"),
            },
            PluginCommand {
                name: "late",
                key: Some("g x"),
            },
            PluginCommand {
                name: "plain",
                key: None,
            },
            PluginCommand {
                name: "refused",
                key: Some("ctrl+f9"),
            },
            PluginCommand {
                name: "moved",
                key: Some("ctrl+f8"),
            },
            PluginCommand {
                name: "broken",
                key: Some("ctrl+nothing+x"),
            },
        ];
        let config = KeymapConfig {
            preset: Preset::Vim,
            bind: BTreeMap::from([
                ("ctrl+f7".to_string(), "plain".to_string()),
                ("ctrl+f9".to_string(), "none".to_string()),
                ("ctrl+f8".to_string(), "refresh".to_string()),
                ("ctrl+f6".to_string(), "moved".to_string()),
                ("ctrl+f5".to_string(), "no-such-command".to_string()),
            ]),
        };
        let (keymap, warnings) = Keymap::build_with(&config, &commands);

        assert_eq!(keymap.lookup(&seq("g x")), Lookup::Command("git-status"));
        assert_eq!(keymap.keys_for_command("git-status"), ["g x"]);
        assert_eq!(keymap.lookup(&seq("ctrl+f7")), Lookup::Command("plain"));
        assert_eq!(keymap.lookup(&seq("ctrl+f6")), Lookup::Command("moved"));

        // Existing bindings are never taken over or cut off.
        assert_eq!(keymap.lookup(&seq("j")), Lookup::Action(Action::CursorDown));
        assert_eq!(keymap.lookup(&seq("g")), Lookup::Prefix);
        assert_eq!(
            keymap.lookup(&seq("g g")),
            Lookup::Action(Action::CursorTop)
        );
        assert!(keymap.keys_for_command("greedy").is_empty());
        assert!(keymap.keys_for_command("prefix").is_empty());
        assert!(keymap.keys_for_command("longer").is_empty());
        assert!(
            keymap.keys_for_command("late").is_empty(),
            "first come, first served"
        );

        // What the user says about a key wins over a plugin's wish for it.
        assert_eq!(keymap.lookup(&seq("ctrl+f9")), Lookup::Unbound);
        assert_eq!(
            keymap.lookup(&seq("ctrl+f8")),
            Lookup::Action(Action::Refresh)
        );
        assert_eq!(keymap.keys_for_command("moved"), ["ctrl+f6"]);

        assert_eq!(warnings.len(), 2, "{warnings:#?}");
        assert!(warnings[0].contains("unknown action \"no-such-command\""));
        assert!(warnings[1].starts_with("plugin command \"broken\":"));

        // Without the plugins their names are unknown.
        let (_, warnings) = Keymap::build(&config);
        assert_eq!(warnings.len(), 3, "{warnings:#?}");
    }
}
