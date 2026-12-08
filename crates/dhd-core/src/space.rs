//! How much room is left on a filesystem.

use std::path::Path;

/// The bytes still free for the user on the filesystem a path is on, or
/// nothing where that cannot be told.
pub fn free(path: &Path) -> Option<u64> {
    let stat = rustix::fs::statvfs(path).ok()?;
    // Filesystems that are not real disks (proc, some network mounts)
    // report no blocks at all.
    if stat.f_blocks == 0 {
        return None;
    }
    Some(stat.f_bavail.saturating_mul(stat.f_frsize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_folder_has_room_and_a_missing_one_is_unknown() {
        let dir = tempfile::tempdir().unwrap();
        assert!(free(dir.path()).is_some());
        assert_eq!(free(&dir.path().join("nowhere")), None);
        assert_eq!(free(Path::new("/proc")), None);
    }
}
