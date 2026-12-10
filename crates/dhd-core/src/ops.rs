//! File operations. Every function here blocks; callers run them off the UI
//! thread.

use std::ffi::{OsStr, OsString};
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

/// How often a paused operation looks to see whether it may go on.
const PAUSE_LOOK: std::time::Duration = std::time::Duration::from_millis(40);

/// The link between a running operation and whoever started it: the
/// operation reports how far it has got, and the starter can ask it to stop.
/// Share it between threads in an `Arc`.
#[derive(Debug, Default)]
pub struct Control {
    cancelled: AtomicBool,
    /// Asked to wait where it is until let go on.
    paused: AtomicBool,
    items: AtomicUsize,
    bytes: AtomicU64,
    /// How many bytes there are to write in all, once that is known: none
    /// means not known.
    total: AtomicU64,
    /// The name of what is being worked on now.
    doing: Mutex<Option<String>>,
    /// For tests that stop an operation at every place it can be stopped:
    /// how often it has been asked whether to stop, and at which asking
    /// the answer becomes yes of itself. At nought, never.
    #[cfg(test)]
    looks: AtomicUsize,
    #[cfg(test)]
    stop_at: AtomicUsize,
    /// For tests that have every write fail in turn: how many places where
    /// something is written have been come to, and at which of them the
    /// disk is said to be full. At nought, at none.
    #[cfg(test)]
    writes: AtomicUsize,
    #[cfg(test)]
    fail_at: AtomicUsize,
    /// For tests of a drive that cannot keep some things: the names it
    /// will not have.
    #[cfg(test)]
    unkept: Mutex<Vec<OsString>>,
}

impl Control {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets how many bytes have been written so far.
    pub fn set_bytes(&self, bytes: u64) {
        self.bytes.store(bytes, Ordering::Relaxed);
    }

    /// Adds to how many bytes have been written, or read.
    pub(crate) fn add_bytes(&self, bytes: u64) {
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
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

    /// Asks the operation to wait where it is: at the next place it could
    /// be stopped, which within a big file is every few mebibytes. Nothing
    /// is undone and nothing is lost; [`Control::resume`] lets it go on.
    pub fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
    }

    /// Lets a paused operation go on.
    pub fn resume(&self) {
        self.paused.store(false, Ordering::Relaxed);
    }

    /// Whether it has been asked to wait. Asked to stop, it is not
    /// waiting any more: it is stopping.
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed) && !self.cancelled.load(Ordering::Relaxed)
    }

    /// For the operation itself: waits here while it is paused, then says
    /// whether it is to stop. Whoever watches an operation asks
    /// [`Control::is_cancelled`], which never waits.
    pub(crate) fn stopped(&self) -> bool {
        while self.is_paused() {
            std::thread::sleep(PAUSE_LOOK);
        }
        self.is_cancelled()
    }

    pub fn is_cancelled(&self) -> bool {
        #[cfg(test)]
        if self.looks.fetch_add(1, Ordering::Relaxed) + 1 == self.stop_at.load(Ordering::Relaxed) {
            self.cancel();
        }
        self.cancelled.load(Ordering::Relaxed)
    }

    /// Called before each thing an operation writes, with where. It does
    /// nothing, but in a test it can stand in for the disk and refuse.
    #[cfg(not(test))]
    #[inline(always)]
    fn before_writing(&self, _at: &Path) -> Result<()> {
        Ok(())
    }

    #[cfg(test)]
    fn before_writing(&self, at: &Path) -> Result<()> {
        let name = at.file_name().unwrap_or_default();
        if self.unkept.lock().unwrap().iter().any(|no| no == name) {
            return Err(Error::Unkept {
                path: at.to_path_buf(),
                what: "a name like this",
            });
        }
        if self.writes.fetch_add(1, Ordering::Relaxed) + 1 == self.fail_at.load(Ordering::Relaxed) {
            return Err(Error::io(at, io::Error::from(io::ErrorKind::StorageFull)));
        }
        Ok(())
    }

    /// One for which the `write`th thing written fails, the disk being
    /// full.
    #[cfg(test)]
    pub(crate) fn failing_at(write: usize) -> Self {
        let control = Self::new();
        control.fail_at.store(write, Ordering::Relaxed);
        control
    }

    /// One for which nothing of any of these names can be made, as on a
    /// drive that cannot keep such a thing.
    #[cfg(test)]
    pub(crate) fn refusing(names: &[&str]) -> Self {
        let control = Self::new();
        *control.unkept.lock().unwrap() = names.iter().map(OsString::from).collect();
        control
    }

    /// Whether it got as far as the write that was to fail.
    #[cfg(test)]
    pub(crate) fn has_failed(&self) -> bool {
        self.writes.load(Ordering::Relaxed) >= self.fail_at.load(Ordering::Relaxed)
    }

    /// One that stops of itself the `look`th time it is asked whether to.
    #[cfg(test)]
    pub(crate) fn stopping_at(look: usize) -> Self {
        let control = Self::new();
        control.stop_at.store(look, Ordering::Relaxed);
        control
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
        if self.stopped() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// What was left out of a copy, and why each.
pub type Left = Vec<(PathBuf, Error)>;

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
    /// For copies: what inside a folder was not copied with the rest of
    /// it, because where it was going cannot keep such a thing: a link on
    /// a drive in FAT, a name with a `?` in it there. The folder itself is
    /// among the `done`, as whole as it can be there.
    pub left_out: Left,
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
        self.left_out.extend(more.left_out);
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
        if control.stopped() {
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
    /// [`Clash::Replace`], for going on with one that could not finish:
    /// a file that is there already with the length and the date of the
    /// one coming is left as it is. It is, as like as not, the copy the
    /// first try made, and putting it in the bin to copy it again would
    /// fill the bin with the room that ran out.
    ReplaceUnlike,
    /// It is left where it was.
    Skip,
}

impl Clash {
    /// The way to try again what this way could not finish.
    #[must_use]
    pub fn going_on(self) -> Self {
        match self {
            Self::Replace => Self::ReplaceUnlike,
            other => other,
        }
    }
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
        let link = unique_destination(dest_dir, name);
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
                copy_tidily(source, dest, control, Some(&mut report.left_out))?;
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
    let wanted = dest_dir.join(name);
    let taken = fs::symlink_metadata(&wanted).is_ok();
    match clash {
        Some((Clash::Skip, _)) if taken && !already_there => {
            report.skipped.push(source.to_path_buf());
        }
        Some((clash @ (Clash::Replace | Clash::ReplaceUnlike), bin)) if taken && !already_there => {
            let leave_alike = clash == Clash::ReplaceUnlike;
            merge(source, &wanted, way, bin, leave_alike, control, report)?;
            report.done.push(wanted);
        }
        _ => {
            let dest = unique_destination(dest_dir, name);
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
    // What is still part-made at the end is still begun: going on once
    // more goes on with it where it is, and starts no second copy beside.
    let part_made = |pair: &&(PathBuf, PathBuf)| fs::symlink_metadata(&pair.1).is_ok();
    for (index, (source, dest)) in begun.iter().enumerate() {
        if control.stopped() {
            report.cancelled = true;
            let rest = begun[index..].iter().filter(part_made);
            report.begun.extend(rest.cloned());
            break;
        }
        control.set_doing(source);
        let left = match way {
            Way::Copy => Some(&mut report.left_out),
            Way::Move => None,
        };
        match fill(source, dest, way, control, left) {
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
                let rest = begun[index..].iter().filter(part_made);
                report.begun.extend(rest.cloned());
                break;
            }
            Err(error) => {
                report.failed.push((source.clone(), error));
                report
                    .begun
                    .extend(Some(&begun[index]).filter(part_made).cloned());
            }
        }
        control.item_done();
    }
    report
}

/// Makes `dest` a whole copy of `source`, given that a copy was begun
/// there. With somewhere to note it, what cannot be kept there is left out
/// as it is from any copy.
fn fill(
    source: &Path,
    dest: &Path,
    way: Way,
    control: &Control,
    mut left: Option<&mut Left>,
) -> Result<()> {
    control.check()?;
    let Ok(there) = fs::symlink_metadata(dest) else {
        // It never got this far: as for the first time.
        return match way {
            Way::Copy => copy_tidily(source, dest, control, left),
            Way::Move => move_to(source, dest, control),
        };
    };
    let meta = fs::symlink_metadata(source).map_err(|e| Error::io(source, e))?;
    if meta.is_dir() && there.is_dir() {
        for item in fs::read_dir(source).map_err(|e| Error::io(source, e))? {
            let item = item.map_err(|e| Error::io(source, e))?;
            let (from, to) = (item.path(), dest.join(item.file_name()));
            let filled = fill(&from, &to, way, control, left.as_deref_mut());
            leaving_out(filled, from, left.as_deref_mut(), control)?;
        }
        // As the copy would have left it, had it got to the end.
        keep_permissions(dest, &meta)?;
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

/// Whether what is at `dest` is what a copy of `source` would be: a file
/// of its length and its date, to the two seconds a drive in FAT keeps,
/// or a link to the same place. Never a folder: those are gone into.
fn alike(source: &Path, dest: &Path) -> bool {
    let (Ok(coming), Ok(there)) = (fs::symlink_metadata(source), fs::symlink_metadata(dest)) else {
        return false;
    };
    if coming.is_file() && there.is_file() {
        let (Ok(its), Ok(theirs)) = (coming.modified(), there.modified()) else {
            return false;
        };
        let apart = its
            .duration_since(theirs)
            .unwrap_or_else(|earlier| earlier.duration());
        return coming.len() == there.len() && apart <= crate::compare::SLACK;
    }
    coming.file_type().is_symlink()
        && there.file_type().is_symlink()
        && fs::read_link(source).is_ok_and(|to| fs::read_link(dest).is_ok_and(|other| other == to))
}

/// Whether two files hold the same, read through to be sure of it.
fn same_contents(one: &Path, other: &Path, control: &Control) -> Result<bool> {
    use std::os::unix::fs::OpenOptionsExt;

    // Opened so as never to wait, should either have been swapped for a
    // pipe since it was looked at.
    let open = |path: &Path| -> Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
            .open(path)
            .map_err(|e| Error::io(path, e))?;
        match file.metadata() {
            Ok(opened) if opened.is_file() => Ok(file),
            _ => {
                let changed = io::Error::new(io::ErrorKind::InvalidInput, "it is no longer a file");
                Err(Error::io(path, changed))
            }
        }
    };
    let (mut one_file, mut other_file) = (open(one)?, open(other)?);
    let (mut piece, mut beside) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        control.check()?;
        let read = one_file.read(&mut piece).map_err(|e| Error::io(one, e))?;
        // As much of the other as there was of the one, however it comes.
        let mut had = 0;
        while had < read {
            match other_file.read(&mut beside[had..read]) {
                Ok(0) => return Ok(false),
                Ok(more) => had += more,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(Error::io(other, error)),
            }
        }
        if read == 0 {
            // The one is at its end: so must the other be.
            let more = other_file.read(&mut beside[..1]);
            return Ok(more.map_err(|e| Error::io(other, e))? == 0);
        }
        if piece[..read] != beside[..read] {
            return Ok(false);
        }
    }
}

/// Puts `source` at `dest` whatever is there: a folder onto a folder goes
/// in beside what that holds, and anything else that is in the way goes to
/// the bin first.
///
/// With `leave_alike`, which is for going on with what could not finish, a
/// file or a link that is there and is [`alike`] is left there. A copy
/// goes by that alone, as nothing is taken away either side. A move takes
/// the source away, so it reads both through first, and replaces as ever
/// if they turn out not to hold the same.
fn merge(
    source: &Path,
    dest: &Path,
    way: Way,
    bin: &dyn Bin,
    leave_alike: bool,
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
            let (from, onto) = (item.path(), dest.join(item.file_name()));
            let merged = merge(&from, &onto, way, bin, leave_alike, control, report);
            let left = match way {
                Way::Copy => Some(&mut report.left_out),
                Way::Move => None,
            };
            leaving_out(merged, from, left, control)?;
        }
        // Everything in it has gone across, so it is empty and goes too.
        if way == Way::Move {
            fs::remove_dir(source).map_err(|e| Error::io(source, e))?;
        }
        return Ok(());
    }
    if leave_alike && alike(source, dest) {
        let is_file = fs::symlink_metadata(source).is_ok_and(|meta| meta.is_file());
        match way {
            Way::Copy => {
                // It was counted in what there was to do, and is done.
                control
                    .bytes
                    .fetch_add(weight_of(source), Ordering::Relaxed);
                return Ok(());
            }
            Way::Move if !is_file || same_contents(source, dest, control)? => {
                remove_any(source).map_err(|e| Error::io(source, e))?;
                // Undone, it goes back to where it was like the rest.
                report
                    .moved
                    .push((source.to_path_buf(), dest.to_path_buf()));
                return Ok(());
            }
            Way::Move => {}
        }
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

/// How long a name may be, in bytes, on the file systems of Linux.
const LONGEST_NAME: usize = 255;
/// How much after the last dot is still taken for an extension, dot and
/// all, when a name is numbered.
const LONGEST_EXTENSION: usize = 32;

/// A path in `dest_dir` that does not exist yet: `name` itself, or
/// `stem (1).ext`, `stem (2).ext` and so on.
///
/// A name is bytes, and need not be text: one from an old drive, or made
/// by a program, may be in no encoding at all. It is kept byte for byte,
/// never turned to text and back, which would give the copy another name.
pub fn unique_destination(dest_dir: &Path, name: impl AsRef<OsStr>) -> PathBuf {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    let name = name.as_ref();
    let first = dest_dir.join(name);
    if fs::symlink_metadata(&first).is_err() {
        return first;
    }

    // Split on the last dot, but treat a leading dot (".bashrc") as part of
    // the stem. What follows a dot far from the end is no extension, and
    // is not kept at the cost of the name.
    let bytes = name.as_bytes();
    let (stem, extension) = match bytes.iter().rposition(|byte| *byte == b'.') {
        Some(dot) if dot > 0 && bytes.len() - dot <= LONGEST_EXTENSION => bytes.split_at(dot),
        _ => (bytes, &[][..]),
    };

    (1u32..)
        .map(|n| {
            let number = format!(" ({n})");
            // A name as long as names may be has no room for a number:
            // the end of it gives way, and not through a character.
            let mut room = LONGEST_NAME
                .saturating_sub(number.len() + extension.len())
                .min(stem.len());
            while room > 0 && room < stem.len() && stem[room] & 0xC0 == 0x80 {
                room -= 1;
            }
            let mut numbered = stem[..room].to_vec();
            numbered.extend_from_slice(number.as_bytes());
            numbered.extend_from_slice(extension);
            dest_dir.join(OsString::from_vec(numbered))
        })
        .find(|candidate| fs::symlink_metadata(candidate).is_err())
        .expect("an unused name exists")
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err(Error::InvalidName(name.to_string()));
    }
    Ok(())
}

/// The name of a thing, as it is: see [`unique_destination`].
fn file_name(source: &Path) -> Result<&OsStr> {
    source
        .file_name()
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
            if let Err(error) = copy_tidily(source, dest, control, None) {
                // A move takes all of a thing or none. Where part of it
                // cannot be kept, no going on with it will make it whole,
                // so what was made is taken away again: the thing is where
                // it was, and nowhere else.
                if error.is_for_good() {
                    let _ = remove_made(dest);
                }
                return Err(error);
            }
            control.before_writing(source)?;
            remove_any(source).map_err(|e| Error::io(source, e))
        }
        Err(error) => Err(Error::io(source, error)),
    }
}

/// Copies `source` to `dest`, which must not exist. If the copy is cancelled
/// the part already made is removed again; after any other failure it is
/// left for the user to look at.
///
/// Given somewhere to note it in `left`, what inside a folder cannot be
/// kept at `dest` is left out and the rest copied. Given nowhere, the
/// first such thing fails the copy, as anything else would.
fn copy_tidily(
    source: &Path,
    dest: &Path,
    control: &Control,
    mut left: Option<&mut Left>,
) -> Result<()> {
    let noted = left.as_deref().map_or(0, Vec::len);
    let result = copy_recursive(source, dest, control, left.as_deref_mut());
    if matches!(result, Err(Error::Cancelled)) {
        // Best effort: there is nothing more to do if this fails too.
        let _ = remove_made(dest);
        // Nothing of it was left out of a copy that is not there.
        if let Some(left) = left {
            left.truncate(noted);
        }
    }
    result
}

/// What to make of how one thing inside a folder went. With somewhere to
/// note it, a thing that cannot be kept where it was going is noted and
/// passed over, and what is beside it goes on: one link does not keep a
/// folder of photos off a stick. Anything else that went wrong still
/// stops the folder.
fn leaving_out(
    went: Result<()>,
    from: PathBuf,
    left: Option<&mut Left>,
    control: &Control,
) -> Result<()> {
    match (went, left) {
        (Err(error), Some(left)) if error.is_for_good() => {
            // It was counted in what there was to do, and is done with.
            control.bytes.fetch_add(weight_of(&from), Ordering::Relaxed);
            left.push((from, error));
            Ok(())
        }
        (went, _) => went,
    }
}

/// What copying all of this would have written.
fn weight_of(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return file_weight(&meta);
    }
    let inside = fs::read_dir(path).into_iter().flatten().flatten();
    inside.map(|item| weight_of(&item.path())).sum()
}

/// What failing to make something at `dest` comes to. Some refusals are
/// the drive's, for what the thing is, and are said so: `kind` is what was
/// being made, where that is something not every drive can keep. The rest
/// is passed on as it came.
fn not_made(dest: &Path, kind: Option<&'static str>, error: io::Error) -> Error {
    use rustix::io::Errno;

    let is = |errno: Errno| error.raw_os_error() == Some(errno.raw_os_error());
    let what = if is(Errno::INVAL) || is(Errno::ILSEQ) {
        // FAT and its kin on a `?`, a `:`, a space at the end, or a name
        // that is not text.
        Some("a name like this")
    } else if is(Errno::NAMETOOLONG) {
        Some("a name this long")
    } else if is(Errno::PERM) || error.kind() == io::ErrorKind::Unsupported {
        // Not "you may not", which is another number: "there is no such
        // thing here".
        kind
    } else {
        None
    };
    match what {
        Some(what) => Error::Unkept {
            path: dest.to_path_buf(),
            what,
        },
        None => Error::io(dest, error),
    }
}

/// Removes what this operation made a moment ago, whatever it is like. The
/// copy of a folder that may not be written to may not be written to
/// either, once it is done, and nothing can then be taken out of it: a
/// copy stopped after that would be left there, part of one, with nothing
/// said. What was made here is this operation's to open and take away.
fn remove_made(path: &Path) -> io::Result<()> {
    match remove_any(path) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            open_up(path);
            remove_any(path)
        }
        other => other,
    }
}

/// Lets the folders at and under `path` be gone into and changed by
/// whoever owns them.
fn open_up(path: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if !meta.is_dir() {
        return;
    }
    let mode = meta.permissions().mode();
    if mode & 0o700 != 0o700 {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o700));
    }
    for item in fs::read_dir(path).into_iter().flatten().flatten() {
        open_up(&item.path());
    }
}

fn copy_recursive(
    source: &Path,
    dest: &Path,
    control: &Control,
    mut left: Option<&mut Left>,
) -> Result<()> {
    control.check()?;
    let meta = fs::symlink_metadata(source).map_err(|e| Error::io(source, e))?;

    if meta.file_type().is_symlink() {
        let target = fs::read_link(source).map_err(|e| Error::io(source, e))?;
        control.before_writing(dest)?;
        std::os::unix::fs::symlink(target, dest).map_err(|e| not_made(dest, Some("a link"), e))?;
    } else if meta.is_dir() {
        control.before_writing(dest)?;
        fs::create_dir(dest).map_err(|e| not_made(dest, None, e))?;
        for item in fs::read_dir(source).map_err(|e| Error::io(source, e))? {
            let item = item.map_err(|e| Error::io(source, e))?;
            let (from, to) = (item.path(), dest.join(item.file_name()));
            let copied = copy_recursive(&from, &to, control, left.as_deref_mut());
            leaving_out(copied, from, left.as_deref_mut(), control)?;
        }
        control.before_writing(dest)?;
        keep_permissions(dest, &meta)?;
        // Last, since putting things into it counts as changing it.
        if let Ok(folder) = File::open(dest) {
            keep_date(&folder, &meta);
        }
    } else if meta.is_file() {
        copy_file(source, dest, &meta, control)?;
    } else {
        control.before_writing(dest)?;
        copy_special(source, dest, &meta)?;
    }
    Ok(())
}

/// Gives a copy the permissions of its source. Some places cannot hold
/// them: a drive in FAT, as most sticks and cards are, has no such thing,
/// and a phone will not be told. The copy is no less a copy for that, so
/// there it is left with what the place gives it.
fn keep_permissions(dest: &Path, source: &fs::Metadata) -> Result<()> {
    match fs::set_permissions(dest, source.permissions()) {
        Err(error)
            if !matches!(
                error.kind(),
                io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported
            ) =>
        {
            Err(Error::io(dest, error))
        }
        _ => Ok(()),
    }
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
    let (kind, what) = if kind.is_fifo() {
        (FileType::Fifo, "a pipe")
    } else if kind.is_socket() {
        (FileType::Socket, "a socket")
    } else {
        return Err(Error::Device(source.to_path_buf()));
    };
    mknodat(CWD, dest, kind, Mode::from_raw_mode(meta.mode()), 0)
        .map_err(|e| not_made(dest, Some(what), e.into()))?;
    // What was asked for is cut down to what new files are allowed here.
    keep_permissions(dest, meta)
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
    control.before_writing(dest)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|e| not_made(dest, None, e))?;

    let mut fill = || -> Result<()> {
        use rustix::fs::{SeekFrom, seek};
        use std::io::Seek;

        // A file may claim more room than it has ever been given: the
        // image of a disk, a download not yet filled in. What was never
        // written reads as noughts and takes no room. Only what is there
        // is copied, and the gaps are left as gaps, so that the copy takes
        // no more room than the file does.
        let mut at = 0u64;
        loop {
            control.check()?;
            // Where there is next something to read, and where that ends.
            let (start, end) = match seek(&input, SeekFrom::Data(at)) {
                Ok(start) => match seek(&input, SeekFrom::Hole(start)) {
                    Ok(end) => (start, end),
                    Err(_) => (start, u64::MAX),
                },
                // Nothing more: a gap to the end, or the end itself.
                Err(rustix::io::Errno::NXIO) => break,
                // This place cannot say. Then all of it is read.
                Err(_) => (at, u64::MAX),
            };
            control.bytes.fetch_add(start - at, Ordering::Relaxed);
            for file in [&mut input, &mut output] {
                file.seek(io::SeekFrom::Start(start))
                    .map_err(|e| Error::io(source, e))?;
            }
            at = start;
            while at < end {
                control.check()?;
                let most = COPY_CHUNK.min(end - at);
                let copied =
                    io::copy(&mut (&mut input).take(most), &mut output).map_err(|error| {
                        // One word for both ends: which of them it was is
                        // told by what went wrong.
                        let writing = matches!(
                            error.kind(),
                            io::ErrorKind::StorageFull
                                | io::ErrorKind::QuotaExceeded
                                | io::ErrorKind::FileTooLarge
                                | io::ErrorKind::ReadOnlyFilesystem
                        );
                        Error::io(if writing { dest } else { source }, error)
                    })?;
                if copied == 0 {
                    // The end, sooner than was said: it has been cut short
                    // since it was looked at.
                    break;
                }
                at += copied;
                control.bytes.fetch_add(copied, Ordering::Relaxed);
                control.before_writing(dest)?;
            }
            if end == u64::MAX {
                break;
            }
        }
        // A gap at the end is the last of the file all the same.
        let whole = input.metadata().map_or(at, |now| now.len());
        if whole > at {
            control.before_writing(dest)?;
            output.set_len(whole).map_err(|e| Error::io(dest, e))?;
            control.bytes.fetch_add(whole - at, Ordering::Relaxed);
        }
        control.before_writing(dest)?;
        keep_permissions(dest, meta)?;
        keep_date(&output, meta);
        Ok(())
    };
    let filled = fill();
    if filled.is_err() {
        // Part of a file under the whole file's name is worse than none:
        // it looks like the file. It was made here a moment ago, so it is
        // this copy's to take away again.
        let _ = fs::remove_file(dest);
    }
    filled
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
    use crate::undo::FolderBin;
    use std::collections::BTreeMap;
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
    fn a_name_as_long_as_names_may_be_still_gets_a_number() {
        let dir = tempfile::tempdir().unwrap();
        let numbered = |name: &str| {
            write(&dir.path().join(name), "first");
            let report = copy_into(&[dir.path().join(name)], dir.path(), &Control::new());
            assert!(report.is_clean(), "{:?}", report.failed);
            let copy = report.done[0]
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .to_string();
            assert_eq!(fs::read_to_string(&report.done[0]).unwrap(), "first");
            copy
        };
        // The end of the name gives way to the number, and the extension
        // stays.
        let long = "n".repeat(251) + ".txt";
        assert_eq!(numbered(&long), "n".repeat(247) + " (1).txt");
        assert_eq!(numbered(&long), "n".repeat(247) + " (2).txt");
        // Not through a character: é is two bytes, and 125 of them with
        // the extension leave one byte of room, which is not enough for
        // half of one.
        let wide = "é".repeat(125) + ".txt";
        assert_eq!(numbered(&wide), "é".repeat(123) + " (1).txt");
        // With no extension, and with a dot too far from the end to be one.
        let plain = "p".repeat(255);
        assert_eq!(numbered(&plain), "p".repeat(251) + " (1)");
        let dotted = format!("v1.{}", "d".repeat(252));
        assert_eq!(numbered(&dotted), format!("v1.{} (1)", "d".repeat(248)));
        // A name with room to spare is numbered as it ever was.
        assert_eq!(numbered("short.tar.gz"), "short.tar (1).gz");
    }

    #[test]
    fn what_is_left_out_is_counted_as_done_with() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir_all(&dst).unwrap();
        let thing = part_unkeepable(&src);
        write(&thing.join("deep/no/big.bin"), &"b".repeat(4096));

        let control = Control::refusing(&UNKEEPABLE);
        let report = copy_into(std::slice::from_ref(&thing), &dst, &control);
        assert_eq!(report.left_out.len(), 3);
        // The bar comes to its end, though not all of it was written.
        assert!(control.bytes_total().is_some_and(|total| total > 4096));
        assert_eq!(Some(control.bytes_done()), control.bytes_total());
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
        within(10, work)
    }

    /// As [`in_time`], with so many seconds to answer in.
    fn within<T: Send + 'static>(seconds: u64, work: impl FnOnce() -> T + Send + 'static) -> T {
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tell.send(work());
        });
        told.recv_timeout(std::time::Duration::from_secs(seconds))
            .expect("it waited on something it should never have waited on")
    }

    #[test]
    fn a_paused_operation_waits_where_it_is_and_goes_on_or_stops_when_told() {
        use std::sync::Arc;
        use std::time::Duration;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let sources: Vec<PathBuf> = (0..6)
            .map(|n| {
                let path = root.join(format!("file-{n}"));
                fs::write(&path, vec![n as u8; 3 * COPY_CHUNK as usize / 2]).unwrap();
                path
            })
            .collect();
        fs::create_dir(root.join("into")).unwrap();
        fs::create_dir(root.join("other")).unwrap();

        // Paused before it has begun, it does nothing at all.
        let control = Arc::new(Control::new());
        control.pause();
        assert!(control.is_paused());
        let copying = std::thread::spawn({
            let (sources, into, control) = (sources.clone(), root.join("into"), control.clone());
            move || copy_into(&sources, &into, &control)
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(!copying.is_finished());
        assert_eq!(fs::read_dir(root.join("into")).unwrap().count(), 0);
        assert_eq!(control.bytes_done(), 0);

        // Let go on, it does all of it, and what it made is whole.
        control.resume();
        let report = in_time(move || copying.join().unwrap());
        assert!(
            report.is_clean() && !report.cancelled,
            "{:?}",
            report.failed
        );
        assert_eq!(report.done.len(), 6);
        for source in &sources {
            let copy = root.join("into").join(source.file_name().unwrap());
            assert_eq!(fs::read(source).unwrap(), fs::read(copy).unwrap());
        }

        // Paused part of the way through a file, it stays there: no more
        // is written however long it is left.
        let control = Arc::new(Control::new());
        let copying = std::thread::spawn({
            let (sources, into, control) = (sources.clone(), root.join("other"), control.clone());
            move || copy_into(&sources, &into, &control)
        });
        // There is no saying from here how far it has got: wherever that
        // is, once paused it gets no further.
        control.pause();
        std::thread::sleep(Duration::from_millis(150));
        let so_far = control.bytes_done();
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(control.bytes_done(), so_far);

        // Stopped while paused, it stops: it does not wait to be let go on.
        if !copying.is_finished() {
            control.cancel();
            assert!(!control.is_paused());
            let report = in_time(move || copying.join().unwrap());
            assert!(report.cancelled);
            assert!(report.done.len() < 6);
        }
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

    #[test]
    fn a_name_that_is_not_text_is_kept_byte_for_byte() {
        use std::os::unix::ffi::OsStrExt;

        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        for name in ["src", "copies", "links", "moved", "bin"] {
            fs::create_dir(at(name)).unwrap();
        }
        // Latin-1, as an old drive might have it: not UTF-8.
        let odd = OsStr::from_bytes(b"caf\xe9.txt");
        let numbered = OsStr::from_bytes(b"caf\xe9 (1).txt");
        write(&at("src").join(odd), "x");
        let source = vec![at("src").join(odd)];
        let names = |folder: &str| -> Vec<OsString> {
            let mut names: Vec<OsString> = fs::read_dir(at(folder))
                .unwrap()
                .map(|item| item.unwrap().file_name())
                .collect();
            names.sort();
            names
        };

        // A copy, and a second beside it with a number put in.
        let report = copy_into(&source, &at("copies"), &Control::new());
        assert_eq!(report.done, [at("copies").join(odd)]);
        let report = copy_into(&source, &at("copies"), &Control::new());
        assert_eq!(report.done, [at("copies").join(numbered)]);
        assert_eq!(names("copies"), [numbered, odd]);

        // What is replaced goes to the bin under its own name.
        let bin = FolderBin::new(at("bin"));
        let control = Control::new();
        let report = copy_into_with(&source, &at("copies"), Clash::Replace, &bin, &control);
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(names("bin"), [odd]);

        // A link, and a move.
        let report = link_into(&source, &at("links"), &Control::new());
        assert_eq!(report.done, [at("links").join(odd)]);
        let report = move_into(&source, &at("moved"), &Control::new());
        assert_eq!(report.done, [at("moved").join(odd)]);
        assert_eq!(names("moved"), [odd]);
        assert!(names("src").is_empty());
    }

    /// Everything at and under `root`: each path from it, with what is
    /// there and all of it that a copy is to keep.
    fn snapshot(root: &Path) -> BTreeMap<PathBuf, String> {
        use std::os::unix::fs::{FileTypeExt, PermissionsExt};

        fn walk(root: &Path, at: &Path, all: &mut BTreeMap<PathBuf, String>) {
            let meta = fs::symlink_metadata(at).unwrap();
            let kind = meta.file_type();
            let mode = meta.permissions().mode() & 0o777;
            let what = if kind.is_symlink() {
                format!("link to {:?}", fs::read_link(at).unwrap())
            } else if kind.is_dir() {
                for item in fs::read_dir(at).unwrap() {
                    walk(root, &item.unwrap().path(), all);
                }
                format!("folder {mode:o} {:?}", meta.modified().unwrap())
            } else if kind.is_fifo() {
                format!("pipe {mode:o}")
            } else {
                let bytes = fs::read(at).unwrap();
                // FNV-1a: enough to tell one file's contents from another's.
                let sum = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |sum, byte| {
                    (sum ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
                });
                let changed = meta.modified().unwrap();
                format!("file {mode:o} {changed:?} {} {sum:x}", bytes.len())
            };
            all.insert(at.strip_prefix(root).unwrap().to_path_buf(), what);
        }
        let mut all = BTreeMap::new();
        walk(root, root, &mut all);
        all
    }

    /// Three things to copy or move, with one of everything awkward in
    /// them: a file longer than is copied in one piece, folders in folders
    /// and an empty one, links that lead somewhere and nowhere, a pipe, a
    /// file that may not be written, and names that are hard to carry.
    fn awkward(root: &Path) -> Vec<PathBuf> {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::PermissionsExt;

        let thing = root.join("thing");
        fs::create_dir_all(thing.join("deep/er/est")).unwrap();
        fs::create_dir(thing.join("empty")).unwrap();
        write(&thing.join("a.txt"), "aaa");
        write(&thing.join("deep/er/est/leaf"), "leaf");
        write(&thing.join(OsStr::from_bytes(b"caf\xe9.txt")), "odd");
        write(&thing.join(" spaces and\na new line"), "spaced");
        let long: Vec<u8> = (0..COPY_CHUNK + 4096).map(|n| (n % 251) as u8).collect();
        fs::write(thing.join("long.bin"), long).unwrap();
        // Contents, a gap, contents again, and a gap to the end.
        {
            use std::io::{Seek, SeekFrom};
            let mut holed = File::create(thing.join("holed.bin")).unwrap();
            holed.write_all(&[b'h'; 4096]).unwrap();
            holed.seek(SeekFrom::Start(1 << 20)).unwrap();
            holed.write_all(&[b'o'; 4096]).unwrap();
            holed.set_len((1 << 20) + (1 << 19)).unwrap();
        }
        write(&thing.join("sealed.txt"), "sealed");
        let sealed = fs::Permissions::from_mode(0o444);
        fs::set_permissions(thing.join("sealed.txt"), sealed).unwrap();
        std::os::unix::fs::symlink("a.txt", thing.join("link")).unwrap();
        std::os::unix::fs::symlink("nowhere", thing.join("deep/broken")).unwrap();
        pipe(&thing.join("deep/pipe"), 0o600);
        write(&root.join("lone.txt"), "lone");
        fs::create_dir(root.join("other")).unwrap();
        write(&root.join("other/x"), "x");
        vec![thing, root.join("lone.txt"), root.join("other")]
    }

    /// A folder on another file system than the one tests' folders are
    /// made on, where there is one to be had: the build's own folder is on
    /// a disk, and the others are as a rule kept in memory.
    fn elsewhere(than: &Path) -> Option<tempfile::TempDir> {
        use std::os::unix::fs::MetadataExt;

        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let dir = tempfile::tempdir_in(target).ok()?;
        let other = fs::metadata(dir.path()).ok()?.dev() != fs::metadata(than).ok()?.dev();
        other.then_some(dir)
    }

    #[test]
    fn a_copy_stopped_anywhere_leaves_whole_copies_or_none() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir(&src).unwrap();
        let sources = awkward(&src);
        let before = snapshot(&src);

        let mut stops = 0;
        for look in 1.. {
            let dst = dir.path().join(format!("dst-{look}"));
            fs::create_dir(&dst).unwrap();
            let report = copy_into(&sources, &dst, &Control::stopping_at(look));
            let why = format!("stopped at look {look}");

            assert_eq!(snapshot(&src), before, "the sources changed, {why}");
            assert!(report.failed.is_empty(), "{:?}, {why}", report.failed);
            // What is there is what was finished, each as its source is:
            // of the one it stopped in, nothing is left.
            let mut there: Vec<PathBuf> = fs::read_dir(&dst)
                .unwrap()
                .map(|item| item.unwrap().path())
                .collect();
            there.sort();
            let mut made = report.made.clone();
            made.sort();
            assert_eq!(there, made, "{why}");
            for copy in &made {
                let source = src.join(copy.file_name().unwrap());
                assert_eq!(snapshot(copy), snapshot(&source), "{why}");
            }
            fs::remove_dir_all(&dst).unwrap();
            if !report.cancelled {
                assert_eq!(made.len(), sources.len());
                break;
            }
            stops += 1;
        }
        // It was stopped in the adding up, between things, in folders and
        // part-way through the long file.
        assert!(stops > 15, "{stops}");
    }

    #[test]
    fn a_move_to_another_drive_stopped_anywhere_loses_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let Some(other) = elsewhere(dir.path()) else {
            return;
        };

        let mut stops = 0;
        for look in 1.. {
            let src = dir.path().join(format!("src-{look}"));
            let dst = other.path().join(format!("dst-{look}"));
            fs::create_dir(&src).unwrap();
            fs::create_dir(&dst).unwrap();
            let sources = awkward(&src);
            let before: Vec<_> = sources.iter().map(|source| snapshot(source)).collect();
            let report = move_into(&sources, &dst, &Control::stopping_at(look));
            let why = format!("stopped at look {look}");

            assert!(report.failed.is_empty(), "{:?}, {why}", report.failed);
            // Each thing is whole in one place and not at all in the
            // other: never part in each, and never in neither.
            for (source, before) in sources.iter().zip(&before) {
                let moved = dst.join(source.file_name().unwrap());
                let went = report.done.contains(&moved);
                let (whole, gone) = if went {
                    (&moved, source)
                } else {
                    (source, &moved)
                };
                assert_eq!(&snapshot(whole), before, "{why}");
                assert!(fs::symlink_metadata(gone).is_err(), "{gone:?}, {why}");
            }
            fs::remove_dir_all(&src).unwrap();
            fs::remove_dir_all(&dst).unwrap();
            if !report.cancelled {
                assert_eq!(report.done.len(), sources.len());
                break;
            }
            stops += 1;
        }
        assert!(stops > 15, "{stops}");
    }

    /// What is in every file at and under these folders, in order: the
    /// same before and after, if nothing was lost and nothing doubled.
    fn contents(roots: &[&Path]) -> Vec<Vec<u8>> {
        fn walk(at: &Path, all: &mut Vec<Vec<u8>>) {
            let meta = fs::symlink_metadata(at).unwrap();
            if meta.is_dir() {
                for item in fs::read_dir(at).unwrap() {
                    walk(&item.unwrap().path(), all);
                }
            } else if meta.is_file() {
                all.push(fs::read(at).unwrap());
            }
        }
        let mut all = Vec::new();
        for root in roots {
            walk(root, &mut all);
        }
        all.sort();
        all
    }

    /// Moves, or copies, the awkward things onto others of their names,
    /// stopping at each place in turn. Where they go has files where files
    /// are coming, a folder where a folder is, and files where a folder
    /// and a link are.
    fn onto_what_is_there(way: Way, trouble: Trouble, dir: &Path, other: &Path) {
        let mut stops = 0;
        for look in 1.. {
            let (src, dst) = (
                dir.join(format!("src-{look}")),
                other.join(format!("dst-{look}")),
            );
            let kept = other.join(format!("bin-{look}"));
            fs::create_dir(&src).unwrap();
            fs::create_dir_all(dst.join("thing/deep/er/est")).unwrap();
            let sources = awkward(&src);
            write(&dst.join("thing/a.txt"), "the a that was there");
            write(
                &dst.join("thing/deep/er/est/leaf"),
                "the leaf that was there",
            );
            write(&dst.join("thing/deep/beside"), "not in the way");
            write(&dst.join("thing/link"), "a file where a link is coming");
            write(&dst.join("thing/empty"), "a file where a folder is coming");
            write(&dst.join("lone.txt"), "the lone that was there");
            write(&dst.join("other"), "a file where a folder is coming, again");
            let bin = FolderBin::new(kept.clone());
            let everywhere = [src.as_path(), dst.as_path(), kept.as_path()];
            fs::create_dir(&kept).unwrap();
            let before = contents(&everywhere);
            let sources_before = snapshot(&src);

            let control = trouble.at(look);
            let report = match way {
                Way::Move => move_into_with(&sources, &dst, Clash::Replace, &bin, &control),
                Way::Copy => copy_into_with(&sources, &dst, Clash::Replace, &bin, &control),
            };
            let why = format!("{trouble:?} at {look}");
            let ended = trouble.did_not_come(&control, &report);
            if trouble == Trouble::Stopped {
                assert!(report.failed.is_empty(), "{:?}, {why}", report.failed);
            }
            let after = contents(&everywhere);
            if way == Way::Copy {
                assert_eq!(snapshot(&src), sources_before, "{why}");
            }
            if way == Way::Move && trouble == Trouble::Stopped {
                // Each file is in one place still: where it was, where it
                // was going, or the bin.
                assert!(after == before, "{why}");
            } else {
                // Each is somewhere still. There may be two of one: a
                // copy, or what a move left of itself when the disk was
                // full, which is there to be gone on with.
                let mut left = after.clone();
                for file in &before {
                    let found = left.iter().position(|other| other == file);
                    left.remove(found.unwrap_or_else(|| panic!("a file is gone, {why}")));
                }
            }
            if ended {
                assert_eq!(report.done.len(), sources.len());
                assert_eq!(
                    fs::read_to_string(dst.join("thing/deep/beside")).unwrap(),
                    "not in the way"
                );
                assert_eq!(fs::read_to_string(dst.join("thing/a.txt")).unwrap(), "aaa");
                assert_eq!(fs::read_to_string(dst.join("other/x")).unwrap(), "x");
                if way == Way::Move {
                    assert_eq!(fs::read_dir(&src).unwrap().count(), 0);
                }
            }
            for folder in [&src, &dst, &kept] {
                fs::remove_dir_all(folder).unwrap();
            }
            if ended {
                break;
            }
            stops += 1;
        }
        assert!(stops > 15, "{stops}");
    }

    /// What goes wrong part-way, at each place in turn that it can.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Trouble {
        /// It is asked to stop.
        Stopped,
        /// The disk is full: what it goes to write next is refused.
        DiskFull,
    }

    impl Trouble {
        fn at(self, place: usize) -> Control {
            match self {
                Self::Stopped => Control::stopping_at(place),
                Self::DiskFull => Control::failing_at(place),
            }
        }

        /// Whether the operation was over before it got to that place: so
        /// that every place has had its turn.
        fn did_not_come(self, control: &Control, report: &Report) -> bool {
            match self {
                Self::Stopped => !report.cancelled,
                Self::DiskFull => !control.has_failed(),
            }
        }
    }

    #[test]
    fn replacing_stopped_anywhere_loses_nothing() {
        let dir = tempfile::tempdir().unwrap();
        onto_what_is_there(Way::Move, Trouble::Stopped, dir.path(), dir.path());
        onto_what_is_there(Way::Copy, Trouble::Stopped, dir.path(), dir.path());
        // A move within one drive writes nothing, so has nothing to fail.
        onto_what_is_there(Way::Copy, Trouble::DiskFull, dir.path(), dir.path());
    }

    #[test]
    fn replacing_on_another_drive_stopped_anywhere_loses_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let Some(other) = elsewhere(dir.path()) else {
            return;
        };
        for trouble in [Trouble::Stopped, Trouble::DiskFull] {
            onto_what_is_there(Way::Move, trouble, dir.path(), other.path());
            onto_what_is_there(Way::Copy, trouble, dir.path(), other.path());
        }
    }

    /// Moves the awkward things, stopping at each place in turn, and takes
    /// back what had gone: all is then as it was. Then moves them all, and
    /// stops the taking back at each place in turn.
    fn there_and_back(dir: &Path, other: &Path) {
        use crate::undo::Undo;

        let bin = FolderBin::new(dir.join("bin"));
        let whole = |sources: &[PathBuf]| -> Vec<_> {
            sources.iter().map(|source| snapshot(source)).collect()
        };
        let mut stops = 0;
        for look in 1.. {
            let (src, dst) = (
                dir.join(format!("src-{look}")),
                other.join(format!("dst-{look}")),
            );
            fs::create_dir(&src).unwrap();
            fs::create_dir(&dst).unwrap();
            let sources = awkward(&src);
            let before = whole(&sources);
            let report = move_into(&sources, &dst, &Control::stopping_at(look));
            if let Some(undo) = Undo::of_moves(&report) {
                let back = undo.apply(&bin, &Control::new());
                assert!(back.is_clean(), "{:?}, stopped at look {look}", back.failed);
            }
            assert_eq!(whole(&sources), before, "stopped at look {look}");
            assert_eq!(fs::read_dir(&dst).unwrap().count(), 0);
            fs::remove_dir_all(&src).unwrap();
            fs::remove_dir_all(&dst).unwrap();
            if !report.cancelled {
                break;
            }
            stops += 1;
        }
        assert!(stops > 0, "{stops}");

        for look in 1.. {
            let (src, dst) = (
                dir.join(format!("src-b{look}")),
                other.join(format!("dst-b{look}")),
            );
            fs::create_dir(&src).unwrap();
            fs::create_dir(&dst).unwrap();
            let sources = awkward(&src);
            let before = whole(&sources);
            let report = move_into(&sources, &dst, &Control::new());
            let undo = Undo::of_moves(&report).unwrap();
            let back = undo.apply(&bin, &Control::stopping_at(look));
            let why = format!("taking back stopped at look {look}");
            assert!(back.failed.is_empty(), "{:?}, {why}", back.failed);
            // Each is whole where it was or where it went, and not in both.
            for (source, before) in sources.iter().zip(&before) {
                let moved = dst.join(source.file_name().unwrap());
                let (whole, gone) = if back.done.contains(source) {
                    (source, &moved)
                } else {
                    (&moved, source)
                };
                assert_eq!(&snapshot(whole), before, "{why}");
                assert!(fs::symlink_metadata(gone).is_err(), "{gone:?}, {why}");
            }
            // What it did not get to is still to take back, and no more
            // than that.
            let rest = undo.rest(&back);
            assert_eq!(rest.is_some(), back.cancelled, "{why}");
            assert_eq!(
                rest.as_ref().map_or(0, Undo::len) + back.done.len(),
                sources.len(),
                "{why}"
            );
            if let Some(rest) = rest {
                assert!(rest.apply(&bin, &Control::new()).is_clean(), "{why}");
            }
            assert_eq!(whole(&sources), before, "{why}");
            assert_eq!(fs::read_dir(&dst).unwrap().count(), 0, "{why}");
            fs::remove_dir_all(&src).unwrap();
            fs::remove_dir_all(&dst).unwrap();
            if !back.cancelled {
                break;
            }
        }
    }

    #[test]
    fn a_move_stopped_anywhere_can_be_taken_back_and_the_taking_back_stopped() {
        let dir = tempfile::tempdir().unwrap();
        there_and_back(dir.path(), dir.path());
    }

    #[test]
    fn a_move_to_another_drive_can_be_taken_back_and_the_taking_back_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let Some(other) = elsewhere(dir.path()) else {
            return;
        };
        there_and_back(dir.path(), other.path());
    }

    /// Numbers that look thrown but come the same for the same seed, so
    /// that a tree that shows something up can be made again.
    struct Dice(u64);

    impl Dice {
        /// A number under `sides`.
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % sides
        }
    }

    /// A name not yet in `taken`: now and then one of the usual trouble,
    /// else any bytes a name may have.
    fn any_name(dice: &mut Dice, taken: &mut Vec<Vec<u8>>) -> OsString {
        use std::os::unix::ffi::OsStringExt;

        loop {
            let name: Vec<u8> = match dice.roll(12) {
                0 => b"-rf".to_vec(),
                1 => b" ".to_vec(),
                2 => b".hidden".to_vec(),
                3 => b"a (1).txt".to_vec(),
                4 => vec![b'n'; 255],
                5 => b"caf\xe9.tar.gz".to_vec(),
                6 => b"...".to_vec(),
                _ => (0..=dice.roll(24))
                    .map(|_| {
                        loop {
                            let byte = dice.roll(256) as u8;
                            if byte != 0 && byte != b'/' {
                                break byte;
                            }
                        }
                    })
                    .collect(),
            };
            if name != b"." && name != b".." && !taken.contains(&name) {
                taken.push(name.clone());
                return OsString::from_vec(name);
            }
        }
    }

    /// Fills `folder` with files, folders, links and pipes as the dice say.
    fn grow(dice: &mut Dice, folder: &Path, depth: u32) {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, SystemTime};

        let mut taken = Vec::new();
        let most = if depth == 0 { 4 } else { 0 };
        for _ in 0..most + dice.roll(5) {
            let at = folder.join(any_name(dice, &mut taken));
            match dice.roll(10) {
                0..=4 => {
                    let long = match dice.roll(6) {
                        0 => 0,
                        5 => 60_000 + dice.roll(20_000),
                        _ => dice.roll(5000),
                    };
                    let bytes: Vec<u8> = (0..long).map(|_| dice.roll(256) as u8).collect();
                    fs::write(&at, bytes).unwrap();
                    let changed = SystemTime::UNIX_EPOCH + Duration::from_secs(dice.roll(1 << 31));
                    let file = File::options().write(true).open(&at).unwrap();
                    if dice.roll(4) == 0 {
                        // With a gap after what is in it.
                        file.set_len(long + 300_000).unwrap();
                    }
                    file.set_modified(changed).unwrap();
                    let mode = [0o644, 0o600, 0o444, 0o755, 0o640][dice.roll(5) as usize];
                    fs::set_permissions(&at, fs::Permissions::from_mode(mode)).unwrap();
                }
                5 | 6 if depth < 4 => {
                    fs::create_dir(&at).unwrap();
                    grow(dice, &at, depth + 1);
                    let mode = [0o755, 0o700][dice.roll(2) as usize];
                    fs::set_permissions(&at, fs::Permissions::from_mode(mode)).unwrap();
                }
                7 => {
                    // To a neighbour, round in a ring, or nowhere at all.
                    let to: OsString = match dice.roll(5) {
                        0 => "..".into(),
                        1 => ".".into(),
                        2 => "/no/such/place".into(),
                        3 => "nothing of this name".into(),
                        _ => {
                            use std::os::unix::ffi::OsStringExt;
                            OsString::from_vec(taken[0].clone())
                        }
                    };
                    std::os::unix::fs::symlink(to, &at).unwrap();
                }
                8 => pipe(&at, 0o600),
                _ => fs::create_dir(&at).unwrap(),
            }
        }
    }

    #[test]
    fn trees_of_any_shape_come_through_whatever_is_done_to_them() {
        use crate::undo::Undo;

        let dir = tempfile::tempdir().unwrap();
        let other = elsewhere(dir.path());
        let has_cp = std::process::Command::new("cp")
            .arg("--version")
            .output()
            .is_ok_and(|ran| ran.status.success());

        for seed in 1..=60u64 {
            let at = |name: &str| dir.path().join(format!("{name}-{seed}"));
            let why = format!("seed {seed}");
            let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let tree = at("src").join("tree");
            fs::create_dir_all(&tree).unwrap();
            grow(&mut dice, &tree, 0);
            let before = snapshot(&tree);
            let source = vec![tree.clone()];
            for name in ["copies", "theirs", "bin"] {
                fs::create_dir(at(name)).unwrap();
            }

            // A copy is as its source is, and the source as it was. A
            // second beside it is too, under a numbered name.
            let report = copy_into(&source, &at("copies"), &Control::new());
            assert!(report.is_clean(), "{:?}, {why}", report.failed);
            assert_eq!(snapshot(&at("copies").join("tree")), before, "{why}");
            let report = copy_into(&source, &at("copies"), &Control::new());
            assert_eq!(report.done, [at("copies").join("tree (1)")], "{why}");
            assert_eq!(snapshot(&report.done[0]), before, "{why}");
            assert_eq!(snapshot(&tree), before, "{why}");

            // It is what `cp -a` makes of the same, where that is here.
            if has_cp {
                let theirs = std::process::Command::new("cp")
                    .arg("-a")
                    .arg("--")
                    .args([&tree, &at("theirs")])
                    .status()
                    .unwrap();
                assert!(theirs.success(), "{why}");
                assert_eq!(snapshot(&at("theirs").join("tree")), before, "{why}");
            }

            // Stopped somewhere, a copy leaves nothing of itself.
            let look = 1 + dice.roll(40) as usize;
            let report = copy_into(&source, &at("bin"), &Control::stopping_at(look));
            if report.cancelled {
                assert_eq!(fs::read_dir(at("bin")).unwrap().count(), 0, "{why}");
            } else {
                fs::remove_dir_all(at("bin").join("tree")).unwrap();
            }

            // To another drive and back, stopped somewhere on the way out.
            if let Some(other) = &other {
                let look = 1 + dice.roll(40) as usize;
                let report = move_into(&source, other.path(), &Control::stopping_at(look));
                assert!(report.failed.is_empty(), "{:?}, {why}", report.failed);
                if let Some(back) = Undo::of_moves(&report) {
                    assert!(!tree.exists(), "{why}");
                    let back = back.apply(&FolderBin::new(at("bin")), &Control::new());
                    assert!(back.is_clean(), "{:?}, {why}", back.failed);
                }
                assert_eq!(snapshot(&tree), before, "{why}");
                assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0, "{why}");
            }

            // To the bin and out of it again.
            let bin = FolderBin::new(at("bin"));
            let report = trash(&source, &bin, &Control::new());
            assert!(report.is_clean() && !tree.exists(), "{why}");
            let back = Undo::Restore(report.done).apply(&bin, &Control::new());
            assert!(back.is_clean(), "{:?}, {why}", back.failed);
            assert_eq!(snapshot(&tree), before, "{why}");

            // And gone for good, with the copies.
            let all = vec![tree.clone(), at("copies"), at("theirs")];
            let report = delete(&all, &Control::new());
            assert!(report.is_clean(), "{:?}, {why}", report.failed);
            assert!(all.iter().all(|path| !path.exists()), "{why}");
        }
    }

    /// Every file at and under `root` that is not, byte for byte, the file
    /// of its name under `like`.
    fn unlike(root: &Path, like: &Path) -> Vec<PathBuf> {
        fn walk(at: &Path, like: &Path, wrong: &mut Vec<PathBuf>) {
            let meta = fs::symlink_metadata(at).unwrap();
            if meta.is_dir() {
                for item in fs::read_dir(at).unwrap() {
                    let item = item.unwrap();
                    walk(&item.path(), &like.join(item.file_name()), wrong);
                }
            } else if meta.is_file() && fs::read(at).ok() != fs::read(like).ok() {
                wrong.push(at.to_path_buf());
            }
        }
        let mut wrong = Vec::new();
        walk(root, like, &mut wrong);
        wrong
    }

    /// Copies, or moves, the awkward things with the disk full at each
    /// write in turn, and then goes on with what was begun.
    fn with_the_disk_full(way: Way, dir: &Path, other: &Path) {
        let mut failures = 0;
        for write in 1.. {
            let (src, dst) = (
                dir.join(format!("src-{write}")),
                other.join(format!("dst-{write}")),
            );
            fs::create_dir(&src).unwrap();
            fs::create_dir(&dst).unwrap();
            let sources = awkward(&src);
            let before: Vec<_> = sources.iter().map(|source| snapshot(source)).collect();
            let control = Control::failing_at(write);
            let report = match way {
                Way::Copy => copy_into(&sources, &dst, &control),
                Way::Move => move_into(&sources, &dst, &control),
            };
            let why = format!("the disk full at write {write}");

            if control.has_failed() {
                // It is said, of the one thing it happened to, and the
                // others went all the same.
                assert_eq!(report.failed.len(), 1, "{:?}, {why}", report.failed);
                assert!(
                    matches!(&report.failed[0].1, Error::Io { source, .. }
                        if source.kind() == io::ErrorKind::StorageFull),
                    "{}, {why}",
                    report.failed[0].1
                );
                assert_eq!(report.done.len(), sources.len() - 1, "{why}");
                // What it was happening to is all still where it was, and
                // no part of a file is left under the file's name.
                let failed = &report.failed[0].0;
                let which = sources.iter().position(|source| source == failed).unwrap();
                assert_eq!(snapshot(failed), before[which], "{why}");
                let part = dst.join(failed.file_name().unwrap());
                if part.exists() {
                    assert_eq!(unlike(&part, failed), Vec::<PathBuf>::new(), "{why}");
                    assert_eq!(report.begun, [(failed.clone(), part)], "{why}");
                }
                // With room made, going on with it finishes it where it
                // is; had nothing been begun, it is done as if for the
                // first time.
                let more = match (way, report.begun.is_empty()) {
                    (Way::Copy, false) => finish_copies(&report.begun, &Control::new()),
                    (Way::Move, false) => finish_moves(&report.begun, &Control::new()),
                    (Way::Copy, true) => {
                        copy_into(std::slice::from_ref(failed), &dst, &Control::new())
                    }
                    (Way::Move, true) => {
                        move_into(std::slice::from_ref(failed), &dst, &Control::new())
                    }
                };
                assert!(more.is_clean(), "{:?}, {why}", more.failed);
                failures += 1;
            } else {
                assert!(report.is_clean(), "{:?}, {why}", report.failed);
            }

            // Either way it is all there in the end, once each.
            assert_eq!(fs::read_dir(&dst).unwrap().count(), sources.len(), "{why}");
            for (source, before) in sources.iter().zip(&before) {
                let there = dst.join(source.file_name().unwrap());
                assert_eq!(&snapshot(&there), before, "{why}");
                match way {
                    Way::Copy => assert_eq!(&snapshot(source), before, "{why}"),
                    Way::Move => assert!(fs::symlink_metadata(source).is_err(), "{why}"),
                }
            }
            fs::remove_dir_all(&src).unwrap();
            fs::remove_dir_all(&dst).unwrap();
            if !control.has_failed() {
                break;
            }
        }
        assert!(failures > 15, "{failures}");
    }

    #[test]
    fn a_copy_with_the_disk_full_anywhere_can_be_gone_on_with() {
        let dir = tempfile::tempdir().unwrap();
        with_the_disk_full(Way::Copy, dir.path(), dir.path());
    }

    #[test]
    fn a_move_to_another_drive_that_fills_up_anywhere_can_be_gone_on_with() {
        let dir = tempfile::tempdir().unwrap();
        let Some(other) = elsewhere(dir.path()) else {
            return;
        };
        with_the_disk_full(Way::Move, dir.path(), other.path());
    }

    /// Run with `cargo test -p dhd-core -- --ignored --nocapture
    /// a_hundred_thousand` to see what a very full folder costs.
    #[test]
    #[ignore = "timing check, not a correctness test"]
    fn a_hundred_thousand_files_in_one_folder() {
        use crate::listing::{ListOptions, SortKey, list_dir, list_names, sort_entries};

        const MANY: usize = 100_000;
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("many"), dir.path().join("dst"));
        fs::create_dir(&src).unwrap();
        fs::create_dir(&dst).unwrap();
        let timed = |what: &str, started: std::time::Instant| {
            println!("{what:<34} {:>10.1?}", started.elapsed());
        };

        let started = std::time::Instant::now();
        for n in 0..MANY {
            // Names that sort neither as they were made nor as numbers.
            let name = format!(
                "{}-file {n}.{}",
                (n * 7919) % 1000,
                ["txt", "jpg", "rs"][n % 3]
            );
            fs::write(src.join(name), [b'x'; 16]).unwrap();
        }
        timed("making them", started);

        let options = ListOptions::default();
        let started = std::time::Instant::now();
        let mut entries = list_dir(&src, &options).unwrap();
        timed("listing, sorted by name", started);
        assert_eq!(entries.len(), MANY);
        for sort in [SortKey::Size, SortKey::Modified, SortKey::Name] {
            let started = std::time::Instant::now();
            sort_entries(&mut entries, &ListOptions { sort, ..options });
            timed(&format!("sorting again by {sort:?}"), started);
        }
        let started = std::time::Instant::now();
        assert_eq!(list_names(&src, &options).unwrap().len(), MANY);
        timed("names only, as for a side column", started);
        let started = std::time::Instant::now();
        assert_eq!(crate::walk::walk(&src, false, MANY * 2).entries.len(), MANY);
        timed("walking, as the finder does", started);

        let control = Control::new();
        let started = std::time::Instant::now();
        let report = copy_into(std::slice::from_ref(&src), &dst, &control);
        timed("copying the folder", started);
        assert!(report.is_clean());
        assert_eq!(control.bytes_done(), 16 * MANY as u64);
        let started = std::time::Instant::now();
        let all: Vec<PathBuf> = entries.iter().map(|entry| entry.path.clone()).collect();
        let report = copy_into(&all, &dst, &Control::new());
        timed("copying them one by one", started);
        assert_eq!(report.done.len(), MANY);
        let started = std::time::Instant::now();
        assert_eq!(clashes(&all, &dst).len(), MANY);
        timed("seeing which names are taken", started);
        let started = std::time::Instant::now();
        let report = delete(&all, &Control::new());
        timed("deleting them one by one", started);
        assert_eq!(report.done.len(), MANY);
        let started = std::time::Instant::now();
        assert!(delete(std::slice::from_ref(&dst), &Control::new()).is_clean());
        timed("deleting a folder of them", started);
    }

    /// Copying and moving onto a drive of another kind than tests are
    /// otherwise run on: FAT, as sticks and cards are, has no links, no
    /// permissions and no room for some names. What must hold on any of
    /// them: it ends, what is said to be done is there byte for byte, what
    /// is not there is said, no part of a file is left, and the sources
    /// are as they were. The rest is printed, to be read.
    ///
    /// `dist/try-drives.sh` makes small drives of several kinds and runs
    /// this on each. By hand, on a drive of your own:
    /// `DHD_TRY_DRIVE=/run/media/you/STICK cargo test -p dhd-core -- --ignored --nocapture a_drive_of`
    /// It writes only in a folder of its own there, and removes it.
    #[test]
    #[ignore = "needs a drive to try it on: dist/try-drives.sh makes them"]
    fn a_drive_of_another_kind_loses_nothing_and_says_what_it_will_not_take() {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::PermissionsExt;

        let drive = std::env::var_os("DHD_TRY_DRIVE")
            .map(PathBuf::from)
            .expect("DHD_TRY_DRIVE names the drive to try: dist/try-drives.sh sets it");
        let home = tempfile::tempdir().unwrap();
        // Removed when this ends, however it ends.
        let there = tempfile::Builder::new()
            .prefix("dhd-try-")
            .tempdir_in(&drive)
            .unwrap();
        let say = |what: &str, how: String| println!("  {what:<30} {how}");
        let folder = |on: &Path, name: &str| {
            let folder = on.join(name);
            fs::create_dir(&folder).unwrap();
            folder
        };
        let copy = |sources: Vec<PathBuf>, into: &Path| {
            let into = into.to_path_buf();
            within(120, move || copy_into(&sources, &into, &Control::new()))
        };
        let outcome = |report: &Report| match report.failed.first() {
            None => "taken".to_string(),
            Some((_, error)) => format!("refused: {error}"),
        };
        println!("On {}:", drive.display());

        // Plain files, whoever may read and run them: these must all go,
        // on a drive with no notion of that too.
        let (from, to) = (folder(home.path(), "plain"), folder(there.path(), "plain"));
        let mut plain = Vec::new();
        for (name, mode) in [
            ("plain.txt", 0o644),
            ("private.txt", 0o600),
            ("sealed.txt", 0o444),
            ("script.sh", 0o755),
        ] {
            write(&from.join(name), name);
            fs::set_permissions(from.join(name), fs::Permissions::from_mode(mode)).unwrap();
            plain.push(from.join(name));
        }
        let long: Vec<u8> = (0..COPY_CHUNK + 4096).map(|n| (n % 251) as u8).collect();
        fs::write(from.join("long.bin"), long).unwrap();
        plain.push(from.join("long.bin"));
        let report = copy(plain.clone(), &to);
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(unlike(&from, &to), Vec::<PathBuf>::new());
        for source in &plain {
            let copy = to.join(source.file_name().unwrap());
            let (was, is) = (fs::metadata(source).unwrap(), fs::metadata(&copy).unwrap());
            let apart = match (was.modified().unwrap(), is.modified().unwrap()) {
                (was, is) if was == is => "date kept".to_string(),
                (was, is) => {
                    let apart = was.duration_since(is).unwrap_or_else(|gap| gap.duration());
                    format!("date {apart:.1?} out")
                }
            };
            say(
                &source.file_name().unwrap().to_string_lossy(),
                format!(
                    "{:o} became {:o}, {apart}",
                    was.permissions().mode() & 0o777,
                    is.permissions().mode() & 0o777
                ),
            );
        }

        // Names, one at a time. Each goes across whole or is refused: none
        // is called done and is not there.
        let (from, to) = (folder(home.path(), "names"), folder(there.path(), "names"));
        let names: [&[u8]; 14] = [
            b"caf\xe9 not utf-8.txt",
            "caf\u{e9} \u{fc}n\u{ef}.txt".as_bytes(),
            "\u{1f4c1} folder.txt".as_bytes(),
            b"what?.txt",
            b"a:b.txt",
            b"star*.txt",
            b"quote\".txt",
            b"back\\slash.txt",
            b"trailing dot.",
            b"trailing space ",
            b"CON",
            b" new\nline.txt",
            b"UPPER.TXT",
            b"upper.txt",
        ];
        let long_name = vec![b'n'; 255];
        for name in names.iter().copied().chain([long_name.as_slice()]) {
            let source = from.join(OsStr::from_bytes(name));
            fs::write(&source, name).unwrap();
            let report = copy(vec![source.clone()], &to);
            let shown = String::from_utf8_lossy(&name[..name.len().min(28)]).replace('\n', "\\n");
            match report.done.first() {
                Some(done) => {
                    assert!(report.is_clean(), "{:?}", report.failed);
                    assert_eq!(fs::read(done).unwrap(), name, "{shown}");
                    let renamed = done.file_name() != source.file_name();
                    let as_what = match renamed {
                        true => format!(", as {:?}", done.file_name().unwrap()),
                        false => String::new(),
                    };
                    say(&shown, format!("taken{as_what}"));
                }
                None => {
                    assert_eq!(report.failed.len(), 1, "{shown}");
                    say(&shown, outcome(&report));
                }
            }
        }
        // Whatever the drive made of them, as many are there as were said
        // to be, each with what its source has.
        let mut there_now: Vec<Vec<u8>> = fs::read_dir(&to)
            .unwrap()
            .map(|item| fs::read(item.unwrap().path()).unwrap())
            .collect();
        there_now.sort();
        there_now.dedup();
        assert_eq!(there_now.len(), fs::read_dir(&to).unwrap().count());

        // What is not a file, one at a time.
        let (from, to) = (folder(home.path(), "kinds"), folder(there.path(), "kinds"));
        write(&from.join("a.txt"), "aaa");
        std::os::unix::fs::symlink("a.txt", from.join("a link")).unwrap();
        std::os::unix::fs::symlink("nowhere", from.join("a broken link")).unwrap();
        pipe(&from.join("a pipe"), 0o600);
        fs::create_dir(from.join("an empty folder")).unwrap();
        for name in ["a link", "a broken link", "a pipe", "an empty folder"] {
            let report = copy(vec![from.join(name)], &to);
            assert_eq!(report.done.len() + report.failed.len(), 1, "{name}");
            let there = fs::symlink_metadata(to.join(name)).is_ok();
            assert_eq!(there, report.failed.is_empty(), "{name}");
            say(name, outcome(&report));
        }

        // A folder with some of everything. What the drive refuses of it
        // is left out and said, and all the rest of it is there, whole.
        let from = folder(home.path(), "tree");
        let to = folder(there.path(), "tree");
        let sources = awkward(&from);
        let before = snapshot(&from);
        let report = copy(sources.clone(), &to);
        assert_eq!(snapshot(&from), before);
        for source in &sources {
            let copy = to.join(source.file_name().unwrap());
            let name = source.file_name().unwrap().to_string_lossy().into_owned();
            let failed = report.failed.iter().find(|(failed, _)| failed == source);
            if copy.exists() {
                assert_eq!(unlike(&copy, source), Vec::<PathBuf>::new(), "{name}");
            }
            match failed {
                None => {
                    assert!(report.done.contains(&copy), "{name}");
                    let left: Vec<&(PathBuf, Error)> = report
                        .left_out
                        .iter()
                        .filter(|(left, _)| left.starts_with(source))
                        .collect();
                    let paths: Vec<PathBuf> = left.iter().map(|(left, _)| left.clone()).collect();
                    assert_eq!(
                        gone_without(source, &copy, &paths),
                        Vec::<PathBuf>::new(),
                        "{name}"
                    );
                    if left.is_empty() {
                        let was = contents(&[source.as_path()]);
                        assert!(was == contents(&[copy.as_path()]), "{name}");
                        say(&format!("the folder's {name:?}"), "taken".into());
                    }
                    for (_, error) in left {
                        assert!(error.is_for_good(), "{error}");
                        say(
                            &format!("the folder's {name:?}"),
                            format!("taken, without: {error}"),
                        );
                    }
                }
                Some((_, error)) => {
                    let begun = report.begun.iter().any(|(begun, _)| begun == source);
                    assert_eq!(begun, copy.exists(), "{name}");
                    say(
                        &format!("the folder's {name:?}"),
                        format!("stopped at: {error}"),
                    );
                }
            }
        }

        // With no room left. Only on a small drive: a large one is not
        // filled to find out.
        let free = rustix::fs::statvfs(there.path())
            .map(|drive| drive.f_bavail.saturating_mul(drive.f_frsize))
            .unwrap();
        if free > 256 << 20 {
            say(
                "no room left",
                format!("not tried: {} MiB are free", free >> 20),
            );
            return;
        }
        let (from, to) = (folder(home.path(), "full"), folder(there.path(), "full"));
        let big = from.join("big.bin");
        let size = free + (1 << 20);
        let piece: Vec<u8> = (0..1u32 << 20).map(|n| (n % 241) as u8).collect();
        {
            use std::io::Write;
            let mut file = File::create(&big).unwrap();
            let mut written = 0;
            while written < size {
                file.write_all(&piece).unwrap();
                written += piece.len() as u64;
            }
        }
        let size = fs::metadata(&big).unwrap().len();
        let room = |error: &Error| {
            matches!(error, Error::Io { source, .. } if matches!(
                source.kind(),
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded | io::ErrorKind::FileTooLarge
            ))
        };
        let report = copy(vec![big.clone()], &to);
        assert_eq!(report.failed.len(), 1);
        assert!(room(&report.failed[0].1), "{}", report.failed[0].1);
        assert!(!to.join("big.bin").exists(), "part of it was left");
        say("a file too big for it", outcome(&report));
        let (source, into) = (big.clone(), to.clone());
        let report = within(120, move || move_into(&[source], &into, &Control::new()));
        assert_eq!(report.failed.len(), 1);
        assert!(!to.join("big.bin").exists(), "part of it was left");
        assert_eq!(
            fs::metadata(&big).unwrap().len(),
            size,
            "the move took the original"
        );
        say("moving it there", outcome(&report));
        // And there is room again for what does fit.
        write(&from.join("small.txt"), "small");
        let report = copy(vec![from.join("small.txt")], &to);
        assert!(report.is_clean(), "{:?}", report.failed);
        say("a small file after that", outcome(&report));
    }

    #[test]
    fn the_gaps_in_a_file_are_left_as_gaps() {
        use std::io::{Seek, SeekFrom};
        use std::os::unix::fs::MetadataExt;

        const LONG: u64 = 96 << 20;
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir(&src).unwrap();
        fs::create_dir(&dst).unwrap();
        // The image of a disk, say: a little at the start, a little in the
        // middle, and room claimed to the end.
        let image = src.join("disk.img");
        let mut file = File::create(&image).unwrap();
        file.write_all(b"the start").unwrap();
        file.seek(SeekFrom::Start(40 << 20)).unwrap();
        file.write_all(b"the middle").unwrap();
        file.set_len(LONG).unwrap();
        drop(file);
        let taken = |path: &Path| fs::metadata(path).unwrap().blocks() * 512;
        if taken(&image) >= LONG {
            // No gaps are to be had here: nothing to see.
            return;
        }

        let control = Control::new();
        let report = copy_into(std::slice::from_ref(&image), &dst, &control);
        assert!(report.is_clean(), "{:?}", report.failed);
        let copy = dst.join("disk.img");
        assert_eq!(fs::metadata(&copy).unwrap().len(), LONG);
        // No more room than the original takes, give or take a block or
        // two: not the ninety-six megabytes it is long.
        assert!(
            taken(&copy) <= taken(&image) + (1 << 20),
            "{}",
            taken(&copy)
        );
        // The same to read, gaps and all, and counted as all gone across.
        let mut read = File::open(&copy).unwrap();
        let mut start = [0; 9];
        read.read_exact(&mut start).unwrap();
        assert_eq!(&start, b"the start");
        let mut gap = vec![1; 4096];
        read.read_exact(&mut gap).unwrap();
        assert!(gap.iter().all(|byte| *byte == 0));
        read.seek(SeekFrom::Start(40 << 20)).unwrap();
        let mut middle = [0; 10];
        read.read_exact(&mut middle).unwrap();
        assert_eq!(&middle, b"the middle");
        assert_eq!(control.bytes_done(), LONG);
        assert!(fs::read(&copy).unwrap() == fs::read(&image).unwrap());

        // Nothing but a gap, and nothing at all.
        let empty = src.join("empty.img");
        File::create(&empty).unwrap().set_len(1 << 20).unwrap();
        File::create(src.join("nothing")).unwrap();
        let both = [empty, src.join("nothing")];
        assert!(copy_into(&both, &dst, &Control::new()).is_clean());
        assert_eq!(fs::metadata(dst.join("empty.img")).unwrap().len(), 1 << 20);
        assert_eq!(taken(&dst.join("empty.img")), 0);
        assert_eq!(fs::metadata(dst.join("nothing")).unwrap().len(), 0);
    }

    #[test]
    fn a_stopped_copy_of_folders_that_are_shut_leaves_nothing() {
        use std::os::unix::fs::PermissionsExt;

        /// Opens the folders again when the test ends, however it ends,
        /// so that what it made can be cleared away.
        struct Opened(PathBuf);
        impl Drop for Opened {
            fn drop(&mut self) {
                open_up(&self.0);
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let _opened = Opened(dir.path().to_path_buf());
        let src = dir.path().join("src");
        let thing = src.join("thing");
        // A shut folder made first and one made last, with others between:
        // in whichever order the folder is read, one of them is done with
        // while there is still more to copy, and to be stopped in.
        fs::create_dir_all(thing.join("shut/deeper")).unwrap();
        fs::create_dir(thing.join("open")).unwrap();
        for name in ["shut/inside", "shut/deeper/x", "a", "open/y", "z"] {
            write(&thing.join(name), name);
        }
        fs::create_dir(thing.join("shut too")).unwrap();
        write(&thing.join("shut too/inside"), "inside");
        // As a library's sources are kept, or what came out of an archive.
        let shut = fs::Permissions::from_mode(0o555);
        for folder in ["shut/deeper", "shut", "shut too"] {
            fs::set_permissions(thing.join(folder), shut.clone()).unwrap();
        }
        let before = snapshot(&src);

        let mut stops = 0;
        for look in 1.. {
            let dst = dir.path().join(format!("dst-{look}"));
            fs::create_dir(&dst).unwrap();
            let source = std::slice::from_ref(&thing);
            let report = copy_into(source, &dst, &Control::stopping_at(look));
            assert_eq!(snapshot(&src), before, "stopped at look {look}");
            if !report.cancelled {
                // Whole, and shut as its source is.
                assert_eq!(snapshot(&dst.join("thing")), snapshot(&thing));
                break;
            }
            let left: Vec<_> = fs::read_dir(&dst).unwrap().flatten().collect();
            assert!(left.is_empty(), "{left:?} left, stopped at look {look}");
            stops += 1;
        }
        assert!(stops > 5, "{stops}");
    }

    /// A folder to try a drive that cannot keep everything on: three
    /// things in it that such a drive refuses, one of them a folder, and
    /// around them what it takes.
    fn part_unkeepable(root: &Path) -> PathBuf {
        let thing = root.join("thing");
        fs::create_dir_all(thing.join("deep/no")).unwrap();
        write(&thing.join("a.txt"), "aaa");
        write(&thing.join("odd?.txt"), "odd");
        std::os::unix::fs::symlink("a.txt", thing.join("link")).unwrap();
        write(&thing.join("deep/b.txt"), "bbb");
        write(&thing.join("deep/no/c.txt"), "ccc");
        write(&thing.join("deep/later.txt"), "later");
        write(&thing.join("z.txt"), "zzz");
        thing
    }

    const UNKEEPABLE: [&str; 3] = ["odd?.txt", "link", "no"];

    /// What of the folder made by [`part_unkeepable`] is to be left out.
    fn to_be_left(thing: &Path) -> Vec<PathBuf> {
        vec![
            thing.join("deep/no"),
            thing.join("link"),
            thing.join("odd?.txt"),
        ]
    }

    fn left_of(report: &Report) -> Vec<PathBuf> {
        let mut left: Vec<PathBuf> = report.left_out.iter().map(|(at, _)| at.clone()).collect();
        left.sort();
        left
    }

    /// Everything at and under `source` that has nothing of its name
    /// under `copy`, but for what is at or under one of `left`.
    fn gone_without(source: &Path, copy: &Path, left: &[PathBuf]) -> Vec<PathBuf> {
        fn walk(at: &Path, copy: &Path, left: &[PathBuf], gone: &mut Vec<PathBuf>) {
            if left.iter().any(|left| left == at) {
                assert!(fs::symlink_metadata(copy).is_err(), "{copy:?} is there");
                return;
            }
            let Ok(there) = fs::symlink_metadata(copy) else {
                gone.push(at.to_path_buf());
                return;
            };
            let meta = fs::symlink_metadata(at).unwrap();
            assert_eq!(meta.is_dir(), there.is_dir(), "{at:?}");
            if meta.is_dir() {
                for item in fs::read_dir(at).unwrap() {
                    let item = item.unwrap();
                    walk(&item.path(), &copy.join(item.file_name()), left, gone);
                }
            }
        }
        let mut gone = Vec::new();
        walk(source, copy, left, &mut gone);
        gone
    }

    #[test]
    fn what_a_drive_cannot_keep_is_left_out_of_a_folder_and_the_rest_copied() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir_all(&dst).unwrap();
        let thing = part_unkeepable(&src);
        let before = snapshot(&src);

        let report = copy_into(
            std::slice::from_ref(&thing),
            &dst,
            &Control::refusing(&UNKEEPABLE),
        );
        let copy = dst.join("thing");
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(report.done, std::slice::from_ref(&copy));
        assert_eq!(report.made, std::slice::from_ref(&copy));
        assert!(report.begun.is_empty());
        assert_eq!(left_of(&report), to_be_left(&thing));
        for (_, error) in &report.left_out {
            assert!(error.is_for_good(), "{error}");
            assert!(
                error.to_string().ends_with("cannot be kept there"),
                "{error}"
            );
        }
        // All the rest is there, and is what it was.
        assert_eq!(
            gone_without(&thing, &copy, &to_be_left(&thing)),
            Vec::<PathBuf>::new()
        );
        assert_eq!(unlike(&copy, &thing), Vec::<PathBuf>::new());
        assert_eq!(
            fs::read_to_string(copy.join("deep/later.txt")).unwrap(),
            "later"
        );
        assert_eq!(snapshot(&src), before);
    }

    #[test]
    fn a_thing_by_itself_that_cannot_be_kept_fails_and_not_for_want_of_permission() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir_all(&dst).unwrap();
        let thing = part_unkeepable(&src);

        let sources = [thing.join("link"), thing.join("a.txt")];
        let report = copy_into(&sources, &dst, &Control::refusing(&UNKEEPABLE));
        // The one beside it goes all the same.
        assert_eq!(report.done, [dst.join("a.txt")]);
        assert!(report.left_out.is_empty() && report.begun.is_empty());
        let [(failed, error)] = report.failed.as_slice() else {
            panic!("{:?}", report.failed);
        };
        assert_eq!(failed, &thing.join("link"));
        assert!(error.is_for_good(), "{error}");
        // No administrator would get it there either, so none is offered.
        assert!(!crate::elevated::is_denied(error));
        assert!(fs::symlink_metadata(dst.join("link")).is_err());
    }

    #[test]
    fn a_refusal_is_told_from_what_the_drive_cannot_keep() {
        use rustix::io::Errno;

        let at = Path::new("/drive/thing");
        let made = |kind, errno: Errno| {
            not_made(at, kind, io::Error::from_raw_os_error(errno.raw_os_error()))
        };
        let unkept = |error: Error| match error {
            Error::Unkept { path, what } => {
                assert_eq!(path, at);
                Some(what)
            }
            _ => None,
        };
        // No links or pipes there at all.
        assert_eq!(unkept(made(Some("a link"), Errno::PERM)), Some("a link"));
        assert_eq!(
            unkept(made(Some("a pipe"), Errno::OPNOTSUPP)),
            Some("a pipe")
        );
        // The name, whatever was being made under it.
        assert_eq!(unkept(made(None, Errno::INVAL)), Some("a name like this"));
        assert_eq!(
            unkept(made(Some("a link"), Errno::ILSEQ)),
            Some("a name like this")
        );
        assert_eq!(
            unkept(made(None, Errno::NAMETOOLONG)),
            Some("a name this long")
        );
        // These are not the drive's nature, and going on may get past them.
        for (kind, errno) in [
            (None, Errno::PERM),
            (None, Errno::ACCESS),
            (Some("a link"), Errno::ACCESS),
            (Some("a link"), Errno::NOSPC),
            (None, Errno::ROFS),
        ] {
            let error = made(kind, errno);
            assert!(!error.is_for_good(), "{kind:?} {errno:?}: {error}");
        }
        assert!(crate::elevated::is_denied(&made(None, Errno::ACCESS)));
        assert_eq!(
            made(Some("a link"), Errno::PERM).to_string(),
            "/drive/thing: a link cannot be kept there"
        );
    }

    #[test]
    fn a_move_to_a_drive_that_cannot_keep_all_of_a_folder_moves_none_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let Some(other) = elsewhere(dir.path()) else {
            return;
        };
        let src = dir.path().join("src");
        let thing = part_unkeepable(&src);
        write(&src.join("plain.txt"), "plain");
        let before = snapshot(&src.join("thing"));

        let sources = [thing.clone(), src.join("plain.txt")];
        let report = move_into(&sources, other.path(), &Control::refusing(&UNKEEPABLE));
        // What can go whole goes.
        assert_eq!(report.done, [other.path().join("plain.txt")]);
        assert!(!src.join("plain.txt").exists());
        // The folder is where it was, all of it, and nowhere else.
        let [(failed, error)] = report.failed.as_slice() else {
            panic!("{:?}", report.failed);
        };
        assert_eq!(failed, &thing);
        assert!(error.is_for_good(), "{error}");
        assert!(report.begun.is_empty() && report.left_out.is_empty());
        assert_eq!(snapshot(&thing), before);
        assert!(fs::symlink_metadata(other.path().join("thing")).is_err());
    }

    #[test]
    fn a_copy_with_things_left_out_stopped_anywhere_says_only_what_is_so() {
        let dir = tempfile::tempdir().unwrap();
        let mut stops = 0;
        for look in 1.. {
            let src = dir.path().join(format!("src-{look}"));
            let dst = dir.path().join(format!("dst-{look}"));
            fs::create_dir_all(&dst).unwrap();
            let thing = part_unkeepable(&src);
            fs::create_dir(src.join("second")).unwrap();
            write(&src.join("second/odd?.txt"), "odd");
            write(&src.join("second/fine.txt"), "fine");

            let control = Control::refusing(&UNKEEPABLE);
            control.stop_at.store(look, Ordering::Relaxed);
            let sources = [thing.clone(), src.join("second")];
            let report = copy_into(&sources, &dst, &control);
            // What is there is what is said to be done, and no part of
            // anything else.
            let mut there: Vec<PathBuf> = fs::read_dir(&dst)
                .unwrap()
                .map(|item| item.unwrap().path())
                .collect();
            there.sort();
            let mut done = report.done.clone();
            done.sort();
            assert_eq!(there, done, "stopped at look {look}");
            // Nothing is said to be left out of a copy that is not there.
            for (left, _) in &report.left_out {
                let of = sources
                    .iter()
                    .find(|source| left.starts_with(source))
                    .unwrap();
                let copy = dst.join(of.file_name().unwrap());
                assert!(
                    report.done.contains(&copy),
                    "{left:?}, stopped at look {look}"
                );
            }
            for source in &sources {
                let copy = dst.join(source.file_name().unwrap());
                if copy.exists() {
                    let left = left_of(&report);
                    assert_eq!(gone_without(source, &copy, &left), Vec::<PathBuf>::new());
                }
            }
            if !report.cancelled {
                assert_eq!(report.left_out.len(), 4);
                break;
            }
            stops += 1;
        }
        assert!(stops > 5, "{stops}");
    }

    #[test]
    fn going_on_with_a_copy_leaves_out_what_cannot_be_kept_too() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        let thing = part_unkeepable(&src);
        // As far as it got the first time.
        let copy = dst.join("thing");
        fs::create_dir_all(copy.join("deep")).unwrap();
        write(&copy.join("a.txt"), "aaa");

        let begun = [(thing.clone(), copy.clone())];
        let report = finish_copies(&begun, &Control::refusing(&UNKEEPABLE));
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(report.done, std::slice::from_ref(&copy));
        assert_eq!(left_of(&report), to_be_left(&thing));
        assert_eq!(
            gone_without(&thing, &copy, &to_be_left(&thing)),
            Vec::<PathBuf>::new()
        );
        assert_eq!(unlike(&copy, &thing), Vec::<PathBuf>::new());
    }

    #[test]
    fn going_on_with_a_replacing_leaves_what_it_had_replaced_already() {
        use crate::undo::FolderBin;

        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        let names = ["a.txt", "b.txt", "deep/c.txt", "deep/d.txt"];
        let lay = || {
            let _ = fs::remove_dir_all(dir.path().join("bin"));
            let _ = fs::remove_dir_all(&src);
            let _ = fs::remove_dir_all(&dst);
            for name in names {
                fs::create_dir_all(src.join("album/deep")).unwrap();
                fs::create_dir_all(dst.join("album/deep")).unwrap();
                write(&src.join("album").join(name), &format!("the new {name}"));
                write(&dst.join("album").join(name), "old");
            }
            FolderBin::new(dir.path().join("bin"))
        };
        let sources = [src.join("album")];

        // The disk fills at each write in turn. Gone on with, every old
        // file is in the bin once, and no copy of the new ones is.
        for at in 1..=names.len() {
            let bin = lay();
            let first = copy_into_with(
                &sources,
                &dst,
                Clash::Replace,
                &bin,
                &Control::failing_at(at),
            );
            assert_eq!(first.failed.len(), 1, "failing at {at}");
            let again = copy_into_with(
                &sources,
                &dst,
                Clash::Replace.going_on(),
                &bin,
                &Control::new(),
            );
            assert!(again.is_clean(), "at {at}: {:?}", again.failed);
            for name in names {
                let now = fs::read_to_string(dst.join("album").join(name)).unwrap();
                assert_eq!(now, format!("the new {name}"), "at {at}");
            }
            let binned = first.replaced.len() + again.replaced.len();
            assert_eq!(binned, names.len(), "at {at}");
            assert_eq!(bin.holds().len(), names.len(), "at {at}");
            // What the first try made is its own to take back; what
            // going on made is all that going on says it made.
            assert_eq!(first.made.len() + again.made.len(), names.len(), "at {at}");

            // Replacing outright, which is what pasting again does, bins
            // what is there whatever it is.
            let outright = copy_into_with(&sources, &dst, Clash::Replace, &bin, &Control::new());
            assert_eq!(outright.replaced.len(), names.len());
        }

        // A move takes the source away, so being as long and as old is
        // not enough for it: it reads both, and replaces what differs.
        let bin = lay();
        let dated = |path: &Path, contents: &str| {
            write(path, contents);
            let file = File::options().write(true).open(path).unwrap();
            let then = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(86_400);
            file.set_modified(then).unwrap();
        };
        dated(&src.join("album/a.txt"), "same");
        dated(&dst.join("album/a.txt"), "same");
        dated(&src.join("album/b.txt"), "abcd");
        dated(&dst.join("album/b.txt"), "wxyz");
        std::os::unix::fs::symlink("a.txt", src.join("album/link")).unwrap();
        std::os::unix::fs::symlink("a.txt", dst.join("album/link")).unwrap();
        let moved = move_into_with(&sources, &dst, Clash::ReplaceUnlike, &bin, &Control::new());
        assert!(moved.is_clean(), "{:?}", moved.failed);
        assert!(!src.join("album").exists(), "all of it went");
        assert_eq!(fs::read_to_string(dst.join("album/a.txt")).unwrap(), "same");
        assert_eq!(fs::read_to_string(dst.join("album/b.txt")).unwrap(), "abcd");
        let mut replaced = moved.replaced.clone();
        replaced.sort();
        assert_eq!(
            replaced,
            [
                dst.join("album/b.txt"),
                dst.join("album/deep/c.txt"),
                dst.join("album/deep/d.txt"),
            ]
        );
        assert_eq!(bin.holds().len(), 3);
        // Undone, what was left where it was goes back with the rest.
        let pair = |name: &str| (src.join("album").join(name), dst.join("album").join(name));
        assert!(moved.moved.contains(&pair("a.txt")));
        assert!(moved.moved.contains(&pair("link")));

        // A copy takes nothing away, and goes by length and date alone.
        let bin = lay();
        dated(&src.join("album/b.txt"), "abcd");
        dated(&dst.join("album/b.txt"), "wxyz");
        let copied = copy_into_with(&sources, &dst, Clash::ReplaceUnlike, &bin, &Control::new());
        assert!(copied.is_clean());
        assert_eq!(fs::read_to_string(dst.join("album/b.txt")).unwrap(), "wxyz");
        assert_eq!(copied.replaced.len(), names.len() - 1);
        // Two seconds apart is as near as some drives keep a date; more
        // than that is another file.
        let late = File::options()
            .write(true)
            .open(dst.join("album/b.txt"))
            .unwrap();
        let then = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(86_403);
        late.set_modified(then).unwrap();
        let copied = copy_into_with(&sources, &dst, Clash::ReplaceUnlike, &bin, &Control::new());
        assert_eq!(copied.replaced, [dst.join("album/b.txt")]);
        assert_eq!(fs::read_to_string(dst.join("album/b.txt")).unwrap(), "abcd");
    }

    #[test]
    fn going_on_that_fails_or_is_stopped_again_still_knows_what_was_begun() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        let make = |name: &str| {
            let thing = src.join(name);
            fs::create_dir_all(thing.join("deep")).unwrap();
            for file in ["a.txt", "b.txt", "deep/c.txt", "deep/d.txt"] {
                write(&thing.join(file), file);
            }
            // As far as each got the first time.
            fs::create_dir_all(dst.join(name)).unwrap();
            write(&dst.join(name).join("a.txt"), "a.txt");
            (thing, dst.join(name))
        };
        let begun = [make("one"), make("two")];

        for way in [Way::Copy, Way::Move] {
            // The disk full again at each place in turn: whatever is still
            // part-made is still begun, so that going on a third time goes
            // on with it and makes no "one (1)" beside it.
            for at in 1..40 {
                let _ = fs::remove_dir_all(&src);
                let _ = fs::remove_dir_all(&dst);
                let begun = [make("one"), make("two")];
                let control = Control::failing_at(at);
                let report = finish(&begun, way, &control);
                if !control.has_failed() {
                    assert!(report.is_clean() && report.begun.is_empty());
                    break;
                }
                let failed: Vec<&PathBuf> = report.failed.iter().map(|(path, _)| path).collect();
                let again: Vec<&PathBuf> = report.begun.iter().map(|(from, _)| from).collect();
                assert_eq!(again, failed, "{way:?} failing at {at}");
                // And a third time, with room, it is all there, once.
                let third = finish(&report.begun, way, &Control::new());
                assert!(third.is_clean(), "{way:?} at {at}: {:?}", third.failed);
                let mut there: Vec<_> = fs::read_dir(&dst)
                    .unwrap()
                    .map(|entry| entry.unwrap().file_name())
                    .collect();
                there.sort();
                assert_eq!(there, ["one", "two"], "{way:?} failing at {at}");
                for (_, copy) in &begun {
                    let last = fs::read_to_string(copy.join("deep/d.txt")).unwrap();
                    assert_eq!(last, "deep/d.txt");
                }
            }

            // Stopped at each place in turn: the one it was on and those
            // it had not come to are all still to be gone on with.
            for at in 1..40 {
                let _ = fs::remove_dir_all(&src);
                let _ = fs::remove_dir_all(&dst);
                let begun = [make("one"), make("two")];
                let report = finish(&begun, way, &Control::stopping_at(at));
                if !report.cancelled {
                    break;
                }
                let done = report.done.len();
                assert_eq!(report.begun, begun[done..], "{way:?} stopped at {at}");
                let again = finish(&report.begun, way, &Control::new());
                assert!(again.is_clean(), "{way:?} at {at}: {:?}", again.failed);
                assert_eq!(again.done.len(), 2 - done);
            }
        }
        let _ = begun;
    }

    #[test]
    fn a_folder_put_onto_one_that_is_there_leaves_out_what_cannot_be_kept() {
        use crate::undo::FolderBin;

        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        let thing = part_unkeepable(&src);
        let copy = dst.join("thing");
        fs::create_dir_all(copy.join("deep")).unwrap();
        write(&copy.join("a.txt"), "old");
        write(&copy.join("kept.txt"), "was here");

        let bin = FolderBin::new(dir.path().join("bin"));
        let control = Control::refusing(&UNKEEPABLE);
        let report = copy_into_with(
            std::slice::from_ref(&thing),
            &dst,
            Clash::Replace,
            &bin,
            &control,
        );
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(report.done, std::slice::from_ref(&copy));
        assert_eq!(report.replaced, [copy.join("a.txt")]);
        assert_eq!(left_of(&report), to_be_left(&thing));
        assert_eq!(
            gone_without(&thing, &copy, &to_be_left(&thing)),
            Vec::<PathBuf>::new()
        );
        assert_eq!(fs::read_to_string(copy.join("a.txt")).unwrap(), "aaa");
        assert_eq!(
            fs::read_to_string(copy.join("kept.txt")).unwrap(),
            "was here"
        );
    }
}
