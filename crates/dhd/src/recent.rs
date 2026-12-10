//! The files opened lately: those the desktop's applications say they have
//! opened (`recently-used.xbel`, which GTK and KDE programs both write),
//! and those opened from here, which not every program notes.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// How many files opened from here are remembered.
const KEPT: usize = 200;

/// A file, and when it was last opened, in seconds since 1970.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub path: PathBuf,
    pub when: i64,
}

/// One attribute of a tag: `name="value"`, with the value as it is written.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    loop {
        let at = rest.find(name)?;
        let before = rest[..at].chars().next_back();
        let after = &rest[at + name.len()..];
        // The whole name, not the end of a longer one.
        if before.is_none_or(char::is_whitespace)
            && let Some(value) = after.trim_start().strip_prefix('=')
        {
            let value = value.trim_start();
            let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let value = &value[1..];
            return value.find(quote).map(|end| &value[..end]);
        }
        rest = after;
    }
}

/// `&amp;` and the like, as XML writes what it may not write plainly.
fn plain(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The path a `file://` address is of. Any other kind of address is of no
/// file here.
fn path_of(address: &str) -> Option<PathBuf> {
    let rest = address.strip_prefix("file://")?;
    // A host may be named before the path: only this machine's files.
    let path = &rest[rest.find('/')?..];
    if !matches!(&rest[..rest.len() - path.len()], "" | "localhost") {
        return None;
    }
    let mut bytes = Vec::with_capacity(path.len());
    let mut left = path.bytes();
    while let Some(byte) = left.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let pair = [left.next()?, left.next()?];
        let pair = std::str::from_utf8(&pair).ok()?;
        bytes.push(u8::from_str_radix(pair, 16).ok()?);
    }
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

/// What the desktop's list of recent files holds, in the order it is
/// written. An entry that cannot be made out is passed over.
pub fn from_desktop(text: &str) -> Vec<Seen> {
    let mut seen = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("<bookmark") {
        rest = &rest[at + "<bookmark".len()..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        rest = &rest[end..];
        // `<bookmark:applications>` and its kin are not entries.
        if !tag.starts_with(char::is_whitespace) {
            continue;
        }
        let Some(path) = attribute(tag, "href").and_then(|href| path_of(&plain(href))) else {
            continue;
        };
        // When it was last opened, or failing that changed, or added.
        let when = ["visited", "modified", "added"]
            .iter()
            .filter_map(|name| attribute(tag, name))
            .find_map(|time| chrono::DateTime::parse_from_rfc3339(time).ok())
            .map_or(0, |time| time.timestamp());
        seen.push(Seen { path, when });
    }
    seen
}

/// The files opened from here, as noted in `file`: a line each, the time
/// and then the path.
pub fn own(file: &Path) -> Vec<Seen> {
    let Ok(text) = fs::read(file) else {
        return Vec::new();
    };
    text.split(|byte| *byte == b'\n')
        .filter_map(|line| {
            let tab = line.iter().position(|byte| *byte == b'\t')?;
            let when = std::str::from_utf8(&line[..tab]).ok()?.parse().ok()?;
            let path = &line[tab + 1..];
            (!path.is_empty()).then(|| Seen {
                path: PathBuf::from(OsString::from_vec(path.to_vec())),
                when,
            })
        })
        .collect()
}

/// Notes in `file` that this was opened now, ahead of what was opened
/// before, and forgets the oldest past a couple of hundred.
pub fn note(file: &Path, path: &Path, now: i64) -> std::io::Result<()> {
    // A name with a new line in it would not come back as it went.
    if path.as_os_str().as_bytes().contains(&b'\n') {
        return Ok(());
    }
    let mut seen = own(file);
    seen.retain(|before| before.path != path);
    seen.insert(
        0,
        Seen {
            path: path.to_path_buf(),
            when: now,
        },
    );
    seen.truncate(KEPT);
    write(file, &seen)
}

/// Writes a list as [`own`] reads one.
fn write(file: &Path, seen: &[Seen]) -> std::io::Result<()> {
    let mut text = Vec::new();
    for one in seen {
        text.extend_from_slice(one.when.to_string().as_bytes());
        text.push(b'\t');
        text.extend_from_slice(one.path.as_os_str().as_bytes());
        text.push(b'\n');
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(file, text)
}

/// How many files asked to be forgotten are kept note of. One that drops
/// off the end comes back only if the desktop still lists it, which by
/// then it seldom does.
const FORGOTTEN: usize = 1000;

/// Notes in `file` that these are to be left out of the files opened
/// lately, as of now. The desktop's own list is not written to: it is the
/// other programs', and they go on showing what they showed. One that is
/// opened again after this is listed again.
pub fn forget(file: &Path, paths: &[PathBuf], now: i64) -> std::io::Result<()> {
    let mut noted = own(file);
    noted.retain(|before| !paths.contains(&before.path));
    let whole = |path: &&PathBuf| !path.as_os_str().as_bytes().contains(&b'\n');
    for path in paths.iter().filter(whole) {
        noted.insert(
            0,
            Seen {
                path: path.clone(),
                when: now,
            },
        );
    }
    noted.truncate(FORGOTTEN);
    write(file, &noted)
}

/// Takes back what [`forget`] noted of this file, which has been opened
/// again from here.
pub fn recall(file: &Path, path: &Path) -> std::io::Result<()> {
    let mut noted = own(file);
    let before = noted.len();
    noted.retain(|one| one.path != path);
    if noted.len() == before {
        return Ok(());
    }
    write(file, &noted)
}

/// The files opened lately, from the desktop's list and from the list of
/// those opened from here, newest first, without what was asked to be
/// forgotten since it was last opened and without what is gone.
pub fn read(
    desktop: Option<&Path>,
    own_file: Option<&Path>,
    forgotten: Option<&Path>,
    most: usize,
) -> Vec<Seen> {
    let desktop = desktop
        .and_then(|file| fs::read_to_string(file).ok())
        .map(|text| from_desktop(&text))
        .unwrap_or_default();
    let here = own_file.map(own).unwrap_or_default();
    let forgotten: HashMap<PathBuf, i64> = forgotten
        .map(own)
        .unwrap_or_default()
        .into_iter()
        .map(|one| (one.path, one.when))
        .collect();
    let mut all = newest(vec![here, desktop], usize::MAX, |path| {
        path.symlink_metadata().is_ok()
    });
    all.retain(|one| forgotten.get(&one.path).is_none_or(|at| one.when > *at));
    all.truncate(most);
    all
}

/// Several lists as one: newest first, each file once, by when it was last
/// opened in any of them, and only what `there` says is still to be found.
pub fn newest(lists: Vec<Vec<Seen>>, most: usize, there: impl Fn(&Path) -> bool) -> Vec<Seen> {
    let mut all: Vec<Seen> = lists.into_iter().flatten().collect();
    // The newest first; of two opened at once, in the order of their names.
    all.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| a.path.cmp(&b.path)));
    let mut had = HashSet::new();
    all.retain(|one| had.insert(one.path.clone()));
    all.into_iter()
        .filter(|one| there(&one.path))
        .take(most)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0"
      xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks"
      xmlns:mime="http://www.freedesktop.org/standards/shared-mime-info">
  <bookmark href="file:///home/jens/notes%20on%20gates.txt" added="2026-12-01T09:00:00Z" modified="2026-12-09T21:10:11.123456Z" visited="2026-12-09T21:10:12Z">
    <info>
      <metadata owner="http://freedesktop.org">
        <mime:mime-type type="text/plain"/>
        <bookmark:applications>
          <bookmark:application name="kate" exec="&apos;kate %u&apos;" modified="2026-12-09T21:10:11Z" count="3"/>
        </bookmark:applications>
      </metadata>
    </info>
  </bookmark>
  <bookmark visited='2026-12-08T08:00:00+01:00' href='file://localhost/home/jens/R&amp;D/caf%C3%A9.pdf'/>
  <bookmark href="file:///home/jens/old.txt" added="2026-11-01T00:00:00Z"/>
  <bookmark href="smb://server/share/report.odt" modified="2026-12-09T23:00:00Z"/>
  <bookmark href="file://elsewhere/home/jens/theirs.txt" modified="2026-12-09T23:00:00Z"/>
  <bookmark href="file:///home/jens/undated.txt"/>
  <bookmark href="file:///home/jens/bad%zz.txt" modified="2026-12-09T23:00:00Z"/>
  <bookmark href="file:///home/jens/cut-off.txt" modified="2026-12-0
"#;

    fn seen(path: &str, when: i64) -> Seen {
        Seen {
            path: PathBuf::from(path),
            when,
        }
    }

    #[test]
    fn the_desktop_s_list_is_read_for_the_files_of_this_machine() {
        assert_eq!(
            from_desktop(DESKTOP),
            [
                // When it was opened, not when it was changed or added.
                seen("/home/jens/notes on gates.txt", 1796850612),
                // Seven in the morning, by the clock the others are told by.
                seen("/home/jens/R&D/café.pdf", 1796713200),
                seen("/home/jens/old.txt", 1793491200),
                // No date is the oldest there is.
                seen("/home/jens/undated.txt", 0),
            ]
        );
        assert!(from_desktop("").is_empty());
        assert!(from_desktop("not a list at all <bookmark").is_empty());
    }

    #[test]
    fn what_was_opened_from_here_is_noted_newest_first_and_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state/recent-files");
        assert!(own(&file).is_empty());

        note(&file, Path::new("/a/one.txt"), 100).unwrap();
        note(&file, Path::new("/a/two words.txt"), 200).unwrap();
        // Not text, and kept as it is all the same.
        let odd = PathBuf::from(OsString::from_vec(b"/a/od\xffd".to_vec()));
        note(&file, &odd, 300).unwrap();
        note(&file, Path::new("/a/one.txt"), 400).unwrap();
        // One that would not come back whole is not noted.
        note(&file, Path::new("/a/two\nlines"), 500).unwrap();
        assert_eq!(
            own(&file),
            [
                seen("/a/one.txt", 400),
                Seen {
                    path: odd,
                    when: 300
                },
                seen("/a/two words.txt", 200),
            ]
        );

        // No more than a couple of hundred are kept: the oldest go.
        for n in 0..KEPT as i64 + 20 {
            note(&file, Path::new(&format!("/b/{n}")), 1000 + n).unwrap();
        }
        let kept = own(&file);
        assert_eq!(kept.len(), KEPT);
        assert_eq!(
            kept[0],
            seen(&format!("/b/{}", KEPT + 19), 1000 + KEPT as i64 + 19)
        );
        assert!(!kept.contains(&seen("/a/one.txt", 400)));
    }

    #[test]
    fn what_is_forgotten_is_left_out_until_it_is_opened_again() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        for name in ["a.txt", "b.txt", "c.txt"] {
            fs::write(at(name), name).unwrap();
        }
        let (desktop, here, forgotten) = (at("desktop.xbel"), at("recent-files"), at("forgotten"));
        fs::write(
            &desktop,
            format!(
                r#"<xbel><bookmark href="file://{}" visited="1970-01-01T00:01:40Z"/></xbel>"#,
                at("a.txt").display()
            ),
        )
        .unwrap();
        note(&here, &at("b.txt"), 200).unwrap();
        note(&here, &at("c.txt"), 300).unwrap();
        note(&here, &at("gone.txt"), 400).unwrap();
        let listed = || -> Vec<PathBuf> {
            let all = read(Some(&desktop), Some(&here), Some(&forgotten), 10);
            all.into_iter().map(|one| one.path).collect()
        };
        assert_eq!(listed(), [at("c.txt"), at("b.txt"), at("a.txt")]);

        // One of the desktop's and one of ours are forgotten. Neither list
        // is changed: they are only left out.
        forget(&forgotten, &[at("a.txt"), at("c.txt")], 500).unwrap();
        assert_eq!(listed(), [at("b.txt")]);
        assert!(fs::read_to_string(&desktop).unwrap().contains("a.txt"));
        assert_eq!(own(&here).len(), 3);

        // Opened again since, by another program or from here, it is back.
        note(&here, &at("c.txt"), 600).unwrap();
        assert_eq!(listed(), [at("c.txt"), at("b.txt")]);
        // Opened from here in the very second it was forgotten, too.
        forget(&forgotten, &[at("b.txt")], 700).unwrap();
        note(&here, &at("b.txt"), 700).unwrap();
        assert_eq!(listed(), [at("c.txt")]);
        recall(&forgotten, &at("b.txt")).unwrap();
        assert_eq!(listed(), [at("b.txt"), at("c.txt")]);
        // Nothing to take back is nothing done.
        recall(&forgotten, &at("never.txt")).unwrap();
        recall(&at("no-such-file"), &at("b.txt")).unwrap();
        assert!(!at("no-such-file").exists());

        // Only so many, and with no list of what is forgotten, all.
        assert_eq!(read(Some(&desktop), Some(&here), None, 2).len(), 2);
        assert_eq!(read(None, None, None, 10), []);
    }

    #[test]
    fn the_lists_are_put_together_newest_first() {
        let desktop = vec![seen("/a", 50), seen("/b", 300), seen("/gone", 999)];
        let here = vec![seen("/c", 200), seen("/a", 400), seen("/d", 200)];
        let all = newest(vec![desktop.clone(), here.clone()], 10, |path| {
            path != Path::new("/gone")
        });
        assert_eq!(
            all,
            [
                seen("/a", 400),
                seen("/b", 300),
                seen("/c", 200),
                seen("/d", 200)
            ]
        );
        // So many and no more, counting only what is still there.
        let two = newest(vec![desktop, here], 2, |path| path != Path::new("/a"));
        assert_eq!(two, [seen("/gone", 999), seen("/b", 300)]);
    }
}
