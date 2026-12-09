use super::*;
use crate::Config;

/// What Matugen's GTK template writes, as DankMaterialShell lays it out.
const MATUGEN_GTK: &str = "\
/* BEGIN DMS OVERRIDE */
/*
* GTK Colors
* Generated with Matugen
*/
@define-color destructive_bg_color #ffb4ab;
@define-color error_bg_color #ffb4ab;
@define-color accent_color #b2c5ff;
@define-color accent_bg_color #8899cc;
@define-color window_bg_color #192235;
@define-color window_fg_color #e0e2ef;
@define-color view_bg_color #161f32;
@define-color view_fg_color @window_fg_color;
@define-color headerbar_bg_color #192235;
@define-color sidebar_bg_color rgb(35, 44, 63);
@define-color sidebar_backdrop_color @sidebar_bg_color;
.navigation-sidebar row:selected,
.navigation-sidebar child:selected {
  background-color: #444465;
  color: #e2dfff;
}
/* END DMS OVERRIDE */
";

fn hex(color: Color) -> String {
    color.to_string()
}

/// A config folder with GTK's colours beside it.
struct Desk {
    dir: tempfile::TempDir,
}

impl Desk {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("dhd/themes")).unwrap();
        fs::create_dir(dir.path().join("gtk-4.0")).unwrap();
        Self { dir }
    }

    fn config_dir(&self) -> PathBuf {
        self.dir.path().join("dhd")
    }

    fn gtk(&self) -> PathBuf {
        self.dir.path().join("gtk-4.0/gtk.css")
    }

    fn resolve(&self, config: &str, chosen: Option<&str>) -> Resolved {
        let config = Config::parse(config).unwrap();
        resolve(
            &config.theme,
            chosen,
            Sources {
                config_dir: Some(&self.config_dir()),
                gtk_css: Some(&self.gtk()),
            },
        )
    }
}

#[test]
fn the_desktops_gtk_colours_are_followed() {
    let desk = Desk::new();
    let gtk = desk.dir.path().join("gtk-4.0");
    fs::write(
        desk.gtk(),
        "@import 'colors.css';\n@import url(\"wallpaper-colors.css\");",
    )
    .unwrap();
    // The desktop's own file names nothing DHD knows, bar one colour that
    // the later file overrides.
    fs::write(
        gtk.join("colors.css"),
        "@define-color borders_breeze #41485a;\n@define-color view_bg_color #000000;\n",
    )
    .unwrap();
    fs::write(gtk.join("wallpaper-colors.css"), MATUGEN_GTK).unwrap();

    let found = desk.resolve("", None);
    let theme = &found.theme;
    assert_eq!(found.complaint, None);
    assert_eq!(found.name, "auto");
    assert_eq!(found.from, "the desktop's colours");
    assert_eq!(hex(theme.background), "#161f32", "the later file wins");
    assert_eq!(hex(theme.surface), "#232c3f");
    assert_eq!(hex(theme.text), "#e0e2ef", "a reference is followed");
    assert_eq!(hex(theme.accent), "#b2c5ff");
    assert_eq!(hex(theme.danger), "#ffb4ab");
    // What GTK has no name for is worked out from the rest.
    assert_eq!(hex(theme.marked), "#e0af68");
    assert_eq!(theme.muted, mix(theme.text, theme.background, 0.42));
    assert_eq!(theme.selection, mix(theme.background, theme.accent, 0.24));
    // Everything that decides the look is watched, the theme.css that is
    // not there yet included.
    assert_eq!(
        found.files,
        [
            desk.config_dir().join("theme.css"),
            desk.gtk(),
            gtk.join("colors.css"),
            gtk.join("wallpaper-colors.css")
        ]
    );

    // What the config writes itself stays; the rest follow.
    let found = desk.resolve("[theme]\naccent = \"#ff0000\"\nfont_size = 15\n", None);
    assert_eq!(hex(found.theme.accent), "#ff0000");
    assert_eq!(hex(found.theme.background), "#161f32");
    assert_eq!(found.theme.font_size, 15.0);

    // Naming the built-in look stops the following.
    let found = desk.resolve("[theme]\nname = \"dhd-dark\"\n", None);
    assert_eq!(hex(found.theme.accent), "#4fb3d9");
    assert_eq!(found.from, "built in");
}

#[test]
fn without_colours_to_follow_the_look_is_built_in() {
    let desk = Desk::new();
    let plain = Config::default().theme;
    let nothing = |desk: &Desk| {
        let found = desk.resolve("", None);
        assert_eq!(found.theme, plain);
        assert_eq!(found.complaint, None);
        assert_eq!(found.from, "the built-in look");
    };
    nothing(&desk);
    fs::write(
        desk.gtk(),
        "@define-color borders_breeze #41485a;\nwindow { color: red; }",
    )
    .unwrap();
    nothing(&desk);
    // Half a set is not enough, and a sheet importing itself is survived.
    fs::write(
        desk.gtk(),
        "@define-color view_bg_color #161f32;\n@import 'gtk.css';",
    )
    .unwrap();
    nothing(&desk);
    // Nowhere to look at all.
    let found = resolve(&plain, None, Sources::default());
    assert_eq!(found.theme, plain);
    assert!(found.files.is_empty());
    // The built-in look is the theme file of that name.
    assert_eq!(
        desk.resolve("[theme]\nname = \"dhd-dark\"\n", None)
            .theme
            .background,
        plain.background
    );
    let sheet = parse(builtin(DEFAULT).unwrap()).unwrap();
    assert_eq!(
        sheet.colors,
        [
            plain.background,
            plain.surface,
            plain.text,
            plain.muted,
            plain.accent,
            plain.selection,
            plain.marked,
            plain.search,
            plain.border,
            plain.danger,
            plain.popup
        ]
    );

    // What floats over the window is the surface made solid, unless the
    // theme gives it a colour of its own.
    let thin = parse(
        ":root { --background: #10141880; --surface: #1a202740; --text: #e6e6e6; \
         --accent: #ff8800; }",
    )
    .unwrap();
    assert_eq!(thin.colors[1].to_string(), "#1a202740");
    assert_eq!(thin.colors[10].to_string(), "#1a2027");
    let own = parse(
        ":root { --background: #101418; --text: #e6e6e6; --accent: #ff8800; \
         --popup: #000000cc; }",
    )
    .unwrap();
    assert_eq!(own.colors[10].to_string(), "#000000cc");
    // The menus, dialogs, palette, hints and running operations take it.
    let desk = Desk::new();
    let themes = desk.config_dir().join("themes");
    fs::create_dir_all(&themes).unwrap();
    fs::write(
        themes.join("thin.css"),
        ":root { --background: #10141880; --surface: #1a202740; --text: #e6e6e6; \
         --accent: #ff8800; }",
    )
    .unwrap();
    let found = desk.resolve("[theme]\nname = \"thin\"\n", None);
    assert_eq!(found.complaint, None);
    for part in ["menu", "picker", "dialog", "hints", "jobs"] {
        let fill = found.look.props(&[(part, &[])]).background.unwrap();
        assert_eq!(fill.to_string(), "#1a2027", "{part}");
    }
    let sidebar = found.look.props(&[("sidebar", &[])]).background.unwrap();
    assert_eq!(sidebar.to_string(), "#1a202740");
    // The config's word for it wins, as for any colour.
    let found = desk.resolve("[theme]\nname = \"thin\"\npopup = \"#22222280\"\n", None);
    let menu = found.look.props(&[("menu", &[])]).background.unwrap();
    assert_eq!(menu.to_string(), "#22222280");
}

#[test]
fn a_theme_says_where_what_floats_comes_up() {
    use crate::Place;

    // Written a few ways, and read the same.
    for (written, place) in [
        ("top-left", Place::TopLeft),
        ("left top", Place::TopLeft),
        ("Bottom", Place::Bottom),
        ("bottom-center", Place::Bottom),
        ("centre", Place::Center),
        ("center center", Place::Center),
        ("right", Place::Right),
        ("bottom_right", Place::BottomRight),
    ] {
        assert_eq!(Place::parse(written), Some(place), "{written}");
    }
    for wrong in ["", "up", "top-top", "left right", "top left corner"] {
        assert_eq!(Place::parse(wrong), None, "{wrong}");
    }
    for place in Place::ALL {
        assert_eq!(Place::parse(place.name()), Some(place));
    }

    let plain = Theme::default();
    assert_eq!(plain.hints_position, Place::BottomRight);
    assert_eq!(plain.jobs_position, Place::BottomRight);
    assert_eq!(plain.picker_position, Place::Top);

    let desk = Desk::new();
    let themes = desk.config_dir().join("themes");
    fs::create_dir_all(&themes).unwrap();
    let colours = "--background: #101418; --text: #e6e6e6; --accent: #ff8800;";
    fs::write(
        themes.join("moved.css"),
        format!(":root {{ {colours} --hints-position: top left; --picker-position: center; }}"),
    )
    .unwrap();
    let found = desk.resolve("[theme]\nname = \"moved\"\n", None);
    assert_eq!(found.complaint, None);
    assert_eq!(found.theme.hints_position, Place::TopLeft);
    assert_eq!(found.theme.picker_position, Place::Center);
    // What it does not place stays where it was.
    assert_eq!(found.theme.jobs_position, Place::BottomRight);

    // The config's word wins over the theme's, and needs no theme.
    let found = desk.resolve(
        "[theme]\nname = \"moved\"\nhints_position = \"bottom\"\njobs_position = \"top-right\"\n",
        None,
    );
    assert_eq!(found.theme.hints_position, Place::Bottom);
    assert_eq!(found.theme.jobs_position, Place::TopRight);
    assert_eq!(found.theme.picker_position, Place::Center);
    assert!(Config::parse("[theme]\npicker_position = \"centre\"\n").is_ok());
    assert!(Config::parse("[theme]\npicker_position = \"upstairs\"\n").is_err());

    // A place that is none is said, and the theme is not worn.
    fs::write(
        themes.join("odd.css"),
        format!(":root {{ {colours} --jobs-position: upstairs; }}"),
    )
    .unwrap();
    let found = desk.resolve("[theme]\nname = \"odd\"\n", None);
    let complaint = found.complaint.unwrap();
    assert!(
        complaint.ends_with(
            "--jobs-position: expected a place such as top-left, bottom or center, found \"upstairs\""
        ),
        "{complaint}"
    );
}

#[test]
fn a_theme_is_a_css_file() {
    let desk = Desk::new();
    fs::write(desk.gtk(), MATUGEN_GTK).unwrap();
    let themes = desk.config_dir().join("themes");
    fs::write(
        themes.join("paper.css"),
        "/* Paper: a light theme. */
@import 'inks.css';
:root {
  --background: #fdf8ff;
  --text: var(--ink);
  --accent: var(--missing, hsl(260, 25%, 45%));
  --selection: rgba(232, 222, 248, 1);
  --font: \"Inter\";
  --font-size: 15px;
  --row-height: 32;
  --radius: 0px;
  --syntax: 'GitHub';
}
.unrelated { color: red; }
",
    )
    .unwrap();
    fs::write(themes.join("inks.css"), "--ink: #1c1b20;\n--ignored: 1;\n").unwrap();

    let found = desk.resolve("[theme]\nname = \"paper\"\n", None);
    let theme = &found.theme;
    assert_eq!(found.complaint, None);
    assert_eq!(found.from, "themes/paper.css");
    assert_eq!(hex(theme.background), "#fdf8ff");
    assert_eq!(hex(theme.text), "#1c1b20", "through the import and var()");
    assert_eq!(
        hex(theme.accent),
        "#69568f",
        "the fallback of var(), as hsl"
    );
    assert_eq!(hex(theme.selection), "#e8def8");
    assert_eq!(
        (
            theme.font.as_str(),
            theme.font_size,
            theme.row_height,
            theme.radius
        ),
        ("Inter", 15.0, 32.0, 0.0)
    );
    assert_eq!(theme.syntax, "GitHub");
    // A light background gets the darker stand-ins for what is left out.
    assert_eq!(hex(theme.marked), "#9a6700");
    assert_eq!(hex(theme.danger), "#ba1a1a");
    assert_eq!(
        found.files,
        [themes.join("paper.css"), themes.join("inks.css")]
    );

    // The config still has the last word, on sizes as on colours.
    let found = desk.resolve(
        "[theme]\nname = \"paper\"\nfont_size = 12\nradius = 4\ntext = \"#000000\"\n",
        None,
    );
    assert_eq!((found.theme.font_size, found.theme.radius), (12.0, 4.0));
    assert_eq!(hex(found.theme.text), "#000000");
    assert_eq!(found.theme.row_height, 32.0);

    // A theme picked while running stands in for the config's.
    assert_eq!(desk.resolve("", Some("paper")).name, "paper");
    let found = desk.resolve("[theme]\nname = \"paper\"\nfont_size = 12\n", Some("nord"));
    assert_eq!((found.name.as_str(), found.theme.font_size), ("nord", 12.0));
    assert_eq!(hex(found.theme.background), "#2e3440");
    assert_eq!(desk.resolve("", Some("auto")).from, "the desktop's colours");

    // A theme.css beside the config comes before the desktop's colours.
    let own = desk.config_dir().join("theme.css");
    fs::write(&own, "--background:#101010;--text:#eeeeee;--accent:#ff8800").unwrap();
    let found = desk.resolve("", None);
    assert_eq!(found.from, "theme.css");
    assert_eq!(hex(found.theme.accent), "#ff8800");
    assert_eq!(found.files, std::slice::from_ref(&own));
    // GTK's names work in one too, so Matugen's GTK output is a theme.
    fs::write(&own, MATUGEN_GTK).unwrap();
    assert_eq!(hex(desk.resolve("", None).theme.accent), "#b2c5ff");

    // Mistakes are said, and the built-in look stands in.
    let plain = Config::default().theme;
    for (css, complaint) in [
        (
            "--accent: #65558f;",
            "--background, --text and --accent are needed",
        ),
        (
            "--background: #000; --text: #fff; --accent: purplish;",
            "--accent: \"purplish\" is not a colour",
        ),
        (
            "--background: #000; --text: #fff; --accent: var(--nope);",
            "--accent: \"var(--nope)\" leads nowhere",
        ),
        (
            "--background: #000; --text: #fff; --accent: #f00; --font-size: big;",
            "--font-size: expected a number",
        ),
        (
            "--background: #000; --text: #fff; --accent: #f00; --font-size: 500px;",
            "font_size must be between",
        ),
    ] {
        fs::write(&own, css).unwrap();
        let found = desk.resolve("", None);
        let said = found.complaint.unwrap();
        assert!(said.contains(complaint), "{said}");
        assert!(said.contains("theme.css"), "{said}");
        assert_eq!(found.theme, plain);
        assert_eq!(
            found.files,
            std::slice::from_ref(&own),
            "still watched, to see it mended"
        );
    }
    fs::remove_file(&own).unwrap();
    let found = desk.resolve("[theme]\nname = \"papr\"\n", None);
    let said = found.complaint.unwrap();
    assert!(
        said.contains("no theme called \"papr\"") && said.contains("paper"),
        "{said}"
    );
    assert_eq!(found.files, [themes.join("papr.css")]);
}

#[test]
fn the_built_in_themes_are_all_sound() {
    let desk = Desk::new();
    fs::write(desk.config_dir().join("themes/mine.css"), "").unwrap();
    fs::write(desk.config_dir().join("themes/nord.css"), "").unwrap();
    fs::write(desk.config_dir().join("themes/notes.txt"), "").unwrap();
    let listed = list(Some(&desk.config_dir()));
    assert_eq!(listed.len(), BUILTIN.len() + 1);
    assert!(listed.windows(2).all(|pair| pair[0].name < pair[1].name));
    let builtin_of = |name: &str| {
        listed
            .iter()
            .find(|theme| theme.name == name)
            .unwrap()
            .builtin
    };
    assert!(!builtin_of("mine") && builtin_of("dracula"));
    assert!(
        !builtin_of("nord"),
        "a file of the same name takes its place"
    );
    assert_eq!(list(None).len(), BUILTIN.len());

    for (name, css) in BUILTIN {
        let sheet = parse(css).unwrap_or_else(|e| panic!("{name}: {e}"));
        let [background, surface, text, muted, accent, selection, ..] = sheet.colors;
        assert_ne!(background, surface, "{name}");
        // Text must stand out from what is behind it, under the cursor too.
        // The floors are what Solarized, the faintest of them, manages.
        for (behind, floor) in [(background, 4.3), (surface, 4.3), (selection, 3.8)] {
            assert!(contrast(text, behind) >= floor, "{name}: text on {behind}");
            assert!(
                contrast(accent, behind) >= 2.5,
                "{name}: accent on {behind}"
            );
        }
        assert!(contrast(muted, background) >= 2.2, "{name}: muted");
        // The theme for code it names has to be one there is; that is
        // checked where the names are known, in the app.
        assert!(sheet.syntax.is_some(), "{name}");
    }
}

/// How far apart two colours are in lightness, as WCAG reckons it.
fn contrast(a: Color, b: Color) -> f32 {
    let luminance = |c: Color| {
        let channel = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn css_colours_are_read() {
    assert_eq!(css_color(" #abc "), Some(Color::rgb(0xaa, 0xbb, 0xcc)));
    assert_eq!(css_color("rgb(1, 2, 3)"), Some(Color::rgb(1, 2, 3)));
    assert_eq!(css_color("rgb(1 2 3 / 0.5)").map(|c| c.a), Some(128));
    assert_eq!(
        css_color("rgba(255,0,0,0.5)"),
        Some(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 128
        })
    );
    assert_eq!(css_color("hsl(0, 100%, 50%)"), Some(Color::rgb(255, 0, 0)));
    assert_eq!(
        css_color("hsl(120deg 100% 25%)"),
        Some(Color::rgb(0, 128, 0))
    );
    assert_eq!(
        css_color("hsl(240, 100%, 50%)"),
        Some(Color::rgb(0, 0, 255))
    );
    assert_eq!(css_color("White"), Some(Color::rgb(255, 255, 255)));
    assert_eq!(css_color("mix(@a, @b, 0.5)"), None);
    assert_eq!(css_color("purple"), Some(Color::rgb(128, 0, 128)));
    assert_eq!(css_color("Grey"), Some(Color::rgb(128, 128, 128)));
    assert_eq!(css_color("purplish"), None);
    assert_eq!(without_comments("a/* b */c/* d"), "ac");
}

#[test]
fn a_theme_restyles_parts_of_the_window_and_names_its_icons() {
    let desk = Desk::new();
    let themes = desk.config_dir().join("themes");
    fs::write(
        themes.join("shared.css"),
        ".tabs { background: #010101 }\n.sidebar { background: #020202 }\n",
    )
    .unwrap();
    fs::write(
        themes.join("mine.css"),
        "@import 'shared.css';\n\
         :root {\n  --background: #101010; --text: #f0f0f0; --accent: #00ff00;\n\
         \x20 --edge: #334455; --icons: \"Papirus\";\n}\n\
         /* A comment\n   over two lines. */\n\
         .sidebar { background: var(--edge); }\n\
         .files .row:selected {\n  background: var(--accent);\n  colour: black;\n}\n\
         @media (min-width: 10px) { .header { background: red } }\n\
         .sidbar { background: red }\n",
    )
    .unwrap();

    let found = desk.resolve("[theme]\nname = \"mine\"\naccent = \"#ff00ff\"\n", None);
    assert_eq!(found.complaint, None);
    // What is wrong is said, with where; the theme stands all the same.
    assert_eq!(found.warnings.len(), 2, "{:#?}", found.warnings);
    assert!(found.warnings[0].starts_with("mine.css:11: colour is not something a rule can set"));
    assert!(found.warnings[1].starts_with("mine.css:14: .sidbar: there is no part called .sidbar"));

    let look = &found.look;
    // Its own rule for the sidebar comes after the imported one.
    assert_eq!(
        hex(look.props(&[("sidebar", &[])]).background.unwrap()),
        "#334455"
    );
    assert_eq!(
        hex(look.props(&[("tabs", &[])]).background.unwrap()),
        "#010101"
    );
    // What is inside an at-rule is passed over.
    assert_ne!(
        hex(look.props(&[("header", &[])]).background.unwrap()),
        "#ff0000"
    );
    // A colour pinned in the config is the one rules see.
    let row = look.props(&[("files", &[]), ("row", &["selected"])]);
    assert_eq!(hex(row.background.unwrap()), "#ff00ff");
    let icon = look.props(&[("files", &[]), ("row", &["folder"]), ("icon", &[])]);
    assert_eq!(hex(icon.color.unwrap()), "#ff00ff");

    // A theme may say which icons go with it; the config's word wins.
    assert_eq!(found.theme.icons, "Papirus");
    let pinned = desk.resolve("[theme]\nname = \"mine\"\nicons = \"dhd\"\n", None);
    assert_eq!(pinned.theme.icons, "dhd");

    // GTK's own sheets are full of rules for GTK's widgets: none of that
    // is DHD's business, and none of it is complained of.
    fs::write(desk.gtk(), MATUGEN_GTK).unwrap();
    let followed = desk.resolve("", None);
    assert_eq!(followed.warnings, [] as [String; 0]);
    assert_eq!(followed.look, followed.theme.look());

    // Every built-in theme is sound.
    for theme in list(None) {
        let found = desk.resolve("", Some(&theme.name));
        assert_eq!(found.warnings, [] as [String; 0], "{}", theme.name);
    }
}

#[test]
fn how_solid_a_colour_is_can_be_a_share_or_a_percentage() {
    let alpha = |text: &str| super::css_color(text).unwrap().a;
    assert_eq!(alpha("rgb(0 0 0 / 0.5)"), 128);
    assert_eq!(alpha("rgb(0 0 0 / 50%)"), 128);
    assert_eq!(alpha("rgba(10, 20, 30, 25%)"), 64);
    assert_eq!(alpha("hsl(200 50% 50% / 100%)"), 255);
    assert_eq!(alpha("rgb(1 2 3)"), 255);
}
