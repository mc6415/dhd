//! File operations. Every function here blocks; callers run them off the UI
//! thread.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::undo::Bin;
use crate::{Error, Result};

/// Large files are copied in pieces of this size, so progress can be reported
/// and a cancel request noticed part-way through one.
const COPY_CHUNK: u64 = 8 * 1024 * 1024;

/// The link between a running operation and whoever started it: the
/// operation reports how far it has got, and the starter can ask it to stop.
/// Share it between threads in an `Arc`.
#[derive(Debug, Default)]
pub struct Control {
    cancelled: AtomicBool,
    items: AtomicUsize,
    bytes: AtomicU64,
    /// How many bytes there are to write in all, once that is known: none
    /// means not known.
    total: AtomicU64,
    /// The name of what is being worked on now.
    doing: Mutex<Option<String>>,
}

impl Control {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets how many bytes have been written so far.
    pub fn set_bytes(&self, bytes: u64) {
        self.bytes.store(bytes, Ordering::Relaxed);
    }

    /// Sets how many bytes there are to write in all, for a share of the
    /// whole to be shown.
    pub fn set_total(&self, bytes: u64) {
        self.total.store(bytes, Ordering::Relaxed);
    }

    /// Notes what is being worked on now, by its name.
    pub fn set_doing(&self, path: &Path) {
        if let (Some(name), Ok(mut doing)) = (path.file_name(), self.doing.lock()) {
            *doing = Some(name.to_string_lossy().into_owned());
        }
    }

    /// Sets how many items have been dealt with: for an operation done
    /// by another process, which says how far it has got.
    pub fn set_items(&self, items: usize) {
        self.items.store(items, Ordering::Relaxed);
    }

    /// Counts one more item as dealt with.
    pub(crate) fn item_done(&self) {
        self.items.fetch_add(1, Ordering::Relaxed);
    }

    /// Asks the operation to stop. It finishes the step it is on, tidies up
    /// anything half-made, and returns.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// How many of the paths given to the operation have been dealt with.
    pub fn items_done(&self) -> usize {
        self.items.load(Ordering::Relaxed)
    }

    /// File contents copied so far, in bytes.
    pub fn bytes_done(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    /// How many bytes there are to write in all: known for copies, and
    /// for moves to another drive, once what is to go has been added up.
    pub fn bytes_total(&self) -> Option<u64> {
        Some(self.total.load(Ordering::Relaxed)).filter(|total| *total > 0)
    }

    /// The name of the file or folder being worked on now.
    pub fn doing(&self) -> Option<String> {
        self.doing.lock().ok()?.clone()
    }

    fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Outcome of an operation over several paths. One failure does not stop the
/// rest of the batch.
#[derive(Debug, Default)]
pub struct Report {
    /// The operation was asked to stop before it had dealt with every path.
    pub cancelled: bool,
    /// Paths that now exist (copy, move) or were removed (trash, delete).
    pub done: Vec<PathBuf>,
    /// For moves and renames: where each thing was, and where it is now.
    pub moved: Vec<(PathBuf, PathBuf)>,
    /// Sources left untouched because the operation would change nothing,
    /// or because something of that name was there and was to be kept.
    pub skipped: Vec<PathBuf>,
    /// For copies: what was not there before, the outermost of each. Taking
    /// the copy back removes these and nothing else, which matters when a
    /// folder was copied into one that was already there.
    pub made: Vec<PathBuf>,
    /// What was in the way and went to the bin to make room.
    pub replaced: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, Error)>,
    /// Copies that failed part-way and were left for a look: the source,
    /// and where the part of it that went across is. Whoever goes on with
    /// one (see [`finish_copies`]) fills this in and makes no second copy.
    pub begun: Vec<(PathBuf, PathBuf)>,
}

impl Report {
    pub fn is_clean(&self) -> bool {
        self.failed.is_empty()
    }

    /// Takes in what a second part of the same operation came to.
    pub fn absorb(&mut self, more: Report) {
        self.cancelled |= more.cancelled;
        self.done.extend(more.done);
        self.moved.extend(more.moved);
        self.skipped.extend(more.skipped);
        self.made.extend(more.made);
        self.replaced.extend(more.replaced);
        self.failed.extend(more.failed);
        self.begun.extend(more.begun);
    }
}

/// Runs `step` on each path until done or cancelled, counting progress.
pub(crate) fn each(
    paths: &[PathBuf],
    control: &Control,
    mut step: impl FnMut(&Path, &mut Report) -> Result<()>,
) -> Report {
    let mut report = Report::default();
    for path in paths {
        if control.is_cancelled() {
            report.cancelled = true;
            break;
        }
        control.set_doing(path);
        match step(path, &mut report) {
            Ok(()) => {}
            Err(Error::Cancelled) => {
                report.cancelled = true;
                break;
            }
            Err(error) => report.failed.push((path.clone(), error)),
        }
        control.items.fetch_add(1, Ordering::Relaxed);
    }
    report
}

/// What to do with something that is going where its name is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Clash {
    /// It goes in under a numbered name, beside what is there.
    #[default]
    KeepBoth,
    /// It takes the place of what is there, which goes to the bin. A
    /// folder going onto a folder is merged into it, and only the files
    /// inside that clash are replaced.
    Replace,
    /// It is left where it was.
    Skip,
}

/// The sources whose names are taken in `dest_dir`. One that is already in
/// that folder does not count: copying it there makes a duplicate, and
/// moving it there does nothing.
pub fn clashes(sources: &[PathBuf], dest_dir: &Path) -> Vec<PathBuf> {
    sources
        .iter()
        .filter(|source| source.parent() != Some(dest_dir))
        .filter(|source| {
            source
                .file_name()
                .is_some_and(|name| fs::symlink_metadata(dest_dir.join(name)).is_ok())
        })
        .cloned()
        .collect()
}

/// Copies each source into `dest_dir`. Nothing is overwritten: a name that is
/// already taken gets a numbered suffix. A copy that is cancelled part-way
/// leaves no half-made item behind.
pub fn copy_into(sources: &[PathBuf], dest_dir: &Path, control: &Control) -> Report {
    weigh(sources, dest_dir, Way::Copy, control);
    each(sources, control, |source, report| {
        place(source, dest_dir, Way::Copy, None, control, report)
    })
}

/// Moves each source into `dest_dir`. Nothing is overwritten. A source that
/// is already in `dest_dir` is skipped.
pub fn move_into(sources: &[PathBuf], dest_dir: &Path, control: &Control) -> Report {
    weigh(sources, dest_dir, Way::Move, control);
    each(sources, control, |source, report| {
        place(source, dest_dir, Way::Move, None, control, report)
    })
}

/// [`copy_into`], with a say in what happens where a name is taken.
pub fn copy_into_with(
    sources: &[PathBuf],
    dest_dir: &Path,
    clash: Clash,
    bin: &dyn Bin,
    control: &Control,
) -> Report {
    weigh(sources, dest_dir, Way::Copy, control);
    each(sources, control, |source, report| {
        place(
            source,
            dest_dir,
            Way::Copy,
            Some((clash, bin)),
            control,
            report,
        )
    })
}

/// [`move_into`], with a say in what happens where a name is taken.
pub fn move_into_with(
    sources: &[PathBuf],
    dest_dir: &Path,
    clash: Clash,
    bin: &dyn Bin,
    control: &Control,
) -> Report {
    weigh(sources, dest_dir, Way::Move, control);
    each(sources, control, |source, report| {
        place(
            source,
            dest_dir,
            Way::Move,
            Some((clash, bin)),
            control,
            report,
        )
    })
}

/// Makes a link in `dest_dir` to each source, under the source's name, or
/// a numbered one where that is taken. The links say where the sources are
/// in full, so they still lead there when they are moved.
pub fn link_into(sources: &[PathBuf], dest_dir: &Path, control: &Control) -> Report {
    each(sources, control, |source, report| {
        let name = file_name(source)?;
        let link = unique_destination(dest_dir, &name);
        std::os::unix::fs::symlink(source, &link).map_err(|error| Error::io(&link, error))?;
        report.done.push(link.clone());
        report.made.push(link);
        Ok(())
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Copy,
    Move,
}

/// Adds up what there is to write before any of it is written, so that
/// how far along the operation is can be shown as a share of the whole.
///
/// Where that cannot be told quickly, nothing is said and only the count
/// of items is known: a folder on a server or a phone would have to be
/// read through twice. What a move within one drive takes is left out,
/// since nothing is copied for it.
fn weigh(sources: &[PathBuf], dest_dir: &Path, way: Way, control: &Control) {
    use std::os::unix::fs::MetadataExt;

    let dest_drive = fs::metadata(dest_dir).map(|meta| meta.dev()).ok();
    let mut total = 0u64;
    for source in sources {
        let Ok(meta) = fs::symlink_metadata(source) else {
            continue;
        };
        if way == Way::Move && Some(meta.dev()) == dest_drive {
            continue;
        }
        if !meta.is_dir() {
            total = total.saturating_add(file_weight(&meta));
            continue;
        }
        if crate::sizes::is_slow(source) {
            return;
        }
        let mut waiting = vec![source.clone()];
        while let Some(folder) = waiting.pop() {
            if control.is_cancelled() {
                return;
            }
            let Ok(inside) = fs::read_dir(&folder) else {
                continue;
            };
            for entry in inside.flatten() {
                match entry.metadata() {
                    Ok(meta) if meta.is_dir() => waiting.push(entry.path()),
                    Ok(meta) => total = total.saturating_add(file_weight(&meta)),
                    Err(_) => {}
                }
            }
        }
    }
    // Beside what was written before this began, if this is the second
    // part of something.
    control.set_total(total.saturating_add(control.bytes_done()));
}

/// What copying this takes: a file's contents, and nothing for a link,
/// which is made again and not read.
fn file_weight(meta: &fs::Metadata) -> u64 {
    if meta.is_file() { meta.len() } else { 0 }
}

impl Way {
    /// Puts `source` at `dest`, which is free, and notes it.
    fn put(self, source: &Path, dest: &Path, control: &Control, report: &mut Report) -> Result<()> {
        match self {
            Self::Copy => {
                copy_tidily(source, dest, control)?;
                report.made.push(dest.to_path_buf());
            }
            Self::Move => {
                move_to(source, dest, control)?;
                report
                    .moved
                    .push((source.to_path_buf(), dest.to_path_buf()));
            }
        }
        Ok(())
    }
}

/// Puts one source into `dest_dir`.
fn place(
    source: &Path,
    dest_dir: &Path,
    way: Way,
    clash: Option<(Clash, &dyn Bin)>,
    control: &Control,
    report: &mut Report,
) -> Result<()> {
    let name = file_name(source)?;
    let already_there = source.parent() == Some(dest_dir);
    if already_there && way == Way::Move {
        report.skipped.push(source.to_path_buf());
        return Ok(());
    }
    ensure_not_into_itself(source, dest_dir)?;
    let wanted = dest_dir.join(&name);
    let taken = fs::symlink_metadata(&wanted).is_ok();
    match clash {
        Some((Clash::Skip, _)) if taken && !already_there => {
            report.skipped.push(source.to_path_buf());
        }
        Some((Clash::Replace, bin)) if taken && !already_there => {
            merge(source, &wanted, way, bin, control, report)?;
            report.done.push(wanted);
        }
        _ => {
            let dest = unique_destination(dest_dir, &name);
            if let Err(error) = way.put(source, &dest, control, report) {
                // Part of it is there and was left: noted, so that going on
                // with it does not start a second copy beside the first.
                if !matches!(error, Error::Cancelled) && fs::symlink_metadata(&dest).is_ok() {
                    report.begun.push((source.to_path_buf(), dest));
                }
                return Err(error);
            }
            report.done.push(dest);
        }
    }
    Ok(())
}

/// Goes on with copies that were begun and left part-made: each pair is a
/// source and where the part of its copy is. What is there already is left
/// as it is, and what is missing is added. Nothing is replaced: a file
/// that is there and is not the size of its source stops that one.
pub fn finish_copies(begun: &[(PathBuf, PathBuf)], control: &Control) -> Report {
    finish(begun, Way::Copy, control)
}

/// [`finish_copies`], for moves: what went across the first time goes from
/// where it was, and the rest is moved.
pub fn finish_moves(begun: &[(PathBuf, PathBuf)], control: &Control) -> Report {
    finish(begun, Way::Move, control)
}

fn finish(begun: &[(PathBuf, PathBuf)], way: Way, control: &Control) -> Report {
    let mut report = Report::default();
    for (source, dest) in begun {
        if control.is_cancelled() {
            report.cancelled = true;
            break;
        }
        control.set_doing(source);
        match fill(source, dest, way, control) {
            Ok(()) => {
                match way {
                    // The whole of it counts as made now, the part that
                    // was there before too: it was this copy's.
                    Way::Copy => report.made.push(dest.clone()),
                    Way::Move => report.moved.push((source.clone(), dest.clone())),
                }
                report.done.push(dest.clone());
            }
            Err(Error::Cancelled) => {
                report.cancelled = true;
                break;
            }
            Err(error) => report.failed.push((source.clone(), error)),
        }
        control.item_done();
    }
    report
}

/// Makes `dest` a whole copy of `source`, given that a copy was begun
/// there.
fn fill(source: &Path, dest: &Path, way: Way, control: &Control) -> Result<()> {
    control.check()?;
    let Ok(there) = fs::symlink_metadata(dest) else {
        // It never got this far: as for the first time.
        return match way {
            Way::Copy => copy_tidily(source, dest, control),
            Way::Move => move_to(source, dest, control),
        };
    };
    let meta = fs::symlink_metadata(source).map_err(|e| Error::io(source, e))?;
    if meta.is_dir() && there.is_dir() {
        for item in fs::read_dir(source).map_err(|e| Error::io(source, e))? {
            let item = item.map_err(|e| Error::io(source, e))?;
            fill(&item.path(), &dest.join(item.file_name()), way, control)?;
        }
        // As the copy would have left it, had it got to the end.
        fs::set_permissions(dest, meta.permissions()).map_err(|e| Error::io(dest, e))?;
        if let Ok(folder) = File::open(dest) {
            keep_date(&folder, &meta);
        }
        if way == Way::Move {
            fs::remove_dir(source).map_err(|e| Error::io(source, e))?;
        }
        return Ok(());
    }
    // It went across the first time, if it is what the source is: the
    // same kind of thing and, for a file, as long.
    let same = !meta.is_dir()
        && meta.file_type() == there.file_type()
        && (!meta.is_file() || meta.len() == there.len());
    if !same {
        return Err(Error::AlreadyExists(dest.to_path_buf()));
    }
    if meta.is_file() {
        // What stopped the first try may have been just this.
        let _ = fs::set_permissions(dest, meta.permissions());
        if let Ok(copy) = OpenOptions::new().write(true).open(dest) {
            keep_date(&copy, &meta);
        }
    } else if !meta.file_type().is_symlink() {
        // A pipe or a socket is not opened: that would wait.
        let _ = fs::set_permissions(dest, meta.permissions());
    }
    if way == Way::Move {
        remove_any(source).map_err(|e| Error::io(source, e))?;
    }
    Ok(())
}

/// Puts `source` at `dest` whatever is there: a folder onto a folder goes
/// in beside what that holds, and anything else that is in the way goes to
/// the bin first.
fn merge(
    source: &Path,
    dest: &Path,
    way: Way,
    bin: &dyn Bin,
    control: &Control,
    report: &mut Report,
) -> Result<()> {
    control.check()?;
    let is_folder = |path: &Path| fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
    if fs::symlink_metadata(dest).is_err() {
        return way.put(source, dest, control, report);
    }
    if is_folder(source) && is_folder(dest) {
        for item in fs::read_dir(source).map_err(|e| Error::io(source, e))? {
            let item = item.map_err(|e| Error::io(source, e))?;
            let onto = dest.join(item.file_name());
            merge(&item.path(), &onto, way, bin, control, report)?;
        }
        // Everything in it has gone across, so it is empty and goes too.
        if way == Way::Move {
            fs::remove_dir(source).map_err(|e| Error::io(source, e))?;
        }
        return Ok(());
    }
    if let Err(error) = bin.discard(dest) {
        // The bin's own words for it say little. If the folder may not be
        // changed, that is why, and it is said as any other refusal is.
        let shut = dest.parent().is_some_and(|folder| {
            rustix::fs::access(folder, rustix::fs::Access::WRITE_OK).is_err()
        });
        return Err(if shut {
            Error::io(dest, io::Error::from(io::ErrorKind::PermissionDenied))
        } else {
            error
        });
    }
    report.replaced.push(dest.to_path_buf());
    way.put(source, dest, control, report)
}

/// Moves each path to the trash, from where it can be restored.
pub fn trash(paths: &[PathBuf], bin: &dyn Bin, control: &Control) -> Report {
    each(paths, control, |path, report| {
        bin.discard(path)?;
        report.done.push(path.to_path_buf());
        Ok(())
    })
}

/// Deletes each path permanently. Directories go with their contents;
/// symlinks are removed without touching their target.
pub fn delete(paths: &[PathBuf], control: &Control) -> Report {
    each(paths, control, |path, report| {
        remove_any(path).map_err(|error| Error::io(path, error))?;
        report.done.push(path.to_path_buf());
        Ok(())
    })
}

/// Renames `path` within its directory. Refuses to replace an existing entry.
pub fn rename(path: &Path, new_name: &str) -> Result<PathBuf> {
    validate_name(new_name)?;
    let parent = path.parent().unwrap_or(Path::new("/"));
    let dest = parent.join(new_name);
    if dest == path {
        return Ok(dest);
    }
    if fs::symlink_metadata(&dest).is_ok() {
        return Err(Error::AlreadyExists(dest));
    }
    fs::rename(path, &dest).map_err(|e| Error::io(path, e))?;
    Ok(dest)
}

/// What [`create`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    /// The file or folder asked for.
    pub path: PathBuf,
    /// The outermost thing that was not there before: `path` itself, or the
    /// first of the folders made on the way to it. Taking this away takes
    /// away everything that was made.
    pub top: PathBuf,
}

/// Makes an empty file, or a folder, under `parent`. `input` is a name or a
/// path of names (`notes/2026/plan.txt`): folders on the way that are not
/// there are made too. A path ending in `/` asks for a folder whatever
/// `folder` says. Never writes over something that is there.
pub fn create(parent: &Path, input: &str, folder: bool) -> Result<Created> {
    let folder = folder || input.ends_with('/');
    let names: Vec<&str> = input.trim_end_matches('/').split('/').collect();
    // An empty name is a doubled or a leading slash: paths start here.
    if input.starts_with('/') {
        return Err(Error::InvalidName(input.to_string()));
    }
    for name in &names {
        validate_name(name)?;
    }
    let dest = names
        .iter()
        .fold(parent.to_path_buf(), |path, name| path.join(name));
    if fs::symlink_metadata(&dest).is_ok() {
        return Err(Error::AlreadyExists(dest));
    }

    let mut made: Vec<PathBuf> = Vec::new();
    let result = (|| {
        let mut at = parent.to_path_buf();
        for name in &names[..names.len() - 1] {
            at.push(name);
            match fs::metadata(&at) {
                Ok(found) if found.is_dir() => {}
                // A file is in the way of the folder.
                Ok(_) => return Err(Error::AlreadyExists(at)),
                Err(_) => {
                    fs::create_dir(&at).map_err(|e| Error::io(&at, e))?;
                    made.push(at.clone());
                }
            }
        }
        if folder {
            fs::create_dir(&dest).map_err(|e| Error::io(&dest, e))?;
        } else {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&dest)
                .map_err(|e| Error::io(&dest, e))?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(Created {
            top: made.first().cloned().unwrap_or_else(|| dest.clone()),
            path: dest,
        }),
        Err(error) => {
            // Leave nothing half made: the folders are empty, and only
            // empty ones go.
            for folder in made.iter().rev() {
                let _ = fs::remove_dir(folder);
            }
            Err(error)
        }
    }
}

/// Creates a directory called `name` in `parent`.
pub fn create_dir(parent: &Path, name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    create(parent, name, true).map(|created| created.path)
}

/// Makes an empty file. Never writes over something that is there.
pub fn create_file(parent: &Path, name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    create(parent, name, false).map(|created| created.path)
}

/// A path in `dest_dir` that does not exist yet: `name` itself, or
/// `stem (1).ext`, `stem (2).ext` and so on.
pub fn unique_destination(dest_dir: &Path, name: &str) -> PathBuf {
    let first = dest_dir.join(name);
    if fs::symlink_metadata(&first).is_err() {
        return first;
    }

    // Split on the last dot, but treat a leading dot (".bashrc") as part of
    // the stem.
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };

    (1u32..)
        .map(|n| dest_dir.join(format!("{stem} ({n}){extension}")))
        .find(|candidate| fs::symlink_metadata(candidate).is_err())
        .expect("an unused name exists")
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err(Error::InvalidName(name.to_string()));
    }
    Ok(())
}

fn file_name(source: &Path) -> Result<String> {
    source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| Error::InvalidName(source.to_string_lossy().into_owned()))
}

/// Refuses to place a directory inside itself or one of its descendants.
fn ensure_not_into_itself(source: &Path, dest_dir: &Path) -> Result<()> {
    let is_real_dir = fs::symlink_metadata(source)
        .map(|m| m.is_dir())
        .unwrap_or(false);
    if !is_real_dir {
        return Ok(());
    }
    let source_real = fs::canonicalize(source).map_err(|e| Error::io(source, e))?;
    let dest_real = fs::canonicalize(dest_dir).map_err(|e| Error::io(dest_dir, e))?;
    if dest_real.starts_with(&source_real) {
        return Err(Error::IntoItself(source.to_path_buf()));
    }
    Ok(())
}

/// Moves `source` to `dest`, which must not exist.
pub(crate) fn move_to(source: &Path, dest: &Path, control: &Control) -> Result<()> {
    match fs::rename(source, dest) {
        Ok(()) => Ok(()),
        // A rename cannot cross filesystems: copy, then remove the original.
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            copy_tidily(source, dest, control)?;
            remove_any(source).map_err(|e| Error::io(source, e))
        }
        Err(error) => Err(Error::io(source, error)),
    }
}

/// Copies `source` to `dest`, which must not exist. If the copy is cancelled
/// the part already made is removed again; after any other failure it is
/// left for the user to look at.
fn copy_tidily(source: &Path, dest: &Path, control: &Control) -> Result<()> {
    let result = copy_recursive(source, dest, control);
    if matches!(result, Err(Error::Cancelled)) {
        // Best effort: there is nothing more to do if this fails too.
        let _ = remove_any(dest);
    }
    result
}

fn copy_recursive(source: &Path, dest: &Path, control: &Control) -> Result<()> {
    control.check()?;
    let meta = fs::symlink_metadata(source).map_err(|e| Error::io(source, e))?;

    if meta.file_type().is_symlink() {
        let target = fs::read_link(source).map_err(|e| Error::io(source, e))?;
        std::os::unix::fs::symlink(target, dest).map_err(|e| Error::io(dest, e))?;
    } else if meta.is_dir() {
        fs::create_dir(dest).map_err(|e| Error::io(dest, e))?;
        for item in fs::read_dir(source).map_err(|e| Error::io(source, e))? {
            let item = item.map_err(|e| Error::io(source, e))?;
            copy_recursive(&item.path(), &dest.join(item.file_name()), control)?;
        }
        fs::set_permissions(dest, meta.permissions()).map_err(|e| Error::io(dest, e))?;
        // Last, since putting things into it counts as changing it.
        if let Ok(folder) = File::open(dest) {
            keep_date(&folder, &meta);
        }
    } else if meta.is_file() {
        copy_file(source, dest, &meta, control)?;
    } else {
        copy_special(source, dest, &meta)?;
    }
    Ok(())
}

/// Makes at `dest` what `source` is, where that is not a file, a folder or
/// a link. A named pipe or a socket has nothing in it to copy, and must
/// not be read to find that out: opening a pipe waits for a program to
/// write to it, which may be for ever. Another is made under the new name,
/// as `cp -a` does. A device is refused.
fn copy_special(source: &Path, dest: &Path, meta: &fs::Metadata) -> Result<()> {
    use rustix::fs::{CWD, FileType, Mode, mknodat};
    use std::os::unix::fs::{FileTypeExt, MetadataExt};

    let kind = meta.file_type();
    let kind = if kind.is_fifo() {
        FileType::Fifo
    } else if kind.is_socket() {
        FileType::Socket
    } else {
        return Err(Error::Device(source.to_path_buf()));
    };
    mknodat(CWD, dest, kind, Mode::from_raw_mode(meta.mode()), 0)
        .map_err(|e| Error::io(dest, e.into()))?;
    // What was asked for is cut down to what new files are allowed here.
    fs::set_permissions(dest, meta.permissions()).map_err(|e| Error::io(dest, e))
}

/// Copies one file's contents and permissions, a chunk at a time.
fn copy_file(source: &Path, dest: &Path, meta: &fs::Metadata, control: &Control) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;

    control.set_doing(source);
    // It was a file when it was looked at. Should it have been swapped for
    // a pipe since, opening it must still not wait: it is opened so as
    // never to, and looked at again.
    let mut input = OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(source)
        .map_err(|e| Error::io(source, e))?;
    if !input.metadata().is_ok_and(|opened| opened.is_file()) {
        let changed = io::Error::new(io::ErrorKind::InvalidInput, "it is no longer a file");
        return Err(Error::io(source, changed));
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|e| Error::io(dest, e))?;

    loop {
        control.check()?;
        let copied = io::copy(&mut (&mut input).take(COPY_CHUNK), &mut output)
            .map_err(|e| Error::io(source, e))?;
        if copied == 0 {
            break;
        }
        control.bytes.fetch_add(copied, Ordering::Relaxed);
    }
    fs::set_permissions(dest, meta.permissions()).map_err(|e| Error::io(dest, e))?;
    keep_date(&output, meta);
    Ok(())
}

/// Gives a copy the date its source was last changed, as other file
/// managers do: a copy of an old photo is still an old photo. Where the
/// file system will not have it, the copy keeps today's.
fn keep_date(copy: &File, source: &fs::Metadata) {
    if let Ok(changed) = source.modified() {
        let _ = copy.set_modified(changed);
    }
}

pub(crate) fn remove_any(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;

    fn write(path: &Path, contents: &str) {
        File::create(path)
            .unwrap()
            .write_all(contents.as_bytes())
            .unwrap();
    }

    #[test]
    fn copy_keeps_source_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir(&src).unwrap();
        fs::create_dir(&dst).unwrap();
        write(&src.join("a.txt"), "new");
        write(&dst.join("a.txt"), "old");

        let report = copy_into(&[src.join("a.txt")], &dst, &Control::new());

        assert!(report.is_clean());
        assert_eq!(report.done, [dst.join("a (1).txt")]);
        assert_eq!(fs::read_to_string(dst.join("a.txt")).unwrap(), "old");
        assert_eq!(fs::read_to_string(dst.join("a (1).txt")).unwrap(), "new");
        assert!(src.join("a.txt").exists());
    }

    #[test]
    fn copy_directory_recursively_with_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("tree"), dir.path().join("dst"));
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::create_dir(&dst).unwrap();
        write(&src.join("nested/deep.txt"), "deep");
        std::os::unix::fs::symlink("nested/deep.txt", src.join("link")).unwrap();

        let report = copy_into(std::slice::from_ref(&src), &dst, &Control::new());

        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(
            fs::read_to_string(dst.join("tree/nested/deep.txt")).unwrap(),
            "deep"
        );
        assert_eq!(
            fs::read_link(dst.join("tree/link")).unwrap(),
            Path::new("nested/deep.txt")
        );
    }

    #[test]
    fn copy_in_place_makes_a_numbered_duplicate() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("notes.tar.gz"), "x");

        let report = copy_into(
            &[dir.path().join("notes.tar.gz")],
            dir.path(),
            &Control::new(),
        );

        assert_eq!(report.done, [dir.path().join("notes.tar (1).gz")]);
    }

    #[test]
    fn copy_directory_into_itself_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a");
        fs::create_dir_all(src.join("b")).unwrap();

        let report = copy_into(std::slice::from_ref(&src), &src.join("b"), &Control::new());

        assert_eq!(report.failed.len(), 1);
        assert!(matches!(report.failed[0].1, Error::IntoItself(_)));
        assert!(fs::read_dir(src.join("b")).unwrap().next().is_none());
    }

    #[test]
    fn copy_reports_progress_and_keeps_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir(&src).unwrap();
        fs::create_dir(&dst).unwrap();
        write(&src.join("a"), "12345");
        write(&src.join("run.sh"), "123");
        fs::set_permissions(src.join("run.sh"), fs::Permissions::from_mode(0o750)).unwrap();

        let control = Control::new();
        let report = copy_into(&[src.join("a"), src.join("run.sh")], &dst, &control);

        assert!(report.is_clean() && !report.cancelled);
        assert_eq!(control.items_done(), 2);
        assert_eq!(control.bytes_done(), 8);
        assert_eq!(control.bytes_total(), Some(8), "added up before it began");
        assert_eq!(control.doing().as_deref(), Some("run.sh"));
        let mode = fs::metadata(dst.join("run.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o750);
    }

    #[test]
    fn a_copy_left_part_made_is_noted_and_can_be_finished() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir_all(src.join("thing/deep")).unwrap();
        fs::create_dir(&dst).unwrap();
        write(&src.join("thing/a"), "aaa");
        write(&src.join("thing/deep/b"), "bbbbb");
        write(&src.join("thing/locked"), "secret");
        write(&src.join("thing/z"), "zz");
        // One file in it that may not be read, as a root's file would be.
        let locked = src.join("thing/locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(&locked).is_ok() {
            // Running as root, which reads anything: nothing to see here.
            return;
        }

        let report = copy_into(&[src.join("thing")], &dst, &Control::new());
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.begun, [(src.join("thing"), dst.join("thing"))]);
        assert!(report.made.is_empty() && report.done.is_empty());
        assert!(dst.join("thing").is_dir(), "left for a look");

        // The same again would start beside it.
        let again = copy_into(&[src.join("thing")], &dst, &Control::new());
        assert_eq!(again.begun, [(src.join("thing"), dst.join("thing (1)"))]);
        fs::remove_dir_all(dst.join("thing (1)")).unwrap();

        // Whoever may read it goes on where the first try stopped. What
        // went across already is not written again.
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).unwrap();
        // Which of them that is depends on the order the folder is read in.
        use std::os::unix::fs::MetadataExt;
        let names = ["a", "deep/b", "locked", "z"];
        let which = |name: &str| {
            fs::metadata(dst.join("thing").join(name))
                .ok()
                .map(|m| m.ino())
        };
        let before: Vec<Option<u64>> = names.iter().map(|name| which(name)).collect();
        let control = Control::new();
        let report = finish_copies(&report.begun, &control);
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(report.done, [dst.join("thing")]);
        assert_eq!(
            report.made,
            [dst.join("thing")],
            "the whole of it is the copy's"
        );
        for (name, holds) in [
            ("a", "aaa"),
            ("deep/b", "bbbbb"),
            ("locked", "secret"),
            ("z", "zz"),
        ] {
            assert_eq!(
                fs::read_to_string(dst.join("thing").join(name)).unwrap(),
                holds
            );
        }
        for (name, was) in names.iter().zip(before) {
            assert!(
                was.is_none() || was == which(name),
                "{name} was written again"
            );
        }
        assert!(!dst.join("thing (1)").exists());
        assert!(src.join("thing/a").exists(), "a copy leaves the source");

        // Something else of that name with other contents is not taken
        // for the copy.
        write(&dst.join("thing/a"), "not the same length");
        let report = finish_copies(&[(src.join("thing"), dst.join("thing"))], &Control::new());
        assert!(matches!(report.failed[0].1, Error::AlreadyExists(_)));

        // A move that got part-way: what is across goes from where it
        // was, the rest follows, and the folder goes last.
        let moved = dir.path().join("moved");
        fs::create_dir_all(moved.join("thing/deep")).unwrap();
        write(&moved.join("thing/deep/b"), "bbbbb");
        write(&src.join("thing/a"), "aaa");
        let report = finish_moves(&[(src.join("thing"), moved.join("thing"))], &Control::new());
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(report.moved, [(src.join("thing"), moved.join("thing"))]);
        assert!(!src.join("thing").exists());
        assert_eq!(
            fs::read_to_string(moved.join("thing/locked")).unwrap(),
            "secret"
        );
    }

    #[test]
    fn what_is_to_be_copied_is_added_up_first() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir_all(src.join("deep/er")).unwrap();
        fs::create_dir(&dst).unwrap();
        write(&src.join("a"), "12345");
        write(&src.join("deep/b"), "123");
        write(&src.join("deep/er/c"), "1234567");
        std::os::unix::fs::symlink(src.join("a"), src.join("deep/link")).unwrap();

        // A folder counts for everything in it; a link for nothing.
        let control = Control::new();
        weigh(
            &[src.join("deep"), src.join("a")],
            &dst,
            Way::Copy,
            &control,
        );
        assert_eq!(control.bytes_total(), Some(15));

        // Moving within one drive copies nothing, so there is no whole to
        // be a share of.
        let control = Control::new();
        weigh(
            &[src.join("deep"), src.join("a")],
            &dst,
            Way::Move,
            &control,
        );
        assert_eq!(control.bytes_total(), None);

        // Nothing is known of what is not there.
        let control = Control::new();
        weigh(&[src.join("gone")], &dst, Way::Copy, &control);
        assert_eq!(control.bytes_total(), None);
    }

    #[test]
    fn a_cancelled_operation_does_nothing_more() {
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("dst");
        fs::create_dir(&dst).unwrap();
        write(&dir.path().join("a"), "a");

        let control = Control::new();
        control.cancel();
        let sources = [dir.path().join("a")];

        for report in [
            copy_into(&sources, &dst, &control),
            move_into(&sources, &dst, &control),
            delete(&sources, &control),
        ] {
            assert!(report.cancelled);
            assert!(report.done.is_empty() && report.failed.is_empty());
        }
        assert!(dir.path().join("a").exists());
        assert!(fs::read_dir(&dst).unwrap().next().is_none());
        assert_eq!(control.items_done(), 0);
    }

    #[test]
    fn a_copy_cancelled_part_way_removes_what_it_made() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("tree"), dir.path().join("dst"));
        fs::create_dir(&src).unwrap();
        fs::create_dir(&dst).unwrap();
        // Enough files that the copy is still busy when the cancel arrives.
        for n in 0..5000 {
            write(&src.join(format!("file-{n}")), "data");
        }

        let control = Control::new();
        let report = std::thread::scope(|scope| {
            scope.spawn(|| {
                // Cancel as soon as the copy has started making the folder.
                while !dst.join("tree").exists() {
                    std::hint::spin_loop();
                }
                control.cancel();
            });
            copy_into(std::slice::from_ref(&src), &dst, &control)
        });

        assert!(report.cancelled);
        assert!(report.done.is_empty() && report.failed.is_empty());
        assert!(
            fs::read_dir(&dst).unwrap().next().is_none(),
            "the half-made copy is removed"
        );
        assert_eq!(
            fs::read_dir(&src).unwrap().count(),
            5000,
            "the source is whole"
        );
    }

    #[test]
    fn move_removes_source_and_skips_same_directory() {
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("dst");
        fs::create_dir(&dst).unwrap();
        write(&dir.path().join("a.txt"), "a");
        write(&dst.join("stay.txt"), "s");

        let report = move_into(
            &[dir.path().join("a.txt"), dst.join("stay.txt")],
            &dst,
            &Control::new(),
        );

        assert!(report.is_clean());
        assert_eq!(report.done, [dst.join("a.txt")]);
        assert_eq!(report.skipped, [dst.join("stay.txt")]);
        assert!(!dir.path().join("a.txt").exists());
        assert!(dst.join("stay.txt").exists());
    }

    #[test]
    fn delete_removes_tree_but_not_symlink_target() {
        let dir = tempfile::tempdir().unwrap();
        let keep = dir.path().join("keep");
        fs::create_dir(&keep).unwrap();
        write(&keep.join("f"), "f");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&keep, &link).unwrap();
        let tree = dir.path().join("tree");
        fs::create_dir_all(tree.join("x/y")).unwrap();

        let report = delete(&[link.clone(), tree.clone()], &Control::new());

        assert!(report.is_clean(), "{:?}", report.failed);
        assert!(!tree.exists());
        assert!(fs::symlink_metadata(&link).is_err());
        assert!(keep.join("f").exists());
    }

    /// Uses the real desktop trash, so it only runs on request:
    /// `cargo test -p dhd-core -- --ignored`. It removes its own item from
    /// the trash afterwards.
    #[test]
    #[ignore = "touches the real desktop trash"]
    fn trash_moves_to_the_desktop_trash() {
        let name = format!("dhd-trash-test-{}", std::process::id());
        let dir = std::env::current_dir().unwrap();
        let file = dir.join(&name);
        write(&file, "bye");

        let report = trash(
            std::slice::from_ref(&file),
            &crate::undo::DesktopBin,
            &Control::new(),
        );

        assert!(report.is_clean(), "{:?}", report.failed);
        assert!(!file.exists());
        let ours: Vec<_> = ::trash::os_limited::list()
            .unwrap()
            .into_iter()
            .filter(|item| item.name.to_string_lossy() == name.as_str())
            .collect();
        assert_eq!(ours.len(), 1, "the file is in the trash");
        ::trash::os_limited::purge_all(ours).unwrap();
    }

    #[test]
    fn rename_refuses_to_replace_and_rejects_bad_names() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a"), "a");
        write(&dir.path().join("b"), "b");

        assert!(matches!(
            rename(&dir.path().join("a"), "b"),
            Err(Error::AlreadyExists(_))
        ));
        assert!(matches!(
            rename(&dir.path().join("a"), "x/y"),
            Err(Error::InvalidName(_))
        ));
        assert_eq!(
            rename(&dir.path().join("a"), "c").unwrap(),
            dir.path().join("c")
        );
        assert_eq!(fs::read_to_string(dir.path().join("b")).unwrap(), "b");
    }

    #[test]
    fn files_and_folders_are_made_along_a_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        // A file in folders that are not there yet.
        let made = create(root, "notes/2026/plan.txt", false).unwrap();
        assert_eq!(made.path, root.join("notes/2026/plan.txt"));
        assert_eq!(made.top, root.join("notes"));
        assert!(made.path.is_file());

        // Beside it, only the new part is new.
        let made = create(root, "notes/2026/todo.txt", false).unwrap();
        assert_eq!(made.top, made.path);
        let made = create(root, "notes/2027/jan", true).unwrap();
        assert_eq!(made.top, root.join("notes/2027"));
        assert!(made.path.is_dir());

        // A closing slash asks for a folder, from either key.
        let made = create(root, "src/lib/", false).unwrap();
        assert!(made.path.is_dir());
        assert_eq!(made.path, root.join("src/lib"));

        // Nothing is written over, and nothing is left half made.
        assert!(matches!(
            create(root, "notes/2026/plan.txt", false),
            Err(Error::AlreadyExists(_))
        ));
        assert!(matches!(
            create(root, "notes/2026/plan.txt/inside", false),
            Err(Error::AlreadyExists(_))
        ));
        for bad in ["/etc/x", "a//b", "a/../b", "", "/", "a/./b"] {
            assert!(
                matches!(create(root, bad, false), Err(Error::InvalidName(_))),
                "{bad:?}"
            );
        }
        assert!(!root.join("a").exists());
    }

    #[test]
    fn create_dir_refuses_existing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            create_dir(dir.path(), "new").unwrap(),
            dir.path().join("new")
        );
        assert!(matches!(
            create_dir(dir.path(), "new"),
            Err(Error::AlreadyExists(_))
        ));
        assert!(matches!(
            create_dir(dir.path(), ".."),
            Err(Error::InvalidName(_))
        ));
    }

    #[test]
    fn unique_destination_keeps_dotfile_names_whole() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join(".bashrc"), "");
        assert_eq!(
            unique_destination(dir.path(), ".bashrc"),
            dir.path().join(".bashrc (1)")
        );
    }

    #[test]
    fn a_copy_keeps_the_date_its_source_was_changed() {
        use std::time::{Duration, SystemTime};

        let dir = tempfile::tempdir().unwrap();
        let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
        fs::create_dir_all(src.join("album")).unwrap();
        fs::create_dir(&dest).unwrap();
        write(&src.join("album/photo.jpg"), "pixels");
        let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        for old in [src.join("album/photo.jpg"), src.join("album")] {
            File::open(&old).unwrap().set_modified(long_ago).unwrap();
        }

        let report = copy_into(&[src.join("album")], &dest, &Control::new());
        assert!(report.is_clean());
        let changed = |path: PathBuf| fs::metadata(path).unwrap().modified().unwrap();
        assert_eq!(changed(dest.join("album/photo.jpg")), long_ago);
        assert_eq!(changed(dest.join("album")), long_ago);
    }

    #[test]
    fn links_are_made_to_what_was_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
        fs::create_dir_all(src.join("folder")).unwrap();
        fs::create_dir(&dest).unwrap();
        write(&src.join("a.txt"), "a");
        write(&dest.join("a.txt"), "taken");

        let report = link_into(
            &[src.join("a.txt"), src.join("folder")],
            &dest,
            &Control::new(),
        );
        assert!(report.is_clean());
        // A taken name is not written over: the link goes in beside it.
        assert_eq!(report.made, [dest.join("a (1).txt"), dest.join("folder")]);
        assert_eq!(
            fs::read_link(dest.join("a (1).txt")).unwrap(),
            src.join("a.txt")
        );
        assert_eq!(fs::read_to_string(dest.join("a (1).txt")).unwrap(), "a");
        assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "taken");
        assert!(dest.join("folder").is_dir());
    }

    #[test]
    fn a_taken_name_is_kept_beside_replaced_or_skipped() {
        use crate::undo::FolderBin;

        let dir = tempfile::tempdir().unwrap();
        let (src, dest) = (dir.path().join("src"), dir.path().join("dest"));
        let fresh = || {
            let _ = fs::remove_dir_all(&src);
            let _ = fs::remove_dir_all(&dest);
            for folder in [src.join("album/deep"), dest.join("album/deep")] {
                fs::create_dir_all(folder).unwrap();
            }
            write(&src.join("notes.txt"), "new notes");
            write(&src.join("only.txt"), "only here");
            write(&src.join("album/one.jpg"), "new one");
            write(&src.join("album/two.jpg"), "new two");
            write(&src.join("album/deep/three.jpg"), "new three");
            write(&dest.join("notes.txt"), "old notes");
            write(&dest.join("album/one.jpg"), "old one");
            write(&dest.join("album/kept.jpg"), "was here");
            write(&dest.join("album/deep/three.jpg"), "old three");
        };
        let sources = || {
            vec![
                src.join("notes.txt"),
                src.join("only.txt"),
                src.join("album"),
            ]
        };
        let read = |path: PathBuf| fs::read_to_string(path).unwrap();
        let control = Control::new();

        fresh();
        assert_eq!(
            clashes(&sources(), &dest),
            [src.join("notes.txt"), src.join("album")]
        );
        // What is already in the folder does not clash with itself.
        assert!(clashes(&[dest.join("notes.txt")], &dest).is_empty());

        // Skipping leaves both sides of a clash as they were.
        let bin = FolderBin::new(dir.path().join("bin"));
        let report = copy_into_with(&sources(), &dest, Clash::Skip, &bin, &control);
        assert_eq!(report.skipped, [src.join("notes.txt"), src.join("album")]);
        assert_eq!(report.made, [dest.join("only.txt")]);
        assert_eq!(read(dest.join("notes.txt")), "old notes");
        assert!(!dest.join("album/two.jpg").exists());

        // Keeping both numbers the newcomer.
        fresh();
        let report = copy_into_with(&sources(), &dest, Clash::KeepBoth, &bin, &control);
        assert!(report.is_clean() && report.replaced.is_empty());
        assert_eq!(read(dest.join("notes (1).txt")), "new notes");
        assert_eq!(read(dest.join("notes.txt")), "old notes");
        assert!(dest.join("album (1)/two.jpg").exists());

        // Replacing puts the old file in the bin, and merges folders: what
        // was only in the old one stays, and only what clashes is replaced.
        fresh();
        let report = copy_into_with(&sources(), &dest, Clash::Replace, &bin, &control);
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(read(dest.join("notes.txt")), "new notes");
        assert_eq!(read(dest.join("album/one.jpg")), "new one");
        assert_eq!(read(dest.join("album/two.jpg")), "new two");
        assert_eq!(read(dest.join("album/deep/three.jpg")), "new three");
        assert_eq!(read(dest.join("album/kept.jpg")), "was here");
        assert_eq!(
            read(src.join("album/one.jpg")),
            "new one",
            "a copy leaves the source"
        );
        let mut replaced = report.replaced.clone();
        replaced.sort();
        assert_eq!(
            replaced,
            [
                dest.join("album/deep/three.jpg"),
                dest.join("album/one.jpg"),
                dest.join("notes.txt"),
            ]
        );
        assert_eq!(bin.holds().len(), 3, "nothing is lost");
        assert_eq!(report.done.len(), 3);
        // Taking the copy back removes what it made, never the folder that
        // was there before.
        assert!(!report.made.contains(&dest.join("album")));
        assert!(report.made.contains(&dest.join("album/two.jpg")));

        // Moving the same way empties the folder it merges from.
        fresh();
        let report = move_into_with(&sources(), &dest, Clash::Replace, &bin, &control);
        assert!(report.is_clean(), "{:?}", report.failed);
        assert!(!src.join("album").exists() && !src.join("notes.txt").exists());
        assert_eq!(read(dest.join("album/deep/three.jpg")), "new three");
        assert_eq!(read(dest.join("album/kept.jpg")), "was here");
        // And it can be moved back, folder and all.
        let back = crate::undo::Undo::of_moves(&report).unwrap();
        let undone = back.apply(&bin, &control);
        assert!(undone.is_clean(), "{:?}", undone.failed);
        assert_eq!(read(src.join("album/deep/three.jpg")), "new three");
        assert_eq!(read(src.join("notes.txt")), "new notes");
        assert_eq!(read(dest.join("album/kept.jpg")), "was here");
    }

    /// What `work` gives, or a failed test if it has not come in ten
    /// seconds: for what once waited for ever.
    fn in_time<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tell.send(work());
        });
        told.recv_timeout(std::time::Duration::from_secs(10))
            .expect("it waited on something it should never have opened")
    }

    fn pipe(path: &Path, mode: u32) {
        use rustix::fs::{CWD, FileType, Mode, mknodat};
        use std::os::unix::fs::PermissionsExt;

        mknodat(CWD, path, FileType::Fifo, Mode::from_raw_mode(mode), 0).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn pipes_and_sockets_are_made_again_and_never_read() {
        use std::os::unix::fs::{FileTypeExt, PermissionsExt};

        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir_all(src.join("thing")).unwrap();
        fs::create_dir(&dst).unwrap();
        write(&src.join("thing/a"), "aaa");
        pipe(&src.join("thing/pipe"), 0o640);
        // Nothing listens on it once this line is done with.
        drop(std::os::unix::net::UnixListener::bind(src.join("thing/socket")).unwrap());
        let kind = |path: PathBuf| fs::symlink_metadata(path).unwrap().file_type();

        // In a folder: nothing writes to the pipe, so reading it would
        // never end.
        let (from, to) = (src.join("thing"), dst.clone());
        let report = in_time(move || copy_into(&[from], &to, &Control::new()));
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(fs::read_to_string(dst.join("thing/a")).unwrap(), "aaa");
        assert!(kind(dst.join("thing/pipe")).is_fifo());
        assert!(kind(dst.join("thing/socket")).is_socket());
        let mode = fs::symlink_metadata(dst.join("thing/pipe")).unwrap();
        assert_eq!(mode.permissions().mode() & 0o777, 0o640);
        // The originals are as they were.
        assert!(kind(src.join("thing/pipe")).is_fifo());

        // By itself, and beside one of its name.
        let (from, to) = (src.join("thing/pipe"), dst.join("thing"));
        let report = in_time(move || copy_into(&[from], &to, &Control::new()));
        assert_eq!(report.done, [dst.join("thing/pipe (1)")]);
        assert!(kind(dst.join("thing/pipe (1)")).is_fifo());
    }

    #[test]
    fn a_copy_that_got_as_far_as_a_pipe_is_finished_without_waiting_on_it() {
        use std::os::unix::fs::FileTypeExt;

        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir_all(src.join("thing")).unwrap();
        write(&src.join("thing/a"), "aaa");
        pipe(&src.join("thing/pipe"), 0o600);
        // As a copy stopped part-way would have left it: the pipe across,
        // the file not.
        fs::create_dir_all(dst.join("thing")).unwrap();
        pipe(&dst.join("thing/pipe"), 0o600);

        let begun = vec![(src.join("thing"), dst.join("thing"))];
        let report = in_time(move || finish_copies(&begun, &Control::new()));
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(fs::read_to_string(dst.join("thing/a")).unwrap(), "aaa");
        let there = fs::symlink_metadata(dst.join("thing/pipe")).unwrap();
        assert!(there.file_type().is_fifo());

        // A file of the pipe's name is not taken for the pipe, though
        // neither has anything in it.
        fs::create_dir_all(dst.join("other")).unwrap();
        write(&dst.join("other/pipe"), "");
        let begun = vec![(src.join("thing"), dst.join("other"))];
        let report = in_time(move || finish_copies(&begun, &Control::new()));
        assert!(matches!(
            report.failed.as_slice(),
            [(_, Error::AlreadyExists(_))]
        ));
    }

    #[test]
    fn a_device_is_refused_and_not_read() {
        // It is only looked at. Read, this one would never end.
        let device = PathBuf::from("/dev/zero");
        if fs::symlink_metadata(&device).is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().to_path_buf();
        let report = in_time(move || copy_into(&[device], &to, &Control::new()));
        assert!(matches!(report.failed.as_slice(), [(_, Error::Device(_))]));
        assert_eq!(
            report.failed[0].1.to_string(),
            "/dev/zero: a device cannot be copied"
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
