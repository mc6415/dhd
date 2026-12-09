use std::cmp::Ordering;
use std::fs;
use std::path::Path;

use crate::{Entry, Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Name,
    Size,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListOptions {
    pub show_hidden: bool,
    pub sort: SortKey,
    pub reverse: bool,
    pub dirs_first: bool,
}

impl Default for ListOptions {
    fn default() -> Self {
        Self {
            show_hidden: false,
            sort: SortKey::Name,
            reverse: false,
            dirs_first: true,
        }
    }
}

/// Lists a directory. Entries that vanish or cannot be read mid-listing are
/// skipped; failing to read the directory itself is an error.
///
/// A path that leads into an archive lists what the archive holds there:
/// see [`crate::inside`].
pub fn list_dir(path: &Path, options: &ListOptions) -> Result<Vec<Entry>> {
    let read = match fs::read_dir(path) {
        Ok(read) => read,
        Err(error) => {
            return match crate::inside::place(path) {
                Some(place) => crate::inside::list(&place, options),
                None => Err(Error::io(path, error)),
            };
        }
    };

    let mut entries: Vec<Entry> = read
        .filter_map(|item| item.ok())
        .filter_map(|item| Entry::from_path(&item.path()).ok())
        .filter(|entry| options.show_hidden || !entry.hidden)
        .collect();

    sort_entries(&mut entries, options);
    Ok(entries)
}

/// A directory entry reduced to its name and kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub name: String,
    /// True for directories and for symlinks that point at a directory.
    pub is_dir: bool,
}

/// Lists the names in a directory without reading each entry's metadata,
/// which makes it cheap enough for side columns and previews. Names are in
/// natural order, directories first when `options.dirs_first` is set; the
/// size and date sort keys do not apply here.
pub fn list_names(path: &Path, options: &ListOptions) -> Result<Vec<Name>> {
    let read = match fs::read_dir(path) {
        Ok(read) => read,
        Err(error) => {
            return match crate::inside::place(path) {
                Some(place) => crate::inside::names(&place, options),
                None => Err(Error::io(path, error)),
            };
        }
    };

    let mut names: Vec<Name> = read
        .filter_map(|item| item.ok())
        .filter_map(|item| {
            let name = item.file_name().to_string_lossy().into_owned();
            if !options.show_hidden && name.starts_with('.') {
                return None;
            }
            let kind = item.file_type().ok()?;
            let is_dir = if kind.is_symlink() {
                fs::metadata(item.path()).is_ok_and(|meta| meta.is_dir())
            } else {
                kind.is_dir()
            };
            Some(Name { name, is_dir })
        })
        .collect();

    names.sort_by(|a, b| {
        if options.dirs_first && a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir);
        }
        natural_cmp(&a.name, &b.name)
    });
    Ok(names)
}

pub fn sort_entries(entries: &mut [Entry], options: &ListOptions) {
    sort_entries_by(entries, options, |entry| entry.size);
}

/// Sorts as [`sort_entries`] does, with `size_of` saying how big each thing
/// is: so that a folder can be sorted by what it holds, once that is known.
pub fn sort_entries_by(
    entries: &mut [Entry],
    options: &ListOptions,
    size_of: impl Fn(&Entry) -> u64,
) {
    entries.sort_by(|a, b| {
        if options.dirs_first && a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir);
        }
        let by_key = match options.sort {
            SortKey::Name => Ordering::Equal,
            SortKey::Size => size_of(a).cmp(&size_of(b)),
            SortKey::Modified => a.modified.cmp(&b.modified),
        };
        let ordering = by_key.then_with(|| natural_cmp(&a.name, &b.name));
        if options.reverse {
            ordering.reverse()
        } else {
            ordering
        }
    });
}

/// Case-insensitive comparison that orders runs of digits by value, so
/// `file2` sorts before `file10`. Ties fall back to a plain comparison so the
/// order is total.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().peekable();
    let mut right = b.chars().peekable();

    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (dx, dy) = (take(&mut left), take(&mut right));
                let (tx, ty) = (dx.trim_start_matches('0'), dy.trim_start_matches('0'));
                let ordering = tx.len().cmp(&ty.len()).then_with(|| tx.cmp(ty));
                if ordering != Ordering::Equal {
                    return ordering;
                }
            }
            (Some(x), Some(y)) => {
                let ordering = x.to_lowercase().cmp(y.to_lowercase());
                if ordering != Ordering::Equal {
                    return ordering;
                }
                left.next();
                right.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    #[test]
    fn natural_order_compares_numbers_by_value() {
        let mut names = vec!["file10", "file2", "File1", "b", "A"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["A", "b", "File1", "file2", "file10"]);
    }

    #[test]
    fn lists_directories_first_and_hides_dotfiles() {
        let dir = tempfile::tempdir().unwrap();
        File::create(dir.path().join("b.txt")).unwrap();
        File::create(dir.path().join("a.txt")).unwrap();
        File::create(dir.path().join(".hidden")).unwrap();
        fs::create_dir(dir.path().join("zdir")).unwrap();

        let names = |show_hidden| -> Vec<String> {
            let options = ListOptions {
                show_hidden,
                ..ListOptions::default()
            };
            list_dir(dir.path(), &options)
                .unwrap()
                .into_iter()
                .map(|e| e.name)
                .collect()
        };

        assert_eq!(names(false), ["zdir", "a.txt", "b.txt"]);
        assert_eq!(names(true), ["zdir", ".hidden", "a.txt", "b.txt"]);
    }

    #[test]
    fn names_follow_the_same_order_and_see_through_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        File::create(dir.path().join("b.txt")).unwrap();
        File::create(dir.path().join(".hidden")).unwrap();
        fs::create_dir(dir.path().join("zdir")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("zdir"), dir.path().join("alink")).unwrap();

        let names = list_names(dir.path(), &ListOptions::default()).unwrap();
        let shown: Vec<(&str, bool)> = names.iter().map(|n| (n.name.as_str(), n.is_dir)).collect();
        assert_eq!(shown, [("alink", true), ("zdir", true), ("b.txt", false)]);
        assert!(list_names(&dir.path().join("nope"), &ListOptions::default()).is_err());
    }

    #[test]
    fn missing_directory_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(list_dir(&dir.path().join("nope"), &ListOptions::default()).is_err());
    }

    #[test]
    fn broken_symlink_is_listed() {
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(dir.path().join("gone"), dir.path().join("link")).unwrap();
        let entries = list_dir(dir.path(), &ListOptions::default()).unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].is_symlink);
        assert!(!entries[0].is_dir);
    }
}
