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
//! Only declarations are read; selectors and braces are there so the file
//! is ordinary CSS to an editor. Background, text and accent are needed, and
//! what else is left out is worked out from those three. `var(--other)` and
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

use crate::{Color, Theme};

/// The names of the colours, as written in `[theme]` and, with two dashes
/// in front, in a theme file.
pub const COLORS: [&str; 10] = [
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
    /// All ten colours, in the order of [`COLORS`].
    pub colors: [Color; 10],
    pub font: Option<String>,
    pub font_size: Option<f32>,
    pub row_height: Option<f32>,
    pub radius: Option<f32>,
    pub syntax: Option<String>,
}

/// A colour as CSS writes it: `#hex`, `rgb(…)`, `rgba(…)`, `hsl(…)`, or
/// `black`, `white`.
fn css_color(value: &str) -> Option<Color> {
    let value = value.trim();
    if value.starts_with('#') {
        return Color::parse(value).ok();
    }
    match value.to_ascii_lowercase().as_str() {
        "black" => return Some(Color::rgb(0, 0, 0)),
        "white" => return Some(Color::rgb(255, 255, 255)),
        _ => {}
    }
    let (function, inner) = value.strip_suffix(')')?.split_once('(')?;
    let function = function.trim().to_ascii_lowercase();
    // A percentage is kept as its number; what it is a percentage of
    // depends on the function.
    let parts: Vec<f32> = inner
        .split([',', ' ', '/'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let part = part.trim();
            part.strip_suffix('%')
                .or_else(|| part.strip_suffix("deg"))
                .unwrap_or(part)
                .parse::<f32>()
        })
        .collect::<Result<_, _>>()
        .ok()?;
    let byte = |value: f32| value.round().clamp(0.0, 255.0) as u8;
    let alpha = |parts: &[f32]| parts.get(3).map_or(255, |a| byte(a * 255.0));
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

/// Everything a stylesheet defines, by name and as written: custom
/// properties without their dashes, and GTK's `@define-color` names.
#[derive(Debug, Default)]
struct Defined(HashMap<String, String>);

impl Defined {
    /// Reads the declarations out of a stylesheet. Imports are handed to
    /// `import`, which reads the sheet they name, if it can.
    fn read(&mut self, css: &str, import: &mut dyn FnMut(&mut Defined, &str)) {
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
                    self.0.insert(name.to_string(), value.trim().to_string());
                }
            } else if let Some(rest) = piece.strip_prefix("--")
                && let Some((name, value)) = rest.split_once(':')
            {
                self.0
                    .insert(name.trim().to_string(), value.trim().to_string());
            }
        }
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
        self.read(&css, &mut |defined, target| {
            defined.read_file(&folder.join(target), depth + 1, files);
        });
    }

    /// What a name stands for, following `var(--other)` and GTK's `@other`.
    fn value(&self, name: &str) -> Option<&str> {
        let mut value = self.0.get(name)?.trim();
        for _ in 0..8 {
            if let Some(other) = value.strip_prefix('@') {
                value = self.0.get(other.trim())?.trim();
            } else if let Some(inner) = value
                .strip_prefix("var(")
                .and_then(|rest| rest.strip_suffix(')'))
            {
                let (other, fallback) = match inner.split_once(',') {
                    Some((other, fallback)) => (other, Some(fallback)),
                    None => (inner, None),
                };
                value = match self.0.get(other.trim().strip_prefix("--")?) {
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
        let gtk: [(&str, &[&str]); 6] = [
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
            } else if self.0.contains_key(name) && strict {
                return Err(format!(
                    "--{name}: {:?} leads nowhere",
                    self.0.get(name).map(String::as_str).unwrap_or_default()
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
        let colors = [
            background,
            get("surface").unwrap_or_else(|| mix(background, text, 0.05)),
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
        ];
        Ok(Some(Sheet {
            colors,
            font: self.string(&["font", "font-family"]),
            font_size: self.number(&["font-size"])?,
            row_height: self.number(&["row-height"])?,
            radius: self.number(&["radius"])?,
            syntax: self.string(&["syntax"]),
        }))
    }
}

/// Reads a theme from CSS text. Imports are not followed.
pub fn parse(css: &str) -> Result<Sheet, String> {
    let mut defined = Defined::default();
    defined.read(css, &mut |_, _| {});
    defined
        .sheet(true)
        .map(|sheet| sheet.expect("a strict sheet is there or an error"))
}

/// Reads a theme file and what it imports. `files` gets every file looked
/// at. `Ok(None)` is a lenient read that found no colours.
fn load(path: &Path, strict: bool, files: &mut Vec<PathBuf>) -> Result<Option<Sheet>, String> {
    let mut defined = Defined::default();
    defined.read_file(path, 0, files);
    defined
        .sheet(strict)
        .map_err(|e| format!("{}: {e}", path.display()))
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
                parse(css).map(Some)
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
    let complaint = match sheet {
        Ok(Some(sheet)) => {
            let mut candidate = theme.clone();
            candidate.apply(&sheet);
            match candidate.validate() {
                Ok(()) => {
                    resolved = candidate;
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
    Resolved {
        theme: resolved,
        name,
        from,
        files,
        complaint,
    }
}

impl Theme {
    /// Takes on a theme file's look, except where `[theme]` wrote its own.
    fn apply(&mut self, sheet: &Sheet) {
        let wrote = |written: &[String], key: &str| written.iter().any(|name| name == key);
        let written = self.written.clone();
        let slots: [&mut Color; 10] = [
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
    }
}

#[cfg(test)]
mod tests;
