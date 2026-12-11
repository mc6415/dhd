//! DHD's configuration: theme, layout, general behaviour and keymap, read
//! from a TOML file. UI-free, like the core.

pub mod draft;
pub mod keymap;
pub mod look;
pub mod themes;

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::{self, Deserializer};

pub use keymap::{Action, Chord, KeyName, Keymap, KeymapConfig, Lookup, PluginCommand, Preset};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{}: {message}", path.display())]
    Parse { path: PathBuf, message: String },
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub theme: Theme,
    pub window: Window,
    pub layout: Layout,
    pub sidebar: Sidebar,
    pub keymap: KeymapConfig,
}

impl Config {
    /// `$XDG_CONFIG_HOME/dhd/config.toml`, usually `~/.config/dhd/config.toml`.
    pub fn default_path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("dhd").join("config.toml"))
    }

    /// Loads the config file. A missing file is not an error: it yields the
    /// defaults.
    pub fn load(path: &Path) -> Result<Self, Error> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|message| Error::Parse {
                path: path.to_path_buf(),
                message,
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(Error::Read {
                path: path.to_path_buf(),
                source,
            }),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut config: Config = toml::from_str(text).map_err(|e| e.message().to_string())?;
        // What `[theme]` writes down itself is kept as written, whatever
        // theme is in use.
        if let Ok(table) = toml::from_str::<toml::Table>(text)
            && let Some(theme) = table.get("theme").and_then(toml::Value::as_table)
        {
            config.theme.written = theme.keys().cloned().collect();
        }
        config.general.validate()?;
        config.layout.validate()?;
        config.theme.validate()?;
        config.window.validate()?;
        Ok(config)
    }
}

/// What a sort order chosen while running applies to.
/// What opening a program does: a compiled one, a script that may be
/// run, a `.desktop` launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Programs {
    /// Asks first, with a terminal on offer.
    #[default]
    Ask,
    /// Runs it. One not yet marked as runnable is still asked about.
    Run,
    /// Hands it to the desktop like any other file.
    Open,
}

/// What opening an archive does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Archives {
    /// Goes inside, as into a folder, to look and to copy things out.
    #[default]
    Browse,
    /// Hands it to the desktop's application for archives.
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortScope {
    /// The folder it was chosen in, which keeps it between runs.
    #[default]
    Folder,
    /// Every folder, until the program closes.
    Everywhere,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Name,
    Size,
    Modified,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    /// Whether dotfiles are shown at startup.
    pub show_hidden: bool,
    pub dirs_first: bool,
    pub sort: Sort,
    pub sort_reverse: bool,
    /// The kind of archive "compress" offers, as a name ending without the
    /// dot. One of [`ARCHIVE_FORMATS`].
    pub archive_format: String,
    /// After the first key of a longer binding, show what can follow.
    pub key_hints: bool,
    /// How long to wait before showing them, in milliseconds, so that keys
    /// typed from memory bring nothing up.
    pub key_hint_delay: u64,
    /// Started without a folder, open the tabs the last run closed with.
    pub restore_tabs: bool,
    /// What sorting with the keys or the column titles applies to.
    pub sort_scope: SortScope,
    /// Whether the drives picker lists the places and bookmarks too, as
    /// one list of everywhere there is to go.
    pub all_destinations: bool,
    /// The terminal "open a terminal here" starts, with any arguments.
    /// Empty looks for one: `$TERMINAL`, then the usual ones.
    pub terminal: String,
    /// What opening a program does.
    pub programs: Programs,
    /// Whether files can be dragged out of the window and dropped into it.
    pub drag_and_drop: bool,
    /// Whether files copied and cut go on the desktop's clipboard, and
    /// files there are pasted: so that it works with other file managers.
    pub clipboard: bool,
    /// Whether the desktop is asked to show a notification when a long
    /// operation ends while the window is not the one in front.
    pub notify: bool,
    /// How many seconds an operation must have run to be worth one.
    pub notify_after: u64,
    /// Whether what is running is listed in a panel in the window, each
    /// operation with how far along it is.
    pub progress_panel: bool,
    /// Whether what is running is shown by the desktop too while the
    /// window is not the one in front: Plasma's job popup, or a
    /// notification with a bar.
    pub desktop_progress: bool,
    /// How many seconds an operation must have run to be shown in either.
    pub progress_after: u64,
    /// Whether something refused for want of permission is offered to be
    /// done as the administrator.
    pub offer_admin: bool,
    /// Whether the size column says what each folder holds, added up in
    /// the background.
    pub folder_sizes: bool,
    /// What opening an archive does.
    pub archives: Archives,
    /// Whether the grid shows pictures of what files hold, kept in the
    /// desktop's shared thumbnail store.
    pub thumbnails: bool,
}

/// The archive kinds `general.archive_format` accepts.
pub const ARCHIVE_FORMATS: [&str; 8] = [
    "zip", "7z", "tar", "tar.gz", "tgz", "tar.bz2", "tar.xz", "tar.zst",
];

impl General {
    fn validate(&self) -> Result<(), String> {
        if ARCHIVE_FORMATS.contains(&self.archive_format.as_str()) {
            Ok(())
        } else {
            Err(format!(
                "general.archive_format must be one of: {}",
                ARCHIVE_FORMATS.join(", ")
            ))
        }
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            show_hidden: false,
            dirs_first: true,
            sort: Sort::Name,
            sort_reverse: false,
            archive_format: "zip".to_string(),
            key_hints: true,
            key_hint_delay: 350,
            restore_tabs: false,
            sort_scope: SortScope::Folder,
            all_destinations: false,
            terminal: String::new(),
            programs: Programs::Ask,
            drag_and_drop: true,
            clipboard: true,
            notify: true,
            notify_after: 5,
            progress_panel: true,
            desktop_progress: true,
            progress_after: 2,
            offer_admin: true,
            folder_sizes: true,
            thumbnails: true,
            archives: Archives::Browse,
        }
    }
}

/// A pane of the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pane {
    Sidebar,
    Files,
    Preview,
}

/// How the files pane is arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// One file list.
    #[default]
    Single,
    /// Two independent file lists side by side.
    Dual,
    /// The parent folder in a column beside the file list.
    Miller,
}

/// How a file list is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// A line each, with size and date.
    #[default]
    List,
    /// A grid of icons, with pictures of what the files hold.
    Grid,
}

/// The numbers beside the entries of a list, for a number typed before a
/// key that moves the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Numbers {
    /// None.
    #[default]
    Off,
    /// How far each entry is from the cursor, as vim's `relativenumber`.
    /// The entry under the cursor has its place in the list.
    Relative,
    /// Each entry's place in the list, counted from one.
    Absolute,
}

impl Numbers {
    /// The one the key for them turns to after this.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Relative,
            Self::Relative => Self::Absolute,
            Self::Absolute => Self::Off,
        }
    }
}

/// The icon sizes the grid steps through.
pub const GRID_ICON_SIZES: [u32; 6] = [48, 64, 96, 128, 192, 256];

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    /// Panes from left to right. Leave one out to hide it; `files` is
    /// required.
    pub panes: Vec<Pane>,
    pub mode: Mode,
    pub sidebar_width: f32,
    pub preview_width: f32,
    /// Width of the parent-folder column in `miller` mode.
    pub parent_width: f32,
    /// How folders are shown that have not been switched with the keys.
    pub view: View,
    /// How many pixels across the icons of the grid are, to start with.
    pub grid_icon_size: u32,
    /// The numbers beside the entries of a list.
    pub numbers: Numbers,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            panes: vec![Pane::Sidebar, Pane::Files, Pane::Preview],
            mode: Mode::Single,
            sidebar_width: 180.0,
            preview_width: 300.0,
            parent_width: 200.0,
            view: View::List,
            grid_icon_size: 96,
            numbers: Numbers::Off,
        }
    }
}

impl Layout {
    fn validate(&self) -> Result<(), String> {
        for pane in [Pane::Sidebar, Pane::Files, Pane::Preview] {
            let count = self.panes.iter().filter(|p| **p == pane).count();
            if count > 1 {
                return Err(format!("layout.panes lists {pane:?} more than once"));
            }
            if pane == Pane::Files && count == 0 {
                return Err("layout.panes must include \"files\"".to_string());
            }
        }
        for (name, width) in [
            ("sidebar_width", self.sidebar_width),
            ("preview_width", self.preview_width),
            ("parent_width", self.parent_width),
        ] {
            if !(60.0..=2000.0).contains(&width) {
                return Err(format!("layout.{name} must be between 60 and 2000"));
            }
        }
        if !(32..=512).contains(&self.grid_icon_size) {
            return Err("layout.grid_icon_size must be between 32 and 512".to_string());
        }
        Ok(())
    }
}

/// An sRGB colour with alpha, written in the config as `#rgb`, `#rrggbb` or
/// `#rrggbbaa`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let bad = || format!("invalid colour {text:?}: expected #rgb, #rrggbb or #rrggbbaa");
        let hex = text.strip_prefix('#').ok_or_else(bad)?;
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| bad());
        match hex.len() {
            3 => {
                let nibble = |i: usize| {
                    u8::from_str_radix(&hex[i..i + 1], 16)
                        .map(|n| n * 17)
                        .map_err(|_| bad())
                };
                Ok(Self::rgb(nibble(0)?, nibble(1)?, nibble(2)?))
            }
            6 => Ok(Self::rgb(byte(0)?, byte(2)?, byte(4)?)),
            8 => Ok(Self {
                r: byte(0)?,
                g: byte(2)?,
                b: byte(4)?,
                a: byte(6)?,
            }),
            _ => Err(bad()),
        }
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)?;
        if self.a != 255 {
            write!(f, "{:02x}", self.a)?;
        }
        Ok(())
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Color::parse(&text).map_err(de::Error::custom)
    }
}

/// What the sidebar lists.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sidebar {
    /// The places at the top, in order. Left out, they are Home, the usual
    /// folders of the desktop that exist, the root, the files opened lately
    /// and the trash; written out, the list is taken as written.
    pub places: Option<Vec<PlaceConfig>>,
}

/// One place in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceConfig {
    /// What it is listed as. Left out, the folder's own name.
    pub name: Option<String>,
    /// The folder. `~` stands for the home folder.
    pub path: String,
}

/// Which window buttons the header shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Buttons {
    /// What suits the desktop: none where windows are tiled, all otherwise.
    #[default]
    Auto,
    None,
    Close,
    All,
}

/// The window's frame. Read when the window opens.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Window {
    /// The desktop's own title bar. Off, DHD's header takes its place.
    pub decorations: bool,
    pub buttons: Buttons,
    /// How round the window's corners are without a title bar; 0 is square.
    pub corner_radius: f32,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            decorations: false,
            buttons: Buttons::Auto,
            corner_radius: 10.0,
        }
    }
}

impl Window {
    fn validate(&self) -> Result<(), String> {
        if !(0.0..=32.0).contains(&self.corner_radius) {
            return Err("window.corner_radius must be between 0 and 32".to_string());
        }
        Ok(())
    }
}

/// Where in the window something that floats over it is put: one of nine
/// places, written `top-left`, `top`, `top-right`, `left`, `center`,
/// `right`, `bottom-left`, `bottom`, `bottom-right`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    TopLeft,
    Top,
    TopRight,
    Left,
    #[serde(alias = "centre", alias = "middle")]
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Place {
    /// Row by row, as they lie in the window.
    pub const ALL: [Place; 9] = [
        Place::TopLeft,
        Place::Top,
        Place::TopRight,
        Place::Left,
        Place::Center,
        Place::Right,
        Place::BottomLeft,
        Place::Bottom,
        Place::BottomRight,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Place::TopLeft => "top-left",
            Place::Top => "top",
            Place::TopRight => "top-right",
            Place::Left => "left",
            Place::Center => "center",
            Place::Right => "right",
            Place::BottomLeft => "bottom-left",
            Place::Bottom => "bottom",
            Place::BottomRight => "bottom-right",
        }
    }

    /// Reads a place as a theme or the config writes it. The two words
    /// may come either way round and with a space between: `right top`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_ascii_lowercase();
        let (mut across, mut down) = (None, None);
        for word in text.split(['-', ' ', '_']).filter(|word| !word.is_empty()) {
            match word {
                "left" if across.is_none() => across = Some(-1),
                "right" if across.is_none() => across = Some(1),
                "top" if down.is_none() => down = Some(-1),
                "bottom" if down.is_none() => down = Some(1),
                "center" | "centre" | "middle" => {}
                _ => return None,
            }
        }
        if text.is_empty() {
            return None;
        }
        Self::ALL.into_iter().find(|place| {
            (place.across(), place.down()) == (across.unwrap_or(0), down.unwrap_or(0))
        })
    }

    /// Which side it is on: -1 the left, 0 the middle, 1 the right.
    pub fn across(self) -> i8 {
        match self {
            Place::TopLeft | Place::Left | Place::BottomLeft => -1,
            Place::Top | Place::Center | Place::Bottom => 0,
            Place::TopRight | Place::Right | Place::BottomRight => 1,
        }
    }

    /// How far down it is: -1 the top, 0 the middle, 1 the bottom.
    pub fn down(self) -> i8 {
        match self {
            Place::TopLeft | Place::Top | Place::TopRight => -1,
            Place::Left | Place::Center | Place::Right => 0,
            Place::BottomLeft | Place::Bottom | Place::BottomRight => 1,
        }
    }
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    /// Font family name. Empty means the toolkit's default font.
    pub font: String,
    pub font_size: f32,
    /// Height of one row in the file list and sidebar; sets the density.
    pub row_height: f32,

    /// The theme: `auto` to follow the desktop, or the name of a theme file
    /// in the `themes` folder or of a built-in theme. See [`themes`].
    pub name: String,
    /// The keys that are written in the config file. They stay as written
    /// over whatever a theme says.
    #[serde(skip)]
    pub written: Vec<String>,
    /// How round the highlights and buttons are; 0 is square.
    pub radius: f32,
    /// Where the icons of files, folders and places come from: `dhd` for
    /// the built-in drawings, `desktop` for the desktop's icon theme, or
    /// the name of an installed icon theme.
    pub icons: String,
    /// Whether the desktop is asked to blur what shows through the window,
    /// where the background lets anything through.
    pub blur: bool,
    /// Where the key hints come up.
    pub hints_position: Place,
    /// Where the list of running operations comes up.
    pub jobs_position: Place,
    /// Where the command palette and the other pickers come up.
    pub picker_position: Place,

    /// Background of the file list.
    pub background: Color,
    /// Background of the sidebar, preview pane and bars.
    pub surface: Color,
    pub text: Color,
    /// Secondary text: sizes, dates, hints.
    pub muted: Color,
    /// Directories, the active place and focus highlights.
    pub accent: Color,
    /// Background of the row under the cursor.
    pub selection: Color,
    /// Text of marked entries.
    pub marked: Color,
    /// Background behind the part of a name that matches the search.
    pub search: Color,
    pub border: Color,
    /// Errors and destructive prompts.
    pub danger: Color,
    /// Background of what floats over the window: menus, dialogs, the
    /// command palette, key hints and the list of running operations.
    pub popup: Color,

    /// Colour theme for code in the preview pane: a theme name, or `auto` to
    /// follow whether `surface` is dark or light.
    pub syntax: String,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            font: String::new(),
            font_size: 14.0,
            row_height: 28.0,
            name: themes::AUTO.to_string(),
            written: Vec::new(),
            radius: 7.0,
            icons: "dhd".to_string(),
            blur: true,
            hints_position: Place::BottomRight,
            jobs_position: Place::BottomRight,
            picker_position: Place::Top,
            background: Color::rgb(0x14, 0x18, 0x1d),
            surface: Color::rgb(0x1a, 0x20, 0x27),
            text: Color::rgb(0xd7, 0xdd, 0xe5),
            muted: Color::rgb(0x7d, 0x88, 0x96),
            accent: Color::rgb(0x4f, 0xb3, 0xd9),
            selection: Color::rgb(0x24, 0x38, 0x4a),
            marked: Color::rgb(0xe0, 0xaf, 0x68),
            search: Color::rgb(0x5c, 0x4a, 0x1f),
            border: Color::rgb(0x2a, 0x32, 0x3c),
            danger: Color::rgb(0xe0, 0x6c, 0x75),
            popup: Color::rgb(0x1a, 0x20, 0x27),
            syntax: "auto".to_string(),
        }
    }
}

impl Theme {
    fn validate(&self) -> Result<(), String> {
        if !(6.0..=72.0).contains(&self.font_size) {
            return Err("theme.font_size must be between 6 and 72".to_string());
        }
        if !(12.0..=200.0).contains(&self.row_height) {
            return Err("theme.row_height must be between 12 and 200".to_string());
        }
        if !(0.0..=24.0).contains(&self.radius) {
            return Err("theme.radius must be between 0 and 24".to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
    }

    #[test]
    fn missing_file_gives_defaults() {
        let config = Config::load(Path::new("/nonexistent/dhd/config.toml")).unwrap();
        assert_eq!(config, Config::default());
    }

    #[test]
    fn parses_a_full_config() {
        let config = Config::parse(
            r##"
            [general]
            show_hidden = true
            sort = "modified"

            [theme]
            font = "Inter"
            font_size = 15
            syntax = "Nord"
            accent = "#f80"
            background = "#10203040"

            [layout]
            panes = ["preview", "files"]
            mode = "miller"
            preview_width = 420

            [keymap]
            preset = "conventional"

            [keymap.bind]
            "ctrl+j" = "cursor_down"
            "##,
        )
        .unwrap();

        assert!(config.general.show_hidden);
        assert_eq!(config.general.sort, Sort::Modified);
        assert_eq!(config.theme.font, "Inter");
        assert_eq!(config.theme.font_size, 15.0);
        assert_eq!(config.theme.syntax, "Nord");
        assert_eq!(Theme::default().syntax, "auto");
        assert_eq!(config.theme.accent, Color::rgb(0xff, 0x88, 0x00));
        assert_eq!(
            config.theme.background,
            Color {
                r: 0x10,
                g: 0x20,
                b: 0x30,
                a: 0x40
            }
        );
        assert_eq!(config.theme.text, Theme::default().text);
        assert_eq!(config.layout.panes, [Pane::Preview, Pane::Files]);
        assert_eq!(config.layout.preview_width, 420.0);
        assert_eq!(config.layout.mode, Mode::Miller);
        assert_eq!(config.layout.parent_width, 200.0);
        assert_eq!(config.keymap.preset, Preset::Conventional);
        assert_eq!(config.keymap.bind["ctrl+j"], "cursor_down");
    }

    #[test]
    fn rejects_bad_values() {
        for text in [
            "[theme]\naccent = \"blue\"",
            "[theme]\naccent = \"#12345\"",
            "[theme]\nfont_size = 500",
            "[layout]\npanes = [\"sidebar\", \"preview\"]",
            "[layout]\npanes = [\"files\", \"files\"]",
            "[layout]\npanes = [\"files\", \"terminal\"]",
            "[layout]\nmode = \"triple\"",
            "[layout]\nparent_width = 5",
            "[keymap]\npreset = \"emacs\"",
            "[typo]\nx = 1",
            "[theme]\ncolour = \"#fff\"",
        ] {
            assert!(Config::parse(text).is_err(), "should reject: {text}");
        }
    }

    #[test]
    fn colour_display_round_trips() {
        for text in ["#4fb3d9", "#10203040"] {
            assert_eq!(Color::parse(text).unwrap().to_string(), text);
        }
    }
}
