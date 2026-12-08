//! What there is to know about a file or folder, how much a folder holds,
//! and changing who may do what with it.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::error::{Error, Result};
use crate::ops::Control;

/// What kind of thing a path names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    /// A link, whatever it leads to.
    Link,
    /// A device, a socket, a pipe.
    Other,
}

/// What is known about one path without looking inside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub path: PathBuf,
    pub kind: Kind,
    /// For a link: where it says it leads.
    pub target: Option<PathBuf>,
    /// For a link: nothing is there.
    pub broken: bool,
    /// Whether it is, or leads to, a folder.
    pub is_dir: bool,
    /// Its own size: for a folder not what it holds, see [`measure`].
    pub size: u64,
    /// Who may read, write and run it: the low nine bits, and the three
    /// above them. For a link, those of what it leads to, which are the
    /// ones that count and the ones [`set_mode`] changes.
    pub mode: u32,
    pub owner: String,
    pub group: String,
    pub modified: Option<SystemTime>,
    pub accessed: Option<SystemTime>,
    pub created: Option<SystemTime>,
}

/// Looks a path up.
pub fn facts(path: &Path) -> Result<Facts> {
    let own = fs::symlink_metadata(path).map_err(|error| Error::io(path, error))?;
    let is_link = own.file_type().is_symlink();
    // What a link leads to is what has the permissions and the owner that
    // matter; a link to nothing has only its own.
    let led_to = if is_link {
        fs::metadata(path).ok()
    } else {
        None
    };
    let meta = led_to.as_ref().unwrap_or(&own);
    Ok(Facts {
        path: path.to_path_buf(),
        kind: if is_link {
            Kind::Link
        } else if own.is_dir() {
            Kind::Folder
        } else if own.is_file() {
            Kind::File
        } else {
            Kind::Other
        },
        target: is_link.then(|| fs::read_link(path).ok()).flatten(),
        broken: is_link && led_to.is_none(),
        is_dir: meta.is_dir(),
        size: meta.len(),
        mode: meta.mode() & 0o7777,
        owner: name_in(&read("/etc/passwd"), meta.uid()),
        group: name_in(&read("/etc/group"), meta.gid()),
        modified: meta.modified().ok(),
        accessed: meta.accessed().ok(),
        created: meta.created().ok(),
    })
}

fn read(table: &str) -> String {
    fs::read_to_string(table).unwrap_or_default()
}

/// The name that goes with a number in a table laid out as `/etc/passwd`
/// and `/etc/group` are: `name:x:number:…`. A number with no name there,
/// as one from another machine or a directory service has, stays a number.
pub fn name_in(table: &str, id: u32) -> String {
    table
        .lines()
        .find_map(|line| {
            let mut fields = line.split(':');
            let name = fields.next()?;
            (fields.nth(1)?.parse() == Ok(id)).then(|| name.to_string())
        })
        .unwrap_or_else(|| id.to_string())
}

/// Sets who may read, write and run a path. For a link, it is what the
/// link leads to that changes.
pub fn set_mode(path: &Path, mode: u32) -> Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o7777))
        .map_err(|error| Error::io(path, error))
}

/// How much some paths hold between them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    /// The sizes of the files, added up: what they hold, not the room they
    /// take on the drive.
    pub bytes: u64,
    pub files: u64,
    pub folders: u64,
    /// Folders that could not be looked into, so are not counted.
    pub unread: u64,
}

/// Adds up what `paths` hold, going into folders but not through links.
/// `None` when asked to stop first.
pub fn measure(paths: &[PathBuf], control: &Control) -> Option<Tally> {
    let mut tally = Tally::default();
    let mut waiting: Vec<PathBuf> = Vec::new();
    for path in paths {
        note(path, &mut tally, &mut waiting);
    }
    while let Some(folder) = waiting.pop() {
        if control.is_cancelled() {
            return None;
        }
        let Ok(inside) = fs::read_dir(&folder) else {
            tally.unread += 1;
            continue;
        };
        for entry in inside.flatten() {
            note(&entry.path(), &mut tally, &mut waiting);
        }
    }
    Some(tally)
}

fn note(path: &Path, tally: &mut Tally, waiting: &mut Vec<PathBuf>) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_dir() {
        tally.folders += 1;
        waiting.push(path.to_path_buf());
    } else {
        tally.files += 1;
        tally.bytes += meta.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_looked_up() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.txt");
        fs::write(&file, "twelve bytes").unwrap();
        set_mode(&file, 0o640).unwrap();

        let known = facts(&file).unwrap();
        assert_eq!(known.kind, Kind::File);
        assert_eq!((known.size, known.mode, known.is_dir), (12, 0o640, false));
        assert!(known.modified.is_some() && known.target.is_none());
        assert!(!known.owner.is_empty() && !known.group.is_empty());

        let folder = facts(dir.path()).unwrap();
        assert_eq!((folder.kind, folder.is_dir), (Kind::Folder, true));

        // A link has the permissions of what it leads to, and changing
        // them changes that.
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        let known = facts(&link).unwrap();
        assert_eq!(known.kind, Kind::Link);
        assert_eq!(known.target.as_deref(), Some(file.as_path()));
        assert_eq!((known.mode, known.size, known.broken), (0o640, 12, false));
        set_mode(&link, 0o600).unwrap();
        assert_eq!(facts(&file).unwrap().mode, 0o600);

        // One that leads nowhere is still something.
        let dangling = dir.path().join("dangling");
        std::os::unix::fs::symlink(dir.path().join("gone"), &dangling).unwrap();
        let known = facts(&dangling).unwrap();
        assert!(known.broken && known.kind == Kind::Link && !known.is_dir);

        assert!(facts(&dir.path().join("gone")).is_err());
    }

    #[test]
    fn numbers_are_given_their_names() {
        let table =
            "root:x:0:0::/root:/bin/sh\n# a comment\nada:x:1000:1000:Ada:/home/ada:/bin/sh\n";
        assert_eq!(name_in(table, 1000), "ada");
        assert_eq!(name_in(table, 0), "root");
        assert_eq!(name_in(table, 4242), "4242");
        assert_eq!(name_in("wheel:x:998:ada\n", 998), "wheel");
    }

    #[test]
    fn what_folders_hold_is_added_up() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("one"), "1").unwrap();
        fs::write(root.join("a/two"), "22").unwrap();
        fs::write(root.join("a/b/three"), "333").unwrap();
        // A link is counted as itself, and not gone through.
        std::os::unix::fs::symlink(&root, root.join("a/back")).unwrap();
        let link = fs::symlink_metadata(root.join("a/back")).unwrap().len();

        let tally = measure(std::slice::from_ref(&root), &Control::new()).unwrap();
        assert_eq!(
            tally,
            Tally {
                bytes: 6 + link,
                files: 4,
                folders: 3,
                unread: 0
            }
        );
        // Several things are added together.
        let both = measure(&[root.join("one"), root.join("a/b")], &Control::new()).unwrap();
        assert_eq!((both.bytes, both.files, both.folders), (4, 2, 1));

        let stopped = Control::new();
        stopped.cancel();
        assert_eq!(measure(&[root], &stopped), None);
    }
}
