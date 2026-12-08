//! Renaming many entries at once from a pattern.
//!
//! [`plan`] works out the new names and what is wrong with them without
//! touching the disk; [`apply`] carries a plan out.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use regex::RegexBuilder;

use crate::error::Error;
use crate::ops::{Control, Report};

/// What stands in the way of one rename.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Not a usable file name: empty, `.`, `..` or with a `/` in it.
    Invalid,
    /// Another entry in the plan gets the same name.
    Duplicate,
    /// Something else in the folder already has the name.
    Exists,
}

impl Problem {
    pub fn describe(&self) -> &'static str {
        match self {
            Problem::Invalid => "not a valid name",
            Problem::Duplicate => "same name twice",
            Problem::Exists => "already exists",
        }
    }
}

/// One entry of a bulk rename.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    pub path: PathBuf,
    pub old: String,
    pub new: String,
    pub problem: Option<Problem>,
}

impl Planned {
    pub fn changes(&self) -> bool {
        self.old != self.new
    }
}

/// Splits a name into what a template replaces and the extension that is
/// kept: `photo.jpg` → `photo`, `jpg`. Folders and dot-files have no
/// extension.
fn split(name: &str, is_dir: bool) -> (&str, Option<&str>) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() && !is_dir => {
            (&name[..dot], Some(&name[dot + 1..]))
        }
        _ => (name, None),
    }
}

/// Fills in `{n}`, `{n:03}`, `{name}` and `{ext}`. Anything else in braces
/// is left as it is, and so is a token after a `$`, which belongs to the
/// regex (`${1}`). `escape` protects the inserted text from being read as a
/// regex group reference.
fn expand(template: &str, number: usize, stem: &str, extension: &str, escape: bool) -> String {
    let protect = |text: &str| {
        if escape {
            text.replace('$', "$$")
        } else {
            text.to_string()
        }
    };
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let (before, from_brace) = rest.split_at(open);
        out.push_str(before);
        let Some(close) = from_brace.find('}') else {
            break;
        };
        let token = &from_brace[1..close];
        let filled = if before.ends_with('$') {
            None
        } else {
            match token {
                "n" => Some(number.to_string()),
                "name" => Some(protect(stem)),
                "ext" => Some(protect(extension)),
                _ => token
                    .strip_prefix("n:")
                    .and_then(|width| width.parse::<usize>().ok())
                    .filter(|width| *width <= 20)
                    .map(|width| format!("{number:0width$}")),
            }
        };
        match filled {
            Some(filled) => out.push_str(&filled),
            None => out.push_str(&from_brace[..=close]),
        }
        rest = &from_brace[close + 1..];
        if rest.is_empty() {
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Works out new names for `paths`, in order.
///
/// - With `find` empty, `replace` is a template for the name without its
///   extension, which is kept: `trip-{n:02}` turns `IMG_7.jpg` into
///   `trip-01.jpg`.
/// - Otherwise `find` is a regular expression and every match in the whole
///   name is replaced; `$1` in `replace` is the first group. Lower-case
///   patterns ignore case, as the folder search does.
///
/// `{n}` counts the entries from 1, `{name}` is the old name without
/// extension and `{ext}` the old extension. An empty `replace` with an empty
/// `find` changes nothing.
///
/// The only error is a pattern that is not a valid regular expression.
pub fn plan(paths: &[PathBuf], find: &str, replace: &str) -> Result<Vec<Planned>, String> {
    let pattern = if find.is_empty() {
        None
    } else {
        let ignore_case = !find.chars().any(char::is_uppercase);
        let built = RegexBuilder::new(find)
            .case_insensitive(ignore_case)
            .build()
            .map_err(|error| match error {
                regex::Error::Syntax(text) => {
                    // The last line is the message; the rest draws the pattern.
                    let message = text.lines().last().unwrap_or_default();
                    message.trim_start_matches("error: ").to_string()
                }
                other => other.to_string(),
            })?;
        Some(built)
    };

    let mut planned: Vec<Planned> = paths
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let old = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let (stem, extension) = split(&old, path.is_dir());
            let number = index + 1;
            let new = match &pattern {
                Some(pattern) => {
                    let with = expand(replace, number, stem, extension.unwrap_or(""), true);
                    pattern.replace_all(&old, with.as_str()).into_owned()
                }
                None if replace.is_empty() => old.clone(),
                None => {
                    let stem = expand(replace, number, stem, extension.unwrap_or(""), false);
                    match extension {
                        Some(extension) => format!("{stem}.{extension}"),
                        None => stem,
                    }
                }
            };
            Planned {
                path: path.clone(),
                old,
                new,
                problem: None,
            }
        })
        .collect();

    // Names that will be free once the plan has run.
    let vacated: HashSet<PathBuf> = planned
        .iter()
        .filter(|item| item.changes())
        .map(|item| item.path.clone())
        .collect();
    let mut uses: HashMap<PathBuf, usize> = HashMap::new();
    for item in &planned {
        *uses.entry(destination(item)).or_default() += 1;
    }
    for item in &mut planned {
        let destination = destination(item);
        let invalid = item.new.is_empty()
            || item.new == "."
            || item.new == ".."
            || item.new.contains('/')
            || item.new.contains('\0');
        item.problem = if invalid {
            Some(Problem::Invalid)
        } else if uses[&destination] > 1 {
            Some(Problem::Duplicate)
        } else if item.changes()
            && fs::symlink_metadata(&destination).is_ok()
            && !vacated.contains(&destination)
        {
            Some(Problem::Exists)
        } else {
            None
        };
    }
    Ok(planned)
}

fn destination(item: &Planned) -> PathBuf {
    item.path.parent().unwrap_or(Path::new("/")).join(&item.new)
}

/// Carries out a plan. Entries with a problem, and entries whose name does
/// not change, are left alone. Names can be swapped or shifted along
/// (`a`→`b`, `b`→`a`): one entry is parked under a temporary name to make
/// room. `done` holds the new paths.
pub fn apply(plan: &[Planned], control: &Control) -> Report {
    let mut report = Report::default();
    // (where it is now, where it started, where it goes)
    let mut pending: Vec<(PathBuf, PathBuf, PathBuf)> = plan
        .iter()
        .filter(|item| item.changes() && item.problem.is_none())
        .map(|item| (item.path.clone(), item.path.clone(), destination(item)))
        .collect();
    let exists = |path: &Path| fs::symlink_metadata(path).is_ok();
    let mut parked = 0;

    while !pending.is_empty() {
        if control.is_cancelled() {
            report.cancelled = true;
            break;
        }

        // Anything whose new name is free can go straight there.
        if let Some(index) = pending.iter().position(|(_, _, to)| !exists(to)) {
            let (from, original, to) = pending.remove(index);
            match fs::rename(&from, &to) {
                Ok(()) => {
                    report.moved.push((original, to.clone()));
                    report.done.push(to);
                }
                Err(error) => report.failed.push((original, Error::io(from, error))),
            }
            control.item_done();
            continue;
        }

        // A name held by something that is not moving away is a clash that
        // appeared after the plan was made.
        let blocked = pending
            .iter()
            .position(|(_, _, to)| !pending.iter().any(|(holder, _, _)| holder == to));
        if let Some(index) = blocked {
            let (_, original, to) = pending.remove(index);
            report.failed.push((original, Error::AlreadyExists(to)));
            control.item_done();
            continue;
        }

        // What is left waits on itself in a ring: move one out of the way.
        let (from, original, _) = &pending[0];
        let parent = from.parent().unwrap_or(Path::new("/"));
        let temporary = loop {
            parked += 1;
            let candidate = parent.join(format!(".dhd-rename-{}-{parked}", std::process::id()));
            if !exists(&candidate) {
                break candidate;
            }
        };
        match fs::rename(from, &temporary) {
            Ok(()) => pending[0].0 = temporary,
            Err(error) => {
                let failure = (original.clone(), Error::io(from.clone(), error));
                report.failed.push(failure);
                pending.remove(0);
                control.item_done();
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(names: &[&str]) -> (tempfile::TempDir, Vec<PathBuf>) {
        let dir = tempfile::tempdir().unwrap();
        let paths = names
            .iter()
            .map(|name| {
                let path = dir.path().join(name);
                if let Some(folder) = name.strip_suffix('/') {
                    let path = dir.path().join(folder);
                    fs::create_dir(&path).unwrap();
                    path
                } else {
                    // Each file holds its own first name, to follow it around.
                    fs::write(&path, name).unwrap();
                    path
                }
            })
            .collect();
        (dir, paths)
    }

    fn new_names(planned: &[Planned]) -> Vec<&str> {
        planned.iter().map(|item| item.new.as_str()).collect()
    }

    fn problems(planned: &[Planned]) -> Vec<Option<Problem>> {
        planned.iter().map(|item| item.problem.clone()).collect()
    }

    fn listing(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_template_renames_the_stem_and_keeps_the_extension() {
        let (_dir, paths) = folder(&[
            "IMG_7.jpg",
            "IMG_9.JPG",
            "notes",
            ".hidden",
            "album/",
            "a.tar.gz",
        ]);
        let planned = plan(&paths, "", "trip-{n:02}").unwrap();
        assert_eq!(
            new_names(&planned),
            [
                "trip-01.jpg",
                "trip-02.JPG",
                "trip-03",
                "trip-04",
                "trip-05",
                "trip-06.gz"
            ]
        );
        assert_eq!(problems(&planned), vec![None; 6]);

        let planned = plan(&paths, "", "{n}_{name}_{ext}{unknown}{n:x}").unwrap();
        assert_eq!(planned[0].new, "1_IMG_7_jpg{unknown}{n:x}.jpg");
        assert_eq!(planned[4].new, "5_album_{unknown}{n:x}");

        // Nothing typed yet: nothing changes.
        let planned = plan(&paths, "", "").unwrap();
        assert!(
            planned
                .iter()
                .all(|item| !item.changes() && item.problem.is_none())
        );
    }

    #[test]
    fn a_pattern_replaces_every_match_in_the_whole_name() {
        let (_dir, paths) = folder(&["IMG_0007.jpeg", "img_0009.jpeg", "Readme.md"]);
        assert_eq!(
            new_names(&plan(&paths, "img_", "photo-").unwrap()),
            ["photo-0007.jpeg", "photo-0009.jpeg", "Readme.md"],
            "lower case ignores case"
        );
        assert_eq!(
            new_names(&plan(&paths, "IMG_", "photo-").unwrap()),
            ["photo-0007.jpeg", "img_0009.jpeg", "Readme.md"],
            "a capital makes it exact"
        );
        assert_eq!(
            new_names(&plan(&paths, r"\.jpeg$", ".jpg").unwrap()),
            ["IMG_0007.jpg", "img_0009.jpg", "Readme.md"]
        );
        assert_eq!(
            new_names(&plan(&paths, r"^(\w+?)_0*(\d+)", "${2}-$1-{n}").unwrap()),
            ["7-IMG-1.jpeg", "9-img-2.jpeg", "Readme.md"]
        );
        assert_eq!(
            new_names(&plan(&paths, "e", "").unwrap()),
            ["IMG_0007.jpg", "img_0009.jpg", "Radm.md"],
            "an empty replacement deletes the matches"
        );

        let error = plan(&paths, "(", "x").unwrap_err();
        assert!(error.contains("unclosed group"), "{error}");
        assert!(!error.contains('\n'));
    }

    #[test]
    fn old_names_with_dollar_signs_are_kept_literally() {
        let (_dir, paths) = folder(&["cost$1.txt"]);
        let planned = plan(&paths, "^.*$", "{name}-copy.{ext}").unwrap();
        assert_eq!(planned[0].new, "cost$1-copy.txt");
    }

    #[test]
    fn problems_are_found_before_anything_is_renamed() {
        let (dir, paths) = folder(&["a.txt", "b.txt", "c.txt", "keep.txt"]);
        let chosen = &paths[..3];

        let same = plan(chosen, "", "same").unwrap();
        assert_eq!(problems(&same), vec![Some(Problem::Duplicate); 3]);

        let taken = plan(chosen, "^a", "keep").unwrap();
        assert_eq!(problems(&taken), [Some(Problem::Exists), None, None]);

        let invalid = plan(chosen, "^b.*", "").unwrap();
        assert_eq!(problems(&invalid), [None, Some(Problem::Invalid), None]);
        let slash = plan(chosen, "^c", "x/y").unwrap();
        assert_eq!(slash[2].problem, Some(Problem::Invalid));

        // Taking a name that another entry gives up is fine.
        let shift = plan(chosen, "^a", "b").unwrap();
        assert_eq!(
            problems(&shift),
            [Some(Problem::Duplicate), Some(Problem::Duplicate), None]
        );
        let (_d, two) = folder(&["a", "b"]);
        let swap = plan(&two, "", "{name}").unwrap();
        assert_eq!(problems(&swap), [None, None]);

        // Entries with problems are skipped; the rest go ahead.
        let report = apply(&taken, &Control::new());
        assert!(report.done.is_empty() && report.failed.is_empty());
        assert_eq!(listing(dir.path()), ["a.txt", "b.txt", "c.txt", "keep.txt"]);
    }

    #[test]
    fn names_can_be_swapped_and_shifted() {
        // a→b, b→c, c→a: every new name is held by another entry.
        let (dir, paths) = folder(&["a", "b", "c", "d"]);
        let ring = |old: &str, new: &str| Planned {
            path: dir.path().join(old),
            old: old.into(),
            new: new.into(),
            problem: None,
        };
        let planned = [
            ring("a", "b"),
            ring("b", "c"),
            ring("c", "a"),
            ring("d", "e"),
        ];
        let control = Control::new();
        let report = apply(&planned, &control);
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(report.done.len(), 4);
        assert_eq!(control.items_done(), 4);
        assert_eq!(
            listing(dir.path()),
            ["a", "b", "c", "e"],
            "nothing temporary is left"
        );
        let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(
            (read("a"), read("b"), read("c"), read("e")),
            ("c".into(), "a".into(), "b".into(), "d".into())
        );
        drop(paths);
    }

    #[test]
    fn a_clash_that_appears_later_fails_only_that_entry() {
        let (dir, paths) = folder(&["a.txt", "b.txt"]);
        let planned = plan(&paths, "", "new-{n}").unwrap();
        assert_eq!(problems(&planned), [None, None]);
        fs::write(dir.path().join("new-1.txt"), "in the way").unwrap();

        let report = apply(&planned, &Control::new());
        assert_eq!(report.done, [dir.path().join("new-2.txt")]);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].0, paths[0]);
        assert!(matches!(report.failed[0].1, Error::AlreadyExists(_)));
        assert_eq!(
            fs::read_to_string(dir.path().join("new-1.txt")).unwrap(),
            "in the way",
            "never overwritten"
        );

        let stopped = Control::new();
        stopped.cancel();
        let report = apply(&plan(&paths[..1], "", "z").unwrap(), &stopped);
        assert!(report.cancelled && report.done.is_empty());
    }
}
