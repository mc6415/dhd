//! What a folder holds, for the size column of a list.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::ops::Control;

/// What came of adding a folder up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The sizes of the files under it, added together.
    Bytes(u64),
    /// It could not be looked into.
    Unreadable,
    /// It is somewhere adding up would be slow or mean nothing: a server,
    /// a phone, or a filesystem that is not a drive at all (`/proc`).
    Skipped,
    /// Asked to stop before it was done.
    Stopped,
}

/// The kinds of filesystem that are reached over a network, or through a
/// program standing in for one (FUSE: what the desktop mounts servers and
/// phones with). Walking every folder of those can take minutes.
const SLOW: [u32; 9] = [
    0x6573_5546, // FUSE
    0x6969,      // NFS
    0x517B,      // SMB
    0xFF53_4D42, // CIFS
    0xFE53_4D42, // SMB2
    0x0102_1997, // 9p
    0x5346_414F, // AFS
    0x00C3_6400, // Ceph
    0x7461_636F, // OCFS2
];

/// Whether this folder is somewhere slow to read from: on a server or a
/// phone, or not on a drive at all. Folders there are not added up, and no
/// pictures are made of the files.
pub fn is_slow(folder: &Path) -> bool {
    let Ok(stat) = rustix::fs::statfs(folder) else {
        return false;
    };
    // No blocks at all: not a drive, but the kernel talking (proc, sysfs).
    stat.f_blocks == 0 || SLOW.contains(&(stat.f_type as u32))
}

/// Adds up the sizes of the files under `folder`: what they hold, not the
/// room they take on the drive.
///
/// Links are not followed, a file with several names is counted once, and
/// other drives mounted somewhere under the folder are left out, as `du -x`
/// leaves them out: the size is of what is on this drive.
pub fn of_folder(folder: &Path, control: &Control) -> Outcome {
    if is_slow(folder) {
        return Outcome::Skipped;
    }
    let Ok(top) = fs::metadata(folder) else {
        return Outcome::Unreadable;
    };
    let drive = top.dev();
    if fs::read_dir(folder).is_err() {
        return Outcome::Unreadable;
    }

    let mut bytes = 0u64;
    // Files with more than one name, by where they are on the drive.
    let mut seen: HashSet<u64> = HashSet::new();
    let mut waiting: Vec<PathBuf> = vec![folder.to_path_buf()];
    while let Some(folder) = waiting.pop() {
        if control.is_cancelled() {
            return Outcome::Stopped;
        }
        // One that cannot be read adds nothing.
        let Ok(inside) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in inside.flatten() {
            // Of the entry itself: a link is not followed.
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                if meta.dev() == drive {
                    waiting.push(entry.path());
                }
            } else if meta.nlink() < 2 || seen.insert(meta.ino()) {
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    Outcome::Bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_added_up_all_the_way_down() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().join("top");
        fs::create_dir_all(top.join("a/b")).unwrap();
        fs::write(top.join("one"), "12345").unwrap();
        fs::write(top.join("a/two"), "1234567").unwrap();
        fs::write(top.join("a/b/three"), "123").unwrap();
        // Something big outside, linked to from inside: not followed.
        fs::write(dir.path().join("outside"), vec![0u8; 4096]).unwrap();
        std::os::unix::fs::symlink(dir.path().join("outside"), top.join("link")).unwrap();
        let link = fs::symlink_metadata(top.join("link")).unwrap().len();

        assert_eq!(
            of_folder(&top, &Control::default()),
            Outcome::Bytes(15 + link)
        );
        assert_eq!(
            of_folder(&top.join("a/b"), &Control::default()),
            Outcome::Bytes(3)
        );
    }

    #[test]
    fn a_file_with_two_names_is_counted_once() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("first"), "1234567890").unwrap();
        fs::hard_link(dir.path().join("first"), dir.path().join("second")).unwrap();
        assert_eq!(
            of_folder(dir.path(), &Control::default()),
            Outcome::Bytes(10)
        );
    }

    #[test]
    fn what_cannot_or_should_not_be_added_up_says_so() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            of_folder(&dir.path().join("gone"), &Control::default()),
            Outcome::Unreadable
        );
        assert_eq!(
            of_folder(Path::new("/proc"), &Control::default()),
            Outcome::Skipped
        );

        fs::create_dir(dir.path().join("inside")).unwrap();
        let control = Control::default();
        control.cancel();
        assert_eq!(of_folder(dir.path(), &control), Outcome::Stopped);
    }
}
