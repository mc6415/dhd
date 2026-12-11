//! Drives the editor without a window, as the app's own tests drive it:
//! messages in, and what `update` asks for run until nothing is left.
//! The sample window inside is the tests' kind of DHD window, which
//! touches nothing of the real desktop.

use std::fs;
use std::path::{Path, PathBuf};

use iced::futures::StreamExt;
use iced_runtime::Action as RuntimeAction;
use iced_runtime::task::into_stream;

use super::*;

/// The fonts the tests' desktop has installed.
const FONTS: [&str; 5] = [
    "DejaVu Sans",
    "DejaVu Sans Mono",
    "Fira Sans",
    "Inter",
    "Noto Sans",
];

struct Bench {
    editor: Editor,
    runtime: tokio::runtime::Runtime,
    exited: bool,
    /// DHD's own folders, as the editor is told of them.
    config_dir: PathBuf,
    state_dir: PathBuf,
    _dir: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        Self::with("", &[], None)
    }

    /// With this in DHD's config file, these theme files of the user's,
    /// and this theme asked for.
    fn with(config: &str, themes: &[(&str, &str)], start: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        let config_dir = root.join("config");
        let state_dir = root.join("state");
        fs::create_dir_all(config_dir.join("themes")).unwrap();
        if !config.is_empty() {
            fs::write(config_dir.join("config.toml"), config).unwrap();
        }
        for (name, css) in themes {
            fs::write(config_dir.join("themes").join(format!("{name}.css")), css).unwrap();
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_time()
            .build()
            .unwrap();
        let (editor, task) = Editor::new(Setup {
            config_path: Some(config_dir.join("config.toml")),
            state_dir: Some(state_dir.clone()),
            work: Arc::new(Work::make(root.join("work")).unwrap()),
            start: start.map(str::to_string),
            // Never the real desktop's icons.
            icons: dhd_core::icontheme::Sources {
                icon_dirs: vec![root.join("icons")],
                settings: vec![root.join("kdeglobals")],
            },
            // Never the real desktop's fonts.
            fonts: FONTS.iter().map(|font| font.to_string()).collect(),
        });
        let mut bench = Self {
            editor,
            runtime,
            exited: false,
            config_dir,
            state_dir,
            _dir: dir,
        };
        bench.pump(task);
        bench
    }

    fn pump(&mut self, task: Task<Msg>) {
        let mut queue = vec![task];
        while let Some(task) = queue.pop() {
            let Some(stream) = into_stream(task) else {
                continue;
            };
            let _guard = self.runtime.enter();
            let actions: Vec<_> = self.runtime.block_on(stream.collect());
            for action in actions {
                match action {
                    RuntimeAction::Output(message) => queue.push(self.editor.update(message)),
                    RuntimeAction::Exit => self.exited = true,
                    _ => {}
                }
            }
        }
    }

    fn send(&mut self, message: Msg) {
        let task = self.editor.update(message);
        self.pump(task);
    }

    fn theme_file(&self, name: &str) -> PathBuf {
        self.config_dir.join("themes").join(format!("{name}.css"))
    }

    /// The theme of this name as DHD would work it out.
    fn as_dhd_sees(&self, name: &str) -> themes::Resolved {
        themes::resolve(
            &dhd_config::Theme::default(),
            Some(name),
            themes::Sources {
                config_dir: Some(&self.config_dir),
                gtk_css: None,
            },
        )
    }

    fn names(&self) -> Vec<&str> {
        self.editor
            .sample
            .browser()
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect()
    }
}

fn rgb(text: &str) -> Color {
    Color::parse(text).unwrap()
}

fn painted(color: Color) -> iced::Color {
    paint(color)
}

const BY_HAND: &str = "/* Mine, written by hand. */\n\
    :root {\n  --ink: #101418;\n  --background: var(--ink);\n  --text: #e6e6e6;\n  --accent: #ff8800;\n}\n\
    .sidebar { background: #203040; }\n";

#[test]
fn colours_go_to_and_from_hue_saturation_and_lightness() {
    for hex in [
        "#000000", "#ffffff", "#808080", "#ff0000", "#00ff00", "#0000ff", "#2e3440", "#88c0d0",
        "#ebcb8b", "#bf616a", "#123456", "#fedcba",
    ] {
        let colour = rgb(hex);
        assert_eq!(from_hsl(to_hsl(colour), 255), colour, "{hex}");
    }
    assert_eq!(to_hsl(rgb("#ff0000")), (0.0, 1.0, 0.5));
    assert_eq!(to_hsl(rgb("#00ff00")).0, 120.0);
    assert_eq!(to_hsl(rgb("#0000ff")).0, 240.0);
    // Alpha is carried, not worked out.
    assert_eq!(from_hsl((0.0, 1.0, 0.5), 0x80).to_string(), "#ff000080");

    assert!((contrast(rgb("#000"), rgb("#fff")) - 21.0).abs() < 0.01);
    assert!((contrast(rgb("#777"), rgb("#777")) - 1.0).abs() < 0.01);
    assert!((contrast(rgb("#fff"), rgb("#000")) - 21.0).abs() < 0.01);
}

#[test]
fn a_built_in_theme_is_copied_edited_and_saved() {
    let mut b = Bench::with("", &[], Some("nord"));
    assert_eq!(b.editor.from, "nord");
    assert_eq!(b.editor.name, "my-nord");
    assert!(b.editor.is_changed(), "a copy is not yet a file");
    assert_eq!(b.editor.title(), "my-nord • — DHD Themes");
    assert!(b.editor.note.text.is_empty(), "{}", b.editor.note.text);
    // The sample window is DHD's own, in the made-up home, wearing it.
    assert_eq!(
        b.names(),
        [
            "assets",
            "src",
            "Cargo.toml",
            "horizon.svg",
            "main.rs",
            "notes.md",
            "readme.txt",
            "stars.json"
        ]
    );
    assert_eq!(b.editor.sample.tabs.len(), 2);
    assert_eq!(b.editor.sample.devices.len(), 2);
    assert_eq!(b.editor.sample.style.background, painted(rgb("#2e3440")));
    assert_eq!(b.editor.colour(0), rgb("#2e3440"));
    let _ = b.editor.view();

    // A colour is opened and slid: the sample wears it at once.
    b.send(Msg::Colour(4));
    assert_eq!(b.editor.hex, "#88c0d0");
    b.send(Msg::Hue(0.0));
    let accent = b.editor.colour(4);
    assert_ne!(accent, rgb("#88c0d0"));
    assert_eq!(b.editor.hex, accent.to_string());
    assert_eq!(b.editor.sample.style.accent, painted(accent));
    assert_eq!(to_hsl(accent).0, 0.0);
    // Typed, with or without the hash; half-typed, nothing changes.
    b.send(Msg::Hex("#12".to_string()));
    assert_eq!(b.editor.colour(4), accent);
    b.send(Msg::Hex("a3be8c".to_string()));
    assert_eq!(b.editor.colour(4), rgb("#a3be8c"));
    assert_eq!(b.editor.sample.style.accent, painted(rgb("#a3be8c")));
    let _ = b.editor.view();

    // One that can be worked out is left out, and is; the three that
    // cannot, stay.
    b.send(Msg::Colour(1));
    b.send(Msg::Unset(1));
    assert_eq!(b.editor.draft.colors[1], None);
    assert_ne!(b.editor.colour(1), rgb("#292e39"), "worked out now");
    b.send(Msg::Unset(0));
    assert_eq!(b.editor.draft.colors[0], Some(rgb("#2e3440")));

    // Sizes and names: set, they are the theme's; unticked, they are not.
    b.send(Msg::Size(Setting::FontSize, 16.0));
    b.send(Msg::Size(Setting::RowHeight, 34.0));
    b.send(Msg::Size(Setting::Radius, 0.0));
    b.send(Msg::Chosen(Setting::Font, "Fira Sans".to_string()));
    b.send(Msg::Chosen(Setting::Icons, "desktop".to_string()));
    assert_eq!(b.editor.sample.style.font_size, 16.0);
    assert_eq!(b.editor.sample.style.row_height, 34.0);
    assert_eq!(b.editor.draft.font.as_deref(), Some("Fira Sans"));
    b.send(Msg::Own(Setting::RowHeight, false));
    assert_eq!(b.editor.draft.row_height, None);
    assert_eq!(b.editor.sample.style.row_height, 28.0);
    b.send(Msg::Own(Setting::RowHeight, true));
    assert_eq!(b.editor.draft.row_height, Some(28.0));
    let _ = b.editor.view();

    // Saved, it is a theme in the user's folder that DHD reads the same.
    assert!(!b.theme_file("my-nord").exists());
    b.send(Msg::Save);
    assert_eq!(b.editor.note.text, "Saved as themes/my-nord.css");
    assert!(!b.editor.is_changed());
    assert_eq!(b.editor.title(), "my-nord — DHD Themes");
    let css = fs::read_to_string(b.theme_file("my-nord")).unwrap();
    assert_eq!(Draft::read(&css), Some(b.editor.draft.clone()));
    let seen = b.as_dhd_sees("my-nord");
    assert_eq!(seen.complaint, None);
    assert_eq!(seen.theme.accent, rgb("#a3be8c"));
    assert_eq!(seen.theme.surface, b.editor.colour(1));
    assert_eq!(seen.theme.font, "Fira Sans");
    assert_eq!((seen.theme.font_size, seen.theme.radius), (16.0, 0.0));
    assert_eq!(seen.theme.icons, "desktop");
    assert_eq!(seen.theme.syntax, "Nord");
    // Nothing is left behind in the folder but the theme.
    let left: Vec<_> = fs::read_dir(b.config_dir.join("themes"))
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(left, ["my-nord.css"]);

    // It is among the themes now, and saving again goes to the same file.
    assert_eq!(b.editor.from, "my-nord");
    assert!(b.editor.listed.contains(&"my-nord".to_string()));
    b.send(Msg::Size(Setting::Radius, 12.0));
    assert!(b.editor.is_changed());
    b.send(Msg::Save);
    assert_eq!(b.as_dhd_sees("my-nord").theme.radius, 12.0);
}

#[test]
fn changes_are_taken_back_and_made_again() {
    let mut b = Bench::with("", &[], Some("nord"));
    let accent = b.editor.colour(4);
    assert!(!b.editor.can_undo() && !b.editor.can_redo());
    b.send(Msg::Undo);
    assert_eq!(b.editor.note.text, "Nothing to take back");
    b.send(Msg::Redo);
    assert_eq!(b.editor.note.text, "Nothing to make again");

    // A slider dragged is one change, however many steps it took.
    b.send(Msg::Colour(4));
    b.send(Msg::Hue(28.0));
    b.send(Msg::Hue(40.0));
    b.send(Msg::Saturation(0.3));
    let dragged = b.editor.colour(4);
    assert_ne!(dragged, accent);
    assert_eq!(b.editor.undone.len(), 1);
    // Something else changed is another.
    b.send(Msg::Size(Setting::Radius, 2.0));
    b.send(Msg::Size(Setting::Radius, 3.0));
    b.send(Msg::Chosen(Setting::Font, "Inter".to_string()));
    assert_eq!(b.editor.undone.len(), 3);
    let _ = b.editor.view();

    // Taken back one at a time, the newest first; the sample follows,
    // and so do the field and the sliders of the colour that is open.
    b.send(Msg::Undo);
    assert_eq!(
        (b.editor.draft.font.as_deref(), b.editor.font.as_str()),
        (None, "")
    );
    assert_eq!(b.editor.draft.radius, Some(3.0));
    b.send(Msg::Undo);
    assert_eq!(b.editor.draft.radius, None);
    assert_eq!(b.editor.colour(4), dragged);
    b.send(Msg::Undo);
    assert_eq!(b.editor.colour(4), accent);
    assert_eq!(b.editor.hex, accent.to_string());
    assert_eq!(
        painted(accent),
        b.editor
            .sample
            .style
            .part(&[("files", &[]), ("title", &["focused"])])
            .color
    );
    assert!(!b.editor.can_undo());

    // And made again, in the order they were made.
    b.send(Msg::Redo);
    assert_eq!(b.editor.colour(4), dragged);
    assert_eq!(b.editor.hex, dragged.to_string());
    b.send(Msg::Redo);
    b.send(Msg::Redo);
    assert_eq!(b.editor.draft.font.as_deref(), Some("Inter"));
    assert_eq!(b.editor.font, "Inter");
    assert!(!b.editor.can_redo());

    // A change made after taking some back leaves nothing to make again.
    b.send(Msg::Undo);
    b.send(Msg::Blur(false));
    assert!(!b.editor.can_redo());
    assert_eq!(b.editor.draft.font, None);

    // The same slider after a pause is a change of its own, and so it is
    // after the colour was shut and opened again.
    let steps = b.editor.undone.len();
    b.send(Msg::Lightness(0.5));
    b.send(Msg::Lightness(0.6));
    assert_eq!(b.editor.undone.len(), steps + 1);
    b.editor.last_edit = b
        .editor
        .last_edit
        .map(|(edit, at)| (edit, at.checked_sub(SAME_EDIT * 2).unwrap_or(at)));
    b.send(Msg::Lightness(0.7));
    assert_eq!(b.editor.undone.len(), steps + 2);
    b.send(Msg::Colour(4));
    b.send(Msg::Colour(4));
    b.send(Msg::Lightness(0.8));
    assert_eq!(b.editor.undone.len(), steps + 3);
    // What changes nothing is nothing to take back.
    b.send(Msg::Lightness(0.8));
    b.send(Msg::Blur(false));
    assert_eq!(b.editor.undone.len(), steps + 3);

    // A colour is put back as it was when the theme was opened, and once
    // saved, as it was saved.
    b.send(Msg::Reset(4));
    assert_eq!(b.editor.colour(4), accent);
    assert_eq!(b.editor.hex, accent.to_string());
    b.send(Msg::Hue(200.0));
    let saved = b.editor.colour(4);
    b.send(Msg::Save);
    b.send(Msg::Colour(4));
    b.send(Msg::Colour(4));
    b.send(Msg::Hue(90.0));
    b.send(Msg::Reset(4));
    assert_eq!(b.editor.colour(4), saved);
    // Saving does not take away what can be taken back.
    assert!(b.editor.can_undo());
    let _ = b.editor.view();

    // Begun again from another theme, there is nothing to take back.
    b.send(Msg::From("dracula".to_string()));
    b.send(Msg::From("dracula".to_string()));
    assert_eq!(b.editor.from, "dracula");
    assert!(!b.editor.can_undo() && !b.editor.can_redo());
}

#[test]
fn a_colour_is_chosen_in_the_square_of_its_hue() {
    // Across is how strong, up is how bright; there and back is the same.
    for (saturation, lightness) in [(0.43, 0.67), (1.0, 0.5), (0.2, 0.1), (0.9, 0.95)] {
        let (across, up) = to_shade(saturation, lightness);
        let (back, light) = from_shade(across, up);
        assert!((back - saturation).abs() < 0.001 && (light - lightness).abs() < 0.001);
    }
    assert_eq!(to_shade(1.0, 0.5), (1.0, 1.0));
    assert_eq!(to_shade(0.0, 1.0), (0.0, 1.0));
    assert_eq!(to_shade(0.5, 0.0), (0.0, 0.0));

    let mut b = Bench::with("", &[], Some("nord"));
    b.send(Msg::Colour(4));
    b.send(Msg::Hue(200.0));
    let was = b.editor.colour(4);
    let hue = b.editor.hsl.0;
    let steps = b.editor.undone.len();
    // As after a pause: what follows is a change of its own.
    b.editor.last_edit = None;
    let (wide, tall) = SQUARE;

    // The pointer over the square changes nothing until it is pressed.
    b.send(Msg::ShadeAt(Point::new(wide, 0.0)));
    assert_eq!(b.editor.colour(4), was);
    // Pressed, the colour is the one under it: the top corner on the
    // right is the hue itself, at its strongest and brightest.
    b.send(Msg::ShadeHeld(true));
    assert_eq!(b.editor.colour(4), from_hsl((hue, 1.0, 0.5), 255));
    assert_eq!(b.editor.hex, b.editor.colour(4).to_string());
    assert_eq!(
        painted(b.editor.colour(4)),
        b.editor
            .sample
            .style
            .part(&[("files", &[]), ("title", &["focused"])])
            .color
    );
    // Held and moved, the colour follows: white at the top on the left,
    // black all along the foot.
    b.send(Msg::ShadeAt(Point::new(0.0, 0.0)));
    assert_eq!(b.editor.colour(4), rgb("#ffffff"));
    b.send(Msg::ShadeAt(Point::new(wide * 0.75, tall)));
    assert_eq!(b.editor.colour(4), rgb("#000000"));
    // Black keeps where it was across, and its hue, to come back up to.
    assert_eq!(b.editor.shade, (0.75, 0.0));
    b.send(Msg::ShadeAt(Point::new(wide * 0.75, tall / 2.0)));
    assert!((b.editor.hsl.0 - hue).abs() < 0.001);
    let (_, saturation, lightness) = to_hsl(b.editor.colour(4));
    let (across, up) = to_shade(saturation, lightness);
    assert!(
        (across - 0.75).abs() < 0.02 && (up - 0.5).abs() < 0.02,
        "{across} {up}"
    );
    // The sliders say the same.
    assert!((b.editor.hsl.1 - saturation).abs() < 0.02);
    let _ = b.editor.view();

    // Let go, it stays; and so it does when the pointer leaves.
    b.send(Msg::ShadeHeld(false));
    let left = b.editor.colour(4);
    b.send(Msg::ShadeAt(Point::new(0.0, 0.0)));
    assert_eq!(b.editor.colour(4), left);
    // How thin it was is kept.
    b.send(Msg::Opacity(0.5));
    b.send(Msg::ShadeHeld(true));
    assert_eq!(b.editor.colour(4).a, 128);
    b.send(Msg::ShadeHeld(false));

    // The whole of a drag is one change to take back.
    assert_eq!(b.editor.undone.len(), steps + 1);
    b.send(Msg::Undo);
    assert_eq!(b.editor.colour(4), was);
    // A slider moved puts the ring where the colour now is.
    b.send(Msg::Saturation(1.0));
    b.send(Msg::Lightness(0.5));
    assert_eq!(b.editor.shade, (1.0, 1.0));
}

/// A spot of the window as a click reads it: all one colour but for some
/// pixels that are other ones.
fn spot(behind: Color, others: &[Color]) -> Vec<[u8; 3]> {
    let mut spot = vec![[behind.r, behind.g, behind.b]; 81];
    for (place, other) in others.iter().enumerate() {
        spot[place * 3 + 1] = [other.r, other.g, other.b];
    }
    spot
}

#[test]
fn what_a_spot_is_painted_with_is_told_from_its_pixels() {
    let b = Bench::with("", &[], Some("nord"));
    let seen = b.editor.seen(None);
    let half = |over: Color, under: Color| laid_over(Color { a: 128, ..over }, under);
    let (list, bar, text, dim, accent) = (seen[0], seen[1], seen[2], seen[3], seen[4]);

    // Nothing drawn there: it is what is behind.
    assert_eq!(painted_with(&spot(list, &[]), &seen), Some(0));
    assert_eq!(painted_with(&spot(bar, &[]), &seen), Some(1));
    assert_eq!(painted_with(&spot(seen[5], &[]), &seen), Some(5));
    // A letter: its edges are part way to its colour, and it is known by
    // the pixel furthest gone, whatever it is written on.
    let letter = [half(text, list), text, half(text, list)];
    assert_eq!(painted_with(&spot(list, &letter), &seen), Some(2));
    let letter = [half(text, seen[5]), text];
    assert_eq!(painted_with(&spot(seen[5], &letter), &seen), Some(2));
    // Dim text is on the way from the list to the text's colour, and is
    // not taken for it; nor is a thin letter of the text's taken for dim.
    let letter = [half(dim, list), dim];
    assert_eq!(painted_with(&spot(list, &letter), &seen), Some(3));
    let most = laid_over(Color { a: 215, ..text }, list);
    assert_eq!(painted_with(&spot(list, &[most]), &seen), Some(2));
    // An icon, a line between panes, a marked name.
    assert_eq!(
        painted_with(&spot(list, &[half(accent, list), accent]), &seen),
        Some(4)
    );
    assert_eq!(painted_with(&spot(list, &[seen[8]]), &seen), Some(8));
    assert_eq!(painted_with(&spot(list, &[seen[6]]), &seen), Some(6));
    assert_eq!(painted_with(&spot(bar, &[seen[9]]), &seen), Some(9));
    // What is in no colour of the theme's is given as what it is on.
    assert_eq!(painted_with(&spot(bar, &[rgb("#19e63c")]), &seen), Some(1));
    // And a spot that is nothing of the theme's at all is not guessed at.
    assert_eq!(painted_with(&spot(rgb("#19e63c"), &[]), &seen), None);
    assert_eq!(painted_with(&[], &seen), None);

    // See-through, the list and the bars are known by what is behind.
    let mut thin = Bench::with("", &[], Some("nord"));
    thin.send(Msg::Colour(0));
    thin.send(Msg::Opacity(0.5));
    let sky = rgb("#e8875d");
    let seen = thin.editor.seen(Some(sky));
    assert_eq!(seen[0], laid_over(thin.editor.colour(0), sky));
    assert_eq!(seen[1], thin.editor.colour(1));
    assert_eq!(painted_with(&spot(seen[0], &[]), &seen), Some(0));
    assert_eq!(painted_with(&spot(seen[0], &[seen[2]]), &seen), Some(2));
}

#[test]
fn a_click_on_the_sample_opens_what_is_painted_there() {
    let mut b = Bench::with("", &[], Some("nord"));
    b.send(Msg::Tab(Tab::Places));
    // The window as it would be drawn, all the file list's colour but for
    // a letter of the dim text's where the click is.
    let (wide, tall) = (WINDOW.0 as u32, WINDOW.1 as u32);
    let (list, dim) = (b.editor.colour(0), b.editor.colour(3));
    let at = Point::new(900.0, 500.0);
    let mut drawn: Vec<u8> = (0..wide * tall)
        .flat_map(|_| [list.r, list.g, list.b, 255])
        .collect();
    let shot = |drawn: &[u8]| window::Screenshot::new(drawn.to_vec(), Size::new(wide, tall), 1.0);

    // Where the pointer is over the sample is kept as where in the
    // window that is, for the click to be looked up at.
    b.send(Msg::Pointed(Point::new(
        at.x - SAMPLE_AT.0,
        at.y - SAMPLE_AT.1,
    )));
    assert_eq!(b.editor.pointed, Some(at));
    // In a window this tall the first colours open without scrolling, and
    // the last ones scroll the page to show their sliders.
    assert_eq!(b.editor.scrolled_for(0), 0.0);
    assert!(b.editor.scrolled_for(10) > b.editor.scrolled_for(8));

    // Nothing there but the list: its colour is opened, on its page.
    b.send(Msg::Picked(shot(&drawn), at));
    assert_eq!((b.editor.tab, b.editor.open), (Tab::Colours, Some(0)));
    assert_eq!(b.editor.hex, list.to_string());
    let _ = b.editor.view();

    // A letter there: the colour it is written in.
    let first = ((at.y as u32 * wide + at.x as u32 + 1) * 4) as usize;
    drawn[first..first + 3].copy_from_slice(&[dim.r, dim.g, dim.b]);
    b.send(Msg::Picked(shot(&drawn), at));
    assert_eq!(b.editor.open, Some(3));
    // Clicked again, it stays open.
    b.send(Msg::Picked(shot(&drawn), at));
    assert_eq!(b.editor.open, Some(3));
    // Nothing is changed by looking.
    assert!(!b.editor.can_undo());
    assert_eq!(b.editor.draft, b.editor.began);

    // A click with nowhere known to be, or off the picture, does nothing.
    b.send(Msg::Picked(shot(&drawn), Point::new(-50.0, 90000.0)));
    assert_eq!(b.editor.open, Some(3));
    assert_eq!(
        b.editor.note.text,
        "Nothing of the theme's is painted just there"
    );
}

/// Draws the editor as it stands and gives the picture back, as a click
/// on the sample is given it, with where each of these texts is drawn.
fn drawn_with(b: &Bench, name: &str, texts: &[&str]) -> (window::Screenshot, Vec<iced::Rectangle>) {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    fs::create_dir_all(&directory).unwrap();
    for entry in fs::read_dir(&directory).unwrap().flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        if file.starts_with(&format!("{name}-")) {
            fs::remove_file(entry.path()).unwrap();
        }
    }
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        Size::new(WINDOW.0, WINDOW.1),
        b.editor.view(),
    );
    // The desk the sample stands on is where clicks are reckoned from.
    let desk = ui.find(iced_test::selector::id(DESK)).unwrap().bounds();
    assert!(
        (desk.x - DESK_AT.0).abs() <= 1.0 && (desk.y - DESK_AT.1).abs() <= 1.0,
        "{desk:?}"
    );
    let places = texts
        .iter()
        .map(|text| {
            ui.find(*text)
                .unwrap_or_else(|_| panic!("{text} is not drawn"))
                .bounds()
        })
        .collect();
    let snapshot = ui.snapshot(&b.editor.theme()).unwrap();
    assert!(snapshot.matches_image(directory.join(name)).unwrap());
    let file = fs::read_dir(&directory)
        .unwrap()
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(&format!("{name}-"))
        })
        .unwrap();
    let picture = image::open(file.path()).unwrap().to_rgba8();
    let size = Size::new(picture.width(), picture.height());
    let scale = picture.width() as f32 / WINDOW.0;
    (
        window::Screenshot::new(picture.into_raw(), size, scale),
        places,
    )
}

/// The real thing: the sample drawn, and clicks on parts of it. Run with
///
/// ```text
/// ICED_TEST_BACKEND=tiny-skia cargo test -p dhd -- --ignored picks_colours_off_the_sample
/// ```
#[test]
#[ignore = "draws the window; run it by name"]
fn picks_colours_off_the_sample() {
    // On a letter of a text: a little in from where it begins.
    let on = |place: iced::Rectangle| Point::new(place.x + 3.0, place.center_y());
    let texts = [
        "readme.txt",
        "main.rs",
        "Modified",
        "Bookmarks",
        "stars.json",
        "nas (smb)",
        "assets",
    ];
    let clicks = |places: &[iced::Rectangle]| {
        vec![
            ("a name in the list", on(places[0]), 2),
            ("the name under the cursor", on(places[1]), 2),
            (
                "the row under the cursor",
                Point::new(places[1].x + 200.0, places[1].center_y()),
                5,
            ),
            ("a heading of the list", on(places[2]), 3),
            ("a heading of the sidebar", on(places[3]), 3),
            (
                "the list, where it is empty",
                Point::new(places[4].x + 60.0, places[4].y + 150.0),
                0,
            ),
            (
                "the sidebar, where it is empty",
                Point::new(places[5].x, places[5].y + 150.0),
                1,
            ),
            (
                "a folder's icon",
                Point::new(places[6].x - 17.0, places[6].center_y()),
                4,
            ),
        ]
    };
    let mut wrong = Vec::new();
    let mut tried = |b: &mut Bench, name: &str, also: &[(&str, Point, usize)]| {
        let (shot, places) = drawn_with(b, name, &texts);
        let mut all = clicks(&places);
        all.extend_from_slice(also);
        for (what, at, colour) in all {
            b.send(Msg::Colour(9));
            b.send(Msg::Picked(shot.clone(), at));
            if b.editor.open != Some(colour) {
                wrong.push(format!(
                    "{name}: {what} at {at:?} is {:?}, not {colour}",
                    b.editor.open
                ));
            }
        }
    };

    let mut b = Bench::with("", &[], Some("nord"));
    tried(&mut b, "theme-editor-picked", &[]);

    // As a hand does it: the pointer over a name in the sample, and a
    // click. The editor is told where, and to look.
    b.send(Msg::Colour(9));
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        Size::new(WINDOW.0, WINDOW.1),
        b.editor.view(),
    );
    let name = on(ui.find("readme.txt").unwrap().bounds());
    ui.point_at(name);
    let _ = ui.simulate(iced_test::simulator::click());
    let said: Vec<Msg> = ui.into_messages().collect();
    assert!(matches!(said.last(), Some(Msg::Pick)), "{said:?}");
    let Some(Msg::Pointed(from_corner)) = said.iter().find(|msg| matches!(msg, Msg::Pointed(_)))
    else {
        panic!("{said:?}");
    };
    b.send(Msg::Pointed(*from_corner));
    let pointed = b.editor.pointed.unwrap();
    assert!(
        (pointed.x - name.x).abs() <= 1.0 && (pointed.y - name.y).abs() <= 1.0,
        "{pointed:?} {name:?}"
    );
    let (shot, _) = drawn_with(&b, "theme-editor-picked", &[]);
    b.send(Msg::Picked(shot, pointed));
    assert_eq!(b.editor.open, Some(2));

    // And in the square of the colour now open: pressed in its top
    // corner on the right, the text is the hue itself.
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        Size::new(WINDOW.0, WINDOW.1),
        b.editor.view(),
    );
    let hue = ui.find("Hue").unwrap().bounds();
    ui.point_at(Point::new(
        hue.x + SQUARE.0 - 1.0,
        hue.y - 7.0 - SQUARE.1 + 1.0,
    ));
    let _ = ui.simulate(iced_test::simulator::click());
    let said: Vec<Msg> = ui.into_messages().collect();
    assert!(
        said.iter().any(|msg| matches!(msg, Msg::ShadeHeld(true))),
        "{said:?}"
    );
    for msg in said {
        b.send(msg);
    }
    let (_, saturation, lightness) = to_hsl(b.editor.colour(2));
    assert!(
        saturation > 0.97 && (lightness - 0.5).abs() < 0.02,
        "{saturation} {lightness}"
    );
    assert!(!b.editor.shading);
    let mut light = Bench::with("", &[], Some("solarized-light"));
    tried(&mut light, "theme-editor-picked-light", &[]);

    // See-through, over the made-up wallpaper: blurred and sharp, and
    // where the sun is behind the list.
    let mut thin = Bench::with("", &[], Some("nord"));
    thin.send(Msg::Colour(1));
    thin.send(Msg::Opacity(0.6));
    thin.send(Msg::Colour(0));
    thin.send(Msg::Opacity(0.7));
    let size = thin.editor.sample_size();
    let sun = Point::new(
        DESK_AT.0 + SUN.0 * (size.width + 2.0 * DESK_EDGE),
        DESK_AT.1 + SUN.1 * (size.height + 2.0 * DESK_EDGE) + 40.0,
    );
    tried(
        &mut thin,
        "theme-editor-picked-thin",
        &[("the list over the sun", sun, 0)],
    );
    thin.send(Msg::Blur(false));
    tried(
        &mut thin,
        "theme-editor-picked-sharp",
        &[("the list over the sun", sun, 0)],
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_panel_has_a_page_for_each_kind_of_thing() {
    let mut b = Bench::with("", &[], Some("nord"));
    assert_eq!(b.editor.tab, Tab::Colours);
    for (tab, _) in Tab::ALL {
        b.send(Msg::Tab(tab));
        assert_eq!(b.editor.tab, tab);
        let _ = b.editor.view();
    }
    // Turning the page changes nothing of the theme.
    assert!(!b.editor.can_undo());
    assert_eq!(b.editor.draft, b.editor.began);
}

#[test]
fn a_font_is_chosen_from_those_installed() {
    let mut b = Bench::with("", &[], Some("nord"));
    assert_eq!(b.editor.fonts.options(), FONTS.map(str::to_string));
    assert_eq!(b.editor.draft.font, None);
    assert_eq!(b.editor.font_missing(), None);
    let _ = b.editor.view();

    // Chosen, it is the theme's, and the sample wears it at once.
    b.send(Msg::Chosen(Setting::Font, "Inter".to_string()));
    assert_eq!(b.editor.draft.font.as_deref(), Some("Inter"));
    assert_eq!(b.editor.sample.style.font, Font::with_name("Inter"));
    assert_eq!(b.editor.font_missing(), None);
    assert!(b.editor.is_changed());
    let _ = b.editor.view();

    // What is typed over the list narrows it, and the list is as tall as
    // what is left of it.
    assert_eq!(b.editor.fonts_fitting(), FONTS.len());
    b.send(Msg::FontSought("sans".to_string()));
    assert_eq!(b.editor.fonts_fitting(), 4);
    b.send(Msg::FontSought("Mono deja".to_string()));
    assert_eq!(b.editor.fonts_fitting(), 1);
    b.send(Msg::FontSought("zz".to_string()));
    assert_eq!(b.editor.fonts_fitting(), 0);
    let _ = b.editor.view();
    b.send(Msg::Chosen(Setting::Font, "Inter".to_string()));
    assert_eq!(b.editor.fonts_fitting(), FONTS.len());

    // Unticked, the theme says nothing of the font again.
    b.send(Msg::Own(Setting::Font, false));
    assert_eq!(b.editor.draft.font, None);
    assert_eq!(b.editor.sample.style.font, Font::DEFAULT);

    // A theme from another machine may name a font that is not here. It
    // is kept as it is, and said.
    b.send(Msg::FontTyped("Comic Neue".to_string()));
    assert_eq!(
        b.editor.font_missing().as_deref(),
        Some("Comic Neue is not installed here: text is drawn in the desktop's font.")
    );
    let _ = b.editor.view();
    // Capitals are not what makes a font another font.
    b.send(Msg::FontTyped("fira sans".to_string()));
    assert_eq!(b.editor.font_missing(), None);

    // With no list of fonts to be had, a font is typed as it ever was,
    // and nothing is said of what cannot be known.
    b.editor.fonts = combo_box::State::new(Vec::new());
    b.send(Msg::FontTyped("Comic Neue ".to_string()));
    assert_eq!(b.editor.draft.font.as_deref(), Some("Comic Neue"));
    assert_eq!(b.editor.font_missing(), None);
    let _ = b.editor.view();
}

#[test]
fn a_theme_written_by_hand_is_built_on_and_never_rewritten() {
    let mut b = Bench::with("", &[("mine", BY_HAND)], Some("mine"));
    // Its rules cannot be held here, so it is imported and added to.
    assert_eq!(b.editor.draft, Draft::on("mine.css"));
    assert_eq!(b.editor.name, "my-mine");
    assert_eq!(b.editor.colour(0), rgb("#101418"));
    assert_eq!(b.editor.colour(4), rgb("#ff8800"));
    let _ = b.editor.view();

    b.send(Msg::Colour(4));
    b.send(Msg::Hex("#00aaff".to_string()));
    assert_eq!(b.editor.sample.style.accent, painted(rgb("#00aaff")));
    // The sample has the rule too: it reads the file itself.
    let sidebar = b.editor.sample.style.part(&[("sidebar", &[])]);
    assert_eq!(sidebar.background, Some(painted(rgb("#203040"))));
    // With a file to fall back on, any colour can be left to it.
    b.send(Msg::Unset(4));
    assert_eq!(b.editor.colour(4), rgb("#ff8800"));
    b.send(Msg::Hex("#00aaff".to_string()));

    // Its own name is refused: the file stays as it was written.
    b.send(Msg::Name("mine".to_string()));
    b.send(Msg::Save);
    assert!(b.editor.note.is_error);
    assert!(
        b.editor.note.text.contains("needs a name of its own"),
        "{}",
        b.editor.note.text
    );
    assert_eq!(fs::read_to_string(b.theme_file("mine")).unwrap(), BY_HAND);

    // So is the name of any other file written by hand.
    fs::write(b.theme_file("theirs"), BY_HAND).unwrap();
    b.send(Msg::Name("theirs".to_string()));
    b.send(Msg::Save);
    assert!(
        b.editor.note.text.contains("was written by hand"),
        "{}",
        b.editor.note.text
    );
    assert_eq!(fs::read_to_string(b.theme_file("theirs")).unwrap(), BY_HAND);

    // And names that could not be a file's.
    for bad in ["", "auto", "a/b", ".dot"] {
        b.send(Msg::Name(bad.to_string()));
        b.send(Msg::Save);
        assert!(b.editor.note.is_error, "{bad:?}");
    }

    b.send(Msg::Name("mine-blue".to_string()));
    b.send(Msg::Save);
    assert_eq!(b.editor.note.text, "Saved as themes/mine-blue.css");
    let css = fs::read_to_string(b.theme_file("mine-blue")).unwrap();
    assert!(css.contains("@import \"mine.css\";"), "{css}");
    let seen = b.as_dhd_sees("mine-blue");
    assert_eq!(seen.complaint, None);
    assert_eq!(seen.warnings, Vec::<String>::new());
    assert_eq!(seen.theme.accent, rgb("#00aaff"));
    assert_eq!(seen.theme.background, rgb("#101418"));
    let sidebar = crate::style::Style::with_look(&seen.theme, seen.look).part(&[("sidebar", &[])]);
    assert_eq!(sidebar.background, Some(painted(rgb("#203040"))));

    // Opened again, a theme made here is itself, and saves in place.
    b.send(Msg::From("mine-blue".to_string()));
    assert_eq!(b.editor.name, "mine-blue");
    assert!(!b.editor.is_changed());
    assert_eq!(b.editor.draft.import.as_deref(), Some("mine.css"));
    assert_eq!(b.editor.colour(4), rgb("#00aaff"));
}

#[test]
fn another_theme_made_here_is_replaced_only_when_told_twice() {
    let mut b = Bench::with("", &[], Some("dracula"));
    b.send(Msg::Name("night".to_string()));
    b.send(Msg::Save);
    let first = fs::read_to_string(b.theme_file("night")).unwrap();

    // Begun again from something else, under the same name.
    b.send(Msg::From("gruvbox-dark".to_string()));
    assert_eq!(b.editor.name, "my-gruvbox-dark");
    b.send(Msg::Name("night".to_string()));
    b.send(Msg::Save);
    assert!(!b.editor.note.is_error);
    assert!(
        b.editor.note.text.contains("Save again to replace it"),
        "{}",
        b.editor.note.text
    );
    assert_eq!(fs::read_to_string(b.theme_file("night")).unwrap(), first);
    // Anything changed in between, and it is asked again.
    b.send(Msg::Name("nigh".to_string()));
    b.send(Msg::Name("night".to_string()));
    b.send(Msg::Save);
    assert_eq!(fs::read_to_string(b.theme_file("night")).unwrap(), first);
    b.send(Msg::Save);
    assert_eq!(b.editor.note.text, "Saved as themes/night.css");
    assert_ne!(fs::read_to_string(b.theme_file("night")).unwrap(), first);

    // A second copy of a built-in theme gets a name that is free.
    b.send(Msg::Name("my-nord".to_string()));
    b.send(Msg::Save);
    b.send(Msg::From("nord".to_string()));
    assert_eq!(b.editor.name, "my-nord-2");
}

#[test]
fn it_begins_from_the_theme_dhd_wears() {
    // The one picked while running.
    let dir = tempfile::tempdir().unwrap();
    drop(dir);
    let mut b = Bench::new();
    assert_eq!(b.editor.from, themes::DEFAULT, "auto is not one to edit");
    assert!(b.editor.note.text.is_empty());

    // "Save and use" notes the choice where DHD looks for it.
    b.send(Msg::Use);
    assert!(
        b.editor
            .note
            .text
            .starts_with("Saved. DHD wears my-dhd-dark"),
        "{}",
        b.editor.note.text
    );
    assert_eq!(
        fs::read_to_string(b.state_dir.join("theme")).unwrap(),
        "my-dhd-dark\n"
    );
    assert!(b.theme_file("my-dhd-dark").exists());

    // The config's own word wins over that, in DHD and so here.
    let mut b = Bench::with(
        "[theme]\nname = \"tokyo-night\"\nfont_size = 15\n",
        &[],
        None,
    );
    assert_eq!(b.editor.from, "tokyo-night");
    assert_eq!(b.editor.pinned, ["font_size"]);
    let _ = b.editor.view();
    b.send(Msg::Use);
    assert!(
        b.editor.note.text.contains("Your config names its theme"),
        "{}",
        b.editor.note.text
    );
    assert!(!b.state_dir.join("theme").exists());
    assert!(b.theme_file("my-tokyo-night").exists());

    // One that is not there is said, and the built-in look begun from.
    let b = Bench::with("", &[], Some("missing"));
    assert_eq!(b.editor.from, themes::DEFAULT);
    assert_eq!(b.editor.note.text, "There is no theme called missing");
}

#[test]
fn each_scene_shows_what_it_says() {
    use crate::app::Prompt;

    let mut b = Bench::with("", &[], Some("nord"));
    let under_cursor = |b: &Bench| {
        b.editor
            .sample
            .browser()
            .current()
            .map(|entry| entry.name.clone())
    };
    assert_eq!(under_cursor(&b).as_deref(), Some("main.rs"));

    for scene in Scene::ALL {
        b.send(Msg::Show(scene));
        let sample = &b.editor.sample;
        assert_eq!(b.editor.scene, scene);
        match scene {
            Scene::Files => assert!(sample.prompt.is_none() && sample.menu.is_none()),
            Scene::Marked => {
                assert_eq!(sample.browser().marked.len(), 2);
                assert_eq!(under_cursor(&b).as_deref(), Some("stars.json"));
            }
            Scene::Grid => assert!(sample.grid(sample.browser()).is_some()),
            Scene::TwoPanes => assert_eq!(sample.tab().panes.len(), 2),
            Scene::Rename => assert!(matches!(sample.prompt, Some(Prompt::Rename { .. }))),
            Scene::Delete => assert!(sample.prompt.is_some()),
            Scene::Menu => assert!(sample.menu.is_some()),
            Scene::Palette => assert!(sample.picker.is_some()),
            Scene::KeyHints => assert!(sample.hints_due, "the hints came up by themselves"),
            Scene::Progress => assert_eq!(sample.jobs.len(), 2),
            Scene::Error => assert!(sample.status.is_error),
            Scene::Properties => assert!(sample.props.is_some()),
        }
        // Each begins from the top: nothing of the last one is left.
        if scene != Scene::Grid {
            assert!(sample.grid(sample.browser()).is_none(), "{scene:?}");
        }
        let _ = b.editor.view();
    }
    // Nothing in the made-up home was changed by any of it.
    b.send(Msg::Show(Scene::Files));
    assert_eq!(b.names().len(), 8);
    assert!(!b.exited);

    // The sample is told how much room it has.
    b.send(Msg::Resized(Size::new(1200.0, 700.0)));
    assert_eq!(
        b.editor.sample.window_width,
        1200.0 - PANEL - 2.0 * (GAP + DESK_EDGE)
    );
}

#[test]
fn closing_with_changes_unsaved_is_said_first() {
    // Nothing changed, nothing to say: a copy that was only looked at.
    let mut b = Bench::with("", &[], Some("nord"));
    b.send(Msg::Close);
    assert!(b.exited);

    let mut b = Bench::with("", &[], Some("nord"));
    b.send(Msg::Size(Setting::RowHeight, 40.0));
    b.send(Msg::Close);
    assert!(!b.exited);
    assert!(b.editor.note.text.starts_with("Not saved"));
    // A change in between, and it is said again.
    b.send(Msg::Size(Setting::Radius, 3.0));
    b.send(Msg::Close);
    assert!(!b.exited);
    b.send(Msg::Close);
    assert!(b.exited);

    // Saved, there is nothing to say.
    let mut b = Bench::with("", &[], Some("nord"));
    b.send(Msg::Size(Setting::RowHeight, 40.0));
    b.send(Msg::Save);
    b.send(Msg::Close);
    assert!(b.exited);

    // Beginning from another theme would lose them as well.
    let mut b = Bench::with("", &[], Some("nord"));
    b.send(Msg::Size(Setting::RowHeight, 40.0));
    b.send(Msg::From("dracula".to_string()));
    assert_eq!(b.editor.from, "nord");
    assert_eq!(
        b.editor.note.text,
        "The changes to my-nord are not saved. Choose dracula again to drop them"
    );
    assert_eq!(b.editor.draft.row_height, Some(40.0));
    b.send(Msg::From("dracula".to_string()));
    assert_eq!(b.editor.from, "dracula");
    assert_eq!(b.editor.draft.row_height, None);
    assert_eq!(b.editor.sample.style.row_height, 28.0);
    // Freshly opened, there is nothing to lose.
    b.send(Msg::From("nord".to_string()));
    assert_eq!(b.editor.from, "nord");
    b.send(Msg::Close);
    assert!(b.exited);
}

#[test]
fn colours_too_alike_to_read_are_pointed_out() {
    let mut b = Bench::with("", &[], Some("nord"));
    let hard = |b: &Bench| -> Vec<String> {
        let reads = b.editor.reads();
        reads
            .iter()
            .filter(|read| !read.is_enough())
            .map(Read::title)
            .collect()
    };
    // Every pair is told of, with how well it reads.
    let reads = b.editor.reads();
    assert_eq!(reads.len(), 6);
    assert_eq!(reads[0].title(), "Text on background");
    assert!((reads[0].ratio - 9.1).abs() < 0.3, "{}", reads[0].ratio);
    assert_eq!(hard(&b), Vec::<String>::new());
    b.send(Msg::Colour(2));
    b.send(Msg::Hex("#3b4252".to_string()));
    let said = hard(&b);
    assert!(said.contains(&"Text on background".to_string()), "{said:?}");
    let _ = b.editor.view();
}

#[test]
fn a_colour_can_be_made_see_through() {
    let mut b = Bench::with("", &[], Some("nord"));
    assert!(!b.editor.sample.is_see_through());

    // The background, thinned: the hex says so, and the sample is drawn
    // over something to see through to.
    b.send(Msg::Colour(0));
    b.send(Msg::Opacity(0.8));
    assert_eq!(b.editor.colour(0), rgb("#2e3440cc"));
    assert_eq!(b.editor.hex, "#2e3440cc");
    assert_eq!(b.editor.sample.style.background, painted(rgb("#2e3440cc")));
    assert!(b.editor.sample.is_see_through());
    assert_eq!(b.editor.sample.clear_colour(), iced::Color::TRANSPARENT);
    assert!(b.editor.reads().iter().all(Read::is_enough));
    let _ = b.editor.view();

    // The other sliders leave it as thin as it was, and typing sets it.
    b.send(Msg::Lightness(0.3));
    assert_eq!(b.editor.colour(0).a, 0xcc);
    b.send(Msg::Hex("#10141880".to_string()));
    assert_eq!(b.editor.colour(0).a, 0x80);
    b.send(Msg::Opacity(2.0));
    assert_eq!(b.editor.colour(0), rgb("#101418"));
    assert!(!b.editor.sample.is_see_through());
    assert_eq!(b.editor.hex, "#101418");

    // Each colour is as solid as it says, whatever the others are: with
    // the background solid, the surface alone lets the desktop through,
    // and nothing of the background is under it.
    b.send(Msg::Colour(1));
    b.send(Msg::Opacity(0.0));
    assert!(b.editor.sample.is_see_through());
    let part = |b: &Bench, name: &str| b.editor.sample.style.part(&[(name, &[])]).background;
    for name in ["header", "sidebar", "preview", "status"] {
        assert_eq!(part(&b, name), None, "{name}");
    }
    assert_eq!(part(&b, "files"), Some(painted(rgb("#101418"))));
    b.send(Msg::Opacity(0.5));
    assert_eq!(part(&b, "sidebar").map(|fill| fill.a), Some(128.0 / 255.0));
    let _ = b.editor.view();
    // And the other way about.
    b.send(Msg::Colour(0));
    b.send(Msg::Opacity(0.8));
    assert_eq!(part(&b, "files"), Some(painted(rgb("#101418cc"))));
    assert_eq!(part(&b, "sidebar").map(|fill| fill.a), Some(128.0 / 255.0));

    // What floats over the window has a colour of its own. Left to be
    // worked out, it is the surface made solid, however thin that is.
    assert_eq!(b.editor.draft.colors[10], None);
    assert_eq!(
        b.editor.colour(10),
        Color {
            a: 255,
            ..b.editor.colour(1)
        }
    );
    for name in ["menu", "dialog", "picker", "hints", "jobs"] {
        assert_eq!(part(&b, name), Some(painted(b.editor.colour(10))), "{name}");
    }
    // Given one, they wear it, and the bars do not.
    b.send(Msg::Colour(10));
    b.send(Msg::Hex("#000000".to_string()));
    b.send(Msg::Opacity(0.9));
    assert_eq!(part(&b, "dialog"), Some(painted(rgb("#000000e6"))));
    assert_eq!(part(&b, "sidebar").map(|fill| fill.a), Some(128.0 / 255.0));
    // Thin popups do not make the window see-through: the window is under them.
    b.send(Msg::Unset(10));
    assert_eq!(b.editor.draft.colors[10], None);

    // Text that is thin is judged over what it is written on: at a third
    // it is hard to read.
    b.send(Msg::Colour(2));
    assert!(b.editor.reads().iter().all(Read::is_enough));
    b.send(Msg::Opacity(0.3));
    let reads = b.editor.reads();
    assert!(
        reads
            .iter()
            .any(|read| read.title() == "Text on background" && !read.is_enough()),
        "{reads:?}"
    );
    b.send(Msg::Opacity(1.0));

    // Saved, DHD reads the same.
    b.send(Msg::Save);
    let css = fs::read_to_string(b.theme_file("my-nord")).unwrap();
    assert!(css.contains("--background: #101418cc;"), "{css}");
    assert_eq!(Draft::read(&css), Some(b.editor.draft.clone()));
    let seen = b.as_dhd_sees("my-nord");
    assert_eq!(seen.complaint, None);
    assert_eq!(seen.theme.background, rgb("#101418cc"));
    assert_eq!(seen.theme.surface.a, 0x80);

    assert_eq!(laid_over(rgb("#ffffff80"), rgb("#000000")), rgb("#808080"));
    assert_eq!(laid_over(rgb("#123456"), rgb("#ffffff")), rgb("#123456"));
}

#[test]
fn what_shows_through_is_blurred_unless_the_theme_says_not() {
    let mut b = Bench::with("", &[], Some("nord"));
    // Blurred is how it is; a solid theme has nothing to blur behind.
    assert!(b.editor.shown.blur);
    assert!(b.editor.sample.style.blur);
    assert_eq!(b.editor.sample.blur_wanted(), None);
    b.send(Msg::Colour(0));
    b.send(Msg::Opacity(0.7));
    b.send(Msg::Resized(Size::new(1200.0, 700.0)));
    let wide = (1200.0 - PANEL - 2.0 * (GAP + DESK_EDGE)) as i32;
    let high = (700.0 - SCENES - 2.0 * (GAP + DESK_EDGE)) as i32;
    assert_eq!(b.editor.sample.blur_wanted(), Some((wide, high, 10)));
    let _ = b.editor.view();

    // Turned off, the theme says so, and the sample shows it sharp.
    b.send(Msg::Blur(false));
    assert_eq!(b.editor.draft.blur, Some(false));
    assert!(!b.editor.sample.style.blur);
    assert_eq!(b.editor.sample.blur_wanted(), None);
    let _ = b.editor.view();
    b.send(Msg::Save);
    let css = fs::read_to_string(b.theme_file("my-nord")).unwrap();
    assert!(css.contains("--blur: off;"), "{css}");
    assert_eq!(Draft::read(&css), Some(b.editor.draft.clone()));
    assert!(!b.as_dhd_sees("my-nord").theme.blur);
    // On again, there is nothing to say.
    b.send(Msg::Blur(true));
    assert_eq!(b.editor.draft.blur, None);
    assert!(b.editor.sample.style.blur);
    b.send(Msg::Save);
    assert!(b.as_dhd_sees("my-nord").theme.blur);

    // A theme built on one that turns it off has to say to turn it on.
    let sharp = ":root { --background: #10141880; --text: #e6e6e6; --accent: #ff8800;\n  \
        --blur: off; }\n.sidebar { background: #203040; }\n";
    let mut b = Bench::with("", &[("sharp", sharp)], Some("sharp"));
    assert!(!b.editor.shown.blur);
    b.send(Msg::Blur(true));
    assert_eq!(b.editor.draft.blur, Some(true));
    assert!(b.editor.sample.style.blur);
    b.send(Msg::Save);
    assert!(b.as_dhd_sees("my-sharp").theme.blur);

    // The config's word wins, and is listed as pinned.
    let b = Bench::with("[theme]\nname = \"nord\"\nblur = false\n", &[], None);
    assert_eq!(b.editor.pinned, ["blur"]);
}

#[test]
fn what_floats_can_be_put_somewhere_else() {
    use dhd_config::Place;

    let mut b = Bench::with("", &[], Some("nord"));
    // Where they are until a theme says: hints and progress share a corner.
    assert_eq!(b.editor.draft.places, [None; 3]);
    assert_eq!(b.editor.sample.style.hints_at, Place::BottomRight);
    assert_eq!(b.editor.sample.style.jobs_at, Place::BottomRight);
    assert_eq!(b.editor.sample.style.picker_at, Place::Top);

    // Putting one somewhere brings it up in the sample, to be seen there.
    b.send(Msg::Place(0, Place::TopLeft));
    assert_eq!(b.editor.scene, Scene::KeyHints);
    assert_eq!(b.editor.draft.places[0], Some(Place::TopLeft));
    assert_eq!(b.editor.sample.style.hints_at, Place::TopLeft);
    let _ = b.editor.view();
    b.send(Msg::Place(2, Place::Center));
    assert_eq!(b.editor.scene, Scene::Palette);
    assert_eq!(b.editor.sample.style.picker_at, Place::Center);
    let _ = b.editor.view();
    b.send(Msg::Place(1, Place::Bottom));
    assert_eq!(b.editor.scene, Scene::Progress);
    for place in Place::ALL {
        b.send(Msg::Place(1, place));
        assert_eq!(b.editor.sample.style.jobs_at, place);
        let _ = b.editor.view();
    }

    b.send(Msg::Save);
    let css = fs::read_to_string(b.theme_file("my-nord")).unwrap();
    assert!(css.contains("--hints-position: top-left;"), "{css}");
    assert!(css.contains("--jobs-position: bottom-right;"), "{css}");
    assert!(css.contains("--picker-position: center;"), "{css}");
    assert_eq!(Draft::read(&css), Some(b.editor.draft.clone()));
    let theme = b.as_dhd_sees("my-nord").theme;
    assert_eq!(theme.hints_position, Place::TopLeft);
    assert_eq!(theme.picker_position, Place::Center);

    // Unticked, the theme says nothing and it is back where it was.
    b.send(Msg::OwnPlace(0, false));
    assert_eq!(b.editor.draft.places[0], None);
    assert_eq!(b.editor.sample.style.hints_at, Place::BottomRight);
    // Ticked, it says where it is now.
    b.send(Msg::OwnPlace(0, true));
    assert_eq!(b.editor.draft.places[0], Some(Place::BottomRight));

    // The config's word wins, and is listed as pinned.
    let mut b = Bench::with(
        "[theme]\nname = \"nord\"\nhints_position = \"left\"\n",
        &[],
        None,
    );
    assert_eq!(b.editor.pinned, ["hints_position"]);
    // The sample shows the theme for itself, as it does a pinned colour.
    b.send(Msg::Place(0, Place::Top));
    assert_eq!(b.editor.sample.style.hints_at, Place::Top);
}

#[test]
fn the_sample_folder_goes_with_the_editor() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("all").join("77");
    let work = Work::make(root.clone()).unwrap();
    assert!(work.start.join("main.rs").is_file());
    assert!(work.css.parent().unwrap().is_dir());
    drop(work);
    assert!(!root.exists());

    // What a run that ended badly left is cleared by the next: folders
    // named for programs that are not running. This one is.
    let all = dir.path().join("all");
    let gone = all.join("4194999");
    let here = all.join(std::process::id().to_string());
    fs::create_dir_all(gone.join("home")).unwrap();
    fs::create_dir_all(&here).unwrap();
    sample::clear_stale(&all);
    assert!(!gone.exists());
    assert!(here.exists());
}

/// Draws the editor without opening a window, for looking at. Run with
///
/// ```text
/// ICED_TEST_BACKEND=tiny-skia cargo test -p dhd -- --ignored draws_the_theme_editor
/// ```
#[test]
#[ignore = "writes screenshots; run it by name"]
fn draws_the_theme_editor() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    fs::create_dir_all(&directory).unwrap();
    let shoot_at = |b: &Bench, name: &str, height: f32| {
        for entry in fs::read_dir(&directory).unwrap().flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.starts_with(&format!("{name}-")) {
                fs::remove_file(entry.path()).unwrap();
            }
        }
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(WINDOW.0, height),
            b.editor.view(),
        );
        let snapshot = ui.snapshot(&b.editor.theme()).unwrap();
        assert!(snapshot.matches_image(directory.join(name)).unwrap());
    };
    let shoot = |b: &Bench, name: &str| shoot_at(b, name, WINDOW.1);

    let mut b = Bench::with("", &[], Some("nord"));
    shoot(&b, "theme-editor");
    b.send(Msg::Colour(4));
    b.send(Msg::Hue(28.0));
    b.send(Msg::Size(Setting::Radius, 2.0));
    shoot(&b, "theme-editor-colour");
    for (scene, name) in [
        (Scene::Marked, "theme-editor-marked"),
        (Scene::Grid, "theme-editor-grid"),
        (Scene::Delete, "theme-editor-warning"),
        (Scene::Menu, "theme-editor-menu"),
        (Scene::KeyHints, "theme-editor-hints"),
        (Scene::Progress, "theme-editor-progress"),
        (Scene::Properties, "theme-editor-properties"),
    ] {
        b.send(Msg::Show(scene));
        shoot(&b, name);
    }
    let mut light = Bench::with("", &[], Some("catppuccin-latte"));
    light.send(Msg::Show(Scene::Palette));
    shoot(&light, "theme-editor-light");

    let mut thin = Bench::with("", &[], Some("tokyo-night"));
    thin.send(Msg::Colour(1));
    thin.send(Msg::Opacity(0.6));
    thin.send(Msg::Colour(0));
    thin.send(Msg::Opacity(0.7));
    shoot(&thin, "theme-editor-see-through");
    thin.send(Msg::Show(Scene::Menu));
    shoot(&thin, "theme-editor-see-through-menu");
    thin.send(Msg::Show(Scene::Properties));
    shoot(&thin, "theme-editor-see-through-properties");
    thin.send(Msg::Show(Scene::Files));
    thin.send(Msg::Blur(false));
    shoot(&thin, "theme-editor-see-through-sharp");

    // What floats, put somewhere else.
    let mut moved = Bench::with("", &[], Some("nord"));
    moved.send(Msg::Place(0, dhd_config::Place::TopLeft));
    shoot(&moved, "theme-editor-hints-top-left");
    moved.send(Msg::Place(1, dhd_config::Place::Bottom));
    shoot(&moved, "theme-editor-progress-bottom");
    moved.send(Msg::Place(2, dhd_config::Place::BottomRight));
    shoot(&moved, "theme-editor-commands-bottom-right");
    moved.send(Msg::Place(2, dhd_config::Place::Center));
    shoot(&moved, "theme-editor-commands-center");
    // The other pages of the panel.
    shoot(&moved, "theme-editor-page-colours");
    // A colour low in the list, opened: the page scrolled as far as the
    // editor scrolls it, which is to show all of its card and no further.
    let small = Msg::Resized(Size::new(README_WINDOW.0, README_WINDOW.1));
    let mut low = Bench::with("", &[], Some("nord"));
    low.send(small.clone());
    low.send(Msg::Colour(10));
    let scrolled = low.editor.scrolled_for(10);
    assert!(scrolled > 0.0);
    shoot_scrolled(&mut low, "theme-editor-page-colours-low", scrolled);
    let mut said = Bench::with("", &[], Some("nord"));
    said.send(small);
    said.send(Msg::Save);
    said.send(Msg::Colour(7));
    let scrolled = said.editor.scrolled_for(7);
    shoot_scrolled(&mut said, "theme-editor-page-colours-said", scrolled);
    // All of that page, in a window tall enough for it: a colour open,
    // one pair hard to read, and part of the window see-through.
    let mut tall = Bench::with("", &[], Some("nord"));
    tall.send(Msg::Colour(3));
    tall.send(Msg::Lightness(0.36));
    tall.send(Msg::Colour(0));
    tall.send(Msg::Opacity(0.8));
    shoot_at(&tall, "theme-editor-page-colours-whole", 1400.0);
    moved.send(Msg::Tab(Tab::Places));
    shoot(&moved, "theme-editor-page-places");
    moved.send(Msg::Tab(Tab::Shape));
    moved.send(Msg::Chosen(Setting::Font, "Inter".to_string()));
    moved.send(Msg::Size(Setting::Radius, 3.0));
    shoot(&moved, "theme-editor-page-shape");

    // Each colour for itself: a solid file list between bars that are
    // clear, and the other way about.
    let mut apart = Bench::with("", &[], Some("tokyo-night"));
    apart.send(Msg::Blur(false));
    apart.send(Msg::Colour(1));
    apart.send(Msg::Opacity(0.0));
    shoot(&apart, "theme-editor-surface-clear");
    apart.send(Msg::Show(Scene::TwoPanes));
    shoot(&apart, "theme-editor-surface-clear-panes");
    apart.send(Msg::Opacity(1.0));
    apart.send(Msg::Colour(0));
    apart.send(Msg::Opacity(0.0));
    shoot(&apart, "theme-editor-background-clear-panes");
    // Nothing of the window is left unfilled: with every colour all but
    // solid, none of the wallpaper should be seen in any of these.
    let mut whole = Bench::with("", &[], Some("nord"));
    whole.send(Msg::Blur(false));
    whole.send(Msg::Colour(8));
    whole.send(Msg::Opacity(0.99));
    for (scene, name) in [
        (Scene::Files, "theme-editor-whole"),
        (Scene::TwoPanes, "theme-editor-whole-panes"),
        (Scene::Grid, "theme-editor-whole-grid"),
    ] {
        whole.send(Msg::Show(scene));
        shoot(&whole, name);
    }
}

/// Draws the list of fonts as it is while one is being chosen, and
/// chooses one as a hand would: a click, a few letters, enter.
///
/// ```sh
/// ICED_TEST_BACKEND=tiny-skia cargo test -p dhd -- --ignored draws_the_fonts_to_choose_from
/// ```
#[test]
#[ignore = "writes screenshots; run it by name"]
fn draws_the_fonts_to_choose_from() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    fs::create_dir_all(&directory).unwrap();
    for entry in fs::read_dir(&directory).unwrap().flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        if file.starts_with("theme-editor-fonts") {
            fs::remove_file(entry.path()).unwrap();
        }
    }
    let mut b = Bench::with("", &[], Some("nord"));
    // As many as a desktop has.
    let mut fonts: Vec<String> = FONTS.iter().map(|font| font.to_string()).collect();
    fonts.extend((1..300).map(|number| format!("Made Up {number}")));
    b.editor.fonts = combo_box::State::new(fonts);
    b.send(Msg::Tab(Tab::Shape));
    // Tall enough that the font is on show without scrolling to it.
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        Size::new(WINDOW.0, 1300.0),
        b.editor.view(),
    );
    let label = ui.find("Font").unwrap();
    let at = label.bounds();
    ui.point_at(iced::Point::new(at.x + 200.0, at.center_y()));
    let _ = ui.simulate(iced_test::simulator::click());
    let theme = b.editor.theme();
    let snapshot = ui.snapshot(&theme).unwrap();
    assert!(
        snapshot
            .matches_image(directory.join("theme-editor-fonts"))
            .unwrap()
    );
    let _ = ui.typewrite("mono");
    let snapshot = ui.snapshot(&theme).unwrap();
    assert!(
        snapshot
            .matches_image(directory.join("theme-editor-fonts-narrowed"))
            .unwrap()
    );
    let _ = ui.tap_key(iced::keyboard::key::Named::Enter);
    let said: Vec<Msg> = ui.into_messages().collect();
    assert!(
        matches!(
            said.last(),
            Some(Msg::Chosen(Setting::Font, font)) if font == "DejaVu Sans Mono"
        ),
        "{said:?}"
    );
}

/// The size of the editor's window in the README's pictures.
const README_WINDOW: (f32, f32) = (1440.0, 860.0);

/// Draws the editor at the size of the README's pictures, under this name,
/// with its panel of controls scrolled this far down.
fn shoot_scrolled(b: &mut Bench, name: &str, scrolled: f32) {
    use iced::mouse;

    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots");
    fs::create_dir_all(&directory).unwrap();
    // An existing image would be compared against instead of replaced.
    for entry in fs::read_dir(&directory).unwrap().flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        if file.starts_with(&format!("{name}-")) {
            fs::remove_file(entry.path()).unwrap();
        }
    }
    b.send(Msg::Resized(Size::new(README_WINDOW.0, README_WINDOW.1)));
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        Size::new(README_WINDOW.0, README_WINDOW.1),
        b.editor.view(),
    );
    if scrolled > 0.0 {
        ui.point_at(iced::Point::new(PANEL / 2.0, README_WINDOW.1 / 2.0));
        let _ = ui.simulate([iced::Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Pixels {
                x: 0.0,
                y: -scrolled,
            },
        })]);
        // Away again, so that nothing is drawn as hovered.
        ui.point_at(iced::Point::new(-1.0, -1.0));
    }
    let snapshot = ui.snapshot(&b.editor.theme()).unwrap();
    assert!(snapshot.matches_image(directory.join(name)).unwrap());
}

/// The picture of the theme editor in the README. Run
/// `dist/screenshots.sh`, which runs this and puts it where the README
/// looks for it. Neither this nor the moving pictures show the properties
/// of a file, which name its owner: the account that drew the picture.
#[test]
#[ignore = "writes images for the README"]
fn renders_the_theme_editor_for_the_readme() {
    // A colour being changed, over a list with marks and a search in it.
    let mut b = Bench::with("", &[], Some("tokyo-night"));
    b.send(Msg::Show(Scene::Marked));
    b.send(Msg::Colour(4));
    shoot_scrolled(&mut b, "readme-editor", 0.0);
}

/// The moving pictures of the theme editor in the README: frames, which
/// `dist/screenshots.sh` makes GIFs of. See [`crate::film`].
#[test]
#[ignore = "writes images for the README"]
fn renders_the_theme_editor_moving_for_the_readme() {
    use crate::film::Film;
    use dhd_config::Place;

    // Each colour's opacity for itself: the file list, then the bars, and
    // a menu that stays solid over both.
    let mut b = Bench::with("", &[], Some("tokyo-night"));
    let mut film = Film::new("editor-see-through");
    b.send(Msg::Colour(0));
    shoot_scrolled(&mut b, &film.frame(120), 0.0);
    for step in 1..=5 {
        b.send(Msg::Opacity(1.0 - step as f32 * 0.1));
        shoot_scrolled(&mut b, &film.frame(if step == 5 { 110 } else { 22 }), 0.0);
    }
    b.send(Msg::Colour(1));
    shoot_scrolled(&mut b, &film.frame(80), 0.0);
    for step in 1..=6 {
        b.send(Msg::Opacity(1.0 - step as f32 * 0.1));
        shoot_scrolled(&mut b, &film.frame(if step == 6 { 130 } else { 22 }), 0.0);
    }
    b.send(Msg::Show(Scene::Menu));
    shoot_scrolled(&mut b, &film.frame(260), 0.0);
    film.finish();

    // Where things come up: the key hints round the window, then the
    // command palette down it.
    let mut b = Bench::with("", &[], Some("catppuccin-mocha"));
    let mut film = Film::new("editor-places");
    b.send(Msg::Tab(Tab::Places));
    b.send(Msg::Show(Scene::KeyHints));
    shoot_scrolled(&mut b, &film.frame(130), 0.0);
    for place in [
        Place::Bottom,
        Place::BottomLeft,
        Place::TopLeft,
        Place::Top,
        Place::TopRight,
    ] {
        b.send(Msg::Place(0, place));
        shoot_scrolled(&mut b, &film.frame(85), 0.0);
    }
    for place in [Place::Top, Place::Center, Place::Bottom] {
        b.send(Msg::Place(2, place));
        shoot_scrolled(
            &mut b,
            &film.frame(if place == Place::Bottom { 240 } else { 110 }),
            0.0,
        );
    }
    film.finish();
}
