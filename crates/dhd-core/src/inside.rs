//! Looking inside an archive as if it were a folder.
//!
//! A path that goes on past an archive, `~/pack.zip/docs/a.txt`, names
//! something in it. Listing such a path lists what the archive holds there,
//! so everything that works with paths (going up, history, tabs) works
//! inside an archive too. Nothing here changes an archive: things can be
//! looked at and copied out.
//!
//! `bsdtar` reads the archive. It is asked to rewrite it as an `mtree`
//! listing, which is a line a member with its size, date and kind: made to
//! be read by programs, where the listing made for people is not.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::archive;
use crate::listing::{ListOptions, Name, natural_cmp, sort_entries};
use crate::ops::{self, Clash, Control, Report, unique_destination};
use crate::undo::Bin;
use crate::{Entry, Error, Result};

/// Somewhere inside an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The archive, a file on disk.
    pub archive: PathBuf,
    /// The path within it; empty for the top of the archive.
    pub inner: PathBuf,
}

/// Where a path leads inside an archive, if it does: the path is an archive
/// itself, or goes on past one. A folder, or a file that is not an archive,
/// is not such a place.
pub fn place(path: &Path) -> Option<Place> {
    let mut at = path;
    loop {
        match fs::metadata(at) {
            Ok(meta) if meta.is_file() => {
                let name = at.file_name()?.to_string_lossy();
                let inner = path.strip_prefix(at).ok()?.to_path_buf();
                return archive::is_archive(&name).then(|| Place {
                    archive: at.to_path_buf(),
                    inner,
                });
            }
            // A folder, or something else that is no archive.
            Ok(_) => return None,
            // Not there: perhaps what it is in is an archive.
            Err(_) => at = at.parent()?,
        }
    }
}

/// One thing an archive holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// Where it is in the archive, without a leading `./`.
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub mode: u32,
    /// Where it points, if it is a link.
    pub link: Option<PathBuf>,
}

/// Everything an archive holds, with the folders that are only implied by
/// the paths of what is in them.
#[derive(Debug, Default)]
pub struct Index {
    members: Vec<Member>,
    /// For each folder, the top being the empty path: what is in it.
    children: HashMap<PathBuf, Vec<usize>>,
    at: HashMap<PathBuf, usize>,
}

impl Index {
    fn add(&mut self, member: Member) {
        // A later member of the same name stands in for an earlier one, as
        // it would on unpacking.
        if let Some(&known) = self.at.get(&member.path) {
            self.members[known] = member;
            return;
        }
        // The folders it is in, where the archive does not list them.
        if let Some(parent) = member.path.parent()
            && !parent.as_os_str().is_empty()
            && !self.at.contains_key(parent)
        {
            self.add(Member {
                path: parent.to_path_buf(),
                is_dir: true,
                size: 0,
                modified: None,
                mode: 0o755,
                link: None,
            });
        }
        let index = self.members.len();
        let parent = member.path.parent().unwrap_or(Path::new("")).to_path_buf();
        self.children.entry(parent).or_default().push(index);
        self.at.insert(member.path.clone(), index);
        self.members.push(member);
    }

    /// The member at a path within the archive.
    pub fn member(&self, inner: &Path) -> Option<&Member> {
        self.at.get(inner).map(|&index| &self.members[index])
    }

    /// What is in a folder of the archive; `None` if there is no such folder.
    pub fn inside(&self, inner: &Path) -> Option<Vec<&Member>> {
        let is_top = inner.as_os_str().is_empty();
        if !is_top && !self.member(inner).is_some_and(|member| member.is_dir) {
            return None;
        }
        Some(
            self.children
                .get(inner)
                .map(|children| children.iter().map(|&index| &self.members[index]).collect())
                .unwrap_or_default(),
        )
    }
}

/// Turns the name `mtree` gives into the bytes it stands for: `\040` is a
/// space, and so on for whatever is not plain.
fn unescape(word: &str) -> OsString {
    let bytes = word.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let digits = bytes.get(at + 1..at + 4);
        match (bytes[at], digits) {
            (b'\\', Some(digits)) if digits.iter().all(|d| (b'0'..=b'7').contains(d)) => {
                let value = digits
                    .iter()
                    .fold(0u32, |value, d| value * 8 + u32::from(d - b'0'));
                out.push(value as u8);
                at += 4;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    OsString::from_vec(out)
}

/// A member's path made safe to join to a folder: no `./`, no `/` at the
/// front, and nothing at all for one that climbs out with `..`.
fn tidy(path: &Path) -> Option<PathBuf> {
    let mut tidy = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => tidy.push(name),
            Component::CurDir | Component::RootDir => {}
            Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    (!tidy.as_os_str().is_empty()).then_some(tidy)
}

/// Reads an `mtree` listing.
fn parse(listing: &str) -> Index {
    let mut index = Index::default();
    // Values given once for the lines that follow.
    let mut usual: HashMap<String, String> = HashMap::new();
    // A line may go on over the next, behind a backslash.
    let joined = listing.replace("\\\n", " ");
    for line in joined.lines() {
        let mut words = line.split_ascii_whitespace();
        let Some(first) = words.next() else {
            continue;
        };
        let keys = |words: std::str::SplitAsciiWhitespace<'_>| {
            words
                .filter_map(|word| word.split_once('='))
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect::<Vec<_>>()
        };
        if first.starts_with('#') {
            continue;
        }
        if first == "/set" {
            usual.extend(keys(words));
            continue;
        }
        if first == "/unset" {
            for key in words {
                usual.remove(key);
            }
            continue;
        }
        let Some(path) = tidy(Path::new(&unescape(first))) else {
            continue;
        };
        let mut given = usual.clone();
        given.extend(keys(words));
        let kind = given.get("type").map(String::as_str).unwrap_or("file");
        index.add(Member {
            path,
            is_dir: kind == "dir",
            size: given
                .get("size")
                .and_then(|size| size.parse().ok())
                .unwrap_or(0),
            modified: given
                .get("time")
                .and_then(|time| time.parse::<f64>().ok())
                .filter(|seconds| *seconds > 0.0)
                .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
                .map(|since| SystemTime::UNIX_EPOCH + since),
            mode: given
                .get("mode")
                .and_then(|mode| u32::from_str_radix(mode, 8).ok())
                .unwrap_or(0o644),
            link: (kind == "link")
                .then(|| given.get("link").map(|to| PathBuf::from(unescape(to))))
                .flatten(),
        });
    }
    index
}

/// The longest an archive is read for before giving up on listing it.
const LISTING_TIME: Duration = Duration::from_secs(60);
/// The most a listing may come to.
const LISTING_BYTES: u64 = 256 * 1024 * 1024;

/// Asks `bsdtar` for an archive's listing.
fn read_listing(archive: &Path) -> Result<String> {
    let mut child = Command::new("bsdtar")
        .arg("-cf")
        .arg("-")
        .arg("--format=mtree")
        .arg("--options=mtree:!all,size,time,type,mode,link")
        // The archive as the source of what to write, not a file to pack.
        .arg(format!("@{}", archive.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => {
                Error::Tool("Install bsdtar (libarchive) to look inside archives".into())
            }
            _ => Error::Tool(format!("bsdtar: {error}")),
        })?;
    let mut output = child.stdout.take().expect("stdout is piped");
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = output.by_ref().take(LISTING_BYTES).read_to_end(&mut text);
        text
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() > LISTING_TIME => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Tool(
                    "The archive took too long to read: unpack it to look inside".into(),
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(error) => return Err(Error::Tool(format!("bsdtar: {error}"))),
        }
    };
    let text = reader.join().unwrap_or_default();
    // An archive that is damaged part way still lists what came before.
    if !status.success() && text.len() <= "#mtree\n".len() {
        return Err(Error::Tool("Could not read the archive".into()));
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
}

type Kept = (PathBuf, Option<SystemTime>, u64, Arc<Index>);

/// The last few archives looked into, so that going from folder to folder
/// in one reads it once.
static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
const KEEP: usize = 4;

/// What an archive holds. Read once and kept while the archive is as it was.
pub fn index(archive: &Path) -> Result<Arc<Index>> {
    let meta = fs::metadata(archive).map_err(|error| Error::io(archive, error))?;
    let (modified, size) = (meta.modified().ok(), meta.len());
    if let Ok(kept) = KEPT.lock()
        && let Some((.., index)) = kept
            .iter()
            .find(|(path, at, len, _)| path == archive && *at == modified && *len == size)
    {
        return Ok(index.clone());
    }
    let index = Arc::new(parse(&read_listing(archive)?));
    if let Ok(mut kept) = KEPT.lock() {
        kept.retain(|(path, ..)| path != archive);
        if kept.len() == KEEP {
            kept.remove(0);
        }
        kept.push((archive.to_path_buf(), modified, size, index.clone()));
    }
    Ok(index)
}

fn missing(place: &Place) -> Error {
    Error::Tool(format!(
        "There is no folder {} in {}",
        place.inner.display(),
        place.archive.display()
    ))
}

/// Lists a folder inside an archive, as [`crate::listing::list_dir`] lists
/// one on disk.
pub fn list(place: &Place, options: &ListOptions) -> Result<Vec<Entry>> {
    let index = index(&place.archive)?;
    let members = index.inside(&place.inner).ok_or_else(|| missing(place))?;
    let mut entries: Vec<Entry> = members
        .into_iter()
        .filter_map(|member| {
            let name = member.path.file_name()?.to_string_lossy().into_owned();
            let hidden = name.starts_with('.');
            Some(Entry {
                path: place.archive.join(&member.path),
                name,
                is_dir: member.is_dir,
                is_symlink: member.link.is_some(),
                link_target: member.link.clone(),
                size: member.size,
                modified: member.modified,
                mode: member.mode,
                hidden,
            })
        })
        .filter(|entry| options.show_hidden || !entry.hidden)
        .collect();
    sort_entries(&mut entries, options);
    Ok(entries)
}

/// The names in a folder inside an archive, as
/// [`crate::listing::list_names`] gives those of one on disk.
pub fn names(place: &Place, options: &ListOptions) -> Result<Vec<Name>> {
    let index = index(&place.archive)?;
    let members = index.inside(&place.inner).ok_or_else(|| missing(place))?;
    let mut names: Vec<Name> = members
        .into_iter()
        .filter_map(|member| {
            Some(Name {
                name: member.path.file_name()?.to_string_lossy().into_owned(),
                is_dir: member.is_dir,
            })
        })
        .filter(|name| options.show_hidden || !name.name.starts_with('.'))
        .collect();
    names.sort_by(|a, b| {
        if options.dirs_first && a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir);
        }
        natural_cmp(&a.name, &b.name)
    });
    Ok(names)
}

/// A member's path as `bsdtar` wants it named: it reads names as patterns,
/// so what would stand for something else is marked as itself.
fn as_pattern(inner: &Path) -> OsString {
    let mut pattern = Vec::new();
    for &byte in inner.as_os_str().as_bytes() {
        if matches!(byte, b'\\' | b'*' | b'?' | b'[') {
            pattern.push(b'\\');
        }
        pattern.push(byte);
    }
    OsString::from_vec(pattern)
}

/// Unpacks the named things, and whatever is in them, into `folder`, each
/// at the path it has in the archive.
fn unpack(archive: &Path, inner: &[PathBuf], folder: &Path, control: &Control) -> Result<()> {
    let mut command = Command::new("bsdtar");
    command
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(folder)
        .arg("--");
    command.args(inner.iter().map(|inner| as_pattern(inner)));
    archive::run(command, control, None)
}

/// Copies things out of an archive into `dest_dir`, as a paste of files
/// copies them. They are unpacked beside where they are going and then
/// moved in, so that a name that is taken is dealt with as `clash` says.
/// `made` holds what was not there before.
pub fn copy_out(
    sources: &[PathBuf],
    dest_dir: &Path,
    clash: Clash,
    bin: &dyn Bin,
    control: &Control,
) -> Report {
    let failed = |error: Error| {
        let mut report = Report::default();
        match error {
            Error::Cancelled => report.cancelled = true,
            error => report
                .failed
                .push((sources.first().cloned().unwrap_or_default(), error)),
        }
        report
    };
    let places: Vec<Place> = sources.iter().filter_map(|path| place(path)).collect();
    let Some(archive) = places.first().map(|place| place.archive.clone()) else {
        return failed(Error::Tool("Nothing to copy out of an archive".into()));
    };
    if places.len() != sources.len() || places.iter().any(|place| place.archive != archive) {
        return failed(Error::Tool(
            "Everything copied out together must come from one archive".into(),
        ));
    }
    let inner: Vec<PathBuf> = places.into_iter().map(|place| place.inner).collect();

    let staging = unique_destination(dest_dir, ".dhd-extract");
    if let Err(error) = fs::create_dir(&staging) {
        return failed(Error::io(&staging, error));
    }
    let mut report = match unpack(&archive, &inner, &staging, control) {
        Ok(()) => {
            let staged: Vec<PathBuf> = inner.iter().map(|inner| staging.join(inner)).collect();
            ops::move_into_with(&staged, dest_dir, clash, bin, control)
        }
        Err(error) => failed(error),
    };
    let _ = fs::remove_dir_all(&staging);
    // What a move made is what a copy out made.
    report.made = report.moved.drain(..).map(|(_, now)| now).collect();
    // Named as they were asked for, not as they were while on the way.
    for (path, _) in &mut report.failed {
        if let Ok(within) = path.strip_prefix(&staging) {
            *path = archive.join(within);
        }
    }
    for path in &mut report.skipped {
        if let Ok(within) = path.strip_prefix(&staging) {
            *path = archive.join(within);
        }
    }
    report
}

/// Unpacks one file from an archive into a folder for looking at it, and
/// returns where it is. It is marked read-only: a change made to it would
/// not reach the archive. Unpacked once: asked for again, it is found.
pub fn fetch(place: &Place, cache: &Path, control: &Control) -> Result<PathBuf> {
    use std::hash::{Hash, Hasher};

    let meta = fs::metadata(&place.archive).map_err(|error| Error::io(&place.archive, error))?;
    // A folder for each state of each archive.
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    place.archive.hash(&mut hasher);
    meta.modified().ok().hash(&mut hasher);
    meta.len().hash(&mut hasher);
    let folder = cache.join(format!("{:016x}", hasher.finish()));
    let inner = tidy(&place.inner).ok_or_else(|| missing(place))?;
    let target = folder.join(&inner);
    if fs::symlink_metadata(&target).is_ok() {
        return Ok(target);
    }
    fs::create_dir_all(&folder).map_err(|error| Error::io(&folder, error))?;
    unpack(
        &place.archive,
        std::slice::from_ref(&inner),
        &folder,
        control,
    )?;
    let meta = fs::symlink_metadata(&target).map_err(|error| Error::io(&target, error))?;
    if meta.is_file() {
        let mut permissions = meta.permissions();
        permissions.set_mode(permissions.mode() & !0o222);
        let _ = fs::set_permissions(&target, permissions);
    }
    Ok(target)
}

/// What there is to show of something inside an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Peek {
    /// A folder: the names in it.
    Folder(Vec<Name>),
    /// A file, unpacked to here for looking at.
    File(PathBuf),
    /// Nothing, and why.
    Nothing(String),
}

/// The biggest file that is unpacked just to be previewed.
pub const PEEK_BYTES: u64 = 32 * 1024 * 1024;

/// Gets something inside an archive ready to be previewed: a folder's
/// names from the archive's listing, a file by unpacking it into `cache`.
pub fn peek(place: &Place, cache: &Path, options: &ListOptions) -> Peek {
    if place.inner.as_os_str().is_empty() {
        return Peek::File(place.archive.clone());
    }
    let index = match index(&place.archive) {
        Ok(index) => index,
        Err(error) => return Peek::Nothing(error.to_string()),
    };
    match index.member(&place.inner) {
        None => Peek::Nothing("No longer in the archive".into()),
        Some(member) if member.is_dir => match names(place, options) {
            Ok(names) => Peek::Folder(names),
            Err(error) => Peek::Nothing(error.to_string()),
        },
        Some(Member {
            link: Some(target), ..
        }) => Peek::Nothing(format!("A link to {}", target.display())),
        Some(member) if member.size > PEEK_BYTES => {
            Peek::Nothing("Too big to preview from inside an archive: copy it out".into())
        }
        Some(_) => match fetch(place, cache, &Control::default()) {
            Ok(path) => Peek::File(path),
            Err(error) => Peek::Nothing(error.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::FolderBin;

    /// `pack.zip` holding `docs/a.txt`, `docs/sub/b.txt`, `.dot`, `top.txt`
    /// and a file with an awkward name.
    fn sample(dir: &Path) -> PathBuf {
        let source = dir.join("source");
        fs::create_dir_all(source.join("docs/sub")).unwrap();
        fs::write(source.join("docs/a.txt"), "hello").unwrap();
        fs::write(source.join("docs/sub/b.txt"), "deeper!").unwrap();
        fs::write(source.join("top.txt"), "top").unwrap();
        fs::write(source.join(".dot"), "").unwrap();
        fs::write(source.join("we[i]rd *name.txt"), "odd").unwrap();
        let archive = dir.join("pack.zip");
        let sources = [
            source.join("docs"),
            source.join("top.txt"),
            source.join(".dot"),
            source.join("we[i]rd *name.txt"),
        ];
        archive::create(&sources, &archive, &Control::default()).unwrap();
        archive
    }

    fn names_of(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn a_path_past_an_archive_is_a_place_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let archive = sample(dir.path());
        assert_eq!(
            place(&archive),
            Some(Place {
                archive: archive.clone(),
                inner: PathBuf::new()
            })
        );
        assert_eq!(
            place(&archive.join("docs/sub")).map(|place| place.inner),
            Some(PathBuf::from("docs/sub"))
        );
        // Folders, plain files and what is not there at all are not.
        assert_eq!(place(dir.path()), None);
        assert_eq!(place(&dir.path().join("source/top.txt")), None);
        assert_eq!(place(&dir.path().join("source/top.txt/more")), None);
        assert_eq!(place(&dir.path().join("nowhere/at/all")), None);
    }

    #[test]
    fn an_archive_is_listed_folder_by_folder() {
        let dir = tempfile::tempdir().unwrap();
        let archive = sample(dir.path());
        let options = ListOptions::default();

        let top = list(&place(&archive).unwrap(), &options).unwrap();
        assert_eq!(names_of(&top), ["docs", "top.txt", "we[i]rd *name.txt"]);
        assert!(top[0].is_dir && !top[1].is_dir);
        assert_eq!(top[1].size, 3);
        assert_eq!(top[1].path, archive.join("top.txt"));
        assert!(top[1].modified.is_some());

        let shown = ListOptions {
            show_hidden: true,
            ..options
        };
        let all = list(&place(&archive).unwrap(), &shown).unwrap();
        assert!(names_of(&all).contains(&".dot"));

        let docs = list(&place(&archive.join("docs")).unwrap(), &options).unwrap();
        assert_eq!(names_of(&docs), ["sub", "a.txt"]);
        assert_eq!(docs[1].size, 5);
        let sub = names(&place(&archive.join("docs/sub")).unwrap(), &options).unwrap();
        assert_eq!(sub.len(), 1);
        assert_eq!(sub[0].name, "b.txt");

        // The same through the ordinary listing of a path.
        let docs = crate::listing::list_dir(&archive.join("docs"), &options).unwrap();
        assert_eq!(names_of(&docs), ["sub", "a.txt"]);
        let peeked = crate::listing::list_names(&archive, &options).unwrap();
        assert_eq!(peeked.len(), 3);

        // Not a folder in it.
        assert!(list(&place(&archive.join("nope")).unwrap(), &options).is_err());
        assert!(list(&place(&archive.join("top.txt")).unwrap(), &options).is_err());
    }

    #[test]
    fn folders_an_archive_only_implies_are_listed_too() {
        let listing = "#mtree\n\
            ./a/b/c.txt type=file size=3 time=1700000000.0 mode=644\n\
            ./a\\040b/x type=file size=1\n\
            ./../escape type=file size=9\n\
            ./a/link type=link link=b/c.txt\n\
            ./a/b/c.txt type=file size=7\n";
        let index = parse(listing);
        let top: Vec<_> = index.inside(Path::new("")).unwrap();
        let mut tops: Vec<_> = top.iter().map(|member| member.path.clone()).collect();
        tops.sort();
        assert_eq!(tops, [PathBuf::from("a"), PathBuf::from("a b")]);
        assert!(index.member(Path::new("a/b")).unwrap().is_dir);
        // The later of two with one name is the one that counts.
        assert_eq!(index.member(Path::new("a/b/c.txt")).unwrap().size, 7);
        assert_eq!(index.inside(Path::new("a/b")).unwrap().len(), 1);
        assert_eq!(
            index.member(Path::new("a/link")).unwrap().link.as_deref(),
            Some(Path::new("b/c.txt"))
        );
        assert!(index.inside(Path::new("a/b/c.txt")).is_none());
    }

    #[test]
    fn things_are_copied_out_where_names_are_free_or_taken() {
        let dir = tempfile::tempdir().unwrap();
        let archive = sample(dir.path());
        let bin = FolderBin::new(dir.path().join(".bin"));
        let out = dir.path().join("out");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("top.txt"), "mine").unwrap();

        let sources = [
            archive.join("docs"),
            archive.join("top.txt"),
            archive.join("we[i]rd *name.txt"),
        ];
        let report = copy_out(&sources, &out, Clash::KeepBoth, &bin, &Control::default());
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(
            fs::read_to_string(out.join("docs/sub/b.txt")).unwrap(),
            "deeper!"
        );
        assert_eq!(fs::read_to_string(out.join("top.txt")).unwrap(), "mine");
        assert_eq!(fs::read_to_string(out.join("top (1).txt")).unwrap(), "top");
        assert_eq!(
            fs::read_to_string(out.join("we[i]rd *name.txt")).unwrap(),
            "odd"
        );
        assert_eq!(report.made.len(), 3);
        assert!(report.moved.is_empty());
        // Nothing is left of the way there.
        let left: Vec<_> = fs::read_dir(&out)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name.to_string_lossy().starts_with(".dhd"))
            .collect();
        assert!(left.is_empty(), "{left:?}");

        // One from deep inside comes out by itself.
        let deep = [archive.join("docs/sub/b.txt")];
        let report = copy_out(&deep, &out, Clash::Replace, &bin, &Control::default());
        assert!(report.is_clean());
        assert_eq!(report.done, [out.join("b.txt")]);

        // The archive is as it was.
        assert!(archive.is_file());
    }

    #[test]
    fn a_file_is_fetched_for_looking_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let archive = sample(dir.path());
        let cache = dir.path().join("cache");
        let at = place(&archive.join("docs/a.txt")).unwrap();

        let fetched = fetch(&at, &cache, &Control::default()).unwrap();
        assert!(fetched.starts_with(&cache) && fetched.ends_with("docs/a.txt"));
        assert_eq!(fs::read_to_string(&fetched).unwrap(), "hello");
        let mode = fs::metadata(&fetched).unwrap().permissions().mode();
        assert_eq!(mode & 0o222, 0, "not to be written to");
        assert_eq!(fetch(&at, &cache, &Control::default()).unwrap(), fetched);

        let gone = place(&archive.join("docs/none.txt")).unwrap();
        assert!(fetch(&gone, &cache, &Control::default()).is_err());

        // For a preview: a folder gives its names, a file is fetched.
        let options = ListOptions::default();
        let docs = place(&archive.join("docs")).unwrap();
        let Peek::Folder(names) = peek(&docs, &cache, &options) else {
            panic!("a folder was expected");
        };
        assert_eq!(names.len(), 2);
        assert_eq!(peek(&at, &cache, &options), Peek::File(fetched));
        assert!(matches!(peek(&gone, &cache, &options), Peek::Nothing(_)));
    }
}
