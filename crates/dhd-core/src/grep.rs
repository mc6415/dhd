//! Searching inside the files of a directory tree for a piece of text.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

use crate::listing::natural_cmp;
use crate::ops::Control;

/// Files larger than this are not looked into: they are seldom text, and
/// reading them would make the search slow.
pub const LARGEST_FILE: u64 = 4 * 1024 * 1024;
/// How many lines of one file are reported; a file that has the text on
/// every line would crowd out the rest.
pub const PER_FILE: usize = 20;
/// How much of a line is kept.
const LINE_WIDTH: usize = 200;

/// A line that has the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// The file, relative to the root that was searched.
    pub path: PathBuf,
    /// The line's number, from one.
    pub line: usize,
    /// The line, without the space round it, cut short if long.
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hits {
    pub hits: Vec<Hit>,
    /// How many files were looked into.
    pub files: usize,
    /// The search stopped early: at the limit, or because it was told to.
    pub truncated: bool,
}

/// Finds the lines under `root` that have `query` in them, nearest folders
/// first, up to `limit` lines.
///
/// Capitals in the query make it exact; without any, case is ignored.
/// Links are not followed. Files that are not text (they have a zero byte
/// near the start), files over [`LARGEST_FILE`] and what cannot be read are
/// passed over, as are hidden files and folders unless `show_hidden`.
pub fn search(
    root: &Path,
    query: &str,
    show_hidden: bool,
    limit: usize,
    control: &Control,
) -> Hits {
    let mut found = Hits::default();
    if query.is_empty() {
        return found;
    }
    let exact = query.chars().any(char::is_uppercase);
    let wanted = if exact {
        query.to_string()
    } else {
        query.to_lowercase()
    };
    let mut queue: VecDeque<PathBuf> = VecDeque::from([PathBuf::new()]);

    while let Some(relative_dir) = queue.pop_front() {
        let Ok(read) = fs::read_dir(root.join(&relative_dir)) else {
            continue;
        };
        // A name need not be text: it is kept as it is, and put in order
        // by how it reads.
        let mut children: Vec<(String, std::ffi::OsString, fs::FileType)> = read
            .filter_map(|item| item.ok())
            .filter_map(|item| {
                let name = item.file_name();
                let kind = item.file_type().ok()?;
                let reads = name.to_string_lossy().into_owned();
                (show_hidden || !reads.starts_with('.')).then_some((reads, name, kind))
            })
            .collect();
        children.sort_by(|a, b| natural_cmp(&a.0, &b.0));

        for (_, name, kind) in children {
            if control.is_cancelled() {
                found.truncated = true;
                return found;
            }
            let path = relative_dir.join(name);
            if kind.is_dir() {
                queue.push_back(path);
            } else if kind.is_file() {
                found.files += 1;
                lines_of(root, &path, &wanted, exact, &mut found.hits);
                if found.hits.len() >= limit {
                    found.hits.truncate(limit);
                    found.truncated = true;
                    return found;
                }
            }
        }
    }
    found
}

/// Adds the lines of one file that have the text.
fn lines_of(root: &Path, path: &Path, wanted: &str, exact: bool, hits: &mut Vec<Hit>) {
    let full = root.join(path);
    if fs::metadata(&full).map_or(true, |meta| meta.len() > LARGEST_FILE) {
        return;
    }
    let Ok(bytes) = fs::read(&full) else {
        return;
    };
    if bytes.iter().take(8000).any(|byte| *byte == 0) {
        return;
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut in_this_file = 0;
    for (number, line) in text.lines().enumerate() {
        let has_it = if exact {
            line.contains(wanted)
        } else {
            line.to_lowercase().contains(wanted)
        };
        if !has_it {
            continue;
        }
        let shown = line.trim();
        hits.push(Hit {
            path: path.to_path_buf(),
            line: number + 1,
            text: match shown.char_indices().nth(LINE_WIDTH) {
                Some((end, _)) => format!("{}…", &shown[..end]),
                None => shown.to_string(),
            },
        });
        in_this_file += 1;
        if in_this_file == PER_FILE {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("src/deep")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join("readme.md"), "# Gate\n\nDial the gate home.\n").unwrap();
        fs::write(
            root.join("src/main.rs"),
            "fn main() {\n    dial(Gate::Home);\n}\n",
        )
        .unwrap();
        fs::write(root.join("src/deep/leaf.rs"), "// nothing here\n").unwrap();
        fs::write(root.join(".git/config"), "gate = hidden\n").unwrap();
        fs::write(root.join("picture.bin"), b"gate\0\x01\x02gate").unwrap();
        dir
    }

    fn found(hits: &Hits) -> Vec<(String, usize)> {
        hits.hits
            .iter()
            .map(|hit| (hit.path.to_string_lossy().into_owned(), hit.line))
            .collect()
    }

    #[test]
    fn lines_with_the_text_are_found_nearest_first() {
        let dir = tree();
        let hits = search(dir.path(), "gate", false, 100, &Control::new());
        assert_eq!(
            found(&hits),
            [
                ("readme.md".to_string(), 1),
                ("readme.md".to_string(), 3),
                ("src/main.rs".to_string(), 2)
            ]
        );
        assert_eq!(hits.hits[2].text, "dial(Gate::Home);");
        // The file that is not text was passed over; the hidden one not
        // looked at.
        assert_eq!((hits.files, hits.truncated), (4, false));
    }

    #[test]
    fn a_file_whose_name_is_not_text_is_searched_too() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(OsStr::from_bytes(b"\xff-old"));
        fs::create_dir(&folder).unwrap();
        let odd = OsStr::from_bytes(b"caf\xe9.txt");
        fs::write(folder.join(odd), "a gate here\n").unwrap();

        let hits = search(dir.path(), "gate", false, 100, &Control::new());
        assert_eq!(hits.hits.len(), 1);
        assert_eq!(hits.hits[0].line, 1);
        // Under the name it has, byte for byte, so that it can be opened.
        assert!(dir.path().join(&hits.hits[0].path).is_file());
    }

    #[test]
    fn capitals_make_it_exact_and_hidden_files_are_asked_for() {
        let dir = tree();
        let exact = search(dir.path(), "Gate", false, 100, &Control::new());
        assert_eq!(
            found(&exact),
            [("readme.md".to_string(), 1), ("src/main.rs".to_string(), 2)]
        );
        let hidden = search(dir.path(), "hidden", true, 100, &Control::new());
        assert_eq!(found(&hidden), [(".git/config".to_string(), 1)]);
        assert!(
            search(dir.path(), "", true, 100, &Control::new())
                .hits
                .is_empty()
        );
        assert!(
            search(dir.path(), "no such text", true, 100, &Control::new())
                .hits
                .is_empty()
        );
    }

    #[test]
    fn it_stops_at_the_limit_at_one_file_s_share_and_when_told() {
        let dir = tempfile::tempdir().unwrap();
        let many: String = (0..50).map(|n| format!("line {n} has it\n")).collect();
        fs::write(dir.path().join("a.txt"), &many).unwrap();
        fs::write(dir.path().join("b.txt"), &many).unwrap();
        fs::write(
            dir.path().join("long.txt"),
            format!("it {}\n", "x".repeat(500)),
        )
        .unwrap();

        let all = search(dir.path(), "it", false, 1000, &Control::new());
        assert_eq!(all.hits.len(), 2 * PER_FILE + 1);
        assert!(!all.truncated);
        assert_eq!(
            all.hits.last().unwrap().text.chars().count(),
            LINE_WIDTH + 1
        );

        let some = search(dir.path(), "it", false, 25, &Control::new());
        assert_eq!((some.hits.len(), some.truncated), (25, true));

        let stopped = Control::new();
        stopped.cancel();
        let none = search(dir.path(), "it", false, 1000, &stopped);
        assert!(none.hits.is_empty() && none.truncated);
    }
}
