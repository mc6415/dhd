//! Telling which files are programs, so that opening one starts it.
//!
//! The desktop's own opener is no help here: KDE's refuses to start a
//! program handed to it ("launching executables is not allowed in this
//! context"), and others open it in a text editor. So the file manager
//! decides: a compiled program (an AppImage among them), a script that is
//! allowed to run, or a `.desktop` launcher.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// What kind of program a file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A compiled program: a binary or an AppImage.
    Program,
    /// A text file that names what runs it (`#!/bin/sh`) and may be run.
    Script,
    /// A `.desktop` file that starts an application.
    Launcher {
        name: String,
        /// How to start it, as the file writes it.
        exec: String,
        /// It asks to be run in a terminal.
        terminal: bool,
        /// The folder it asks to be started in.
        folder: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runnable {
    pub kind: Kind,
    /// The file is marked as one that may be run. A program that is not,
    /// a download for one, has to be marked before it will start.
    pub allowed: bool,
}

/// What there is to run in a file, if anything. Goes by what the file
/// starts with, never by its name alone: on drives where every file is
/// marked as runnable, a photo is still a photo.
pub fn runnable(path: &Path) -> Option<Runnable> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let allowed = meta.permissions().mode() & 0o111 != 0;
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if name.ends_with(".desktop") {
        return launcher(path).map(|kind| Runnable {
            kind,
            allowed: true,
        });
    }

    let mut start = Vec::with_capacity(20);
    fs::File::open(path)
        .ok()?
        .take(20)
        .read_to_end(&mut start)
        .ok()?;
    if start.starts_with(b"#!") {
        // A script that may not be run is a text file: it opens as one.
        return allowed.then_some(Runnable {
            kind: Kind::Script,
            allowed,
        });
    }
    is_program(&start, &name).then_some(Runnable {
        kind: Kind::Program,
        allowed,
    })
}

/// Whether a file that starts like this is a compiled program, and not a
/// library, an object file or something else in the same format.
fn is_program(start: &[u8], name: &str) -> bool {
    if start.len() < 18 || !start.starts_with(b"\x7fELF") {
        return false;
    }
    let kind = match start[5] {
        2 => u16::from_be_bytes([start[16], start[17]]),
        _ => u16::from_le_bytes([start[16], start[17]]),
    };
    match kind {
        // A program that loads at a fixed place.
        2 => true,
        // One that loads anywhere, which a shared library is as well. An
        // AppImage says what it is; otherwise the name tells them apart.
        3 => {
            let appimage = start[8..10] == *b"AI" && matches!(start[10], 1 | 2);
            appimage || !(name.ends_with(".so") || name.contains(".so."))
        }
        _ => false,
    }
}

/// What a `.desktop` file starts, if it starts an application.
fn launcher(path: &Path) -> Option<Kind> {
    let text = fs::read_to_string(path).ok()?;
    let mut inside = false;
    let (mut name, mut exec, mut terminal, mut folder) = (None, None, false, None);
    let mut is_application = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
            continue;
        }
        if !inside {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "Type" => is_application = value == "Application",
            "Name" => name = Some(value.to_string()),
            "Exec" => exec = Some(value.to_string()),
            "Terminal" => terminal = value == "true",
            "Path" if !value.is_empty() => folder = Some(PathBuf::from(value)),
            _ => {}
        }
    }
    let exec = exec.filter(|exec| is_application && !exec.is_empty())?;
    Some(Kind::Launcher {
        name: name.unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        }),
        exec,
        terminal,
        folder,
    })
}

/// The command that runs it.
pub fn command(kind: &Kind, path: &Path) -> Vec<OsString> {
    match kind {
        Kind::Program | Kind::Script => vec![path.into()],
        Kind::Launcher { exec, .. } => crate::apps::command(exec),
    }
}

/// The folder it is started in: its own, or the one a launcher names.
pub fn folder(kind: &Kind, path: &Path) -> Option<PathBuf> {
    match kind {
        Kind::Program | Kind::Script => path.parent().map(Path::to_path_buf),
        Kind::Launcher { folder, .. } => folder.clone(),
    }
}

/// Marks a file as one that may be run, by everyone who may read it.
pub fn allow(path: &Path) -> io::Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    let mode = permissions.mode();
    permissions.set_mode(mode | ((mode & 0o444) >> 2));
    fs::set_permissions(path, permissions)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first bytes of a compiled file: `kind` is 2 for a program at a
    /// fixed place, 3 for one that loads anywhere, 1 for an object file.
    fn compiled(kind: u8) -> Vec<u8> {
        let mut bytes = b"\x7fELF\x02\x01\x01\x00".to_vec();
        bytes.extend([0; 8]);
        bytes.extend([kind, 0, 0x3e, 0]);
        bytes
    }

    fn write(path: &Path, bytes: &[u8], mode: u32) {
        fs::write(path, bytes).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn programs_are_told_from_other_files_by_how_they_start() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let kind = |name: &str| runnable(&at(name)).map(|found| (found.kind, found.allowed));

        write(&at("tool"), &compiled(2), 0o755);
        write(&at("game"), &compiled(3), 0o755);
        assert_eq!(kind("tool"), Some((Kind::Program, true)));
        assert_eq!(kind("game"), Some((Kind::Program, true)));
        // A download, not yet marked as one that may be run.
        write(&at("Thing.AppImage"), &compiled(3), 0o644);
        assert_eq!(kind("Thing.AppImage"), Some((Kind::Program, false)));
        // An AppImage that says so is one whatever it is called.
        let mut appimage = compiled(3);
        appimage[8..11].copy_from_slice(b"AI\x02");
        write(&at("odd.so"), &appimage, 0o755);
        assert_eq!(kind("odd.so"), Some((Kind::Program, true)));

        // Libraries and object files are in the same format and are not.
        write(&at("libthing.so"), &compiled(3), 0o755);
        write(&at("libthing.so.1.2"), &compiled(3), 0o755);
        write(&at("part.o"), &compiled(1), 0o755);
        assert_eq!(kind("libthing.so"), None);
        assert_eq!(kind("libthing.so.1.2"), None);
        assert_eq!(kind("part.o"), None);

        // A script is one only when it may be run; otherwise it is text.
        write(&at("build.sh"), b"#!/bin/sh\necho hi\n", 0o755);
        write(&at("notes.sh"), b"#!/bin/sh\necho hi\n", 0o644);
        assert_eq!(kind("build.sh"), Some((Kind::Script, true)));
        assert_eq!(kind("notes.sh"), None);

        // Where every file is marked as runnable, a photo is still a photo.
        write(&at("photo.jpg"), b"\xff\xd8\xff\xe0 and so on", 0o777);
        write(&at("empty"), b"", 0o755);
        assert_eq!(kind("photo.jpg"), None);
        assert_eq!(kind("empty"), None);
        assert_eq!(runnable(dir.path()), None);
        assert_eq!(kind("missing"), None);

        // The command is the file itself, started where it is.
        assert_eq!(command(&Kind::Program, &at("tool")), [at("tool")]);
        assert_eq!(folder(&Kind::Script, &at("build.sh")).unwrap(), dir.path());
    }

    #[test]
    fn launchers_say_what_they_start() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Editor.desktop");
        fs::write(
            &file,
            "[Desktop Entry]\nType=Application\nName=My Editor\n\
             Exec=\"/opt/my editor/run\" --new %F\nTerminal=true\nPath=/opt/my editor\n\n\
             [Desktop Action other]\nExec=never-this\n",
        )
        .unwrap();
        let found = runnable(&file).unwrap();
        assert!(found.allowed);
        let Kind::Launcher {
            name,
            terminal,
            folder: asked,
            ..
        } = &found.kind
        else {
            panic!("{found:?}");
        };
        assert_eq!((name.as_str(), *terminal), ("My Editor", true));
        assert_eq!(asked.as_deref(), Some(Path::new("/opt/my editor")));
        // Started on nothing: the place for files is left out.
        assert_eq!(command(&found.kind, &file), ["/opt/my editor/run", "--new"]);
        assert_eq!(folder(&found.kind, &file), asked.clone());

        // A link, or an entry with nothing to start, is not a launcher.
        fs::write(
            &file,
            "[Desktop Entry]\nType=Link\nURL=https://example.org\n",
        )
        .unwrap();
        assert_eq!(runnable(&file), None);
        fs::write(&file, "[Desktop Entry]\nType=Application\nName=Nothing\n").unwrap();
        assert_eq!(runnable(&file), None);
    }

    #[test]
    fn a_file_is_marked_as_one_that_may_be_run() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Thing.AppImage");
        write(&file, &compiled(3), 0o640);
        allow(&file).unwrap();
        // For those who may read it, and nobody else.
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o750
        );
        assert!(runnable(&file).unwrap().allowed);
    }
}
