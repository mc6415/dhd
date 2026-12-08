//! The resolved look of the app: iced colours, font and metrics built from
//! the `[theme]` section of the config.

use dhd_core::highlight;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use iced::theme::Palette;
use iced::{Color, Font};

#[derive(Debug, Clone)]
pub struct Style {
    pub font: Font,
    pub font_size: f32,
    pub row_height: f32,
    /// How round highlights and buttons are.
    pub radius: f32,

    pub background: Color,
    pub surface: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub selection: Color,
    pub marked: Color,
    pub search: Color,
    pub border: Color,
    pub danger: Color,

    /// The colour theme for code previews, by name.
    pub syntax: String,
    /// Set when the configured syntax theme does not exist.
    pub syntax_warning: Option<String>,
}

/// Picks the code colour theme: the configured one, or one that suits the
/// surface colour. An unknown name falls back to the latter, with a message.
fn syntax_theme(theme: &dhd_config::Theme) -> (String, Option<String>) {
    let surface = theme.surface;
    let brightness =
        0.299 * f32::from(surface.r) + 0.587 * f32::from(surface.g) + 0.114 * f32::from(surface.b);
    let fitting = if brightness < 128.0 {
        highlight::DEFAULT_DARK
    } else {
        highlight::DEFAULT_LIGHT
    };

    if theme.syntax.eq_ignore_ascii_case("auto") {
        return (fitting.to_string(), None);
    }
    let names = highlight::theme_names();
    match names
        .iter()
        .find(|name| name.eq_ignore_ascii_case(&theme.syntax))
    {
        Some(name) => (name.to_string(), None),
        None => (
            fitting.to_string(),
            Some(format!(
                "theme.syntax: no theme called {:?}. Choose auto or one of: {}",
                theme.syntax,
                names.join(", ")
            )),
        ),
    }
}

impl Style {
    pub fn new(theme: &dhd_config::Theme) -> Self {
        let (syntax, syntax_warning) = syntax_theme(theme);
        Self {
            font: font_named(&theme.font),
            font_size: theme.font_size,
            row_height: theme.row_height,
            radius: theme.radius,
            background: color(theme.background),
            surface: color(theme.surface),
            text: color(theme.text),
            muted: color(theme.muted),
            accent: color(theme.accent),
            selection: color(theme.selection),
            marked: color(theme.marked),
            search: color(theme.search),
            border: color(theme.border),
            danger: color(theme.danger),
            syntax,
            syntax_warning,
        }
    }

    /// Height of the header: the path and the window's buttons.
    pub fn header_height(&self) -> f32 {
        self.row_height + 14.0
    }

    /// Height of the status bar and the tab bar.
    pub fn bar_height(&self) -> f32 {
        self.row_height + 6.0
    }

    /// The iced theme behind widgets that are not styled by hand (text input,
    /// scrollbars).
    pub fn iced_theme(&self) -> iced::Theme {
        iced::Theme::custom(
            "DHD",
            Palette {
                background: self.background,
                text: self.text,
                primary: self.accent,
                success: self.accent,
                warning: self.marked,
                danger: self.danger,
            },
        )
    }
}

fn color(c: dhd_config::Color) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, f32::from(c.a) / 255.0)
}

/// iced wants a `&'static str` family name. Names come from the config at
/// runtime, so each distinct one is leaked once and reused afterwards.
fn font_named(name: &str) -> Font {
    static NAMES: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();

    let name = name.trim();
    if name.is_empty() {
        return Font::DEFAULT;
    }

    let mut names = NAMES
        .get_or_init(Default::default)
        .lock()
        .expect("font name cache");
    let interned = match names.get(name).copied() {
        Some(interned) => interned,
        None => {
            let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
            names.insert(leaked);
            leaked
        }
    };
    Font::with_name(interned)
}
