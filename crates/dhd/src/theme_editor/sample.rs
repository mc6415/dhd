//! The sample window: a real DHD window over a made-up home folder, for
//! the theme being edited to be seen on.
//!
//! It is the window DHD itself draws, so it cannot fall out of step with
//! it. It is only looked at: nothing clicked or typed reaches it, and the
//! clocks that would have it look at the drives or the config are not
//! run. What it shows is put there by a [`Scene`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use dhd_config::Action;
use dhd_core::devices::Volume;
use dhd_core::remote::{Remote, Via};
use iced::Task;
use iced::keyboard::{Key, Modifiers};

use crate::Args;
use crate::app::{App, Message, PretendJob, Status};

/// The theme the sample wears: the one being edited, kept under this name
/// in the sample's own config folder.
pub const WORN: &str = "editing";

/// The folders the sample and its window keep their things in. Removed
/// when this goes.
#[derive(Debug)]
pub struct Work {
    root: PathBuf,
    /// The sample window's config file.
    pub config: PathBuf,
    /// The theme being edited, as the sample reads it.
    pub css: PathBuf,
    /// What the sample window remembers.
    state: PathBuf,
    /// The made-up home folder.
    pub home: PathBuf,
    /// The folder the sample opens in.
    pub start: PathBuf,
}

const MAIN_RS: &str = r#"//! Draws the night sky for a place and a time.

use std::collections::HashMap;

/// A star, as the catalogue has it.
#[derive(Debug, Clone)]
struct Star {
    name: String,
    magnitude: f32,
}

fn main() {
    let mut sky: HashMap<&str, Star> = HashMap::new();
    for (name, magnitude) in [("Sirius", -1.46), ("Vega", 0.03)] {
        sky.insert(name, Star { name: name.to_string(), magnitude });
    }
    // The brightest first.
    let brightest = sky.values().min_by(|a, b| a.magnitude.total_cmp(&b.magnitude));
    if let Some(star) = brightest {
        println!("{} at {:.2}", star.name, star.magnitude);
    }
}
"#;

const NOTES_MD: &str = "# Starmap\n\nA map of the sky for tonight.\n\n- [x] read the catalogue\n- [ ] draw the horizon\n- [ ] names in *two* languages\n\nSee `main.rs` for where it starts.\n";

const CARGO_TOML: &str = "[package]\nname = \"starmap\"\nversion = \"0.3.0\"\nedition = \"2024\"\n\n[dependencies]\nchrono = \"0.4\"\n";

const STARS_JSON: &str = "{\n  \"stars\": [\n    { \"name\": \"Sirius\", \"magnitude\": -1.46 },\n    { \"name\": \"Vega\", \"magnitude\": 0.03 }\n  ]\n}\n";

/// A string as TOML writes one.
fn toml(path: &Path) -> String {
    let text = path.display().to_string();
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

impl Work {
    /// Makes the folders under `root`, which is this run's own, with the
    /// made-up home in them.
    pub fn make(root: PathBuf) -> io::Result<Self> {
        let home = root.join("home");
        let start = home.join("Projects").join("starmap");
        let config_dir = root.join("config");
        fs::create_dir_all(start.join("assets"))?;
        fs::create_dir_all(start.join("src"))?;
        fs::create_dir_all(home.join("Documents"))?;
        fs::create_dir_all(home.join("Pictures"))?;
        fs::create_dir_all(home.join("Music"))?;
        fs::create_dir_all(config_dir.join("themes"))?;

        fs::write(start.join("main.rs"), MAIN_RS)?;
        fs::write(start.join("notes.md"), NOTES_MD)?;
        fs::write(start.join("Cargo.toml"), CARGO_TOML)?;
        fs::write(start.join("stars.json"), STARS_JSON)?;
        fs::write(start.join("readme.txt"), "Run it at night.\n")?;
        fs::write(
            start.join("horizon.svg"),
            include_bytes!("../../../../dist/dhd.svg"),
        )?;
        fs::write(start.join(".gitignore"), "target/\n")?;
        fs::write(start.join("src").join("catalogue.rs"), "pub mod stars;\n")?;
        fs::write(
            start.join("assets").join("constellations.txt"),
            "Orion\nLyra\nCygnus\n",
        )?;
        fs::write(home.join("Documents").join("letter.txt"), "Dear Ada,\n")?;

        let config = config_dir.join("config.toml");
        let place = |name: &str, path: &Path| {
            format!("  {{ name = \"{name}\", path = {} }},\n", toml(path))
        };
        fs::write(
            &config,
            format!(
                "# The theme editor's sample window. Made afresh each run.\n\
                 [general]\n\
                 progress_after = 0\n\
                 desktop_progress = false\n\
                 notify = false\n\
                 restore_tabs = false\n\
                 drag_and_drop = false\n\
                 thumbnails = false\n\n\
                 [theme]\n\
                 name = \"{WORN}\"\n\n\
                 [window]\n\
                 decorations = false\n\
                 buttons = \"all\"\n\n\
                 [sidebar]\n\
                 places = [\n{}{}{}{}]\n",
                place("Home", &home),
                place("Documents", &home.join("Documents")),
                place("Pictures", &home.join("Pictures")),
                place("Music", &home.join("Music")),
            ),
        )?;

        let work = Self {
            css: config_dir.join("themes").join(format!("{WORN}.css")),
            config,
            state: root.join("state"),
            home,
            start,
            root,
        };
        work.forget()?;
        Ok(work)
    }

    /// Empties what the sample window remembers, so that each scene
    /// begins as the first did; but for a bookmark, to have one to show.
    pub fn forget(&self) -> io::Result<()> {
        let _ = fs::remove_dir_all(&self.state);
        fs::create_dir_all(&self.state)?;
        fs::write(
            self.state.join("bookmarks"),
            format!("{}\n", self.home.join("Projects").display()),
        )
    }

    /// What a sample window is started with. `icons` is where the
    /// desktop's icon themes are, for a theme that asks for them.
    pub fn args(&self, icons: dhd_core::icontheme::Sources) -> Args {
        Args {
            start_dirs: vec![self.start.clone()],
            reveal: vec![None],
            config_path: Some(self.config.clone()),
            state_dir: Some(self.state.clone()),
            cache_dir: Some(self.root.join("cache")),
            thumbs_dir: Some(self.root.join("thumbnails")),
            recent: None,
            gtk_css: None,
            // "Open with" is not part of the sample.
            apps: dhd_core::apps::Sources {
                data_dirs: Vec::new(),
                mimeapps: Vec::new(),
            },
            icons,
            desktop: crate::app::Desktop::Other,
            rounded: true,
            see_through: true,
            restore: false,
            pick: None,
            print0: false,
            properties: false,
            check: false,
        }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Removes what earlier runs left under `all` by ending badly: the folders
/// named for programs that are no longer running.
pub fn clear_stale(all: &Path) {
    for entry in fs::read_dir(all).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let running = name
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
            .is_some_and(|pid| Path::new("/proc").join(pid.to_string()).exists());
        if !running {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// What the sample window is showing: the states a theme has a say in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    Files,
    Marked,
    Grid,
    TwoPanes,
    Rename,
    Delete,
    Menu,
    Palette,
    KeyHints,
    Progress,
    Error,
    Properties,
}

impl Scene {
    pub const ALL: [Scene; 12] = [
        Scene::Files,
        Scene::Marked,
        Scene::Grid,
        Scene::TwoPanes,
        Scene::Rename,
        Scene::Delete,
        Scene::Menu,
        Scene::Palette,
        Scene::KeyHints,
        Scene::Progress,
        Scene::Error,
        Scene::Properties,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Scene::Files => "Files",
            Scene::Marked => "Marked and found",
            Scene::Grid => "Grid",
            Scene::TwoPanes => "Two panes",
            Scene::Rename => "A prompt",
            Scene::Delete => "A warning",
            Scene::Menu => "A menu",
            Scene::Palette => "Commands",
            Scene::KeyHints => "Key hints",
            Scene::Progress => "Progress",
            Scene::Error => "An error",
            Scene::Properties => "Properties",
        }
    }
}

/// Puts the cursor of the list in front on the entry of this name.
fn cursor_to(app: &mut App, name: &str) {
    let browser = app.browser_mut();
    if let Some(index) = browser.entries.iter().position(|entry| entry.name == name) {
        browser.cursor = index;
    }
}

fn key(character: &str) -> Message {
    Message::Key {
        key: Key::Character(character.into()),
        modifiers: Modifiers::empty(),
        captured: false,
        repeat: false,
    }
}

/// Sets a sample window that has just listed its folder to show `scene`.
/// Returns what the window wants done next, for whoever runs it.
pub fn stage(app: &mut App, scene: Scene, size: iced::Size) -> Vec<Task<Message>> {
    const MIB: u64 = 1024 * 1024;
    let mut tasks = Vec::new();
    let mut send = |app: &mut App, message: Message| tasks.push(app.update(message));
    let run = |action: Action| Message::Run(action);

    send(app, Message::Resized(size));
    // Drives and a server to list, none of them real: one mounted and one
    // not, which a theme can tell apart.
    let drive = |name: &str, device: &str, mount_point: Option<&str>| Volume {
        device: PathBuf::from(device),
        drive: PathBuf::from(device),
        name: name.to_string(),
        mount_point: mount_point.map(PathBuf::from),
        removable: true,
        size: 64 * 1024 * MIB,
        filesystem: "exfat".to_string(),
    };
    send(
        app,
        Message::Devices(Ok(vec![
            drive("Backup", "/dev/sample1", Some("/run/media/sample/Backup")),
            drive("Camera card", "/dev/sample2", None),
        ])),
    );
    send(
        app,
        Message::Remotes(vec![Remote {
            name: "nas (smb)".to_string(),
            path: PathBuf::from("/run/user/0/gvfs/smb-share:server=nas,share=films"),
            via: Via::Gvfs,
        }]),
    );
    // A second tab, for the tab bar to be there.
    send(app, run(Action::NewTab));
    cursor_to(app, "main.rs");

    match scene {
        Scene::Files => {}
        Scene::Marked => {
            for name in ["Cargo.toml", "notes.md"] {
                cursor_to(app, name);
                send(app, run(Action::ToggleMark));
            }
            send(app, run(Action::Search));
            send(app, Message::PromptInput("s".to_string()));
            send(app, Message::PromptSubmit);
            cursor_to(app, "stars.json");
        }
        Scene::Grid => send(app, run(Action::ToggleGrid)),
        Scene::TwoPanes => send(app, run(Action::ToggleSplit)),
        Scene::Rename => {
            cursor_to(app, "notes.md");
            send(app, run(Action::Rename));
        }
        Scene::Delete => {
            cursor_to(app, "readme.txt");
            send(app, run(Action::Delete));
        }
        Scene::Menu => send(app, run(Action::Menu)),
        Scene::Palette => send(app, run(Action::CommandPalette)),
        // The first key of a longer binding; the hints follow by themselves.
        Scene::KeyHints => send(app, key("g")),
        Scene::Progress => {
            app.pretend_job(PretendJob {
                verb: "Copying",
                total: 12,
                items_done: 2,
                bytes: Some((2150 * MIB, 3994 * MIB, 84 * MIB)),
                doing: "holiday-part-two.mp4",
                dest: Some(PathBuf::from("/run/media/sample/Backup")),
            });
            app.pretend_job(PretendJob {
                verb: "Deleting",
                total: 40,
                items_done: 9,
                bytes: None,
                doing: "node_modules",
                dest: None,
            });
        }
        Scene::Error => send(
            app,
            Message::Said(Status::error("Could not open notes.md: permission denied")),
        ),
        Scene::Properties => {
            cursor_to(app, "notes.md");
            send(app, run(Action::Properties));
        }
    }
    // Any message lets the preview catch up with where the cursor is.
    send(app, Message::Progress);
    tasks
}
