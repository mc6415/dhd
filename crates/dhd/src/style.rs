//! The resolved look of the app: iced colours, font and metrics built from
//! the `[theme]` section of the config.

use dhd_config::Place;
use dhd_config::look::{Look, Node};
use dhd_core::highlight;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use iced::theme::Palette;
use iced::{Background, Border, Color, Font, font};

/// The look of one part of the window, as the theme's rules leave it.
#[derive(Debug, Clone, Copy)]
pub struct Part {
    /// What is behind it, if anything of its own.
    pub background: Option<Color>,
    /// The colour of its text and icons.
    pub color: Color,
    pub border: Border,
    pub font: Font,
    size: f32,
    /// The size is a rule's word for this very part.
    size_is_own: bool,
}

impl Part {
    /// The size of its text. `offset` is how much larger than the text
    /// around it this part is drawn (a heading a little smaller, a title a
    /// little larger) for as long as no rule gives it a size of its own.
    pub fn sized(&self, offset: f32) -> f32 {
        if self.size_is_own {
            self.size
        } else {
            (self.size + offset).max(6.0)
        }
    }

    pub fn fill(&self) -> Option<Background> {
        self.background.map(Background::Color)
    }
}

/// The parts that between them cover the window, edge to edge. Each is
/// filled for itself: see [`Style::part`].
pub const REGIONS: [&str; 8] = [
    "header", "tabs", "sidebar", "files", "parent", "preview", "status", "pick",
];

#[derive(Debug, Clone)]
pub struct Style {
    pub font: Font,
    pub font_size: f32,
    pub row_height: f32,

    // The colours the window as a whole is drawn in. Each part's own come
    // from the theme's rules, through [`Style::part`].
    pub background: Color,
    pub text: Color,
    pub accent: Color,
    pub border: Color,
    pub danger: Color,
    pub marked: Color,

    /// Whether the desktop is asked to blur what shows through the window.
    pub blur: bool,
    /// Where the key hints, the running operations and the pickers come up.
    pub hints_at: Place,
    pub jobs_at: Place,
    pub picker_at: Place,
    /// The colour theme for code previews, by name.
    pub syntax: String,
    /// Set when the configured syntax theme does not exist.
    pub syntax_warning: Option<String>,
    /// The theme's rules for the parts of the window.
    look: Arc<Look>,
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
    /// The look of a theme with no rules of its own.
    #[cfg(test)]
    pub fn new(theme: &dhd_config::Theme) -> Self {
        Self::with_look(theme, theme.look())
    }

    pub fn with_look(theme: &dhd_config::Theme, look: Look) -> Self {
        let (syntax, syntax_warning) = syntax_theme(theme);
        Self {
            look: Arc::new(look),
            font: font_named(&theme.font),
            font_size: theme.font_size,
            row_height: theme.row_height,
            background: color(theme.background),
            text: color(theme.text),
            accent: color(theme.accent),
            border: color(theme.border),
            marked: color(theme.marked),
            danger: color(theme.danger),
            blur: theme.blur,
            hints_at: theme.hints_position,
            jobs_at: theme.jobs_position,
            picker_at: theme.picker_position,
            syntax,
            syntax_warning,
        }
    }

    /// The look of the part at the end of `path`: each part on the way in,
    /// with the states it is in. `themes/base.css` in dhd-config lists them.
    ///
    /// The parts in [`REGIONS`] each fill a stretch of the window, and
    /// nothing of the window is drawn under them: what one of them is
    /// filled with is all there is between the eye and the desktop there.
    /// One with no background of its own is filled with the window's.
    pub fn part(&self, path: &[Node<'_>]) -> Part {
        let mut props = self.look.props(path);
        if let ([(name, _)], None) = (path, props.background)
            && REGIONS.contains(name)
        {
            props.background = self.look.props(&[("window", &[])]).background;
        }
        let mut font = self.font;
        if let Some(bold) = props.bold {
            font.weight = if bold {
                font::Weight::Bold
            } else {
                font::Weight::Normal
            };
        }
        if let Some(italic) = props.italic {
            font.style = if italic {
                font::Style::Italic
            } else {
                font::Style::Normal
            };
        }
        Part {
            background: props.background.filter(|fill| fill.a > 0).map(color),
            color: props.color.map_or(self.text, color),
            border: Border {
                color: props.border_color.map_or(self.border, color),
                width: props.border_width.unwrap_or(0.0),
                radius: props.border_radius.unwrap_or(0.0).into(),
            },
            font,
            size: props.font_size.unwrap_or(self.font_size),
            size_is_own: props.font_size_is_own,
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
