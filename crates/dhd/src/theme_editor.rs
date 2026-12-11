//! The theme editor: `dhd --theme-editor`, or DHD run as `dhd-theme`.
//!
//! A panel of controls beside a sample window. The controls edit a
//! [`Draft`], the part of a theme that is variables; every change is
//! written to a theme file of the sample's own, which the sample wears at
//! once. Saving writes the same file into the user's `themes` folder,
//! where a running DHD picks changes up by itself.
//!
//! Files the editor wrote are the only ones it rewrites. A theme written
//! by hand is built on by importing it, and saved under another name.

mod sample;
#[cfg(test)]
mod tests;

use std::f32::consts::{FRAC_PI_2, PI};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dhd_config::draft::{self, Draft};
use dhd_config::themes::{self, COLORS};
use dhd_config::{Color, Config, Place};
use iced::overlay::menu;
use iced::widget::operation::{self, AbsoluteOffset};
use iced::widget::{
    Column, Row, Space, button, checkbox, column, combo_box, container, mouse_area, pick_list, row,
    scrollable, slider, stack, text, text_input, themer,
};
use iced::{
    Alignment, Background, Border, Element, Font, Length, Point, Radians, Size, Subscription, Task,
    Theme, event, gradient, keyboard, mouse, window,
};

use crate::app::{self, App};
pub use sample::Work;
use sample::{Scene, WORN};

/// The size the editor's window opens at.
const WINDOW: (f32, f32) = (1560.0, 900.0);
/// How wide the panel of controls is.
const PANEL: f32 = 380.0;
/// The room around the sample window.
const GAP: f32 = 18.0;
/// How much of the desk shows around the sample window: where a made-up
/// wallpaper is, when the theme is see-through.
const DESK_EDGE: f32 = 16.0;
/// How tall the two rows of scene buttons are, with the room over them.
const SCENES: f32 = 84.0;
/// The square a colour's saturation and brightness are chosen in at once:
/// as wide as the card it is in.
const SQUARE: (f32, f32) = (PANEL - 52.0, 124.0);
/// How far apart the colours of the panel's list are, top to top, and how
/// tall the card of sliders under the open one is: for scrolling to it.
const COLOUR_PITCH: f32 = 44.5;
const TUNER_HEIGHT: f32 = 280.0;
/// How tall the top of the panel is, down to where its page begins.
const PAGE_TOP: f32 = 222.0;
/// How unlike two pixels of the window can be, a channel, and still be
/// the same paint; and how unlike what is behind something drawn is.
const SAME_PAINT: i32 = 6;
const DRAWN: f32 = 8.0;
/// How many changes can be taken back.
const MOST_UNDONE: usize = 200;
/// Changes to the same thing that follow each other this closely are one
/// change to take back: a slider being dragged, a name being typed.
const SAME_EDIT: Duration = Duration::from_millis(800);
/// How wide the names of the settings are, so that their controls line up.
const LABEL: f32 = 96.0;
/// How many fonts the list to choose from shows at once, and how tall
/// each is in it: the rest are scrolled to, or typed for.
const FONTS_SHOWN: usize = 10;
const FONT_LINE: f32 = 28.2;

/// The editor's own colours. Fixed, so that the controls stay readable
/// whatever is done to the theme being edited.
mod chrome {
    use iced::Color;

    pub const DESK: Color = Color::from_rgb8(0x0d, 0x10, 0x14);
    pub const PANEL: Color = Color::from_rgb8(0x17, 0x1c, 0x22);
    /// Behind what is typed in or chosen from.
    pub const FIELD: Color = Color::from_rgb8(0x10, 0x14, 0x19);
    pub const RAISED: Color = Color::from_rgb8(0x22, 0x29, 0x32);
    pub const TEXT: Color = Color::from_rgb8(0xd7, 0xdd, 0xe5);
    pub const MUTED: Color = Color::from_rgb8(0x8a, 0x95, 0xa3);
    pub const ACCENT: Color = Color::from_rgb8(0x4f, 0xb3, 0xd9);
    pub const BORDER: Color = Color::from_rgb8(0x2c, 0x35, 0x40);
    pub const DANGER: Color = Color::from_rgb8(0xe0, 0x6c, 0x75);
    pub const WARNING: Color = Color::from_rgb8(0xe0, 0xaf, 0x68);
}

/// The colours as the panel names them, in the order of [`COLORS`].
const COLOUR_NAMES: [(&str, &str); 11] = [
    ("Background", "the file list"),
    ("Surface", "header, sidebar, preview, status bar"),
    ("Text", "names and other main text"),
    ("Muted", "sizes, dates, hints, icons"),
    ("Accent", "folders, the active place, focus"),
    ("Selection", "the row under the cursor"),
    ("Marked", "marked entries"),
    ("Search", "behind what a search matched"),
    ("Border", "the lines between panes"),
    ("Danger", "errors and warnings"),
    ("Popups", "menus, dialogs, palette, key hints"),
];

/// What can be put somewhere else in the window, in the order of
/// [`themes::PLACED`], and the scene that shows each.
const PLACED_NAMES: [(&str, Scene); 3] = [
    ("Key hints", Scene::KeyHints),
    ("Progress", Scene::Progress),
    ("Commands", Scene::Palette),
];

/// Where a theme has each of those, in that order.
fn places(theme: &dhd_config::Theme) -> [Place; 3] {
    [
        theme.hints_position,
        theme.jobs_position,
        theme.picker_position,
    ]
}

/// The colours a theme has to give itself: the rest can be worked out
/// from these.
const NEEDED: [usize; 3] = [0, 2, 4];

/// What the editor is started with.
#[derive(Debug, Clone)]
pub struct Setup {
    /// DHD's config file. Themes are saved in `themes` beside it.
    pub config_path: Option<PathBuf>,
    /// Where DHD remembers the theme chosen while running.
    pub state_dir: Option<PathBuf>,
    /// The sample window's folders.
    pub work: Arc<Work>,
    /// The theme to begin from. Left out, the one DHD wears.
    pub start: Option<String>,
    /// Where the desktop's icon themes are, for a theme that asks for them.
    pub icons: dhd_core::icontheme::Sources,
    /// The families of the fonts installed, to choose one from. With none
    /// to offer, a font is typed.
    pub fonts: Vec<String>,
}

/// A size or a name a theme can set beside its colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Font,
    FontSize,
    RowHeight,
    Radius,
    Syntax,
    Icons,
}

/// The pages of the panel: a theme is too much to have on show at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Colours,
    Shape,
    Places,
}

impl Tab {
    const ALL: [(Tab, &'static str); 3] = [
        (Tab::Colours, "Colours"),
        (Tab::Shape, "Text and shape"),
        (Tab::Places, "Placement"),
    ];
}

/// What a change is a change to, for taking it back: changes to the same
/// thing one after another are taken back together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edit {
    Colour(usize),
    Size(Setting),
    Font,
    /// Done in one go: a box ticked, a thing chosen.
    Once,
}

fn edit_of(message: &Msg, open: Option<usize>) -> Option<Edit> {
    match message {
        Msg::Hue(_)
        | Msg::Saturation(_)
        | Msg::Lightness(_)
        | Msg::Opacity(_)
        | Msg::Hex(_)
        | Msg::ShadeAt(_)
        | Msg::ShadeHeld(_) => open.map(Edit::Colour),
        Msg::Size(setting, _) => Some(Edit::Size(*setting)),
        Msg::FontTyped(_) => Some(Edit::Font),
        Msg::Unset(_)
        | Msg::Reset(_)
        | Msg::Chosen(..)
        | Msg::Own(..)
        | Msg::Blur(_)
        | Msg::Place(..)
        | Msg::OwnPlace(..) => Some(Edit::Once),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// From the sample window's own work, for the sample of this number.
    Sample(u64, Box<app::Message>),
    /// The sample of this number has listed its folder and can be set to
    /// show its scene.
    Staged(u64),
    /// Something was done to the sample window with the mouse or the
    /// keyboard. It is only to be looked at.
    Ignored,
    Show(Scene),
    /// Begin again from the theme of this name.
    From(String),
    Name(String),
    /// Open or close a colour's sliders.
    Colour(usize),
    Hue(f32),
    Saturation(f32),
    Lightness(f32),
    /// How solid the open colour is, from nought (clear) to one.
    Opacity(f32),
    /// Where the pointer is in the open colour's square, and whether its
    /// button is down there: held, the colour follows the pointer.
    ShadeAt(Point),
    ShadeHeld(bool),
    /// Where the pointer is over the sample window, from its corner.
    Pointed(Point),
    /// The sample was clicked: find the colour it is painted with there.
    Pick,
    /// The window as drawn, and where in it the click was.
    Picked(window::Screenshot, Point),
    Hex(String),
    /// Leave a colour out of the theme.
    Unset(usize),
    /// Put a colour back as it was when the theme was opened or saved.
    Reset(usize),
    /// Turn to another page of the panel.
    Tab(Tab),
    /// Take the last change back, and make it again.
    Undo,
    Redo,
    FontTyped(String),
    /// What is typed over the list of fonts, to narrow it down.
    FontSought(String),
    Size(Setting, f32),
    Chosen(Setting, String),
    /// Whether the theme sets this itself.
    Own(Setting, bool),
    /// Whether what shows through the window is blurred.
    Blur(bool),
    /// Put the one of [`themes::PLACED`] of this number here.
    Place(usize, Place),
    /// Whether the theme says where that one goes.
    OwnPlace(usize, bool),
    Save,
    /// Save, and have DHD wear it.
    Use,
    Resized(Size),
    Close,
}

/// What the editor last had to say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Note {
    pub text: String,
    pub is_error: bool,
}

impl Note {
    fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
        }
    }

    fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }
}

pub struct Editor {
    setup: Setup,
    /// The user's `themes` folder.
    themes_dir: Option<PathBuf>,
    /// The themes there are to begin from, by name.
    listed: Vec<String>,
    /// The one this was begun from.
    from: String,
    /// The name it is saved under.
    pub(crate) name: String,
    pub(crate) draft: Draft,
    /// The name and the draft as last saved or opened: anything else is a
    /// change not yet saved.
    kept: Option<(String, Draft)>,
    /// A theme made here under another name that a save would replace,
    /// once it has been said that it would.
    may_replace: Option<String>,
    /// The theme as it comes out, with what was left out filled in.
    shown: dhd_config::Theme,
    /// What is wrong with the theme as it stands.
    complaint: Option<String>,
    /// The colour whose sliders are showing.
    open: Option<usize>,
    /// Hue (0 to 360), saturation and lightness (0 to 1) of that colour.
    /// Kept apart from the colour so that a grey does not lose its hue.
    hsl: (f32, f32, f32),
    /// Where that colour is in its square: how far across (saturation)
    /// and how far up (brightness), each from nought to one. Kept apart
    /// from the colour so that black does not lose where it was across.
    shade: (f32, f32),
    /// Where the pointer is in the square, and whether it is held there.
    shade_at: Option<Point>,
    shading: bool,
    /// Where the pointer is in the editor's window.
    pointed: Option<Point>,
    /// What is typed in its hex field.
    hex: String,
    /// What is typed in the font field, where there is no list of fonts
    /// to choose from.
    font: String,
    /// The fonts installed, to choose one from.
    fonts: combo_box::State<String>,
    /// What is typed over that list to narrow it down.
    font_sought: String,
    /// The page of the panel that is showing.
    pub(crate) tab: Tab,
    /// The draft as it was opened or last saved: what a colour is put
    /// back to.
    began: Draft,
    /// The drafts before each change, to take changes back; and the ones
    /// taken back, to make them again.
    undone: Vec<Draft>,
    redone: Vec<Draft>,
    /// What was last changed, and when.
    last_edit: Option<(Edit, Instant)>,
    pub(crate) scene: Scene,
    pub(crate) sample: App,
    /// The number of the sample window there is now. Work begun for an
    /// earlier one is dropped when it arrives.
    generation: u64,
    pub(crate) note: Note,
    window: Size,
    /// The window was asked to close with changes unsaved, and said so.
    closing: bool,
    /// Something has been changed since the theme was opened or saved.
    edited: bool,
    /// The theme that was asked to be begun from with changes unsaved,
    /// once it has been said that they would be lost.
    dropping: Option<String>,
    /// What the user's config sets under `[theme]` itself, which stays as
    /// written whatever a theme says.
    pinned: Vec<String>,
    /// The user's config names its theme, so one chosen elsewhere does
    /// not last.
    config_names_theme: bool,
    /// The colour themes for code there are to choose from.
    syntaxes: Vec<String>,
    chrome: Theme,
}

/// A theme opened to work on.
struct Opened {
    draft: Draft,
    /// The name to save it under.
    name: String,
    /// It is a file made here, opened as itself.
    ours: bool,
}

/// A name for a copy of the theme `name` that no file in `dir` has yet.
fn fresh_name(dir: Option<&Path>, name: &str) -> String {
    let taken = |candidate: &str| {
        dir.is_some_and(|dir| dir.join(format!("{candidate}.css")).exists())
            || themes::builtin(candidate).is_some()
    };
    let first = format!("my-{name}");
    if !taken(&first) {
        return first;
    }
    (2..)
        .map(|number| format!("my-{name}-{number}"))
        .find(|candidate| !taken(candidate))
        .expect("there is always another number")
}

/// Opens the theme `name` to work on: a file made here as itself, a
/// theme of variables alone as a copy of it, and one with rules as
/// something to build on.
fn open(dir: Option<&Path>, name: &str) -> Result<Opened, String> {
    let file = dir
        .map(|dir| dir.join(format!("{name}.css")))
        .filter(|file| file.exists());
    let Some(file) = file else {
        let css = themes::builtin(name).ok_or(format!("There is no theme called {name}"))?;
        let sheet = themes::parse(css)?;
        let draft = Draft::of(&sheet).ok_or(format!("{name} cannot be copied"))?;
        return Ok(Opened {
            draft,
            name: fresh_name(dir, name),
            ours: false,
        });
    };
    let css = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    if let Some(draft) = Draft::read(&css) {
        return Ok(Opened {
            draft,
            name: name.to_string(),
            ours: true,
        });
    }
    let sheet = themes::read(&file)?;
    let import = format!("{name}.css");
    if import != draft::plain(&import) {
        return Err(format!(
            "{name} has a name that cannot be written in a theme file"
        ));
    }
    Ok(Opened {
        // Rules, variables of its own, comments: all of that stays in the
        // file, and this says only what differs.
        draft: Draft::of(&sheet).unwrap_or_else(|| Draft::on(&import)),
        name: fresh_name(dir, name),
        ours: false,
    })
}

/// The colours of a theme, in the order of [`COLORS`].
fn colours(theme: &dhd_config::Theme) -> [Color; 11] {
    [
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
    ]
}

fn paint(color: Color) -> iced::Color {
    iced::Color::from_rgba8(color.r, color.g, color.b, f32::from(color.a) / 255.0)
}

/// Hue in degrees, saturation and lightness from nought to one.
pub(crate) fn to_hsl(color: Color) -> (f32, f32, f32) {
    let [r, g, b] = [color.r, color.g, color.b].map(|part| f32::from(part) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let lightness = (most + least) / 2.0;
    let spread = most - least;
    if spread == 0.0 {
        return (0.0, 0.0, lightness);
    }
    let saturation = spread / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if most == r {
        ((g - b) / spread).rem_euclid(6.0)
    } else if most == g {
        (b - r) / spread + 2.0
    } else {
        (r - g) / spread + 4.0
    };
    (hue * 60.0, saturation.min(1.0), lightness)
}

pub(crate) fn from_hsl((hue, saturation, lightness): (f32, f32, f32), alpha: u8) -> Color {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue.rem_euclid(360.0) / 60.0;
    let second = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match sector as u8 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let lift = lightness - chroma / 2.0;
    let part = |value: f32| ((value + lift) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color {
        r: part(r),
        g: part(g),
        b: part(b),
        a: alpha,
    }
}

/// How far apart two colours are to the eye, from 1 (the same) to 21
/// (black on white), as WCAG works it out.
pub(crate) fn contrast(one: Color, other: Color) -> f32 {
    let light = |color: Color| {
        let part = |value: u8| {
            let value = f32::from(value) / 255.0;
            if value <= 0.03928 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b)
    };
    let (a, b) = (light(one), light(other));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The sky and hills of the made-up wallpaper, from the top down: a sky
/// at dusk over two lines of hills, so there is dark, bright and colour to
/// see things against. Blurred, the hills have no edge.
fn sky(blurred: bool) -> gradient::Linear {
    let at = iced::Color::from_rgb8;
    // Two stops a hair apart make an edge; further apart, a soft one.
    let edge = if blurred { 0.05 } else { 0.003 };
    gradient::Linear::new(Radians(std::f32::consts::PI))
        .add_stop(0.0, at(0x16, 0x22, 0x4a))
        .add_stop(0.34, at(0x6f, 0x4a, 0x8e))
        .add_stop(0.58, at(0xe8, 0x87, 0x5d))
        .add_stop(0.72 - edge / 2.0, at(0xf6, 0xd2, 0x8a))
        .add_stop(0.72 + edge / 2.0, at(0x3a, 0x2f, 0x5f))
        .add_stop(0.86 - edge / 2.0, at(0x33, 0x2a, 0x56))
        .add_stop(0.86 + edge / 2.0, at(0x1c, 0x1b, 0x36))
        .add_stop(1.0, at(0x14, 0x14, 0x2a))
}

/// What is in the wallpaper's sky, each as (how far across, how far down,
/// how wide): a sun low over the hills, and stars.
const SUN: (f32, f32, f32) = (0.66, 0.44, 150.0);
const SUNLIGHT: (u8, u8, u8) = (0xff, 0xf1, 0xc9);
/// The sun as blurring leaves it: discs one on another, each as (how many
/// times the sun's width, how strong), the widest first.
const GLOW: [(f32, f32); 5] = [
    (2.2, 0.05),
    (1.9, 0.06),
    (1.6, 0.07),
    (1.3, 0.09),
    (1.0, 0.12),
];
const STARS: [(f32, f32, f32); 12] = [
    (0.06, 0.07, 4.0),
    (0.15, 0.22, 3.0),
    (0.24, 0.05, 3.0),
    (0.33, 0.16, 5.0),
    (0.41, 0.30, 3.0),
    (0.50, 0.09, 4.0),
    (0.58, 0.21, 3.0),
    (0.69, 0.06, 5.0),
    (0.77, 0.26, 3.0),
    (0.85, 0.12, 4.0),
    (0.93, 0.31, 3.0),
    (0.97, 0.04, 3.0),
];

/// One colour as it looks over another that is solid.
pub(crate) fn laid_over(over: Color, under: Color) -> Color {
    let share = f32::from(over.a) / 255.0;
    let mix = |over: u8, under: u8| {
        (f32::from(over) * share + f32::from(under) * (1.0 - share)).round() as u8
    };
    Color {
        r: mix(over.r, under.r),
        g: mix(over.g, under.g),
        b: mix(over.b, under.b),
        a: 255,
    }
}

/// Writes a file whole: under another name first, then moved into place,
/// so that a DHD reading it never finds half of one.
fn write_whole(file: &Path, text: &str) -> std::io::Result<()> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let beside = file.with_file_name(format!(".{name}.saving"));
    std::fs::write(&beside, text)?;
    std::fs::rename(&beside, file)
}

impl Editor {
    pub fn new(setup: Setup) -> (Self, Task<Msg>) {
        app::pretend_home(setup.work.home.clone());
        let config = setup
            .config_path
            .as_deref()
            .and_then(|path| Config::load(path).ok())
            .unwrap_or_default();
        let config_names_theme = config.theme.written.iter().any(|key| key == "name");
        let pinned: Vec<String> = config
            .theme
            .written
            .iter()
            .filter(|key| *key != "name")
            .cloned()
            .collect();
        let themes_dir = setup
            .config_path
            .as_deref()
            .and_then(Path::parent)
            .map(|dir| dir.join("themes"));

        // Begun from the theme that was asked for, else the one DHD
        // wears, else the built-in look.
        let worn = setup
            .state_dir
            .as_ref()
            .filter(|_| !config_names_theme)
            .and_then(|dir| std::fs::read_to_string(dir.join("theme")).ok())
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| config.theme.name.clone());
        let wanted = setup.start.clone().unwrap_or(worn);
        let (from, opened, note) = match open(themes_dir.as_deref(), &wanted) {
            Ok(opened) => (wanted, opened, Note::default()),
            Err(error) => {
                let opened = open(themes_dir.as_deref(), themes::DEFAULT)
                    .expect("the built-in look can be copied");
                // Following the desktop is not a theme to edit, and
                // nothing to complain of.
                let note = if wanted == themes::AUTO {
                    Note::default()
                } else {
                    Note::error(error)
                };
                (themes::DEFAULT.to_string(), opened, note)
            }
        };

        // The sample wears the theme from its first frame.
        let _ = write_whole(&setup.work.css, &opened.draft.css(themes_dir.as_deref()));
        let (sample, task) = App::new(setup.work.args(setup.icons.clone()));
        let mut syntaxes = vec!["auto".to_string()];
        syntaxes.extend(
            dhd_core::highlight::theme_names()
                .into_iter()
                .map(str::to_string),
        );
        let mut editor = Self {
            listed: Vec::new(),
            themes_dir,
            from,
            name: opened.name.clone(),
            kept: opened
                .ours
                .then(|| (opened.name.clone(), opened.draft.clone())),
            font: opened.draft.font.clone().unwrap_or_default(),
            fonts: combo_box::State::new(setup.fonts.clone()),
            font_sought: String::new(),
            tab: Tab::Colours,
            began: opened.draft.clone(),
            undone: Vec::new(),
            redone: Vec::new(),
            last_edit: None,
            draft: opened.draft,
            may_replace: None,
            shown: dhd_config::Theme::default(),
            complaint: None,
            open: None,
            hsl: (0.0, 0.0, 0.0),
            shade: (0.0, 0.0),
            shade_at: None,
            shading: false,
            pointed: None,
            hex: String::new(),
            scene: Scene::Files,
            sample,
            generation: 1,
            note,
            window: Size::new(WINDOW.0, WINDOW.1),
            closing: false,
            edited: false,
            dropping: None,
            pinned,
            config_names_theme,
            syntaxes,
            chrome: Theme::custom(
                "DHD Themes",
                iced::theme::Palette {
                    background: chrome::PANEL,
                    text: chrome::TEXT,
                    primary: chrome::ACCENT,
                    success: chrome::ACCENT,
                    warning: chrome::WARNING,
                    danger: chrome::DANGER,
                },
            ),
            setup,
        };
        editor.list();
        editor.resolve();
        let staged = editor
            .of_sample(task)
            .chain(Task::done(Msg::Staged(editor.generation)));
        (editor, staged)
    }

    pub fn title(&self) -> String {
        let unsaved = if self.is_changed() { " •" } else { "" };
        format!("{}{unsaved} — DHD Themes", self.name)
    }

    pub fn theme(&self) -> Theme {
        self.chrome.clone()
    }

    pub fn subscription(&self) -> Subscription<Msg> {
        Subscription::batch([
            event::listen_with(on_event),
            window::close_requests().map(|_| Msg::Close),
        ])
    }

    /// Whether there is anything a save would write that is not written.
    pub(crate) fn is_changed(&self) -> bool {
        self.kept
            .as_ref()
            .is_none_or(|(name, draft)| *name != self.name || *draft != self.draft)
    }

    /// Lists the themes there are to begin from.
    fn list(&mut self) {
        let config_dir = self.setup.config_path.as_deref().and_then(Path::parent);
        self.listed = themes::list(config_dir)
            .into_iter()
            .map(|theme| theme.name)
            .collect();
    }

    /// Works out the theme as it comes out of the sample's file.
    fn resolve(&mut self) {
        let found = themes::resolve(
            &dhd_config::Theme::default(),
            Some(WORN),
            themes::Sources {
                config_dir: self.setup.work.config.parent(),
                gtk_css: None,
            },
        );
        self.complaint = found.complaint.or(found.warnings.into_iter().next());
        self.shown = found.theme;
    }

    /// After a change to the draft: the sample wears it at once.
    fn changed(&mut self) {
        self.closing = false;
        self.edited = true;
        self.dropping = None;
        self.may_replace = None;
        let css = self.draft.css(self.themes_dir.as_deref());
        if let Err(error) = write_whole(&self.setup.work.css, &css) {
            self.note = Note::error(format!("Could not show the change: {error}"));
            return;
        }
        self.sample.theme_edited();
        self.resolve();
    }

    /// A colour as it comes out: the theme's own, or what stands in for
    /// one it leaves out.
    pub(crate) fn colour(&self, index: usize) -> Color {
        colours(&self.shown)[index]
    }

    /// Whether a colour may be left out of the theme: the three the rest
    /// are worked out from may not, unless a theme this builds on has them.
    fn can_unset(&self, index: usize) -> bool {
        self.draft.import.is_some() || !NEEDED.contains(&index)
    }

    /// Sets the sliders and the hex field to a colour as it stands.
    fn tune_to(&mut self, index: usize) {
        let colour = self.colour(index);
        let (hue, saturation, lightness) = to_hsl(colour);
        // A grey has no hue of its own: the slider stays where it was.
        self.hsl = if saturation == 0.0 {
            (self.hsl.0, 0.0, lightness)
        } else {
            (hue, saturation, lightness)
        };
        self.shade = to_shade(self.hsl.1, self.hsl.2);
        self.hex = colour.to_string();
    }

    /// The pointer is held in the square: the open colour becomes the one
    /// under it, of the hue it has.
    fn shade_here(&mut self) {
        let (Some(index), Some(at)) = (self.open, self.shade_at) else {
            return;
        };
        let across = (at.x / SQUARE.0).clamp(0.0, 1.0);
        let up = 1.0 - (at.y / SQUARE.1).clamp(0.0, 1.0);
        self.shade = (across, up);
        let (saturation, lightness) = from_shade(across, up);
        self.hsl = (self.hsl.0, saturation, lightness);
        let colour = from_hsl(self.hsl, self.colour(index).a);
        self.draft.colors[index] = Some(colour);
        self.hex = colour.to_string();
        self.changed();
    }

    /// Opens a colour's sliders, on the page of colours, and scrolls the
    /// page as little as shows all of them.
    fn open_colour(&mut self, index: usize) -> Task<Msg> {
        self.tab = Tab::Colours;
        self.open = Some(index);
        self.shading = false;
        self.tune_to(index);
        operation::scroll_to(
            PAGE,
            AbsoluteOffset {
                x: 0.0,
                y: self.scrolled_for(index),
            },
        )
    }

    /// How far down the page of colours is scrolled for all of a colour's
    /// card to show: as little as does it.
    pub(crate) fn scrolled_for(&self, index: usize) -> f32 {
        // How tall things are is reckoned, not measured: near enough.
        let mut top = PAGE_TOP;
        if !self.note.text.is_empty() {
            top += 28.0;
        }
        if self.complaint.is_some() {
            top += 44.0;
        }
        let mut lead = 30.0;
        if self.draft.import.is_some() {
            lead += 58.0;
        }
        let foot = lead + (index + 1) as f32 * COLOUR_PITCH + TUNER_HEIGHT + 10.0;
        (foot - (self.window.height - top)).max(0.0)
    }

    /// The colours as they are seen in the window. One that is not solid
    /// is seen mixed with what is under it: under the file list and the
    /// bars is the desktop, and under everything else the file list, as
    /// often as not. Where the desktop's colour is not known, the file
    /// list and the bars are taken as solid.
    fn seen(&self, desktop: Option<Color>) -> [Color; 11] {
        let under_window = |index: usize| match desktop {
            Some(desktop) => laid_over(self.colour(index), desktop),
            None => Color {
                a: 255,
                ..self.colour(index)
            },
        };
        let list = under_window(0);
        std::array::from_fn(|index| match index {
            0 | 1 => under_window(index),
            _ => laid_over(self.colour(index), list),
        })
    }

    /// The made-up wallpaper's colour at a place in the editor's window,
    /// given its sky on that row: the sky, with the sun over it.
    fn wallpaper_at(&self, sky: Color, at: Point) -> Color {
        let size = self.sample_size();
        let (across, down) = (size.width + 2.0 * DESK_EDGE, size.height + 2.0 * DESK_EDGE);
        let (x, y, wide) = SUN;
        let from_sun = ((at.x - DESK_AT.0 - x * across).powi(2)
            + (at.y - DESK_AT.1 - y * down).powi(2))
        .sqrt();
        let lit = |on: Color, strength: f32| {
            laid_over(
                Color {
                    r: SUNLIGHT.0,
                    g: SUNLIGHT.1,
                    b: SUNLIGHT.2,
                    a: (strength * 255.0).round() as u8,
                },
                on,
            )
        };
        if !self.sample.style.blur {
            return if from_sun <= wide / 2.0 {
                lit(sky, 1.0)
            } else {
                sky
            };
        }
        GLOW.iter()
            .filter(|(grown, _)| from_sun <= wide * grown / 2.0)
            .fold(sky, |on, (_, strength)| lit(on, *strength))
    }

    /// A slider moved: the open colour becomes what the three now say.
    fn slide(&mut self, set: impl FnOnce(&mut (f32, f32, f32))) {
        let Some(index) = self.open else {
            return;
        };
        set(&mut self.hsl);
        self.shade = to_shade(self.hsl.1, self.hsl.2);
        let colour = from_hsl(self.hsl, self.colour(index).a);
        self.draft.colors[index] = Some(colour);
        self.hex = colour.to_string();
        self.changed();
    }

    /// How big the sample window is drawn, from the size of the editor's.
    fn sample_size(&self) -> Size {
        Size::new(
            (self.window.width - PANEL - 2.0 * (GAP + DESK_EDGE)).max(480.0),
            (self.window.height - SCENES - 2.0 * (GAP + DESK_EDGE)).max(240.0),
        )
    }

    /// The sample window's own work, to be run and handed back to it.
    fn of_sample(&self, task: Task<app::Message>) -> Task<Msg> {
        let generation = self.generation;
        task.map(move |message| Msg::Sample(generation, Box::new(message)))
    }

    /// Starts the sample window again, to show the scene from the top.
    fn restage(&mut self) -> Task<Msg> {
        self.generation += 1;
        let _ = self.setup.work.forget();
        let (sample, task) = App::new(self.setup.work.args(self.setup.icons.clone()));
        self.sample = sample;
        self.of_sample(task)
            .chain(Task::done(Msg::Staged(self.generation)))
    }

    /// Begins again from another theme.
    fn begin_from(&mut self, name: String) -> Task<Msg> {
        // What was changed would be lost: said once, done when asked again.
        if self.edited && self.dropping.as_deref() != Some(&name) {
            self.note = Note::error(format!(
                "The changes to {} are not saved. Choose {name} again to drop them",
                self.name
            ));
            self.dropping = Some(name);
            return Task::none();
        }
        match open(self.themes_dir.as_deref(), &name) {
            Ok(opened) => {
                self.from = name;
                self.name = opened.name.clone();
                self.kept = opened.ours.then(|| (opened.name, opened.draft.clone()));
                self.font = opened.draft.font.clone().unwrap_or_default();
                self.began = opened.draft.clone();
                self.draft = opened.draft;
                self.undone.clear();
                self.redone.clear();
                self.last_edit = None;
                self.open = None;
                self.note = Note::default();
                self.changed();
                // Worn by the sample, and as yet untouched.
                self.edited = false;
            }
            Err(error) => self.note = Note::error(error),
        }
        Task::none()
    }

    /// Writes the theme into the user's `themes` folder under its name.
    fn save(&mut self) -> Result<String, Note> {
        let dir = self
            .themes_dir
            .clone()
            .ok_or_else(|| Note::error("There is no config folder to save a theme in"))?;
        let name = self.name.clone();
        draft::check_name(&name).map_err(Note::error)?;
        let file = dir.join(format!("{name}.css"));
        if self.draft.import.as_deref() == Some(&format!("{name}.css")) {
            return Err(Note::error(format!(
                "This builds on the theme called {name}, so it needs a name of its own"
            )));
        }
        if file.exists() {
            let made_here = std::fs::read_to_string(&file)
                .ok()
                .is_some_and(|css| Draft::read(&css).is_some());
            if !made_here {
                return Err(Note::error(format!(
                    "themes/{name}.css was written by hand, and is left as it is. \
                     Choose another name"
                )));
            }
            let this_one = self.kept.as_ref().is_some_and(|(kept, _)| *kept == name);
            if !this_one && self.may_replace.as_deref() != Some(&name) {
                self.may_replace = Some(name.clone());
                return Err(Note::info(format!(
                    "There is already a theme called {name}, made here earlier. \
                     Save again to replace it"
                )));
            }
        }
        std::fs::create_dir_all(&dir)
            .and_then(|()| write_whole(&file, &self.draft.css(None)))
            .map_err(|error| Note::error(format!("Could not save {}: {error}", file.display())))?;
        self.kept = Some((name.clone(), self.draft.clone()));
        self.began = self.draft.clone();
        self.may_replace = None;
        self.closing = false;
        self.edited = false;
        self.dropping = None;
        self.list();
        self.from = name.clone();
        Ok(name)
    }

    /// Has DHD wear the theme that was just saved, from its next window.
    fn wear(&mut self, name: &str) -> Note {
        if self.config_names_theme {
            return Note::info(format!(
                "Saved. Your config names its theme: write name = \"{name}\" under \
                 [theme] there for DHD to wear this one"
            ));
        }
        let Some(dir) = &self.setup.state_dir else {
            return Note::error("Saved, but there is nowhere to note the choice");
        };
        match std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(dir.join("theme"), format!("{name}\n")))
        {
            Ok(()) => Note::info(format!(
                "Saved. DHD wears {name} from the next window it opens; in one \
                 that is open, choose it in the theme picker"
            )),
            Err(error) => Note::error(format!("Saved, but the choice was not noted: {error}")),
        }
    }

    pub fn update(&mut self, message: Msg) -> Task<Msg> {
        let edit = edit_of(&message, self.open);
        let before = edit.map(|_| self.draft.clone());
        let task = self.handle(message);
        if let (Some(edit), Some(before)) = (edit, before)
            && before != self.draft
        {
            let now = Instant::now();
            let goes_on = edit != Edit::Once
                && self
                    .last_edit
                    .is_some_and(|(last, at)| last == edit && now.duration_since(at) < SAME_EDIT);
            if !goes_on {
                self.undone.push(before);
                if self.undone.len() > MOST_UNDONE {
                    self.undone.remove(0);
                }
            }
            self.redone.clear();
            self.last_edit = Some((edit, now));
        }
        task
    }

    /// After the draft was put back to an earlier one, or on to a later.
    fn restored(&mut self) {
        self.font = self.draft.font.clone().unwrap_or_default();
        self.last_edit = None;
        self.changed();
        if let Some(index) = self.open {
            self.tune_to(index);
        }
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undone.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redone.is_empty()
    }

    fn handle(&mut self, message: Msg) -> Task<Msg> {
        match message {
            Msg::Tab(tab) => {
                self.tab = tab;
                Task::none()
            }
            Msg::Undo => {
                match self.undone.pop() {
                    Some(earlier) => {
                        let later = std::mem::replace(&mut self.draft, earlier);
                        self.redone.push(later);
                        self.restored();
                        self.note = Note::default();
                    }
                    None => self.note = Note::info("Nothing to take back"),
                }
                Task::none()
            }
            Msg::Redo => {
                match self.redone.pop() {
                    Some(later) => {
                        let earlier = std::mem::replace(&mut self.draft, later);
                        self.undone.push(earlier);
                        self.restored();
                        self.note = Note::default();
                    }
                    None => self.note = Note::info("Nothing to make again"),
                }
                Task::none()
            }
            Msg::Reset(index) => {
                if index < COLORS.len() {
                    self.draft.colors[index] = self.began.colors[index];
                    self.changed();
                    if self.open == Some(index) {
                        self.tune_to(index);
                    }
                }
                Task::none()
            }
            Msg::Sample(generation, message) => {
                if generation != self.generation {
                    return Task::none();
                }
                // The window the sample would be handed is the editor's:
                // nothing is to be dragged out of it or blurred behind it.
                if matches!(*message, app::Message::Native(_) | app::Message::Surface(_)) {
                    return Task::none();
                }
                let task = self.sample.update(*message);
                self.of_sample(task)
            }
            Msg::Staged(generation) => {
                if generation != self.generation {
                    return Task::none();
                }
                let size = self.sample_size();
                let tasks = sample::stage(&mut self.sample, self.scene, size);
                self.of_sample(Task::batch(tasks))
            }
            Msg::Ignored => Task::none(),
            Msg::Show(scene) => {
                self.scene = scene;
                self.restage()
            }
            Msg::From(name) => self.begin_from(name),
            Msg::Name(name) => {
                self.name = name;
                self.may_replace = None;
                Task::none()
            }
            Msg::Colour(index) => {
                // The sliders begin a change of their own each time.
                self.last_edit = None;
                if self.open == Some(index) {
                    self.open = None;
                } else if index < COLORS.len() {
                    return self.open_colour(index);
                }
                Task::none()
            }
            Msg::ShadeAt(at) => {
                self.shade_at = Some(at);
                if self.shading {
                    self.shade_here();
                }
                Task::none()
            }
            Msg::ShadeHeld(held) => {
                self.shading = held;
                if held {
                    self.shade_here();
                }
                Task::none()
            }
            Msg::Pointed(at) => {
                self.pointed = Some(Point::new(at.x + SAMPLE_AT.0, at.y + SAMPLE_AT.1));
                Task::none()
            }
            // What is under the pointer is read off the window as it was
            // drawn: nothing else knows what every pixel of it is.
            Msg::Pick => {
                let Some(at) = self.pointed else {
                    return Task::none();
                };
                window::latest()
                    .and_then(window::screenshot)
                    .map(move |shot| Msg::Picked(shot, at))
            }
            Msg::Picked(shot, at) => {
                let scale = shot.scale_factor;
                let (wide, tall) = (shot.size.width as i32, shot.size.height as i32);
                let pixel = |x: i32, y: i32| -> Option<[u8; 3]> {
                    if !(0..wide).contains(&x) || !(0..tall).contains(&y) {
                        return None;
                    }
                    let first = ((y * wide + x) * 4) as usize;
                    let found = shot.rgba.get(first..first + 3)?;
                    Some([found[0], found[1], found[2]])
                };
                let (x, y) = ((at.x * scale) as i32, (at.y * scale) as i32);
                let near = (2.0 * scale).round().max(1.0) as i32;
                let mut around = Vec::new();
                for row in (y - near)..=(y + near) {
                    for column in (x - near)..=(x + near) {
                        around.extend(pixel(column, row));
                    }
                }
                // Behind a see-through window is the made-up wallpaper.
                // Its sky is the same all along a row, and is there to be
                // read beside the sample, where nothing is over it.
                let desktop = pixel(((DESK_AT.0 + DESK_EDGE / 2.0) * scale) as i32, y)
                    .map(|[r, g, b]| self.wallpaper_at(Color { r, g, b, a: 255 }, at));
                let Some(index) = painted_with(&around, &self.seen(desktop)) else {
                    self.note = Note::info("Nothing of the theme's is painted just there");
                    return Task::none();
                };
                self.last_edit = None;
                self.open_colour(index)
            }
            Msg::Hue(hue) => {
                self.slide(|hsl| hsl.0 = hue);
                Task::none()
            }
            Msg::Saturation(saturation) => {
                self.slide(|hsl| hsl.1 = saturation);
                Task::none()
            }
            Msg::Lightness(lightness) => {
                self.slide(|hsl| hsl.2 = lightness);
                Task::none()
            }
            Msg::Opacity(part) => {
                if let Some(index) = self.open {
                    let colour = Color {
                        a: (part.clamp(0.0, 1.0) * 255.0).round() as u8,
                        ..self.colour(index)
                    };
                    self.draft.colors[index] = Some(colour);
                    self.hex = colour.to_string();
                    self.changed();
                }
                Task::none()
            }
            Msg::Hex(typed) => {
                let trimmed = typed.trim();
                let written = if trimmed.starts_with('#') {
                    trimmed.to_string()
                } else {
                    format!("#{trimmed}")
                };
                self.hex = typed;
                if let (Some(index), Ok(colour)) = (self.open, Color::parse(&written)) {
                    self.draft.colors[index] = Some(colour);
                    self.changed();
                    let (hue, saturation, lightness) = to_hsl(colour);
                    self.hsl = if saturation == 0.0 {
                        (self.hsl.0, 0.0, lightness)
                    } else {
                        (hue, saturation, lightness)
                    };
                }
                Task::none()
            }
            Msg::Unset(index) => {
                if index < COLORS.len() && self.can_unset(index) {
                    self.draft.colors[index] = None;
                    self.changed();
                    if self.open == Some(index) {
                        self.tune_to(index);
                    }
                }
                Task::none()
            }
            Msg::FontTyped(typed) => {
                self.draft.font = Some(draft::plain(&typed));
                self.font = typed;
                self.changed();
                Task::none()
            }
            Msg::FontSought(sought) => {
                self.font_sought = sought;
                Task::none()
            }
            Msg::Size(setting, size) => {
                match setting {
                    Setting::FontSize => self.draft.font_size = Some(size),
                    Setting::RowHeight => self.draft.row_height = Some(size),
                    Setting::Radius => self.draft.radius = Some(size),
                    _ => {}
                }
                self.changed();
                Task::none()
            }
            Msg::Chosen(setting, value) => {
                match setting {
                    Setting::Font => {
                        self.draft.font = Some(draft::plain(&value));
                        self.font = value;
                        // The list begins whole again the next time.
                        self.font_sought.clear();
                    }
                    Setting::Syntax => self.draft.syntax = Some(value),
                    Setting::Icons => self.draft.icons = Some(value),
                    _ => {}
                }
                self.changed();
                Task::none()
            }
            Msg::Blur(blur) => {
                // Blurred is how it is when a theme says nothing, so only
                // a theme built on one that says otherwise has to say so.
                self.draft.blur = (!blur || self.draft.import.is_some()).then_some(blur);
                self.changed();
                Task::none()
            }
            Msg::Place(index, place) => {
                self.draft.places[index] = Some(place);
                self.changed();
                // There is nothing to see of it unless it is up.
                let scene = PLACED_NAMES[index].1;
                if self.scene == scene {
                    return Task::none();
                }
                self.scene = scene;
                self.restage()
            }
            Msg::OwnPlace(index, own) => {
                self.draft.places[index] = own.then(|| places(&self.shown)[index]);
                self.changed();
                Task::none()
            }
            Msg::Own(setting, own) => {
                let shown = &self.shown;
                match setting {
                    Setting::Font => {
                        self.draft.font = own.then(|| shown.font.clone());
                        self.font = self.draft.font.clone().unwrap_or_default();
                    }
                    Setting::FontSize => self.draft.font_size = own.then_some(shown.font_size),
                    Setting::RowHeight => self.draft.row_height = own.then_some(shown.row_height),
                    Setting::Radius => self.draft.radius = own.then_some(shown.radius),
                    Setting::Syntax => self.draft.syntax = own.then(|| shown.syntax.clone()),
                    Setting::Icons => self.draft.icons = own.then(|| shown.icons.clone()),
                }
                self.changed();
                Task::none()
            }
            Msg::Save => {
                self.note = match self.save() {
                    Ok(name) => Note::info(format!("Saved as themes/{name}.css")),
                    Err(note) => note,
                };
                Task::none()
            }
            Msg::Use => {
                self.note = match self.save() {
                    Ok(name) => self.wear(&name),
                    Err(note) => note,
                };
                Task::none()
            }
            Msg::Resized(size) => {
                self.window = size;
                let task = self
                    .sample
                    .update(app::Message::Resized(self.sample_size()));
                self.of_sample(task)
            }
            Msg::Close => {
                if self.edited && !self.closing {
                    self.closing = true;
                    self.note = Note::error("Not saved. Close again to throw the changes away");
                    return Task::none();
                }
                iced::exit()
            }
        }
    }

    // --- The window -------------------------------------------------------

    pub fn view(&self) -> Element<'_, Msg> {
        let page = match self.tab {
            Tab::Colours => self.colours_page(),
            Tab::Shape => self.shape_page(),
            Tab::Places => self.places_page(),
        };
        let rule = || {
            container(Space::new().width(Length::Fill).height(1)).style(|_| container::Style {
                background: Some(chrome::BORDER.into()),
                ..container::Style::default()
            })
        };
        // What is always wanted stays put; only the page under it scrolls.
        let panel = container(column![
            self.header(),
            rule(),
            container(self.tabs()).padding([10, 16]),
            scrollable(page)
                .id(PAGE)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new().width(6).scroller_width(6),
                ))
                .height(Length::Fill),
        ])
        .width(PANEL)
        .height(Length::Fill)
        .style(|_| container::Style {
            background: Some(chrome::PANEL.into()),
            ..container::Style::default()
        });
        let line =
            container(Space::new().width(1).height(Length::Fill)).style(|_| container::Style {
                background: Some(chrome::BORDER.into()),
                ..container::Style::default()
            });

        // The window DHD itself draws, in the theme being edited. Whatever
        // it would have done about a click or a key is dropped.
        let sample = themer(
            Some(self.sample.theme()),
            self.sample.view().map(|_| Msg::Ignored),
        );
        // Over it, something to take the clicks: a click on any part of
        // the sample opens the colour that part is painted with.
        let sample = stack![
            sample,
            mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
                .on_move(Msg::Pointed)
                .on_press(Msg::Pick)
                .interaction(mouse::Interaction::Crosshair),
        ];
        // A theme that is see-through is shown over something to see: a
        // made-up wallpaper, as the desktop would be behind the window.
        let behind: Element<'_, Msg> = if self.sample.is_see_through() {
            self.wallpaper()
        } else {
            Space::new().width(Length::Fill).height(Length::Fill).into()
        };
        let on_desk = stack![
            behind,
            container(sample)
                .id(DESK)
                .padding(DESK_EDGE)
                .width(Length::Fill)
                .height(Length::Fill),
        ];
        let desk = container(column![self.scenes(), on_desk].spacing(GAP))
            .padding(GAP)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(chrome::DESK.into()),
                ..container::Style::default()
            });

        row![panel, line, desk].into()
    }

    /// A made-up wallpaper for behind a sample that is see-through, as the
    /// desktop would be behind the window. Where the theme has what shows
    /// through blurred, it is drawn as blurring would leave it: no edges,
    /// no stars, the sun a glow. That is a likeness, not the desktop's own
    /// blur, which the editor has no way to borrow.
    fn wallpaper(&self) -> Element<'_, Msg> {
        let blurred = self.sample.style.blur;
        let size = self.sample_size();
        let (across, down) = (size.width + 2.0 * DESK_EDGE, size.height + 2.0 * DESK_EDGE);
        let disc = |(x, y, wide): (f32, f32, f32), colour: iced::Color| {
            let disc =
                container(Space::new().width(wide).height(wide)).style(move |_| container::Style {
                    background: Some(colour.into()),
                    border: Border {
                        radius: (wide / 2.0).into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                });
            container(disc)
                .padding(iced::Padding {
                    left: (x * across - wide / 2.0).max(0.0),
                    top: (y * down - wide / 2.0).max(0.0),
                    ..iced::Padding::ZERO
                })
                .width(Length::Fill)
                .height(Length::Fill)
        };
        let mut layers = iced::widget::Stack::new().push(
            container(Space::new().width(Length::Fill).height(Length::Fill)).style(move |_| {
                container::Style {
                    background: Some(Background::Gradient(sky(blurred).into())),
                    ..container::Style::default()
                }
            }),
        );
        let sunlight = iced::Color::from_rgb8(SUNLIGHT.0, SUNLIGHT.1, SUNLIGHT.2);
        if blurred {
            let (x, y, wide) = SUN;
            for (grown, strength) in GLOW {
                layers = layers.push(disc(
                    (x, y, wide * grown),
                    iced::Color {
                        a: strength,
                        ..sunlight
                    },
                ));
            }
        } else {
            layers = layers.push(disc(SUN, sunlight));
            for star in STARS {
                layers = layers.push(disc(star, iced::Color::WHITE));
            }
        }
        layers.into()
    }

    /// The buttons that say what the sample shows, in two rows.
    fn scenes(&self) -> Element<'_, Msg> {
        let half = Scene::ALL.len() / 2;
        let line = |scenes: &[Scene]| {
            let mut line = Row::new().spacing(4);
            for scene in scenes {
                line = line.push(segment(
                    scene.title(),
                    *scene == self.scene,
                    Msg::Show(*scene),
                ));
            }
            line
        };
        // As tall as the sample window is told there is room under.
        container(tray(
            column![line(&Scene::ALL[..half]), line(&Scene::ALL[half..])]
                .spacing(4)
                .into(),
        ))
        .height(SCENES - GAP)
        .into()
    }

    /// The pages of the panel, to turn to.
    fn tabs(&self) -> Element<'_, Msg> {
        let mut line = Row::new().spacing(4);
        for (tab, title) in Tab::ALL {
            line = line.push(segment(title, tab == self.tab, Msg::Tab(tab)));
        }
        tray(line.into())
    }

    /// The top of the panel, which stays put: the theme's name, where it
    /// began, saving it, and taking changes back.
    fn header(&self) -> Element<'_, Msg> {
        let saved = if self.is_changed() {
            text("not saved").size(12).color(chrome::WARNING)
        } else {
            text("saved").size(12).color(chrome::MUTED)
        };
        let mut header = Column::new().spacing(10).padding(16).width(Length::Fill);
        header = header.push(
            row![heading("Theme"), Space::new().width(Length::Fill), saved]
                .align_y(Alignment::Center),
        );
        header = header.push(labelled(
            "Name",
            text_input("a name for it", &self.name)
                .on_input(Msg::Name)
                .on_submit(Msg::Save)
                .size(14)
                .padding([6, 9])
                .style(field)
                .into(),
        ));
        header = header.push(labelled(
            "Begin from",
            pick_list(self.listed.clone(), Some(self.from.clone()), Msg::From)
                .width(Length::Fill)
                .text_size(14)
                .padding([6, 9])
                .style(chooser)
                .menu_style(menu_look)
                .into(),
        ));
        let quiet_button = |words: &'static str, message: Option<Msg>| {
            button(text(words).size(13))
                .padding([6, 11])
                .style(quiet)
                .on_press_maybe(message)
        };
        header = header.push(
            row![
                button(text("Save").size(13))
                    .padding([6, 14])
                    .style(primary)
                    .on_press(Msg::Save),
                quiet_button("Save and use", Some(Msg::Use)),
                Space::new().width(Length::Fill),
                quiet_button("Undo", self.can_undo().then_some(Msg::Undo)),
                quiet_button("Redo", self.can_redo().then_some(Msg::Redo)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
        if !self.note.text.is_empty() {
            header = header.push(text(&self.note.text).size(13).color(if self.note.is_error {
                chrome::DANGER
            } else {
                chrome::ACCENT
            }));
        }
        if let Some(complaint) = &self.complaint {
            header = header.push(text(complaint).size(13).color(chrome::DANGER));
        }
        header.into()
    }

    /// What the user's config has taken out of a theme's hands, said at
    /// the foot of each page.
    fn pinned_note(&self) -> Option<Element<'_, Msg>> {
        (!self.pinned.is_empty()).then(|| {
            small(format!(
                "Your config sets {} itself under [theme]. In DHD that stays as the \
                 config has it, whatever a theme says.",
                self.pinned.join(", ")
            ))
            .into()
        })
    }

    /// The page of colours: each with what it is for, and the one that is
    /// open with its sliders under it.
    fn colours_page(&self) -> Element<'_, Msg> {
        let mut page = Column::new()
            .spacing(10)
            .padding(iced::Padding {
                top: 2.0,
                right: 16.0,
                bottom: 16.0,
                left: 16.0,
            })
            .width(Length::Fill);
        if let Some(import) = &self.draft.import {
            page = page.push(small(format!(
                "Builds on {import}, which has rules of its own. What is not set here is \
                 as that file has it."
            )));
        }
        page = page.push(small(
            "Click a colour, or anything in the sample, to change it.".to_string(),
        ));
        let mut colours = Column::new().spacing(2).width(Length::Fill);
        for index in 0..COLORS.len() {
            colours = colours.push(if self.open == Some(index) {
                // The open colour and its sliders are one card.
                container(column![self.colour_row(index), self.tuner(index)])
                    .width(Length::Fill)
                    .style(|_| container::Style {
                        background: Some(chrome::RAISED.into()),
                        border: Border {
                            radius: 8.0.into(),
                            ..Border::default()
                        },
                        ..container::Style::default()
                    })
                    .into()
            } else {
                self.colour_row(index)
            });
        }
        page = page.push(colours);

        // How well each thing written reads on what it is written on.
        page = page.push(Space::new().height(2));
        page = page.push(heading("How well it reads"));
        let mut reads = Column::new().spacing(5).width(Length::Fill);
        for read in self.reads() {
            let (ink, paper) = (paint(read.ink), paint(read.paper));
            let sample = container(text("Aa").size(12).color(ink))
                .width(34)
                .height(20)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(move |_| container::Style {
                    background: Some(paper.into()),
                    border: Border {
                        color: chrome::BORDER,
                        width: 1.0,
                        radius: 5.0.into(),
                    },
                    ..container::Style::default()
                });
            let colour = if read.is_enough() {
                chrome::TEXT
            } else {
                chrome::WARNING
            };
            reads = reads.push(
                row![
                    sample,
                    text(read.title())
                        .size(13)
                        .width(Length::Fill)
                        .color(colour),
                    text(if read.is_enough() {
                        format!("{:.1}", read.ratio)
                    } else {
                        format!("hard to read  {:.1}", read.ratio)
                    })
                    .size(12)
                    .font(Font::MONOSPACE)
                    .color(colour),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        page = page.push(reads);
        page = page.push(small(
            "Contrast, to 1. Text reads comfortably from 4.5; dim text and icons from 3."
                .to_string(),
        ));
        if self.sample.is_see_through() {
            page = page.push(
                text(
                    "Part of the window is see-through: how well things read there depends \
                     on what is behind the window too.",
                )
                .size(12)
                .color(chrome::WARNING),
            );
        }
        page = page.push(
            checkbox(self.shown.blur)
                .label("Blur what shows through the window")
                .size(16)
                .text_size(13)
                .style(tick)
                .on_toggle(Msg::Blur),
        );
        if !self.sample.is_see_through() {
            page = page.push(small(
                "Nothing shows through yet: lower the opacity of the background or the surface."
                    .to_string(),
            ));
        }
        if let Some(note) = self.pinned_note() {
            page = page.push(note);
        }
        page.into()
    }

    /// The page of the font, the sizes, the colours for code and the icons.
    fn shape_page(&self) -> Element<'_, Msg> {
        let mut page = Column::new()
            .spacing(12)
            .padding(iced::Padding {
                top: 2.0,
                right: 16.0,
                bottom: 16.0,
                left: 16.0,
            })
            .width(Length::Fill);
        page = page.push(small(
            "Ticked, the theme sets it. Unticked, it is left to the config.".to_string(),
        ));
        let draft = &self.draft;
        let shown = &self.shown;
        // Unset, the field says in grey what is used all the same.
        let font_used = if shown.font.is_empty() {
            "the desktop's"
        } else {
            &shown.font
        };
        page = page.push(self.setting(
            Setting::Font,
            "Font",
            draft.font.is_some(),
            if self.fonts.options().is_empty() {
                text_input(font_used, &self.font)
                    .on_input(Msg::FontTyped)
                    .size(14)
                    .padding([6, 9])
                    .style(field)
                    .into()
            } else {
                // A list to choose from, which typing narrows down: there
                // are hundreds of fonts on a desktop.
                combo_box(&self.fonts, font_used, draft.font.as_ref(), |name| {
                    Msg::Chosen(Setting::Font, name)
                })
                .on_input(Msg::FontSought)
                // No taller than a few fonts, and no taller than the few
                // there are once typing has narrowed them down.
                .menu_height(if self.fonts_fitting() > FONTS_SHOWN {
                    Length::Fixed(FONTS_SHOWN as f32 * FONT_LINE)
                } else {
                    Length::Shrink
                })
                // The arrow of iced's own drop-downs, so that it looks
                // like the two below it.
                .icon(text_input::Icon {
                    font: Font::with_name("Iced-Icons"),
                    code_point: '\u{e800}',
                    size: None,
                    spacing: 8.0,
                    side: text_input::Side::Right,
                })
                .size(14.0)
                .padding([6, 9])
                .input_style(field)
                .menu_style(menu_look)
                .into()
            },
        ));
        if let Some(missing) = self.font_missing() {
            page = page.push(text(missing).size(12).color(chrome::WARNING));
        }
        page = page.push(self.sized(
            Setting::FontSize,
            "Text size",
            draft.font_size,
            shown.font_size,
            (8.0, 28.0),
            0.5,
        ));
        page = page.push(self.sized(
            Setting::RowHeight,
            "Row height",
            draft.row_height,
            shown.row_height,
            (16.0, 60.0),
            1.0,
        ));
        page = page.push(self.sized(
            Setting::Radius,
            "Corners",
            draft.radius,
            shown.radius,
            draft::RADIUS,
            1.0,
        ));
        let syntax = self
            .syntaxes
            .iter()
            .find(|name| name.eq_ignore_ascii_case(&shown.syntax))
            .cloned();
        page = page.push(
            self.setting(
                Setting::Syntax,
                "Code colours",
                draft.syntax.is_some(),
                pick_list(self.syntaxes.clone(), syntax, |name| {
                    Msg::Chosen(Setting::Syntax, name)
                })
                .width(Length::Fill)
                .text_size(14)
                .padding([6, 9])
                .style(chooser)
                .menu_style(menu_look)
                .into(),
            ),
        );
        let mut icons = vec!["dhd".to_string(), "desktop".to_string()];
        if !icons.contains(&shown.icons) {
            icons.push(shown.icons.clone());
        }
        page = page.push(
            self.setting(
                Setting::Icons,
                "Icons",
                draft.icons.is_some(),
                pick_list(icons, Some(shown.icons.clone()), |name| {
                    Msg::Chosen(Setting::Icons, name)
                })
                .width(Length::Fill)
                .text_size(14)
                .padding([6, 9])
                .style(chooser)
                .menu_style(menu_look)
                .into(),
            ),
        );
        if let Some(note) = self.pinned_note() {
            page = page.push(note);
        }
        page.into()
    }

    /// The page of where the things that float come up.
    fn places_page(&self) -> Element<'_, Msg> {
        let mut page = Column::new()
            .spacing(14)
            .padding(iced::Padding {
                top: 2.0,
                right: 16.0,
                bottom: 16.0,
                left: 16.0,
            })
            .width(Length::Fill);
        page = page.push(small(
            "Click a place in the little window, and the sample shows it there. Ticked, \
             the theme says where; unticked, it is left to the config."
                .to_string(),
        ));
        for index in 0..PLACED_NAMES.len() {
            page = page.push(self.placing(index));
        }
        if let Some(note) = self.pinned_note() {
            page = page.push(note);
        }
        page.into()
    }

    /// How many of the fonts fit what is typed over their list, as the
    /// list itself finds them: every run of letters and digits typed is
    /// somewhere in the name, capitals and spaces aside.
    fn fonts_fitting(&self) -> usize {
        let bare = |text: &str| -> String {
            text.to_lowercase()
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .collect()
        };
        let sought = self.font_sought.to_lowercase();
        let parts: Vec<&str> = sought.split(|c: char| !c.is_ascii_alphanumeric()).collect();
        self.fonts
            .options()
            .iter()
            .map(|font| bare(font))
            .filter(|font| parts.iter().all(|part| font.contains(part)))
            .count()
    }

    /// What there is to say of a font the theme names that is not among
    /// those installed: a theme made on another machine, or a name typed
    /// into the file by hand.
    fn font_missing(&self) -> Option<String> {
        let font = self.draft.font.as_ref().filter(|font| !font.is_empty())?;
        let fonts = self.fonts.options();
        (!fonts.is_empty() && !fonts.iter().any(|name| name.eq_ignore_ascii_case(font)))
            .then(|| format!("{font} is not installed here: text is drawn in the desktop's font."))
    }

    /// One thing that floats over the window, and a little window with
    /// nine places to click for where it comes up.
    fn placing(&self, index: usize) -> Element<'_, Msg> {
        let now = places(&self.shown)[index];
        let mut pad = Column::new().spacing(3);
        for line in Place::ALL.chunks(3) {
            let mut cells = Row::new().spacing(3);
            for place in line {
                let chosen = *place == now;
                cells = cells.push(
                    button(Space::new())
                        .width(32)
                        .height(19)
                        .padding(0)
                        .style(move |_, status| {
                            let hovered =
                                matches!(status, button::Status::Hovered | button::Status::Pressed);
                            button::Style {
                                background: Some(
                                    if chosen {
                                        chrome::ACCENT
                                    } else if hovered {
                                        chrome::BORDER
                                    } else {
                                        chrome::RAISED
                                    }
                                    .into(),
                                ),
                                border: Border {
                                    radius: 3.0.into(),
                                    ..Border::default()
                                },
                                ..button::Style::default()
                            }
                        })
                        .on_press(Msg::Place(index, *place)),
                );
            }
            pad = pad.push(cells);
        }
        let pad = container(pad).padding(4).style(|_| container::Style {
            background: Some(chrome::FIELD.into()),
            border: Border {
                color: chrome::BORDER,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        });
        row![
            checkbox(self.draft.places[index].is_some())
                .on_toggle(move |own| Msg::OwnPlace(index, own))
                .size(16)
                .style(tick),
            text(PLACED_NAMES[index].0).size(14).width(LABEL),
            pad,
            text(now.name()).size(13).color(chrome::MUTED),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    /// One colour: what it is now, what it is for, and how it is written.
    fn colour_row(&self, index: usize) -> Element<'_, Msg> {
        let (name, what) = COLOUR_NAMES[index];
        let colour = self.colour(index);
        let own = self.draft.colors[index].is_some();
        let open = self.open == Some(index);
        let swatch =
            container(Space::new().width(26).height(26)).style(move |_| container::Style {
                background: Some(paint(colour).into()),
                border: Border {
                    color: chrome::BORDER,
                    width: 1.0,
                    radius: 7.0.into(),
                },
                ..container::Style::default()
            });
        let written = if own {
            colour.to_string()
        } else if self.draft.import.is_some() {
            "as it builds on".to_string()
        } else {
            "worked out".to_string()
        };
        button(
            row![
                swatch,
                column![
                    text(name).size(14),
                    text(what).size(11).color(chrome::MUTED),
                ]
                .width(Length::Fill),
                text(written).size(12).font(Font::MONOSPACE).color(if own {
                    chrome::TEXT
                } else {
                    chrome::MUTED
                }),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([5, 8])
        .style(move |_, status| {
            // Open, it is the head of the card its sliders are in.
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: (hovered && !open).then(|| chrome::RAISED.into()),
                text_color: chrome::TEXT,
                border: Border {
                    radius: 8.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        })
        .on_press(Msg::Colour(index))
        .into()
    }

    /// The open colour's hex field and its sliders, each with what it is
    /// and what it stands at.
    fn tuner(&self, index: usize) -> Element<'_, Msg> {
        let (hue, saturation, lightness) = self.hsl;
        let colour = self.colour(index);
        let opacity = f32::from(colour.a) / 255.0;
        let solid = paint(Color { a: 255, ..colour });
        // The clear end of the opacity strip is a grey the colour stands
        // out from, as it would from whatever is behind it.
        let clear = if lightness < 0.5 {
            iced::Color::from_rgb8(0xb8, 0xb8, 0xb8)
        } else {
            iced::Color::from_rgb8(0x3c, 0x3c, 0x3c)
        };
        let at = |hsl: (f32, f32, f32)| paint(from_hsl(hsl, 255));
        let across = |stops: &[(f32, iced::Color)]| {
            let mut strip = gradient::Linear::new(Radians(FRAC_PI_2));
            for (offset, colour) in stops {
                strip = strip.add_stop(*offset, *colour);
            }
            strip
        };
        let hues: Vec<(f32, iced::Color)> = (0..=6)
            .map(|step| {
                let part = step as f32 / 6.0;
                (part, at((part * 360.0, 1.0, 0.5)))
            })
            .collect();
        let small_button = |words: &'static str, message: Msg| {
            button(text(words).size(12))
                .padding([4, 9])
                .style(quiet)
                .on_press(message)
        };
        let mut top = row![
            text_input("#rrggbb", &self.hex)
                .on_input(Msg::Hex)
                .font(Font::MONOSPACE)
                .size(13)
                .padding([5, 8])
                .width(104)
                .style(field),
            Space::new().width(Length::Fill),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        // Back to how it was when the theme was opened or last saved.
        if self.draft.colors[index] != self.began.colors[index] {
            top = top.push(small_button("Reset", Msg::Reset(index)));
        }
        if self.can_unset(index) && self.draft.colors[index].is_some() {
            let words = if self.draft.import.is_some() {
                "As it builds on"
            } else {
                "Work it out"
            };
            top = top.push(small_button(words, Msg::Unset(index)));
        }
        fn slide<'a>(
            name: &'static str,
            stands_at: String,
            strip: Element<'a, Msg>,
        ) -> Row<'a, Msg> {
            row![
                text(name).size(12).color(chrome::MUTED).width(64),
                strip,
                text(stands_at)
                    .size(12)
                    .font(Font::MONOSPACE)
                    .color(chrome::TEXT)
                    .width(36)
                    .align_x(Alignment::End),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        }
        // Saturation across and brightness up, of the hue the colour has:
        // white to the hue, with black coming up from the foot over it.
        let layer = |colours: gradient::Linear| {
            container(Space::new().width(SQUARE.0).height(SQUARE.1)).style(move |_| {
                container::Style {
                    background: Some(Background::Gradient(colours.into())),
                    border: Border {
                        radius: 6.0.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }
            })
        };
        const RING: f32 = 14.0;
        let ring =
            container(Space::new().width(RING).height(RING)).style(move |_| container::Style {
                background: Some(solid.into()),
                border: Border {
                    color: iced::Color::WHITE,
                    width: 2.0,
                    radius: (RING / 2.0).into(),
                },
                shadow: iced::Shadow {
                    color: iced::Color::BLACK,
                    offset: iced::Vector::ZERO,
                    blur_radius: 3.0,
                },
                ..container::Style::default()
            });
        let (shade_across, shade_up) = self.shade;
        let square = mouse_area(
            container(stack![
                layer(across(&[
                    (0.0, iced::Color::WHITE),
                    (1.0, at((hue, 1.0, 0.5))),
                ])),
                layer(
                    gradient::Linear::new(Radians(PI))
                        .add_stop(0.0, iced::Color::TRANSPARENT)
                        .add_stop(1.0, iced::Color::BLACK)
                ),
                container(ring).padding(iced::Padding {
                    left: (shade_across * SQUARE.0 - RING / 2.0).clamp(0.0, SQUARE.0 - RING),
                    top: ((1.0 - shade_up) * SQUARE.1 - RING / 2.0).clamp(0.0, SQUARE.1 - RING),
                    ..iced::Padding::ZERO
                }),
            ])
            .width(SQUARE.0)
            .height(SQUARE.1),
        )
        .on_move(Msg::ShadeAt)
        .on_press(Msg::ShadeHeld(true))
        .on_release(Msg::ShadeHeld(false))
        .on_exit(Msg::ShadeHeld(false))
        .interaction(mouse::Interaction::Crosshair);
        container(
            column![
                top,
                square,
                slide(
                    "Hue",
                    format!("{hue:.0}°"),
                    strip(
                        across(&hues),
                        slider(0.0..=360.0, hue, Msg::Hue).step(1.0_f32)
                    ),
                ),
                slide(
                    "Saturation",
                    format!("{:.0}%", saturation * 100.0),
                    strip(
                        across(&[
                            (0.0, at((hue, 0.0, lightness))),
                            (1.0, at((hue, 1.0, lightness))),
                        ]),
                        slider(0.0..=1.0, saturation, Msg::Saturation).step(0.005_f32),
                    ),
                ),
                slide(
                    "Lightness",
                    format!("{:.0}%", lightness * 100.0),
                    strip(
                        across(&[
                            (0.0, iced::Color::BLACK),
                            (0.5, at((hue, saturation, 0.5))),
                            (1.0, iced::Color::WHITE),
                        ]),
                        slider(0.0..=1.0, lightness, Msg::Lightness).step(0.005_f32),
                    ),
                ),
                slide(
                    "Opacity",
                    format!("{:.0}%", opacity * 100.0),
                    strip(
                        across(&[(0.0, clear), (1.0, solid)]),
                        slider(0.0..=1.0, opacity, Msg::Opacity).step(0.01_f32),
                    ),
                ),
            ]
            .spacing(7),
        )
        .padding(iced::Padding {
            top: 4.0,
            right: 10.0,
            bottom: 10.0,
            left: 10.0,
        })
        .width(Length::Fill)
        .into()
    }

    /// One of the settings, with the box that says the theme sets it.
    fn setting<'a>(
        &self,
        setting: Setting,
        label: &'a str,
        own: bool,
        control: Element<'a, Msg>,
    ) -> Element<'a, Msg> {
        row![
            checkbox(own)
                .on_toggle(move |own| Msg::Own(setting, own))
                .size(16)
                .style(tick),
            text(label).size(14).width(LABEL),
            control,
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    /// A setting that is a number, as a slider with what it stands at.
    fn sized(
        &self,
        setting: Setting,
        label: &'static str,
        own: Option<f32>,
        shown: f32,
        (least, most): (f32, f32),
        step: f32,
    ) -> Element<'_, Msg> {
        // A size from a file may lie outside what the slider offers.
        let range = least.min(shown)..=most.max(shown);
        self.setting(
            setting,
            label,
            own.is_some(),
            row![
                slider(range, shown, move |size| Msg::Size(setting, size))
                    .step(step)
                    .style(rail),
                text(format!("{shown}"))
                    .size(13)
                    .font(Font::MONOSPACE)
                    .width(34)
                    .align_x(Alignment::End),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        )
    }

    /// How well each thing that is written reads on what it is written
    /// on: the pairs of colours that are put one on the other.
    pub(crate) fn reads(&self) -> Vec<Read> {
        // (what is written, what it is written on, the least that reads)
        let pairs = [
            (2, 0, 4.5),
            (2, 1, 4.5),
            (2, 5, 4.5),
            (3, 0, 3.0),
            (4, 0, 3.0),
            (2, 10, 4.5),
        ];
        // The desktop behind a see-through window cannot be known: the
        // file list and the bars are judged as if solid.
        let seen = self.seen(None);
        pairs
            .into_iter()
            .map(|(over, under, least)| {
                let paper = seen[under];
                let ink = laid_over(self.colour(over), paper);
                Read {
                    over,
                    under,
                    ink,
                    paper,
                    ratio: contrast(ink, paper),
                    least,
                }
            })
            .collect()
    }
}

/// One thing written on another, and how well it reads there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Read {
    /// Which of the colours is written, and which it is written on.
    over: usize,
    under: usize,
    /// The two as they are seen, one on the other.
    ink: Color,
    paper: Color,
    /// Their contrast, to one, and the least that reads.
    pub(crate) ratio: f32,
    least: f32,
}

impl Read {
    pub(crate) fn title(&self) -> String {
        format!(
            "{} on {}",
            COLOUR_NAMES[self.over].0,
            COLOUR_NAMES[self.under].0.to_lowercase()
        )
    }

    pub(crate) fn is_enough(&self) -> bool {
        self.ratio >= self.least
    }
}

/// The page of the panel, for scrolling it.
const PAGE: &str = "page";
/// Where the desk the sample window stands on begins in the editor's
/// window: beside the panel and under the scene buttons.
const DESK_AT: (f32, f32) = (PANEL + 1.0 + GAP, SCENES + GAP);
const DESK: &str = "desk";
/// And where the sample window itself does.
const SAMPLE_AT: (f32, f32) = (DESK_AT.0 + DESK_EDGE, DESK_AT.1 + DESK_EDGE);

/// Where a colour is in the square of its hue: how far across (its
/// saturation as a painter has it) and how far up (its brightness).
pub(crate) fn to_shade(saturation: f32, lightness: f32) -> (f32, f32) {
    let up = lightness + saturation * lightness.min(1.0 - lightness);
    let across = if up <= 0.0 {
        0.0
    } else {
        2.0 * (1.0 - lightness / up)
    };
    (across.clamp(0.0, 1.0), up.clamp(0.0, 1.0))
}

/// And back: the saturation and lightness of a place in the square.
pub(crate) fn from_shade(across: f32, up: f32) -> (f32, f32) {
    let lightness = up * (1.0 - across / 2.0);
    let room = lightness.min(1.0 - lightness);
    let saturation = if room <= 0.0 {
        0.0
    } else {
        (up - lightness) / room
    };
    (saturation.clamp(0.0, 1.0), lightness.clamp(0.0, 1.0))
}

/// Which of the theme's colours a spot of the window is painted with, from
/// the pixels at and around it, given the colours as they are seen.
///
/// Most of a spot is what is behind: the list, a bar, a row. If the spot
/// is all that, that is the answer. Otherwise something is drawn there, a
/// letter or an icon or a line, and what was pointed at is that. Its edges
/// are blurred into what is behind, so the pixel least like what is behind
/// is taken, and of the colours it leans towards, the one it is nearest.
/// What is drawn in no colour of the theme's (code, a picture) is given
/// as what is behind it.
pub(crate) fn painted_with(around: &[[u8; 3]], seen: &[Color; 11]) -> Option<usize> {
    let paint = |index: usize| [seen[index].r, seen[index].g, seen[index].b];
    let apart = |one: [u8; 3], other: [u8; 3]| -> i32 {
        (0..3)
            .map(|part| (i32::from(one[part]) - i32::from(other[part])).abs())
            .max()
            .unwrap_or(0)
    };
    let nearest = |pixel: [u8; 3], within: i32| {
        (0..seen.len())
            .min_by_key(|index| apart(pixel, paint(*index)))
            .filter(|index| apart(pixel, paint(*index)) <= within)
    };

    // What is behind: the colour most of the spot is.
    let base = around.iter().copied().max_by_key(|pixel| {
        around
            .iter()
            .filter(|other| apart(*pixel, **other) <= SAME_PAINT)
            .count()
    })?;
    let behind = nearest(base, 2 * SAME_PAINT);
    let lean = |pixel: [u8; 3]| -> [f32; 3] {
        std::array::from_fn(|part| f32::from(pixel[part]) - f32::from(base[part]))
    };
    let long = |lean: [f32; 3]| lean.iter().map(|part| part * part).sum::<f32>().sqrt();

    // The pixel least like it. All alike, there is nothing drawn here.
    let farthest = around
        .iter()
        .copied()
        .max_by(|one, other| long(lean(*one)).total_cmp(&long(lean(*other))))?;
    let away = lean(farthest);
    if long(away) < DRAWN {
        return behind.or_else(|| nearest(base, 48));
    }
    // The colours it leans towards, and is not further gone than: the
    // edge of a letter is somewhere on the line from what is behind it to
    // the letter's own colour.
    let mut drawn: Option<(usize, i32)> = None;
    for index in (0..seen.len()).filter(|index| Some(*index) != behind) {
        let whole = lean(paint(index));
        if long(whole) < DRAWN {
            continue;
        }
        let along: f32 = (0..3).map(|part| away[part] * whole[part]).sum();
        let alike = along / (long(away) * long(whole));
        let reach = along / (long(whole) * long(whole));
        let off = apart(farthest, paint(index));
        if alike > 0.94 && reach <= 1.25 && drawn.is_none_or(|(_, least)| off < least) {
            drawn = Some((index, off));
        }
    }
    drawn
        .map(|(index, _)| index)
        .or(behind)
        .or_else(|| nearest(farthest, 48))
}

fn heading<'a>(words: &'a str) -> Element<'a, Msg> {
    text(words)
        .size(12)
        .color(chrome::MUTED)
        .font(Font {
            weight: iced::font::Weight::Bold,
            ..Font::DEFAULT
        })
        .into()
}

/// A word of explanation, in small grey letters.
fn small<'a>(words: String) -> iced::widget::Text<'a> {
    text(words).size(12).color(chrome::MUTED)
}

fn labelled<'a>(label: &'a str, control: Element<'a, Msg>) -> Element<'a, Msg> {
    row![text(label).size(14).width(LABEL), control]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

/// Something to hold a row or two of [`segment`]s: they read as one
/// control with one of its parts chosen.
fn tray<'a>(segments: Element<'a, Msg>) -> Element<'a, Msg> {
    container(segments)
        .padding(4)
        .width(Length::Fill)
        .style(|_| container::Style {
            background: Some(chrome::RAISED.into()),
            border: Border {
                radius: 9.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

/// One of the things a [`tray`] offers. The chosen one is filled.
fn segment<'a>(title: &'a str, chosen: bool, message: Msg) -> Element<'a, Msg> {
    button(text(title).size(13).center().width(Length::Fill))
        .width(Length::FillPortion(1))
        .padding([5, 4])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: if chosen {
                    Some(chrome::ACCENT.into())
                } else if hovered {
                    Some(chrome::BORDER.into())
                } else {
                    None
                },
                text_color: if chosen { chrome::DESK } else { chrome::TEXT },
                border: Border {
                    radius: 6.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        })
        .on_press(message)
        .into()
}

/// A colour a little nearer to white: what is pointed at.
fn lifted(colour: iced::Color, by: f32) -> iced::Color {
    iced::Color {
        r: colour.r + (1.0 - colour.r) * by,
        g: colour.g + (1.0 - colour.g) * by,
        b: colour.b + (1.0 - colour.b) * by,
        a: colour.a,
    }
}

/// The button for the thing most likely wanted.
fn primary(_: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered | button::Status::Pressed => lifted(chrome::ACCENT, 0.18),
        button::Status::Disabled => chrome::RAISED,
        button::Status::Active => chrome::ACCENT,
    };
    button::Style {
        background: Some(background.into()),
        text_color: if status == button::Status::Disabled {
            chrome::MUTED
        } else {
            chrome::DESK
        },
        border: Border {
            radius: 6.0.into(),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

/// A button for the rest. One with nothing to do is greyed.
fn quiet(_: &Theme, status: button::Status) -> button::Style {
    let unavailable = status == button::Status::Disabled;
    button::Style {
        background: Some(
            match status {
                button::Status::Hovered | button::Status::Pressed => chrome::BORDER,
                _ => chrome::RAISED,
            }
            .into(),
        ),
        text_color: if unavailable {
            iced::Color {
                a: 0.45,
                ..chrome::MUTED
            }
        } else {
            chrome::TEXT
        },
        border: Border {
            color: if unavailable {
                iced::Color::TRANSPARENT
            } else {
                chrome::BORDER
            },
            width: 1.0,
            radius: 6.0.into(),
        },
        ..button::Style::default()
    }
}

/// Somewhere to type.
fn field(_: &Theme, status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: chrome::FIELD.into(),
        border: Border {
            color: match status {
                text_input::Status::Focused { .. } => chrome::ACCENT,
                text_input::Status::Hovered => chrome::MUTED,
                _ => chrome::BORDER,
            },
            width: 1.0,
            radius: 6.0.into(),
        },
        icon: chrome::MUTED,
        placeholder: chrome::MUTED,
        value: chrome::TEXT,
        selection: iced::Color {
            a: 0.35,
            ..chrome::ACCENT
        },
    }
}

/// Something to choose from, shut.
fn chooser(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    pick_list::Style {
        text_color: chrome::TEXT,
        placeholder_color: chrome::MUTED,
        handle_color: chrome::MUTED,
        background: chrome::FIELD.into(),
        border: Border {
            color: match status {
                pick_list::Status::Opened { .. } => chrome::ACCENT,
                pick_list::Status::Hovered => chrome::MUTED,
                pick_list::Status::Active => chrome::BORDER,
            },
            width: 1.0,
            radius: 6.0.into(),
        },
    }
}

/// And open.
fn menu_look(_: &Theme) -> menu::Style {
    menu::Style {
        background: chrome::RAISED.into(),
        border: Border {
            color: chrome::BORDER,
            width: 1.0,
            radius: 6.0.into(),
        },
        text_color: chrome::TEXT,
        selected_text_color: chrome::DESK,
        selected_background: chrome::ACCENT.into(),
        shadow: iced::Shadow::default(),
    }
}

/// A box to tick.
fn tick(_: &Theme, status: checkbox::Status) -> checkbox::Style {
    let (ticked, hovered) = match status {
        checkbox::Status::Active { is_checked } | checkbox::Status::Disabled { is_checked } => {
            (is_checked, false)
        }
        checkbox::Status::Hovered { is_checked } => (is_checked, true),
    };
    checkbox::Style {
        background: if ticked {
            chrome::ACCENT
        } else {
            chrome::FIELD
        }
        .into(),
        icon_color: chrome::DESK,
        border: Border {
            color: match (ticked, hovered) {
                (true, _) => chrome::ACCENT,
                (false, true) => chrome::MUTED,
                (false, false) => chrome::BORDER,
            },
            width: 1.0,
            radius: 4.0.into(),
        },
        text_color: Some(chrome::TEXT),
    }
}

/// A slider for a size: filled as far as it has gone.
fn rail(_: &Theme, status: slider::Status) -> slider::Style {
    slider::Style {
        rail: slider::Rail {
            backgrounds: (chrome::ACCENT.into(), chrome::BORDER.into()),
            width: 4.0,
            border: Border {
                radius: 2.0.into(),
                ..Border::default()
            },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: 7.0 },
            background: match status {
                slider::Status::Active => chrome::TEXT,
                _ => iced::Color::WHITE,
            }
            .into(),
            border_width: 2.0,
            border_color: chrome::PANEL,
        },
    }
}

/// A slider drawn over a strip of the colours it runs through.
fn strip<'a>(
    colours: gradient::Linear,
    over: iced::widget::Slider<'a, f32, Msg>,
) -> Element<'a, Msg> {
    const KNOB: f32 = 8.0;
    let band = container(
        container(Space::new().width(Length::Fill).height(10)).style(move |_| container::Style {
            background: Some(Background::Gradient(colours.into())),
            border: Border {
                color: chrome::BORDER,
                width: 1.0,
                radius: 5.0.into(),
            },
            ..container::Style::default()
        }),
    )
    // The knob's middle stops its own radius short of each end.
    .padding([0.0, KNOB])
    .height(20)
    .align_y(Alignment::Center);
    let clear = Background::Color(iced::Color::TRANSPARENT);
    let knob = over.height(20).style(move |_, _| slider::Style {
        rail: slider::Rail {
            backgrounds: (clear, clear),
            width: 0.0,
            border: Border::default(),
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: KNOB },
            background: iced::Color::WHITE.into(),
            border_width: 2.0,
            border_color: chrome::DESK,
        },
    });
    stack![band, knob].into()
}

fn on_event(event: iced::Event, _status: event::Status, _window: window::Id) -> Option<Msg> {
    match event {
        iced::Event::Window(window::Event::Resized(size)) => Some(Msg::Resized(size)),
        iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
            if modifiers.command() =>
        {
            let keyboard::Key::Character(letter) = key.as_ref() else {
                return None;
            };
            match (letter.to_lowercase().as_str(), modifiers.shift()) {
                ("s", _) => Some(Msg::Save),
                ("z", false) => Some(Msg::Undo),
                ("z", true) | ("y", _) => Some(Msg::Redo),
                _ => None,
            }
        }
        _ => None,
    }
}

const USAGE: &str = "\
Usage: dhd --theme-editor [OPTIONS] [THEME]
       dhd-theme [OPTIONS] [THEME]

Opens the theme editor: controls for a theme's colours, font and sizes beside
a sample window that wears it. Saving writes ~/.config/dhd/themes/<name>.css.

Arguments:
  [THEME]   The theme to begin from (default: the one DHD wears)

Options:
  -c, --config <FILE>    DHD's config file; themes are saved beside it
      --state-dir <DIR>  Where DHD remembers a theme chosen while running
  -h, --help             Print help";

/// Runs the editor with what was written after the program's name, less
/// `--theme-editor` itself.
pub fn main(mut raw: impl Iterator<Item = String>) -> iced::Result {
    let mut config_path = None;
    let mut state_dir = None;
    let mut start = None;
    let wrong = |message: String| -> ! {
        eprintln!("dhd: {message}\n\n{USAGE}");
        std::process::exit(2);
    };
    while let Some(arg) = raw.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "-c" | "--config" => match raw.next() {
                Some(path) => config_path = Some(PathBuf::from(path)),
                None => wrong("--config needs a file path".to_string()),
            },
            "--state-dir" => match raw.next() {
                Some(path) => state_dir = Some(PathBuf::from(path)),
                None => wrong("--state-dir needs a directory".to_string()),
            },
            flag if flag.starts_with('-') => wrong(format!("unknown option {flag}")),
            _ if start.is_some() => wrong("one theme to begin from".to_string()),
            _ => start = Some(arg),
        }
    }

    // A folder of this run's own for the sample window, cleared away at
    // the end; what runs that ended badly left is cleared now.
    let all = dirs::cache_dir()
        .map(|dir| dir.join("dhd"))
        .unwrap_or_else(std::env::temp_dir)
        .join("theme-editor");
    sample::clear_stale(&all);
    let work = match Work::make(all.join(std::process::id().to_string())) {
        Ok(work) => Arc::new(work),
        Err(error) => {
            eprintln!(
                "dhd: could not make the sample folder under {}: {error}",
                all.display()
            );
            std::process::exit(1);
        }
    };
    let setup = Setup {
        config_path: config_path.or_else(Config::default_path),
        state_dir: state_dir.or_else(|| dirs::state_dir().map(|dir| dir.join("dhd"))),
        work,
        start,
        icons: dhd_core::icontheme::Sources::system(),
        fonts: dhd_core::fonts::installed(),
    };

    iced::application(
        move || Editor::new(setup.clone()),
        Editor::update,
        Editor::view,
    )
    .title(Editor::title)
    .theme(Editor::theme)
    .subscription(Editor::subscription)
    // The editor decides when to close, so it can say what is unsaved.
    .exit_on_close_request(false)
    .window(window::Settings {
        size: Size::new(WINDOW.0, WINDOW.1),
        min_size: Some(Size::new(960.0, 560.0)),
        platform_specific: window::settings::PlatformSpecific {
            application_id: "dhd-theme".to_string(),
            ..Default::default()
        },
        ..Default::default()
    })
    .run()
}
