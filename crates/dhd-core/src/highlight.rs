//! Syntax colouring for text previews. The grammars and colour themes are the
//! set that the `bat` pager ships, so most languages are covered.

use std::sync::OnceLock;

use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Theme};
use syntect::parsing::{SyntaxReference, SyntaxSet};
use two_face::theme::{EmbeddedLazyThemeSet, EmbeddedThemeName};

/// The theme used on dark backgrounds when none is chosen.
pub const DEFAULT_DARK: &str = "OneHalfDark";
/// The theme used on light backgrounds when none is chosen.
pub const DEFAULT_LIGHT: &str = "OneHalfLight";

/// A run of text in one colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    /// Red, green, blue.
    pub color: [u8; 3],
    pub bold: bool,
    pub italic: bool,
}

fn syntaxes() -> &'static SyntaxSet {
    static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
    SYNTAXES.get_or_init(two_face::syntax::extra_newlines)
}

fn themes() -> &'static EmbeddedLazyThemeSet {
    static THEMES: OnceLock<EmbeddedLazyThemeSet> = OnceLock::new();
    THEMES.get_or_init(two_face::theme::extra)
}

/// Themes that only make sense in a terminal: they name the terminal's own
/// palette instead of colours.
fn is_terminal_theme(name: EmbeddedThemeName) -> bool {
    matches!(
        name,
        EmbeddedThemeName::Ansi | EmbeddedThemeName::Base16 | EmbeddedThemeName::Base16_256
    )
}

/// The names a colour theme can be chosen by.
pub fn theme_names() -> Vec<&'static str> {
    EmbeddedLazyThemeSet::theme_names()
        .iter()
        .filter(|name| !is_terminal_theme(**name))
        .map(|name| name.as_name())
        .collect()
}

fn theme(name: &str) -> Option<&'static Theme> {
    EmbeddedLazyThemeSet::theme_names()
        .iter()
        .find(|known| !is_terminal_theme(**known) && known.as_name().eq_ignore_ascii_case(name))
        .map(|known| themes().get(*known))
}

/// The grammar for a file, going by its name and then by its first line
/// (`#!/bin/sh`, `<?xml`). `None` for plain text and unknown kinds.
fn syntax_for(file_name: &str, first_line: &str) -> Option<&'static SyntaxReference> {
    let set = syntaxes();
    let extension = file_name.rsplit_once('.').map(|(_, extension)| extension);
    // Grammars list whole names such as "Makefile" among their extensions.
    set.find_syntax_by_extension(file_name)
        .or_else(|| extension.and_then(|extension| set.find_syntax_by_extension(extension)))
        .or_else(|| {
            extension
                .and_then(|extension| set.find_syntax_by_extension(&extension.to_ascii_lowercase()))
        })
        .or_else(|| set.find_syntax_by_first_line(first_line))
        .filter(|syntax| syntax.name != "Plain Text")
}

/// Colours the lines of a file. Returns `None` when there is nothing to
/// colour: an unknown kind of file, plain text, or an unknown theme.
pub fn highlight(file_name: &str, lines: &[String], theme_name: &str) -> Option<Vec<Vec<Span>>> {
    let syntax = syntax_for(file_name, lines.first()?)?;
    let mut highlighter = HighlightLines::new(syntax, theme(theme_name)?);

    let mut coloured = Vec::with_capacity(lines.len());
    for line in lines {
        // The grammars expect each line to end with its newline.
        let with_newline = format!("{line}\n");
        let ranges = highlighter.highlight_line(&with_newline, syntaxes()).ok()?;

        let mut spans: Vec<Span> = Vec::new();
        for (style, text) in ranges {
            let text = text.trim_end_matches('\n');
            if text.is_empty() {
                continue;
            }
            let color = [style.foreground.r, style.foreground.g, style.foreground.b];
            let bold = style.font_style.contains(FontStyle::BOLD);
            let italic = style.font_style.contains(FontStyle::ITALIC);
            match spans.last_mut() {
                // Neighbours that look the same are one span.
                Some(last) if (last.color, last.bold, last.italic) == (color, bold, italic) => {
                    last.text.push_str(text);
                }
                _ => spans.push(Span {
                    text: text.to_string(),
                    color,
                    bold,
                    italic,
                }),
            }
        }
        coloured.push(spans);
    }
    Some(coloured)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    fn text_of(line: &[Span]) -> String {
        line.iter().map(|span| span.text.as_str()).collect()
    }

    #[test]
    fn code_is_coloured_and_keeps_its_text() {
        let source = lines("fn main() {\n    let n = 7; // seven\n}");
        let coloured = highlight("main.rs", &source, DEFAULT_DARK).expect("Rust is known");

        assert_eq!(coloured.len(), 3);
        for (line, original) in coloured.iter().zip(&source) {
            assert_eq!(&text_of(line), original, "no text is lost or added");
        }
        let keyword = &coloured[0][0];
        assert_eq!(keyword.text, "fn");
        let comment = coloured[1].last().unwrap();
        assert_eq!(comment.text, "// seven");
        assert_ne!(keyword.color, comment.color);
    }

    #[test]
    fn the_kind_comes_from_the_name_or_the_first_line() {
        let toml = lines("[package]\nname = \"dhd\"");
        assert!(highlight("Cargo.toml", &toml, DEFAULT_DARK).is_some());
        assert!(highlight("PHOTO.JSON", &lines("{\"a\": 1}"), DEFAULT_DARK).is_some());
        assert!(highlight("Makefile", &lines("all:\n\techo hi"), DEFAULT_DARK).is_some());
        assert!(highlight("run", &lines("#!/bin/sh\necho hi"), DEFAULT_DARK).is_some());

        assert!(highlight("notes.txt", &lines("just words"), DEFAULT_DARK).is_none());
        assert!(highlight("mystery", &lines("just words"), DEFAULT_DARK).is_none());
        assert!(highlight("empty.rs", &[], DEFAULT_DARK).is_none());
    }

    #[test]
    fn themes_are_chosen_by_name() {
        let names = theme_names();
        assert!(names.contains(&DEFAULT_DARK) && names.contains(&DEFAULT_LIGHT));
        assert!(names.contains(&"Nord") && names.contains(&"gruvbox-dark"));
        assert!(
            !names.contains(&"ansi"),
            "terminal-only themes are left out"
        );

        let source = lines("let n = 7;");
        let dark = highlight("a.rs", &source, DEFAULT_DARK).unwrap();
        let light = highlight("a.rs", &source, DEFAULT_LIGHT).unwrap();
        assert_ne!(dark, light);
        assert_eq!(
            highlight("a.rs", &source, "nord"),
            highlight("a.rs", &source, "Nord")
        );
        assert!(highlight("a.rs", &source, "no-such-theme").is_none());
        assert!(highlight("a.rs", &source, "ansi").is_none());
    }
}
