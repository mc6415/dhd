//! DHD: a keyboard-first, themeable file manager for Wayland.

mod app;
mod blur;
mod browser;
#[cfg_attr(test, allow(dead_code))]
mod clip;
// Tests have no compositor: there only its lists of addresses are used.
#[cfg_attr(test, allow(dead_code))]
mod dnd;
mod errand;
#[cfg(test)]
mod film;
mod format;
mod icons;
mod keys;
mod notice;
mod outside;
mod pick;
mod picker;
mod previewer;
mod recent;
mod style;
mod theme_editor;
mod view;

use std::path::PathBuf;

use iced::window;

use app::App;
use pick::Pick;

const USAGE: &str = "\
Usage: dhd [OPTIONS] [DIRECTORY]...

Arguments:
  [DIRECTORY]...   Directories to open, one tab each (default: the current
                   directory). A file opens its folder with the cursor on it

Options:
  -c, --config <FILE>  Config file (default: ~/.config/dhd/config.toml)
      --state-dir <DIR>  Where visit history is kept (default: ~/.local/state/dhd)
      --properties     Open with the properties of what is named showing
      --check          Say everything that is wrong with the config, its keys, the
                       theme and the plugins, and exit; with 1 when something is.
                       The window has room for the first problem only
      --themes         List the themes there are
      --theme-editor [THEME]
                       Open the theme editor, to make a theme of your own beside a
                       sample window that wears it. dhd --theme-editor --help
      --print-theme <NAME>
                       Print a built-in theme's CSS, to start one of your own
                       from: dhd --print-theme nord > ~/.config/dhd/themes/mine.css
                       The name base prints the rules every theme starts from: each
                       part of the window a theme can restyle, and how
  -h, --help           Print help
  -V, --version        Print version

Picking for another program (prints what was chosen, one path a line; exits
with 1 when nothing was):
      --pick <KIND>    file, files, folder, folders or save
      --title <TEXT>   What the window is asking for
      --accept <TEXT>  Label for the button that accepts
      --filter <NAME:GLOBS>
                       A file type to offer, such as \"Images:*.png,*.jpg\"
                       (repeatable; the first is shown to begin with)
      --filter-index <N>
                       Which filter to begin with, counting from 0
      --name <NAME>    The name offered when saving
      --print0         End each path with a NUL instead of a new line";

/// Prints to standard output. A reader that has gone away, as `head` does,
/// is not worth a panic.
fn say(text: &str) {
    use std::io::Write;
    let _ = std::io::stdout().write_all(text.as_bytes());
}

#[derive(Debug, Clone)]
pub struct Args {
    /// One tab is opened for each; never empty.
    pub start_dirs: Vec<PathBuf>,
    /// For each of `start_dirs`, the file in it to put the cursor on, when
    /// a file was named and not a folder.
    pub reveal: Vec<Option<PathBuf>>,
    pub config_path: Option<PathBuf>,
    /// Directory for data the app remembers between runs.
    pub state_dir: Option<PathBuf>,
    /// Directory for what can be made again: files unpacked from archives
    /// to be looked at.
    pub cache_dir: Option<PathBuf>,
    /// The desktop's store of thumbnails, shared with its other programs.
    pub thumbs_dir: Option<PathBuf>,
    /// The desktop's list of files opened lately, which its programs write.
    pub recent: Option<PathBuf>,
    /// The GTK 4 stylesheet whose colours are followed (Matugen and the
    /// like write them there).
    pub gtk_css: Option<PathBuf>,
    /// Where the desktop lists its applications, for "Open with".
    pub apps: dhd_core::apps::Sources,
    /// Where the desktop keeps its icon themes.
    pub icons: dhd_core::icontheme::Sources,
    /// The kind of desktop the window is on.
    pub desktop: app::Desktop,
    /// The window rounds its own corners.
    pub rounded: bool,
    /// The window was opened see-through where nothing is drawn: for round
    /// corners, or for a theme that lets the desktop show.
    pub see_through: bool,
    /// No folder was named, so the last run's tabs may be brought back.
    pub restore: bool,
    /// Set when choosing files for another program.
    pub pick: Option<Pick>,
    /// End printed paths with a NUL.
    pub print0: bool,
    /// Begin with the properties of what was named showing.
    pub properties: bool,
    /// Say what is wrong with the config and its companions, and open no
    /// window.
    pub check: bool,
}

impl Args {
    fn parse(mut raw: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut config_path = None;
        let mut state_dir = None;
        let mut start_dirs = Vec::new();
        let mut kind = None;
        let mut pick = Pick::new(pick::Kind::File);
        let mut pick_option = None;
        let mut print0 = false;
        let mut properties = false;
        let mut check = false;

        while let Some(arg) = raw.next() {
            match arg.as_str() {
                "-h" | "--help" => {
                    println!("{USAGE}");
                    std::process::exit(0);
                }
                "-V" | "--version" => {
                    println!("dhd {}", env!("CARGO_PKG_VERSION"));
                    std::process::exit(0);
                }
                "--themes" => {
                    let dir = config_path
                        .clone()
                        .or_else(dhd_config::Config::default_path)
                        .and_then(|path| path.parent().map(PathBuf::from));
                    let mut listing = "auto  (follow the desktop's colours)\n".to_string();
                    for theme in dhd_config::themes::list(dir.as_deref()) {
                        let from = if theme.builtin { "built in" } else { "yours" };
                        listing.push_str(&format!("{}  ({from})\n", theme.name));
                    }
                    say(&listing);
                    std::process::exit(0);
                }
                "--print-theme" => {
                    let name = raw.next().ok_or("--print-theme needs a theme's name")?;
                    let css = if name == "base" {
                        dhd_config::look::BASE
                    } else {
                        dhd_config::themes::builtin(&name)
                            .ok_or(format!("no built-in theme called {name}; see --themes"))?
                    };
                    say(css);
                    std::process::exit(0);
                }
                "-c" | "--config" => {
                    let path = raw.next().ok_or("--config needs a file path")?;
                    config_path = Some(PathBuf::from(path));
                }
                "--state-dir" => {
                    let path = raw.next().ok_or("--state-dir needs a directory")?;
                    state_dir = Some(PathBuf::from(path));
                }
                "--pick" => {
                    let wanted = raw.next().unwrap_or_default();
                    kind = Some(
                        pick::Kind::parse(&wanted)
                            .ok_or("--pick needs one of: file, files, folder, folders, save")?,
                    );
                }
                "--print0" => print0 = true,
                "--properties" => properties = true,
                "--check" => check = true,
                "--title" | "--accept" | "--filter" | "--filter-index" | "--name" => {
                    let value = raw.next().ok_or(format!("{arg} needs a value"))?;
                    match arg.as_str() {
                        "--title" => pick.title = Some(value),
                        "--accept" => pick.accept = Some(value),
                        "--filter" => pick.filters.push(pick::Filter::parse(&value)?),
                        "--filter-index" => {
                            pick.filter = value
                                .parse()
                                .map_err(|_| format!("--filter-index {value}: not a number"))?;
                        }
                        _ => {
                            if value.contains('/') {
                                return Err(format!("--name {value}: a name, not a path"));
                            }
                            pick.name = value;
                        }
                    }
                    pick_option = Some(arg);
                }
                flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
                _ => start_dirs.push(PathBuf::from(arg)),
            }
        }

        let pick = match (kind, pick_option) {
            (Some(kind), _) => {
                pick.kind = kind;
                // An index past the end means the first.
                if pick.filter >= pick.filters.len() {
                    pick.filter = 0;
                }
                if start_dirs.len() > 1 {
                    return Err("--pick takes one directory to start in".to_string());
                }
                Some(pick)
            }
            (None, Some(option)) => return Err(format!("{option} only goes with --pick")),
            (None, None) if print0 => return Err("--print0 only goes with --pick".to_string()),
            (None, None) => None,
        };

        if properties && pick.is_some() {
            return Err("--properties does not go with --pick".to_string());
        }
        if properties && start_dirs.is_empty() {
            return Err("--properties needs a file or a folder".to_string());
        }
        let restore = start_dirs.is_empty() && pick.is_none();
        if start_dirs.is_empty() {
            start_dirs.push(
                std::env::current_dir()
                    .ok()
                    .or_else(dirs::home_dir)
                    .unwrap_or_else(|| PathBuf::from("/")),
            );
        }
        // A file stands for its folder, with the cursor on the file.
        let mut reveal = Vec::new();
        for dir in &mut start_dirs {
            let named = std::path::absolute(&*dir).unwrap_or_else(|_| dir.clone());
            *dir = std::fs::canonicalize(&*dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            if dir.is_dir() {
                reveal.push(None);
                continue;
            }
            // The folder as it was named, so a link is shown where it lies
            // and not where it points.
            let folder = named
                .parent()
                .and_then(|folder| std::fs::canonicalize(folder).ok());
            match (folder, named.file_name()) {
                (Some(folder), Some(name)) => {
                    reveal.push(Some(folder.join(name)));
                    *dir = folder;
                }
                _ => return Err(format!("{}: not a file or a folder", dir.display())),
            }
        }

        Ok(Self {
            start_dirs,
            reveal,
            config_path: config_path.or_else(dhd_config::Config::default_path),
            state_dir: state_dir.or_else(|| dirs::state_dir().map(|dir| dir.join("dhd"))),
            cache_dir: dirs::cache_dir().map(|dir| dir.join("dhd")),
            thumbs_dir: dirs::cache_dir().map(|dir| dir.join("thumbnails")),
            recent: dirs::data_dir().map(|dir| dir.join("recently-used.xbel")),
            gtk_css: dirs::config_dir().map(|dir| dir.join("gtk-4.0").join("gtk.css")),
            apps: dhd_core::apps::Sources::system(),
            icons: dhd_core::icontheme::Sources::system(),
            desktop: app::Desktop::default(),
            rounded: false,
            see_through: false,
            restore,
            pick,
            print0,
            properties,
            check,
        })
    }
}

fn main() -> iced::Result {
    // The theme editor is this program under another name, or asked for
    // by an option: a window of its own, with its own options.
    let mut raw = std::env::args();
    let called_as = raw.next().unwrap_or_default();
    let rest: Vec<String> = raw.collect();
    let as_editor = std::path::Path::new(&called_as)
        .file_name()
        .is_some_and(|name| name == "dhd-theme");
    if as_editor || rest.iter().any(|arg| arg == "--theme-editor") {
        return theme_editor::main(rest.into_iter().filter(|arg| arg != "--theme-editor"));
    }

    let mut args = match Args::parse(rest.into_iter()) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("dhd: {message}\n\n{USAGE}");
            std::process::exit(2);
        }
    };

    if args.check {
        let (report, well) = app::check(&args);
        say(&report);
        std::process::exit(if well { 0 } else { 1 });
    }

    // The frame is decided before the window opens; the rest of the config
    // is read, and reread, by the app.
    let frame = args
        .config_path
        .as_deref()
        .and_then(|path| dhd_config::Config::load(path).ok())
        .unwrap_or_default()
        .window;
    args.desktop = app::Desktop::detect(
        &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        std::env::var_os("NIRI_SOCKET").is_some(),
    );
    // Where windows are tiled the compositor shapes them.
    args.rounded =
        !frame.decorations && frame.corner_radius > 0.0 && args.desktop != app::Desktop::Tiling;
    // A window is see-through or not from the moment it opens, so the
    // theme is asked now whether it wants to be.
    args.see_through = args.rounded || app::opens_see_through(&args);
    let (decorations, transparent) = (frame.decorations, args.see_through);

    let picking = args
        .pick
        .as_ref()
        .map(|pick| (pick.outcome.clone(), args.print0));

    let result = iced::application(move || App::new(args.clone()), App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .style(|app, _theme| iced::theme::Style {
            // Round corners, and a theme that is see-through, show what
            // is behind the window.
            background_color: app.clear_colour(),
            text_color: app.style.text,
        })
        .subscription(App::subscription)
        // The app decides when to close, so it can refuse while files are
        // still being copied.
        .exit_on_close_request(false)
        .window(window::Settings {
            size: iced::Size::new(app::INITIAL_WINDOW.0, app::INITIAL_WINDOW.1),
            min_size: Some(iced::Size::new(480.0, 240.0)),
            decorations,
            transparent,
            platform_specific: window::settings::PlatformSpecific {
                application_id: "dhd".to_string(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run();

    // The answer is printed once the window is gone.
    if let (Ok(()), Some((outcome, print0))) = (&result, picking) {
        let Some(paths) = outcome.lock().unwrap().take() else {
            std::process::exit(1);
        };
        if print_paths(&mut std::io::stdout().lock(), &paths, print0).is_err() {
            std::process::exit(1);
        }
    }
    result
}

/// Writes each path as the bytes it is made of, so odd names survive.
fn print_paths(
    out: &mut impl std::io::Write,
    paths: &[PathBuf],
    print0: bool,
) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;

    for path in paths {
        out.write_all(path.as_os_str().as_bytes())?;
        out.write_all(if print0 { b"\0" } else { b"\n" })?;
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Args, String> {
        Args::parse(arguments.iter().map(|argument| argument.to_string()))
    }

    #[test]
    fn picking_is_asked_for_on_the_command_line() {
        let args = parse(&["/"]).unwrap();
        assert!(args.pick.is_none() && !args.print0);

        let args = parse(&[
            "--title",
            "Attach",
            "--pick",
            "files",
            "--filter",
            "Images:*.png,*.jpg",
            "--filter",
            "*",
            "--filter-index",
            "1",
            "--accept",
            "Attach",
            "--print0",
            "/",
        ])
        .unwrap();
        let pick = args.pick.unwrap();
        assert_eq!(pick.kind, pick::Kind::Files);
        assert_eq!((pick.title(), pick.accept()), ("Attach", "Attach"));
        assert_eq!(pick.filters.len(), 2);
        assert_eq!(pick.active_filter().unwrap().name, "*");
        assert!(args.print0);
        assert_eq!(args.start_dirs, [PathBuf::from("/")]);

        let save = parse(&[
            "--pick",
            "save",
            "--name",
            "draft.txt",
            "--filter-index",
            "9",
        ]);
        let pick = save.unwrap().pick.unwrap();
        assert_eq!(
            (pick.name.as_str(), pick.accept(), pick.filter),
            ("draft.txt", "Save", 0)
        );
    }

    #[test]
    fn a_file_stands_for_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::write(root.join("report.pdf"), "").unwrap();
        std::os::unix::fs::symlink("report.pdf", root.join("link")).unwrap();
        let args = parse(&[
            root.join("report.pdf").to_str().unwrap(),
            root.to_str().unwrap(),
            root.join("link").to_str().unwrap(),
        ])
        .unwrap();
        assert_eq!(args.start_dirs, [root.clone(), root.clone(), root.clone()]);
        assert_eq!(
            args.reveal,
            [Some(root.join("report.pdf")), None, Some(root.join("link"))],
            "a link is shown where it lies"
        );
        assert!(parse(&[root.join("missing").to_str().unwrap()]).is_err());
    }

    #[test]
    fn wrong_picking_options_are_refused() {
        for (arguments, complaint) in [
            (&["--pick"][..], "--pick needs one of"),
            (&["--pick", "anything"], "--pick needs one of"),
            (&["--title", "Open"], "--title only goes with --pick"),
            (&["--print0"], "--print0 only goes with --pick"),
            (&["--pick", "file", "--filter"], "--filter needs a value"),
            (
                &["--pick", "file", "--filter", "Images:"],
                "has no patterns",
            ),
            (&["--pick", "file", "--filter-index", "x"], "not a number"),
            (&["--pick", "save", "--name", "a/b"], "a name, not a path"),
            (&["--pick", "file", "/", "/tmp"], "one directory"),
            (
                &["--pick", "file", "--properties", "/"],
                "does not go with --pick",
            ),
            (&["--properties"], "needs a file or a folder"),
        ] {
            let error = parse(arguments).unwrap_err();
            assert!(error.contains(complaint), "{arguments:?}: {error}");
        }
    }

    #[test]
    fn chosen_paths_are_printed_as_they_are() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let odd = PathBuf::from(OsString::from_vec(b"/tmp/caf\xe9 \n.txt".to_vec()));
        let paths = [PathBuf::from("/a b"), odd];
        let mut lines = Vec::new();
        print_paths(&mut lines, &paths, false).unwrap();
        assert_eq!(lines, b"/a b\n/tmp/caf\xe9 \n.txt\n");
        let mut nul = Vec::new();
        print_paths(&mut nul, &paths, true).unwrap();
        assert_eq!(nul, b"/a b\0/tmp/caf\xe9 \n.txt\0");
    }
}
