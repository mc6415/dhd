//! Recursive listing of a directory tree, for fuzzy file finding.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

use crate::listing::natural_cmp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Path relative to the root that was walked.
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Walk {
    pub entries: Vec<Found>,
    /// The walk stopped at the limit; deeper entries are missing.
    pub truncated: bool,
}

/// Lists everything under `root`, nearest levels first, up to `limit`
/// entries.
///
/// Symlinks are listed but not followed, so a link cycle cannot trap the
/// walk. Directories that cannot be read are skipped. Hidden entries, and
/// everything inside hidden directories, are left out unless `show_hidden`.
pub fn walk(root: &Path, show_hidden: bool, limit: usize) -> Walk {
    let mut found = Walk::default();
    let mut queue: VecDeque<PathBuf> = VecDeque::from([PathBuf::new()]);

    while let Some(relative_dir) = queue.pop_front() {
        let Ok(read) = fs::read_dir(root.join(&relative_dir)) else {
            continue;
        };
        // A name need not be text. It is kept as it is, so that what is
        // found can be opened, and put in order by how it reads.
        let mut children: Vec<(String, std::ffi::OsString, bool)> = read
            .filter_map(|item| item.ok())
            .filter_map(|item| {
                let name = item.file_name();
                let is_dir = item.file_type().ok()?.is_dir();
                let reads = name.to_string_lossy().into_owned();
                (show_hidden || !reads.starts_with('.')).then_some((reads, name, is_dir))
            })
            .collect();
        children.sort_by(|a, b| natural_cmp(&a.0, &b.0));

        for (_, name, is_dir) in children {
            if found.entries.len() >= limit {
                found.truncated = true;
                return found;
            }
            let path = relative_dir.join(name);
            if is_dir {
                queue.push_back(path.clone());
            }
            found.entries.push(Found { path, is_dir });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("src/deep")).unwrap();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join("readme.md"), "").unwrap();
        fs::write(dir.path().join("src/main.rs"), "").unwrap();
        fs::write(dir.path().join("src/deep/leaf.rs"), "").unwrap();
        fs::write(dir.path().join(".git/config"), "").unwrap();
        dir
    }

    fn paths(walk: &Walk) -> Vec<String> {
        walk.entries
            .iter()
            .map(|found| found.path.display().to_string())
            .collect()
    }

    #[test]
    fn lists_nearest_levels_first_and_skips_hidden() {
        let dir = tree();
        let found = walk(dir.path(), false, 1000);
        assert_eq!(
            paths(&found),
            [
                "readme.md",
                "src",
                "src/deep",
                "src/main.rs",
                "src/deep/leaf.rs"
            ]
        );
        assert!(!found.truncated);
        assert!(found.entries[1].is_dir);
        assert!(!found.entries[0].is_dir);
    }

    #[test]
    fn a_name_that_is_not_text_is_found_and_kept_as_it_is() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let dir = tree();
        let odd = OsStr::from_bytes(b"caf\xe9.txt");
        fs::write(dir.path().join("src").join(odd), "").unwrap();
        fs::create_dir(dir.path().join(OsStr::from_bytes(b"\xff-old"))).unwrap();

        let found = walk(dir.path(), false, 1000);
        let file = Path::new("src").join(odd);
        assert!(found.entries.iter().any(|found| found.path == file));
        assert!(
            found
                .entries
                .iter()
                .any(|found| found.is_dir && found.path.as_os_str().as_bytes() == b"\xff-old")
        );
        // What was found is there under the name it was found by.
        assert!(dir.path().join(&file).is_file());
    }

    #[test]
    fn hidden_entries_appear_on_request() {
        let dir = tree();
        let found = paths(&walk(dir.path(), true, 1000));
        assert!(found.contains(&".git".to_string()));
        assert!(found.contains(&".git/config".to_string()));
    }

    #[test]
    fn stops_at_the_limit() {
        let dir = tree();
        let found = walk(dir.path(), false, 2);
        assert_eq!(paths(&found), ["readme.md", "src"]);
        assert!(found.truncated);
    }

    #[test]
    fn does_not_follow_symlinked_directories() {
        let dir = tree();
        std::os::unix::fs::symlink(dir.path(), dir.path().join("loop")).unwrap();
        let found = walk(dir.path(), false, 1000);
        assert!(paths(&found).contains(&"loop".to_string()));
        assert!(!paths(&found).iter().any(|p| p.starts_with("loop/")));
    }

    #[test]
    fn unreadable_root_gives_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            walk(&dir.path().join("missing"), false, 10),
            Walk::default()
        );
    }
}
