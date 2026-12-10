//! What differs between two folders, going by their listings: what each has
//! that the other lacks, and of what both have, which is the newer.
//!
//! Nothing is read but the lists as they are on show, so it is at once and
//! costs nothing, and says as much as a list can: names, kinds, sizes and
//! dates. Two files of one size and date with different insides are taken
//! for the same.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use crate::entry::Entry;

/// How far apart two dates may be and still be the same. FAT keeps them to
/// two seconds, so a file copied to a stick and back is that far out.
pub(crate) const SLACK: Duration = Duration::from_secs(2);

/// What two folders do not have alike.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Differences {
    /// Of the first folder: what the second lacks, has as another kind of
    /// thing, has older, or has at another size with the same date.
    pub first: Vec<PathBuf>,
    /// The same of the second folder.
    pub second: Vec<PathBuf>,
    /// How many names only the first has.
    pub only_first: usize,
    /// How many names only the second has.
    pub only_second: usize,
    /// How many names both have for things that are not alike.
    pub unlike: usize,
}

impl Differences {
    /// Whether the two folders are alike, as far as their lists say.
    pub fn is_none(&self) -> bool {
        self.only_first + self.only_second + self.unlike == 0
    }
}

/// Which of two things of one name stands out.
enum Odd {
    Neither,
    First,
    Second,
    Both,
}

/// Two entries of one name. Folders are alike by having the name: what is
/// in them is not looked at.
fn odd_one(first: &Entry, second: &Entry) -> Odd {
    if first.is_dir != second.is_dir {
        return Odd::Both;
    }
    if first.is_dir {
        return Odd::Neither;
    }
    let apart = match (first.modified, second.modified) {
        (Some(first), Some(second)) => match first.duration_since(second) {
            Ok(ahead) if ahead > SLACK => Some(Odd::First),
            Err(behind) if behind.duration() > SLACK => Some(Odd::Second),
            _ => None,
        },
        _ => None,
    };
    match apart {
        // The newer one is the one to carry across.
        Some(newer) => newer,
        // One date, two sizes: there is no telling which is wanted.
        None if first.size != second.size => Odd::Both,
        None => Odd::Neither,
    }
}

/// Compares two folders' lists by name.
pub fn between(first: &[Entry], second: &[Entry]) -> Differences {
    let mut found = Differences::default();
    let mut others: HashMap<&str, &Entry> = second
        .iter()
        .map(|entry| (entry.name.as_str(), entry))
        .collect();
    for entry in first {
        let Some(other) = others.remove(entry.name.as_str()) else {
            found.only_first += 1;
            found.first.push(entry.path.clone());
            continue;
        };
        let odd = odd_one(entry, other);
        if matches!(odd, Odd::First | Odd::Both) {
            found.first.push(entry.path.clone());
        }
        if matches!(odd, Odd::Second | Odd::Both) {
            found.second.push(other.path.clone());
        }
        if !matches!(odd, Odd::Neither) {
            found.unlike += 1;
        }
    }
    // What is left was in the second alone, in the order it is listed.
    for entry in second {
        if others.contains_key(entry.name.as_str()) {
            found.only_second += 1;
            found.second.push(entry.path.clone());
        }
    }
    found.second.sort();
    found.first.sort();
    found
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::SystemTime;

    use super::*;

    fn entry(folder: &str, name: &str, is_dir: bool, size: u64, at: u64) -> Entry {
        Entry {
            path: Path::new(folder).join(name),
            name: name.to_string(),
            is_dir,
            is_symlink: false,
            link_target: None,
            size,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(at)),
            mode: 0o644,
            hidden: false,
        }
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn what_one_folder_has_and_the_other_has_not_or_has_older_is_found() {
        let first = [
            entry("/a", "same.txt", false, 10, 100),
            entry("/a", "only-here.txt", false, 10, 100),
            entry("/a", "newer-here.txt", false, 10, 500),
            entry("/a", "newer-there.txt", false, 99, 100),
            entry("/a", "other-size.txt", false, 10, 100),
            entry("/a", "folder", true, 4096, 100),
            entry("/a", "kind", true, 4096, 100),
            // A stick keeps dates to two seconds: that far out is the same.
            entry("/a", "rounded.txt", false, 10, 101),
        ];
        let second = [
            entry("/b", "same.txt", false, 10, 100),
            entry("/b", "only-there.txt", false, 10, 100),
            entry("/b", "newer-here.txt", false, 10, 100),
            entry("/b", "newer-there.txt", false, 10, 500),
            entry("/b", "other-size.txt", false, 11, 100),
            // A folder is alike by its name, whatever its date.
            entry("/b", "folder", true, 0, 900),
            entry("/b", "kind", false, 4096, 100),
            entry("/b", "rounded.txt", false, 10, 103),
        ];
        let found = between(&first, &second);
        assert_eq!(
            found.first,
            paths(&[
                "/a/kind",
                "/a/newer-here.txt",
                "/a/only-here.txt",
                "/a/other-size.txt"
            ])
        );
        assert_eq!(
            found.second,
            paths(&[
                "/b/kind",
                "/b/newer-there.txt",
                "/b/only-there.txt",
                "/b/other-size.txt"
            ])
        );
        assert_eq!(
            (found.only_first, found.only_second, found.unlike),
            (1, 1, 4)
        );
        assert!(!found.is_none());

        // The other way about, it is the same with the sides changed.
        let back = between(&second, &first);
        assert_eq!((back.first, back.second), (found.second, found.first));
    }

    #[test]
    fn folders_that_are_alike_have_no_differences() {
        let first = [
            entry("/a", "one", false, 1, 1),
            entry("/a", "two", true, 0, 2),
        ];
        let second = [
            entry("/b", "two", true, 0, 7),
            entry("/b", "one", false, 1, 1),
        ];
        assert!(between(&first, &second).is_none());
        assert!(between(&[], &[]).is_none());

        // A date that is not known says nothing: the sizes decide.
        let mut dateless = entry("/b", "one", false, 1, 1);
        dateless.modified = None;
        assert!(between(&first[..1], &[dateless.clone()]).is_none());
        dateless.size = 2;
        assert_eq!(between(&first[..1], &[dateless]).unlike, 1);
    }
}
