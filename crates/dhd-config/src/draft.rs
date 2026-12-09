//! A theme as the theme editor holds it: the part of a theme file that is
//! variables, which is all of most themes.
//!
//! The editor writes a draft out as a theme file and reads back the ones
//! it wrote. A file written by hand may hold rules, variables of its own
//! and comments, which a draft has no room for: such a file is never read
//! into one. A draft builds on it by importing it.

use std::path::Path;

use crate::themes::{self, COLORS, PLACED, Sheet};
use crate::{Color, Place};

/// The first line of every file the editor writes, and how it knows a file
/// for its own.
pub const MARK: &str =
    "/* Made with DHD's theme editor, which rewrites this file when it saves. */";

/// The sizes a theme can set, with the least and most each may be.
pub const FONT_SIZE: (f32, f32) = (6.0, 72.0);
pub const ROW_HEIGHT: (f32, f32) = (12.0, 200.0);
pub const RADIUS: (f32, f32) = (0.0, 24.0);

/// What a theme says with its variables. `None` is "not said here": the
/// colour is worked out from the others, or comes from the file this one
/// builds on; a size or a name is left as the config has it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Draft {
    /// A theme file beside this one that it builds on, by its file name:
    /// `nord.css`.
    pub import: Option<String>,
    /// In the order of [`COLORS`].
    pub colors: [Option<Color>; 11],
    pub font: Option<String>,
    pub font_size: Option<f32>,
    pub row_height: Option<f32>,
    pub radius: Option<f32>,
    pub syntax: Option<String>,
    pub icons: Option<String>,
    /// Whether what shows through the window is blurred. Left out, it is.
    pub blur: Option<bool>,
    /// Where each of [`PLACED`] is put. Left out, it is where the config
    /// or the theme this builds on has it.
    pub places: [Option<Place>; 3],
}

/// A name or a font as it can be written between quotes: without what
/// would end the quotes or the line.
pub fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '"' | '\'' | ';' | '{' | '}' | '\\') && !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

/// Whether a theme may be saved under this name, which becomes a file's.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Give the theme a name".to_string());
    }
    if name == themes::AUTO {
        return Err(format!(
            "{} is the name for following the desktop",
            themes::AUTO
        ));
    }
    if name.starts_with('.') {
        return Err("A name cannot begin with a dot".to_string());
    }
    if name.len() > 64 {
        return Err("That name is too long".to_string());
    }
    if name != plain(name) || name.contains('/') {
        return Err("A name cannot hold / \\ ; { } or quotes".to_string());
    }
    Ok(())
}

impl Draft {
    /// The whole of a theme that is only variables, as its sheet has it.
    /// `None` when the sheet has rules, which a draft cannot hold: build
    /// on such a theme with [`Draft::on`].
    pub fn of(sheet: &Sheet) -> Option<Self> {
        if !sheet.rules.is_empty() {
            return None;
        }
        let mut colors = [None; 11];
        for (index, name) in COLORS.iter().enumerate() {
            // Only what the file wrote: the rest it leaves to be worked
            // out, and so does the copy.
            if sheet.defined.contains_key(*name) {
                colors[index] = Some(sheet.colors[index]);
            }
        }
        Some(Self {
            import: None,
            colors,
            font: sheet.font.as_deref().map(plain),
            font_size: sheet.font_size,
            row_height: sheet.row_height,
            radius: sheet.radius,
            syntax: sheet.syntax.as_deref().map(plain),
            icons: sheet.icons.as_deref().map(plain),
            blur: sheet.blur,
            places: sheet.places,
        })
    }

    /// A theme that says nothing yet but to begin as the file `import`
    /// does.
    pub fn on(import: &str) -> Self {
        Self {
            import: Some(import.to_string()),
            ..Self::default()
        }
    }

    /// The theme file for this. An import is written as a path in
    /// `import_dir` when one is given, for a copy kept somewhere other
    /// than beside the file it builds on.
    pub fn css(&self, import_dir: Option<&Path>) -> String {
        let mut css = format!("{MARK}\n");
        if let Some(import) = &self.import {
            let target = match import_dir {
                Some(dir) => dir.join(import).display().to_string(),
                None => import.clone(),
            };
            css.push_str(&format!("@import \"{target}\";\n"));
        }
        css.push_str("\n:root {\n");
        for (name, color) in COLORS.iter().zip(self.colors) {
            if let Some(color) = color {
                css.push_str(&format!("  --{name}: {color};\n"));
            }
        }
        if let Some(font) = &self.font {
            css.push_str(&format!("  --font: \"{}\";\n", plain(font)));
        }
        for (name, size) in [
            ("font-size", self.font_size),
            ("row-height", self.row_height),
            ("radius", self.radius),
        ] {
            if let Some(size) = size {
                css.push_str(&format!("  --{name}: {size}px;\n"));
            }
        }
        if let Some(syntax) = &self.syntax {
            css.push_str(&format!("  --syntax: \"{}\";\n", plain(syntax)));
        }
        if let Some(icons) = &self.icons {
            css.push_str(&format!("  --icons: \"{}\";\n", plain(icons)));
        }
        if let Some(blur) = self.blur {
            css.push_str(&format!("  --blur: {};\n", if blur { "on" } else { "off" }));
        }
        for (part, place) in PLACED.iter().zip(self.places) {
            if let Some(place) = place {
                css.push_str(&format!("  --{part}-position: {place};\n"));
            }
        }
        css.push_str("}\n");
        css
    }

    /// Reads a file the editor wrote. `None` for any other: one without
    /// the mark, or with a line the editor would not have written, which
    /// is a file someone has since worked on by hand.
    pub fn read(css: &str) -> Option<Self> {
        let rest = css.trim_start().strip_prefix(MARK)?;
        let mut draft = Self::default();
        for line in rest.lines().map(str::trim) {
            if matches!(line, "" | ":root {" | "}") {
                continue;
            }
            if let Some(target) = line
                .strip_prefix("@import \"")
                .and_then(|rest| rest.strip_suffix("\";"))
            {
                // Beside this file, wherever the line says it was.
                let name = Path::new(target).file_name()?.to_str()?;
                draft.import = Some(name.to_string());
                continue;
            }
            let (name, value) = line.strip_prefix("--")?.split_once(':')?;
            let value = value.trim().strip_suffix(';')?.trim();
            let text = || {
                let inner = value.strip_prefix('"')?.strip_suffix('"')?;
                (inner == plain(inner)).then(|| inner.to_string())
            };
            let size = |(least, most): (f32, f32)| {
                let size: f32 = value.strip_suffix("px")?.parse().ok()?;
                (least..=most).contains(&size).then_some(size)
            };
            match name {
                "font" => draft.font = Some(text()?),
                "syntax" => draft.syntax = Some(text()?),
                "icons" => draft.icons = Some(text()?),
                "blur" => {
                    draft.blur = Some(match value {
                        "on" => true,
                        "off" => false,
                        _ => return None,
                    })
                }
                "font-size" => draft.font_size = Some(size(FONT_SIZE)?),
                "row-height" => draft.row_height = Some(size(ROW_HEIGHT)?),
                "radius" => draft.radius = Some(size(RADIUS)?),
                placed if placed.ends_with("-position") => {
                    let part = placed.strip_suffix("-position")?;
                    let index = PLACED.iter().position(|known| *known == part)?;
                    let place = Place::parse(value)?;
                    // Only as the editor writes it.
                    (place.name() == value).then_some(())?;
                    draft.places[index] = Some(place);
                }
                color => {
                    let index = COLORS.iter().position(|known| *known == color)?;
                    draft.colors[index] = Some(Color::parse(value).ok()?);
                }
            }
        }
        Some(draft)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole() -> Draft {
        let mut draft = Draft {
            import: None,
            colors: [None; 11],
            font: Some("Inter Display".to_string()),
            font_size: Some(13.5),
            row_height: Some(30.0),
            radius: Some(0.0),
            syntax: Some("Nord".to_string()),
            icons: Some("desktop".to_string()),
            blur: Some(false),
            places: [Some(Place::TopLeft), None, Some(Place::Center)],
        };
        draft.colors[0] = Some(Color::rgb(0x2e, 0x34, 0x40));
        draft.colors[2] = Some(Color::rgb(0xd8, 0xde, 0xe9));
        draft.colors[4] = Some(Color::rgb(0x88, 0xc0, 0xd0));
        draft.colors[9] = Some(Color {
            r: 0xbf,
            g: 0x61,
            b: 0x6a,
            a: 0x80,
        });
        draft
    }

    #[test]
    fn what_is_written_is_a_theme_and_is_read_back() {
        let draft = whole();
        let css = draft.css(None);
        assert!(css.starts_with(MARK));
        assert_eq!(Draft::read(&css), Some(draft.clone()));

        // To DHD it is a theme like any other.
        let sheet = themes::parse(&css).unwrap();
        assert_eq!(sheet.colors[0], Color::rgb(0x2e, 0x34, 0x40));
        assert_eq!(sheet.colors[9].a, 0x80);
        assert_eq!(sheet.font.as_deref(), Some("Inter Display"));
        assert_eq!(sheet.font_size, Some(13.5));
        assert_eq!(sheet.radius, Some(0.0));
        assert_eq!(sheet.syntax.as_deref(), Some("Nord"));
        assert_eq!(sheet.icons.as_deref(), Some("desktop"));
        assert_eq!(sheet.blur, Some(false));
        assert_eq!(
            sheet.places,
            [Some(Place::TopLeft), None, Some(Place::Center)]
        );
        assert!(css.contains("  --hints-position: top-left;\n"));
        // What was left out is worked out, and stays left out in a copy.
        assert_eq!(Draft::of(&sheet), Some(draft));

        // Nothing said at all is still a file to read.
        let empty = Draft::default();
        assert_eq!(Draft::read(&empty.css(None)), Some(empty));
    }

    #[test]
    fn an_import_is_by_name_beside_the_file_or_by_path_elsewhere() {
        let mut draft = Draft::on("nord.css");
        draft.colors[4] = Some(Color::rgb(1, 2, 3));
        let beside = draft.css(None);
        assert!(beside.contains("@import \"nord.css\";\n"), "{beside}");
        assert_eq!(Draft::read(&beside), Some(draft.clone()));
        let elsewhere = draft.css(Some(Path::new("/home/ada/.config/dhd/themes")));
        assert!(
            elsewhere.contains("@import \"/home/ada/.config/dhd/themes/nord.css\";\n"),
            "{elsewhere}"
        );
        // Read back, it is the file's name again.
        assert_eq!(Draft::read(&elsewhere), Some(draft));
    }

    #[test]
    fn a_file_worked_on_by_hand_is_not_read_as_a_draft() {
        let ours = whole().css(None);
        for theirs in [
            // No mark.
            ours.replacen(MARK, "", 1),
            // A rule, a variable of their own, a comment, another form.
            ours.replace("}\n", "}\n.sidebar { background: red; }\n"),
            ours.replace(":root {\n", ":root {\n  --mine: #123456;\n"),
            ours.replace(":root {\n", ":root {\n  /* darker */\n"),
            ours.replace("#2e3440", "rgb(46, 52, 64)"),
            ours.replace("13.5px", "900px"),
            ours.replace("\"Nord\"", "Nord"),
        ] {
            assert_ne!(theirs, ours);
            assert_eq!(Draft::read(&theirs), None, "{theirs}");
        }
    }

    #[test]
    fn every_built_in_theme_can_be_copied_whole() {
        for theme in themes::list(None) {
            let css = themes::builtin(&theme.name).unwrap();
            let sheet = themes::parse(css).unwrap();
            let draft = Draft::of(&sheet).unwrap_or_else(|| panic!("{} has rules", theme.name));
            let copy = themes::parse(&draft.css(None)).unwrap();
            assert_eq!(copy.colors, sheet.colors, "{}", theme.name);
            assert_eq!(copy.syntax, sheet.syntax, "{}", theme.name);
        }
        // One with rules cannot.
        let ruled = themes::parse(
            ":root { --background: #000; --text: #fff; --accent: #08f; }\n\
             .sidebar { background: #111; }",
        )
        .unwrap();
        assert_eq!(Draft::of(&ruled), None);
    }

    #[test]
    fn names_and_fonts_are_kept_writable() {
        assert_eq!(plain(" Fira \"Code\"; } "), "Fira Code");
        for good in ["mine", "My Nord", "solarized-dark_2", "été"] {
            assert_eq!(check_name(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "auto",
            ".hidden",
            "a/b",
            "a\"b",
            "semi;colon",
            " padded",
        ] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
    }
}
