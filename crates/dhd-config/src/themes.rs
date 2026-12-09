//! Themes: the look, kept in CSS files.
//!
//! A theme is a stylesheet of custom properties:
//!
//! ```css
//! :root {
//!   --background: #2e3440;
//!   --text: #d8dee9;
//!   --accent: #88c0d0;
//! }
//! ```
//!
//! Background, text and accent are needed, and what else is left out is
//! worked out from those three. A theme may go on to restyle parts of the
//! window with rules of its own (`.sidebar { background: … }`): see
//! [`crate::look`]. `var(--other)` and
//! `@import` work. So do GTK's `@define-color` lines under libadwaita's
//! names, which makes the colours Matugen and the like write for GTK
//! programs a theme as they stand.
//!
//! Which theme is used is `name` in `[theme]`. A name is looked for in the
//! `themes` folder beside the config file, then among the built-in ones.
//! `auto`, the default, follows the desktop: a `theme.css` beside the config
//! file if there is one, else GTK 4's colours, else the built-in look.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use crate::look::{Look, RawRule};
use crate::{Color, Place, Theme};

/// What floats over the window and can be put somewhere else in it: the
/// key hints, the list of running operations, and the command palette
/// with the other pickers. A theme writes `--hints-position`, the config
/// `hints_position`, and so on.
pub const PLACED: [&str; 3] = ["hints", "jobs", "picker"];

/// The names of the colours, as written in `[theme]` and, with two dashes
/// in front, in a theme file.
pub const COLORS: [&str; 11] = [
    "background",
    "surface",
    "text",
    "muted",
    "accent",
    "selection",
    "marked",
    "search",
    "border",
    "danger",
    "popup",
];

/// The name that follows the desktop.
pub const AUTO: &str = "auto";
/// The built-in look, and what everything falls back to.
pub const DEFAULT: &str = "dhd-dark";

/// The themes that come with DHD.
const BUILTIN: [(&str, &str); 13] = [
    ("dhd-dark", include_str!("../themes/dhd-dark.css")),
    ("dhd-light", include_str!("../themes/dhd-light.css")),
    (
        "catppuccin-latte",
        include_str!("../themes/catppuccin-latte.css"),
    ),
    (
        "catppuccin-mocha",
        include_str!("../themes/catppuccin-mocha.css"),
    ),
    ("dracula", include_str!("../themes/dracula.css")),
    ("everforest", include_str!("../themes/everforest.css")),
    ("gruvbox-dark", include_str!("../themes/gruvbox-dark.css")),
    ("gruvbox-light", include_str!("../themes/gruvbox-light.css")),
    ("nord", include_str!("../themes/nord.css")),
    ("rose-pine", include_str!("../themes/rose-pine.css")),
    (
        "solarized-dark",
        include_str!("../themes/solarized-dark.css"),
    ),
    (
        "solarized-light",
        include_str!("../themes/solarized-light.css"),
    ),
    ("tokyo-night", include_str!("../themes/tokyo-night.css")),
];

/// `amount` of the way from `from` to `to`.
fn mix(from: Color, to: Color, amount: f32) -> Color {
    let channel = |a: u8, b: u8| {
        (f32::from(a) + (f32::from(b) - f32::from(a)) * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::rgb(
        channel(from.r, to.r),
        channel(from.g, to.g),
        channel(from.b, to.b),
    )
}

fn is_dark(color: Color) -> bool {
    0.299 * f32::from(color.r) + 0.587 * f32::from(color.g) + 0.114 * f32::from(color.b) < 128.0
}

/// What a theme file says, with the colours it leaves out worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// All eleven colours, in the order of [`COLORS`].
    pub colors: [Color; 11],
    pub font: Option<String>,
    pub font_size: Option<f32>,
    pub row_height: Option<f32>,
    pub radius: Option<f32>,
    pub syntax: Option<String>,
    /// The icons to use: `dhd`, `desktop` or an icon theme's name.
    pub icons: Option<String>,
    /// Whether what shows through the window is blurred: `on` or `off`.
    pub blur: Option<bool>,
    /// Where each of [`PLACED`] is put, for those the theme places.
    pub places: [Option<Place>; 3],
    /// The rules for parts of the window, as written.
    pub(crate) rules: Vec<RawRule>,
    /// Every custom property, as written, for the rules to draw on.
    pub(crate) defined: HashMap<String, String>,
}

/// A colour as CSS writes it: `#hex`, `rgb(…)`, `rgba(…)`, `hsl(…)`, or
/// `black`, `white`.
pub(crate) fn css_color(value: &str) -> Option<Color> {
    let value = value.trim();
    if value.starts_with('#') {
        return Color::parse(value).ok();
    }
    // The colours CSS has had names for longest.
    let named = match value.to_ascii_lowercase().as_str() {
        "black" => Some((0, 0, 0)),
        "white" => Some((255, 255, 255)),
        "red" => Some((255, 0, 0)),
        "lime" => Some((0, 255, 0)),
        "blue" => Some((0, 0, 255)),
        "yellow" => Some((255, 255, 0)),
        "aqua" | "cyan" => Some((0, 255, 255)),
        "fuchsia" | "magenta" => Some((255, 0, 255)),
        "gray" | "grey" => Some((128, 128, 128)),
        "silver" => Some((192, 192, 192)),
        "maroon" => Some((128, 0, 0)),
        "green" => Some((0, 128, 0)),
        "navy" => Some((0, 0, 128)),
        "olive" => Some((128, 128, 0)),
        "teal" => Some((0, 128, 128)),
        "purple" => Some((128, 0, 128)),
        "orange" => Some((255, 165, 0)),
        _ => None,
    };
    if let Some((r, g, b)) = named {
        return Some(Color::rgb(r, g, b));
    }
    let (function, inner) = value.strip_suffix(')')?.split_once('(')?;
    let function = function.trim().to_ascii_lowercase();
    // A percentage is kept as its number; what it is a percentage of
    // depends on the function.
    let written: Vec<&str> = inner
        .split([',', ' ', '/'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    let parts: Vec<f32> = written
        .iter()
        .map(|part| {
            part.strip_suffix('%')
                .or_else(|| part.strip_suffix("deg"))
                .unwrap_or(part)
                .parse::<f32>()
        })
        .collect::<Result<_, _>>()
        .ok()?;
    let byte = |value: f32| value.round().clamp(0.0, 255.0) as u8;
    // How solid: a share of one, or a percentage.
    let alpha_in_percent = written.get(3).is_some_and(|part| part.ends_with('%'));
    let alpha = |parts: &[f32]| {
        parts.get(3).map_or(255, |a| {
            byte(a * if alpha_in_percent { 2.55 } else { 255.0 })
        })
    };
    match (function.as_str(), parts.as_slice()) {
        ("rgb" | "rgba", [r, g, b] | [r, g, b, _]) => Some(Color {
            r: byte(*r),
            g: byte(*g),
            b: byte(*b),
            a: alpha(&parts),
        }),
        ("hsl" | "hsla", [h, s, l] | [h, s, l, _]) => {
            let (s, l) = ((s / 100.0).clamp(0.0, 1.0), (l / 100.0).clamp(0.0, 1.0));
            let chroma = (1.0 - (2.0 * l - 1.0).abs()) * s;
            let sector = h.rem_euclid(360.0) / 60.0;
            let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
            let (r, g, b) = match sector as u8 {
                0 => (chroma, x, 0.0),
                1 => (x, chroma, 0.0),
                2 => (0.0, chroma, x),
                3 => (0.0, x, chroma),
                4 => (x, 0.0, chroma),
                _ => (chroma, 0.0, x),
            };
            let lift = l - chroma / 2.0;
            Some(Color {
                r: byte((r + lift) * 255.0),
                g: byte((g + lift) * 255.0),
                b: byte((b + lift) * 255.0),
                a: alpha(&parts),
            })
        }
        _ => None,
    }
}

fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = match rest[start + 2..].find("*/") {
            Some(end) => &rest[start + 2 + end + 2..],
            None => "",
        };
    }
    out.push_str(rest);
    out
}

/// The rules of a stylesheet: each selector with what it sets, bar the
/// custom properties, which are read apart. `file` is what complaints
/// call the sheet. At-rules and what is inside them are passed over.
pub(crate) fn rules_of(css: &str, file: &str) -> Vec<RawRule> {
    // Comments go, their line breaks stay, so that lines keep their numbers.
    let mut text = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        text.push_str(&rest[..start]);
        let end = rest[start + 2..]
            .find("*/")
            .map_or(rest.len(), |end| start + 2 + end + 2);
        text.extend(rest[start..end].chars().filter(|c| *c == '\n'));
        rest = &rest[end..];
    }
    text.push_str(rest);

    let mut rules = Vec::new();
    let mut line = 1;
    let mut depth = 0usize;
    // The piece being read, and the line its first word is on.
    let mut piece = String::new();
    let mut piece_line = 1;
    let mut open: Option<RawRule> = None;
    let declare = |open: &mut Option<RawRule>, piece: &str, at: usize| {
        let Some(rule) = open else {
            return;
        };
        let Some((property, value)) = piece.split_once(':') else {
            return;
        };
        let property = property.trim().to_ascii_lowercase();
        let value = value.trim().trim_end_matches("!important").trim();
        if !property.is_empty() && !property.starts_with("--") {
            rule.declarations
                .push((property, value.to_string(), format!("{file}:{at}")));
        }
    };
    for c in text.chars() {
        if piece.trim().is_empty() {
            piece_line = line;
        }
        match c {
            '{' => {
                depth += 1;
                if depth == 1 {
                    let selectors = piece.trim().to_string();
                    // An at-rule's block is not a rule.
                    if !selectors.starts_with('@') {
                        open = Some(RawRule {
                            selectors,
                            at: format!("{file}:{piece_line}"),
                            declarations: Vec::new(),
                        });
                    }
                }
                piece.clear();
            }
            '}' => {
                if depth == 1 {
                    declare(&mut open, &piece, piece_line);
                    if let Some(rule) = open.take()
                        && !rule.declarations.is_empty()
                    {
                        rules.push(rule);
                    }
                }
                depth = depth.saturating_sub(1);
                piece.clear();
            }
            ';' => {
                if depth == 1 {
                    declare(&mut open, &piece, piece_line);
                }
                piece.clear();
            }
            _ => piece.push(c),
        }
        if c == '\n' {
            line += 1;
        }
    }
    rules
}

/// Everything a stylesheet defines, by name and as written: custom
/// properties without their dashes, and GTK's `@define-color` names. And,
/// for a sheet written as a DHD theme, its rules.
#[derive(Debug, Default)]
struct Defined {
    values: HashMap<String, String>,
    /// Whether rules are wanted: GTK's own sheets are full of rules for
    /// GTK's widgets, which are nothing to DHD.
    with_rules: bool,
    rules: Vec<RawRule>,
}

impl Defined {
    /// Reads the declarations out of a stylesheet. Imports are handed to
    /// `import`, which reads the sheet they name, if it can. `file` is what
    /// complaints call the sheet.
    fn read(&mut self, css: &str, file: &str, import: &mut dyn FnMut(&mut Defined, &str)) {
        // After the loop, so that what a sheet imports comes before its own.
        let own_rules = if self.with_rules {
            rules_of(css, file)
        } else {
            Vec::new()
        };
        for piece in without_comments(css).split([';', '{', '}']) {
            let piece = piece.trim();
            if let Some(target) = piece.strip_prefix("@import") {
                let target = target.trim();
                let target = target
                    .strip_prefix("url(")
                    .and_then(|inner| inner.strip_suffix(')'))
                    .unwrap_or(target)
                    .trim()
                    .trim_matches(['\'', '"']);
                if !target.is_empty() && !target.contains("://") {
                    import(self, target);
                }
            } else if let Some(rest) = piece.strip_prefix("@define-color") {
                if let Some((name, value)) = rest.trim().split_once(char::is_whitespace) {
                    self.values
                        .insert(name.to_string(), value.trim().to_string());
                }
            } else if let Some(rest) = piece.strip_prefix("--")
                && let Some((name, value)) = rest.split_once(':')
            {
                self.values
                    .insert(name.trim().to_string(), value.trim().to_string());
            }
        }
        self.rules.extend(own_rules);
    }

    /// Reads a stylesheet file and the ones it imports, later lines winning.
    /// Every file looked at is noted, readable or not, so that a change to
    /// it is noticed.
    fn read_file(&mut self, path: &Path, depth: u8, files: &mut Vec<PathBuf>) {
        if depth > 6 || files.iter().any(|seen| seen == path) {
            return;
        }
        files.push(path.to_path_buf());
        let Ok(css) = fs::read_to_string(path) else {
            return;
        };
        let folder = path.parent().unwrap_or(Path::new("/")).to_path_buf();
        // An import is read where it stands, so the order of lines decides.
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.read(&css, &name, &mut |defined, target| {
            defined.read_file(&folder.join(target), depth + 1, files);
        });
    }

    /// What a name stands for, following `var(--other)` and GTK's `@other`.
    fn value(&self, name: &str) -> Option<&str> {
        let mut value = self.values.get(name)?.trim();
        for _ in 0..8 {
            if let Some(other) = value.strip_prefix('@') {
                value = self.values.get(other.trim())?.trim();
            } else if let Some(inner) = value
                .strip_prefix("var(")
                .and_then(|rest| rest.strip_suffix(')'))
            {
                let (other, fallback) = match inner.split_once(',') {
                    Some((other, fallback)) => (other, Some(fallback)),
                    None => (inner, None),
                };
                value = match self.values.get(other.trim().strip_prefix("--")?) {
                    Some(found) => found.trim(),
                    None => fallback?.trim(),
                };
            } else {
                return Some(value);
            }
        }
        None
    }

    /// A length such as `14px` or `14`.
    fn number(&self, names: &[&str]) -> Result<Option<f32>, String> {
        let Some((name, value)) = names
            .iter()
            .find_map(|name| self.value(name).map(|value| (name, value)))
        else {
            return Ok(None);
        };
        value
            .strip_suffix("px")
            .unwrap_or(value)
            .trim()
            .parse::<f32>()
            .map(Some)
            .map_err(|_| format!("--{name}: expected a number such as 14px, found {value:?}"))
    }

    fn flag(&self, name: &str) -> Result<Option<bool>, String> {
        let Some(value) = self.string(&[name]) else {
            return Ok(None);
        };
        match value.to_ascii_lowercase().as_str() {
            "on" | "true" | "yes" => Ok(Some(true)),
            "off" | "false" | "no" | "none" => Ok(Some(false)),
            _ => Err(format!("--{name}: expected on or off, found {value:?}")),
        }
    }

    fn place(&self, part: &str) -> Result<Option<Place>, String> {
        let name = format!("{part}-position");
        let Some(value) = self.string(&[&name]) else {
            return Ok(None);
        };
        match Place::parse(&value) {
            Some(place) => Ok(Some(place)),
            None => Err(format!(
                "--{name}: expected a place such as top-left, bottom or center, found {value:?}"
            )),
        }
    }

    fn string(&self, names: &[&str]) -> Option<String> {
        names
            .iter()
            .find_map(|name| self.value(name))
            .map(|value| value.trim_matches(['"', '\'']).trim().to_string())
    }

    /// The sheet these definitions make. `strict` is for files written as
    /// DHD themes, where a colour that cannot be read is a mistake to report;
    /// GTK's own files are taken as they come.
    fn sheet(&self, strict: bool) -> Result<Option<Sheet>, String> {
        // libadwaita's names for what DHD calls its colours, best first.
        let gtk: [(&str, &[&str]); 7] = [
            ("background", &["view_bg_color", "window_bg_color"]),
            (
                "surface",
                &["sidebar_bg_color", "headerbar_bg_color", "card_bg_color"],
            ),
            ("text", &["view_fg_color", "window_fg_color"]),
            ("accent", &["accent_color", "accent_bg_color"]),
            (
                "danger",
                &[
                    "destructive_color",
                    "error_color",
                    "destructive_bg_color",
                    "error_bg_color",
                ],
            ),
            ("marked", &["warning_color", "warning_bg_color"]),
            ("popup", &["popover_bg_color", "dialog_bg_color"]),
        ];

        let mut found: BTreeMap<&str, Color> = BTreeMap::new();
        let mut own_names = false;
        for name in COLORS {
            if let Some(value) = self.value(name) {
                match css_color(value) {
                    Some(color) => {
                        found.insert(name, color);
                        own_names = true;
                    }
                    None if strict => {
                        return Err(format!("--{name}: {value:?} is not a colour"));
                    }
                    None => {}
                }
            } else if self.values.contains_key(name) && strict {
                return Err(format!(
                    "--{name}: {:?} leads nowhere",
                    self.values
                        .get(name)
                        .map(String::as_str)
                        .unwrap_or_default()
                ));
            }
        }
        for (name, sources) in gtk {
            if !found.contains_key(name)
                && let Some(color) = sources
                    .iter()
                    .find_map(|source| self.value(source).and_then(css_color))
            {
                found.insert(name, color);
            }
        }
        // GTK often gives the sidebar the list's colour; DHD tells the two
        // apart, so then the surface is worked out instead.
        if !own_names && found.get("surface") == found.get("background") {
            found.remove("surface");
        }

        let get = |name: &str| found.get(name).copied();
        let (Some(background), Some(text), Some(accent)) =
            (get("background"), get("text"), get("accent"))
        else {
            return if strict {
                Err("--background, --text and --accent are needed at least".to_string())
            } else {
                Ok(None)
            };
        };
        let dark = is_dark(background);
        let marked = get("marked").unwrap_or(if dark {
            Color::rgb(0xe0, 0xaf, 0x68)
        } else {
            Color::rgb(0x9a, 0x67, 0x00)
        });
        let surface = get("surface").unwrap_or_else(|| mix(background, text, 0.05));
        let colors = [
            background,
            surface,
            text,
            get("muted").unwrap_or_else(|| mix(text, background, 0.42)),
            accent,
            get("selection").unwrap_or_else(|| mix(background, accent, 0.24)),
            marked,
            get("search").unwrap_or_else(|| mix(background, marked, 0.35)),
            get("border").unwrap_or_else(|| mix(background, text, 0.12)),
            get("danger").unwrap_or(if dark {
                Color::rgb(0xe0, 0x6c, 0x75)
            } else {
                Color::rgb(0xba, 0x1a, 0x1a)
            }),
            // What floats over the files is solid unless the theme says
            // otherwise, however thin the surface is: it has to be read
            // over whatever is under it.
            get("popup").unwrap_or(Color { a: 255, ..surface }),
        ];
        Ok(Some(Sheet {
            colors,
            font: self.string(&["font", "font-family"]),
            font_size: self.number(&["font-size"])?,
            row_height: self.number(&["row-height"])?,
            radius: self.number(&["radius"])?,
            syntax: self.string(&["syntax"]),
            icons: self.string(&["icons"]),
            blur: self.flag("blur")?,
            places: [
                self.place(PLACED[0])?,
                self.place(PLACED[1])?,
                self.place(PLACED[2])?,
            ],
            rules: self.rules.clone(),
            defined: self.values.clone(),
        }))
    }
}

/// Reads a theme from CSS text. Imports are not followed.
pub fn parse(css: &str) -> Result<Sheet, String> {
    parse_named(css, "theme")
}

/// The same, with what complaints about its rules are to call it.
fn parse_named(css: &str, file: &str) -> Result<Sheet, String> {
    let mut defined = Defined {
        with_rules: true,
        ..Defined::default()
    };
    defined.read(css, file, &mut |_, _| {});
    defined
        .sheet(true)
        .map(|sheet| sheet.expect("a strict sheet is there or an error"))
}

/// Reads a theme file and what it imports. `files` gets every file looked
/// at. `Ok(None)` is a lenient read that found no colours.
fn load(path: &Path, strict: bool, files: &mut Vec<PathBuf>) -> Result<Option<Sheet>, String> {
    let mut defined = Defined {
        with_rules: strict,
        ..Defined::default()
    };
    defined.read_file(path, 0, files);
    defined
        .sheet(strict)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Reads a theme file of the user's, with what it imports.
pub fn read(path: &Path) -> Result<Sheet, String> {
    load(path, true, &mut Vec::new())
        .map(|sheet| sheet.expect("a strict sheet is there or an error"))
}

/// A theme that can be named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    /// It comes with DHD; otherwise it is a file in the `themes` folder.
    pub builtin: bool,
}

/// The themes there are to choose from, by name: the ones in the `themes`
/// folder beside the config file, which win over built-in ones of the same
/// name, and the built-in ones.
pub fn list(config_dir: Option<&Path>) -> Vec<Listed> {
    let mut themes: Vec<Listed> = Vec::new();
    if let Some(dir) = config_dir
        && let Ok(entries) = fs::read_dir(dir.join("themes"))
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ending| ending == "css")
                && let Some(name) = path.file_stem().and_then(|stem| stem.to_str())
                && name != AUTO
            {
                themes.push(Listed {
                    name: name.to_string(),
                    builtin: false,
                });
            }
        }
    }
    for (name, _) in BUILTIN {
        if !themes.iter().any(|theme| theme.name == name) {
            themes.push(Listed {
                name: name.to_string(),
                builtin: true,
            });
        }
    }
    themes.sort_by(|a, b| a.name.cmp(&b.name));
    themes
}

/// The text of a built-in theme, to start a theme of one's own from.
pub fn builtin(name: &str) -> Option<&'static str> {
    BUILTIN
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, css)| *css)
}

/// Where themes are looked for.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sources<'a> {
    /// The folder the config file is in: `theme.css` and `themes/`.
    pub config_dir: Option<&'a Path>,
    /// GTK 4's stylesheet, whose colours `auto` follows.
    pub gtk_css: Option<&'a Path>,
}

/// The theme after everything that decides it has been read.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub theme: Theme,
    /// The name that was asked for: `auto` or a theme's.
    pub name: String,
    /// Where the look came from, in a few words for the status bar.
    pub from: String,
    /// The files that decided it, and the ones that would if they were
    /// there. When one changes the look is stale.
    pub files: Vec<PathBuf>,
    /// What is wrong with the theme, if anything. The built-in look is used
    /// in its place.
    pub complaint: Option<String>,
    /// The look of each part of the window: the usual one, as far as the
    /// theme's rules leave it.
    pub look: Look,
    /// What is wrong with the theme's rules. The rest of the theme stands.
    pub warnings: Vec<String>,
}

/// Works out the look. `chosen` is a theme picked while running, which
/// stands in for the config file's `name`. Whatever else `[theme]` writes
/// down, a colour or a size, stays as written over any theme.
pub fn resolve(theme: &Theme, chosen: Option<&str>, sources: Sources<'_>) -> Resolved {
    let name = chosen.unwrap_or(&theme.name).to_string();

    let mut files = Vec::new();
    let mut from = "the built-in look".to_string();
    let sheet: Result<Option<Sheet>, String> = if name == AUTO {
        let own = sources.config_dir.map(|dir| dir.join("theme.css"));
        match own {
            Some(own) if own.exists() => {
                from = "theme.css".to_string();
                load(&own, true, &mut files)
            }
            own => {
                files.extend(own);
                match sources.gtk_css {
                    Some(gtk) => {
                        let sheet = load(gtk, false, &mut files).unwrap_or_default();
                        if sheet.is_some() {
                            from = "the desktop's colours".to_string();
                        }
                        Ok(sheet)
                    }
                    None => Ok(None),
                }
            }
        }
    } else {
        let own = sources
            .config_dir
            .map(|dir| dir.join("themes").join(format!("{name}.css")));
        match (own, builtin(&name)) {
            (Some(own), _) if own.exists() => {
                from = format!("themes/{name}.css");
                load(&own, true, &mut files)
            }
            (own, Some(css)) => {
                // Should a file of this name appear, it takes over.
                files.extend(own);
                from = "built in".to_string();
                parse_named(css, &format!("{name}.css")).map(Some)
            }
            (own, None) => {
                files.extend(own);
                Err(format!(
                    "no theme called {name:?}. There are: {AUTO}, {}",
                    list(sources.config_dir)
                        .iter()
                        .map(|theme| theme.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            }
        }
    };

    let mut resolved = theme.clone();
    let mut applied: Option<Sheet> = None;
    let complaint = match sheet {
        Ok(Some(sheet)) => {
            let mut candidate = theme.clone();
            candidate.apply(&sheet);
            match candidate.validate() {
                Ok(()) => {
                    resolved = candidate;
                    applied = Some(sheet);
                    None
                }
                Err(e) => Some(format!("{from}: {e}")),
            }
        }
        Ok(None) => None,
        Err(e) => Some(e),
    };
    if complaint.is_some() {
        from = "the built-in look".to_string();
    }
    let mut warnings = Vec::new();
    let look = look_for(&resolved, applied.as_ref(), &mut warnings);
    Resolved {
        theme: resolved,
        name,
        from,
        files,
        complaint,
        look,
        warnings,
    }
}

/// The look a theme gives the parts of the window: the base rules over
/// its colours as they ended up, and then the rules of its own sheet.
fn look_for(theme: &Theme, sheet: Option<&Sheet>, warnings: &mut Vec<String>) -> Look {
    let colors = [
        theme.background,
        theme.surface,
        theme.text,
        theme.muted,
        theme.accent,
        theme.selection,
        theme.marked,
        theme.search,
        theme.border,
        theme.danger,
        theme.popup,
    ];
    // The colours and sizes as the config and the theme left them win
    // over what the sheet wrote under those names.
    let var = |name: &str| -> Option<String> {
        if let Some(position) = COLORS.iter().position(|known| *known == name) {
            return Some(colors[position].to_string());
        }
        match name {
            "radius" => Some(format!("{}px", theme.radius)),
            "font-size" => Some(format!("{}px", theme.font_size)),
            "row-height" => Some(format!("{}px", theme.row_height)),
            _ => sheet.and_then(|sheet| sheet.defined.get(name).cloned()),
        }
    };
    let rules = sheet.map_or(&[][..], |sheet| sheet.rules.as_slice());
    Look::build(rules, &var, warnings)
}

impl Theme {
    /// The look of this theme as it stands, with no rules but the base
    /// ones: for where no theme file is in play.
    pub fn look(&self) -> Look {
        look_for(self, None, &mut Vec::new())
    }

    /// Takes on a theme file's look, except where `[theme]` wrote its own.
    fn apply(&mut self, sheet: &Sheet) {
        let wrote = |written: &[String], key: &str| written.iter().any(|name| name == key);
        let written = self.written.clone();
        let slots: [&mut Color; 11] = [
            &mut self.background,
            &mut self.surface,
            &mut self.text,
            &mut self.muted,
            &mut self.accent,
            &mut self.selection,
            &mut self.marked,
            &mut self.search,
            &mut self.border,
            &mut self.danger,
            &mut self.popup,
        ];
        for ((name, slot), color) in COLORS.iter().zip(slots).zip(sheet.colors) {
            if !wrote(&written, name) {
                *slot = color;
            }
        }
        if let Some(font) = &sheet.font
            && !wrote(&written, "font")
        {
            self.font = font.clone();
        }
        if let Some(size) = sheet.font_size
            && !wrote(&written, "font_size")
        {
            self.font_size = size;
        }
        if let Some(height) = sheet.row_height
            && !wrote(&written, "row_height")
        {
            self.row_height = height;
        }
        if let Some(radius) = sheet.radius
            && !wrote(&written, "radius")
        {
            self.radius = radius;
        }
        if let Some(syntax) = &sheet.syntax
            && !wrote(&written, "syntax")
        {
            self.syntax = syntax.clone();
        }
        if let Some(icons) = &sheet.icons
            && !wrote(&written, "icons")
        {
            self.icons = icons.clone();
        }
        if let Some(blur) = sheet.blur
            && !wrote(&written, "blur")
        {
            self.blur = blur;
        }
        let slots = [
            &mut self.hints_position,
            &mut self.jobs_position,
            &mut self.picker_position,
        ];
        for ((part, slot), place) in PLACED.iter().zip(slots).zip(sheet.places) {
            if let Some(place) = place
                && !wrote(&written, &format!("{part}_position"))
            {
                *slot = place;
            }
        }
    }
}

#[cfg(test)]
mod tests;
