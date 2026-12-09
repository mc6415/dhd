//! Taking back what a file operation did.
//!
//! An operation that can be taken back leaves an [`Undo`] behind: the things
//! it made, the things it moved, or the things it sent to the trash. Nothing
//! is ever removed for good while undoing: what was made goes to the trash,
//! from where it can still be fetched.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use crate::elevated::Request;
use crate::ops::{self, Control, Report};
use crate::{Error, Result};

/// Where discarded things go and come back from: the desktop's trash, or
/// for tests a folder.
pub trait Bin: Send + Sync + std::fmt::Debug {
    /// Puts something in the bin.
    fn discard(&self, path: &Path) -> Result<()>;
    /// Puts back, where they came from, the things last discarded from
    /// these paths. One answer for each path, in order.
    fn restore(&self, paths: &[PathBuf]) -> Vec<Result<()>>;
    /// The folder that stands for the bin when it is looked into. Listing
    /// it shows everything in the bin, wherever each thing is kept.
    fn home(&self) -> PathBuf;
    /// Everything in the bin.
    fn list(&self) -> Result<Vec<Binned>>;
    /// Puts things back where they came from, named by where they are
    /// kept. Each answer is where the thing is again, in order.
    fn put_back(&self, kept: &[PathBuf]) -> Vec<Result<PathBuf>>;
    /// Removes things from the bin for good, named by where they are kept.
    /// One answer for each, in order.
    fn purge(&self, kept: &[PathBuf]) -> Vec<Result<()>>;
}

/// Puts things in the bin back where they came from, named by where they
/// are kept. `done` holds where each is again.
pub fn put_back(kept: &[PathBuf], bin: &dyn Bin, control: &Control) -> Report {
    let mut report = Report::default();
    for (kept, result) in kept.iter().zip(bin.put_back(kept)) {
        match result {
            Ok(back) => report.done.push(back),
            Err(error) => report.failed.push((kept.clone(), error)),
        }
        control.item_done();
    }
    report
}

/// Removes things from the bin for good, named by where they are kept.
pub fn purge(kept: &[PathBuf], bin: &dyn Bin, control: &Control) -> Report {
    let mut report = Report::default();
    for (kept, result) in kept.iter().zip(bin.purge(kept)) {
        match result {
            Ok(()) => report.done.push(kept.clone()),
            Err(error) => report.failed.push((kept.clone(), error)),
        }
        control.item_done();
    }
    report
}

/// Something in the bin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binned {
    /// Where it is kept while it is in the bin.
    pub kept: PathBuf,
    /// Where it was, and goes back to.
    pub from: PathBuf,
    /// When it was put in the bin, if that is known.
    pub when: Option<SystemTime>,
}

/// Where the desktop keeps something its trash lists: the trash says where
/// its note about the thing is (`…/info/name.trashinfo`), and the thing is
/// beside that (`…/files/name`).
fn kept_at(item: &::trash::TrashItem) -> Option<PathBuf> {
    let info = Path::new(&item.id);
    let name = info.file_stem()?;
    Some(info.parent()?.parent()?.join("files").join(name))
}

/// The desktop's trash, with where each thing in it is kept.
fn desktop_items() -> Result<Vec<(PathBuf, ::trash::TrashItem)>> {
    let listed = ::trash::os_limited::list().map_err(|error| Error::Trash(error.to_string()))?;
    Ok(listed
        .into_iter()
        .filter_map(|item| Some((kept_at(&item)?, item)))
        .collect())
}

/// Does `act` to each of the things kept at these places in the desktop's
/// trash.
fn on_desktop_items<T>(
    kept: &[PathBuf],
    act: impl Fn(::trash::TrashItem) -> Result<T>,
) -> Vec<Result<T>> {
    let items = match desktop_items() {
        Ok(items) => items,
        Err(error) => {
            return kept
                .iter()
                .map(|_| Err(Error::Trash(error.to_string())))
                .collect();
        }
    };
    kept.iter()
        .map(|kept| {
            let found = items.iter().find(|(at, _)| at == kept);
            match found {
                Some((_, item)) => act(item.clone()),
                None => Err(Error::Trash(format!(
                    "{} is no longer in the trash",
                    kept.display()
                ))),
            }
        })
        .collect()
}

/// The desktop's trash.
#[derive(Debug, Default, Clone, Copy)]
pub struct DesktopBin;

impl Bin for DesktopBin {
    fn discard(&self, path: &Path) -> Result<()> {
        ::trash::delete(path).map_err(|error| Error::Trash(error.to_string()))
    }

    fn restore(&self, paths: &[PathBuf]) -> Vec<Result<()>> {
        let listed = match ::trash::os_limited::list() {
            Ok(listed) => listed,
            Err(error) => {
                return paths
                    .iter()
                    .map(|_| Err(Error::Trash(error.to_string())))
                    .collect();
            }
        };
        paths
            .iter()
            .map(|path| {
                // The same path may have been trashed more than once: the
                // newest is the one meant.
                let newest = listed
                    .iter()
                    .filter(|item| item.original_path() == *path)
                    .max_by_key(|item| item.time_deleted)
                    .cloned();
                let Some(item) = newest else {
                    return Err(Error::Trash(format!(
                        "{} is no longer in the trash",
                        path.display()
                    )));
                };
                ::trash::os_limited::restore_all([item]).map_err(|error| match error {
                    ::trash::Error::RestoreCollision { path, .. } => Error::AlreadyExists(path),
                    other => Error::Trash(other.to_string()),
                })
            })
            .collect()
    }

    fn home(&self) -> PathBuf {
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("/"))
            .join("Trash/files")
    }

    fn list(&self) -> Result<Vec<Binned>> {
        Ok(desktop_items()?
            .into_iter()
            .map(|(kept, item)| Binned {
                kept,
                from: item.original_path(),
                when: u64::try_from(item.time_deleted)
                    .ok()
                    .map(|seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)),
            })
            .collect())
    }

    fn put_back(&self, kept: &[PathBuf]) -> Vec<Result<PathBuf>> {
        on_desktop_items(kept, |item| {
            let from = item.original_path();
            ::trash::os_limited::restore_all([item])
                .map(|()| from)
                .map_err(|error| match error {
                    ::trash::Error::RestoreCollision { path, .. } => Error::AlreadyExists(path),
                    other => Error::Trash(other.to_string()),
                })
        })
    }

    fn purge(&self, kept: &[PathBuf]) -> Vec<Result<()>> {
        on_desktop_items(kept, |item| {
            ::trash::os_limited::purge_all([item]).map_err(|error| Error::Trash(error.to_string()))
        })
    }
}

/// A bin that is a plain folder. For tests, which must never touch the
/// desktop's trash; what it holds is forgotten when it is dropped.
#[derive(Debug)]
pub struct FolderBin {
    folder: PathBuf,
    /// Where each thing came from and where it is kept, oldest first.
    kept: Mutex<Vec<(PathBuf, PathBuf)>>,
}

impl FolderBin {
    /// Takes one thing out of the list by where it is kept.
    fn take(&self, kept: &Path) -> Result<(PathBuf, PathBuf)> {
        let mut all = self.kept.lock().expect("no one panics holding this");
        match all.iter().position(|(_, slot)| slot == kept) {
            Some(index) => Ok(all.remove(index)),
            None => Err(Error::Trash(format!(
                "{} is no longer in the trash",
                kept.display()
            ))),
        }
    }
}

impl FolderBin {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            kept: Mutex::new(Vec::new()),
        }
    }

    /// Where the things discarded and not restored came from.
    pub fn holds(&self) -> Vec<PathBuf> {
        let kept = self.kept.lock().expect("no one panics holding this");
        kept.iter().map(|(from, _)| from.clone()).collect()
    }
}

impl Bin for FolderBin {
    fn discard(&self, path: &Path) -> Result<()> {
        fs::symlink_metadata(path).map_err(|error| Error::io(path, error))?;
        fs::create_dir_all(&self.folder).map_err(|error| Error::io(&self.folder, error))?;
        let mut kept = self.kept.lock().expect("no one panics holding this");
        let name = path.file_name().unwrap_or_default();
        let slot = ops::unique_destination(&self.folder, name);
        fs::rename(path, &slot).map_err(|error| Error::io(path, error))?;
        kept.push((path.to_path_buf(), slot));
        Ok(())
    }

    fn restore(&self, paths: &[PathBuf]) -> Vec<Result<()>> {
        let mut kept = self.kept.lock().expect("no one panics holding this");
        paths
            .iter()
            .map(|path| {
                let Some(index) = kept.iter().rposition(|(from, _)| from == path) else {
                    return Err(Error::Trash(format!(
                        "{} is no longer in the trash",
                        path.display()
                    )));
                };
                if fs::symlink_metadata(path).is_ok() {
                    return Err(Error::AlreadyExists(path.clone()));
                }
                fs::rename(&kept[index].1, path).map_err(|error| Error::io(path, error))?;
                kept.remove(index);
                Ok(())
            })
            .collect()
    }

    fn home(&self) -> PathBuf {
        self.folder.clone()
    }

    fn list(&self) -> Result<Vec<Binned>> {
        let kept = self.kept.lock().expect("no one panics holding this");
        Ok(kept
            .iter()
            .map(|(from, slot)| Binned {
                kept: slot.clone(),
                from: from.clone(),
                when: fs::symlink_metadata(slot)
                    .and_then(|meta| meta.modified())
                    .ok(),
            })
            .collect())
    }

    fn put_back(&self, kept: &[PathBuf]) -> Vec<Result<PathBuf>> {
        kept.iter()
            .map(|slot| {
                let (from, slot) = self.take(slot)?;
                let back = if fs::symlink_metadata(&from).is_ok() {
                    Err(Error::AlreadyExists(from.clone()))
                } else {
                    fs::rename(&slot, &from).map_err(|error| Error::io(&from, error))
                };
                if let Err(error) = back {
                    let mut all = self.kept.lock().expect("no one panics holding this");
                    all.push((from, slot));
                    return Err(error);
                }
                Ok(from)
            })
            .collect()
    }

    fn purge(&self, kept: &[PathBuf]) -> Vec<Result<()>> {
        kept.iter()
            .map(|slot| {
                let (_, slot) = self.take(slot)?;
                let gone = if fs::symlink_metadata(&slot).is_ok_and(|meta| meta.is_dir()) {
                    fs::remove_dir_all(&slot)
                } else {
                    fs::remove_file(&slot)
                };
                gone.map_err(|error| Error::io(&slot, error))
            })
            .collect()
    }
}

/// How to take back something that was done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Undo {
    /// Things that were made (copies, new folders, archives, what an archive
    /// held): they go to the bin.
    Discard(Vec<PathBuf>),
    /// Things that were moved or renamed: where each is now, and where it
    /// was. Each goes back.
    MoveBack(Vec<(PathBuf, PathBuf)>),
    /// Things that were put in the bin: they come out again.
    Restore(Vec<PathBuf>),
    /// Things that were made out of others that then went to the bin (what
    /// an archive held, and the archive): what was made goes to the bin,
    /// and what was binned comes out again.
    Swap {
        discard: Vec<PathBuf>,
        restore: Vec<PathBuf>,
    },
    /// Something done as the administrator: taking it back is one more
    /// thing for the administrator to do. Whoever can ask for that does so
    /// in place of [`Undo::apply`], which does it as whoever this process
    /// is.
    AsAdmin(Request),
}

impl Undo {
    /// What taking back a report's moves and renames needs, if it made any.
    pub fn of_moves(report: &Report) -> Option<Self> {
        let back: Vec<(PathBuf, PathBuf)> = report
            .moved
            .iter()
            .map(|(was, now)| (now.clone(), was.clone()))
            .collect();
        (!back.is_empty()).then_some(Self::MoveBack(back))
    }

    /// What takes this step back again, once it has been applied with
    /// `report` as the outcome: the way to redo what it undid. Only what
    /// the step managed is in it.
    pub fn inverse(&self, report: &Report) -> Option<Self> {
        let step = match self {
            Self::Discard(_) => Self::Restore(report.done.clone()),
            Self::Restore(_) => Self::Discard(report.done.clone()),
            Self::MoveBack(_) => return Self::of_moves(report),
            // Moves go back and forth. What was deleted to take a copy
            // back is gone: there is no doing that again from here.
            Self::AsAdmin(Request::MoveBack(_)) => {
                return match Self::of_moves(report) {
                    Some(Self::MoveBack(pairs)) => Some(Self::AsAdmin(Request::MoveBack(pairs))),
                    _ => None,
                };
            }
            Self::AsAdmin(_) => return None,
            // Only what went each way goes back the other.
            Self::Swap { discard, restore } => {
                let managed = |paths: &[PathBuf]| -> Vec<PathBuf> {
                    paths
                        .iter()
                        .filter(|path| report.done.contains(path))
                        .cloned()
                        .collect()
                };
                Self::Swap {
                    discard: managed(restore),
                    restore: managed(discard),
                }
            }
        };
        (!step.is_empty()).then_some(step)
    }

    /// What of this step is still to do, when it was stopped with `report`
    /// as the outcome: what it neither managed nor failed at. Stopping an
    /// undo is not a reason to forget the rest of it.
    pub fn rest(&self, report: &Report) -> Option<Self> {
        let tried = |path: &PathBuf| {
            report.done.contains(path) || report.failed.iter().any(|(failed, _)| failed == path)
        };
        let untried = |paths: &[PathBuf]| -> Vec<PathBuf> {
            paths.iter().filter(|path| !tried(path)).cloned().collect()
        };
        let step = match self {
            Self::Discard(paths) => Self::Discard(untried(paths)),
            Self::Restore(paths) => Self::Restore(untried(paths)),
            // What went back is told by where it was, and what failed by
            // where it is.
            Self::MoveBack(pairs) => Self::MoveBack(
                pairs
                    .iter()
                    .filter(|(now, before)| !tried(now) && !tried(before))
                    .cloned()
                    .collect(),
            ),
            Self::Swap { discard, restore } => Self::Swap {
                discard: untried(discard),
                restore: untried(restore),
            },
            // The administrator's work is done whole or not at all.
            Self::AsAdmin(_) => return None,
        };
        (!step.is_empty()).then_some(step)
    }

    /// How many things it deals with.
    pub fn len(&self) -> usize {
        match self {
            Self::Discard(paths) | Self::Restore(paths) => paths.len(),
            Self::MoveBack(pairs) => pairs.len(),
            Self::Swap { discard, restore } => discard.len() + restore.len(),
            Self::AsAdmin(request) => request.total(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Takes it back. One failure does not stop the rest. `done` holds what
    /// is back where it was, or for [`Undo::Discard`] what has gone.
    pub fn apply(&self, bin: &dyn Bin, control: &Control) -> Report {
        match self {
            Self::Discard(paths) => ops::each(paths, control, |path, report| {
                bin.discard(path)?;
                report.done.push(path.to_path_buf());
                Ok(())
            }),
            Self::Restore(paths) => {
                let mut report = Report::default();
                for (path, result) in paths.iter().zip(bin.restore(paths)) {
                    match result {
                        Ok(()) => report.done.push(path.clone()),
                        Err(error) => report.failed.push((path.clone(), error)),
                    }
                    control.item_done();
                }
                report
            }
            Self::MoveBack(pairs) => move_back(pairs, control),
            Self::AsAdmin(request) => request.perform(control),
            Self::Swap { discard, restore } => {
                let mut report = Self::Discard(discard.clone()).apply(bin, control);
                if !report.cancelled {
                    let back = Self::Restore(restore.clone()).apply(bin, control);
                    report.done.extend(back.done);
                    report.failed.extend(back.failed);
                }
                report
            }
        }
    }
}

/// Puts each thing back where it was. One that sits in the place another is
/// going back to (names that were swapped, say) steps aside under a spare
/// name first, so the place is free.
fn move_back(pairs: &[(PathBuf, PathBuf)], control: &Control) -> Report {
    let exists = |path: &Path| fs::symlink_metadata(path).is_ok();
    let wanted: HashSet<&PathBuf> = pairs.iter().map(|(_, before)| before).collect();
    let mut report = Report::default();

    // (where it is, where it was first found, where it goes back to)
    let mut waiting: Vec<(PathBuf, &PathBuf, &PathBuf)> = Vec::new();
    for (now, before) in pairs {
        if wanted.contains(now) {
            let parent = now.parent().unwrap_or(Path::new("/"));
            let spare = ops::unique_destination(parent, ".dhd-undo");
            match fs::rename(now, &spare) {
                Ok(()) => waiting.push((spare, now, before)),
                Err(error) => report.failed.push((now.clone(), Error::io(now, error))),
            }
        } else {
            waiting.push((now.clone(), now, before));
        }
    }

    for (at, now, before) in waiting {
        if control.is_cancelled() {
            report.cancelled = true;
            // What waits under a spare name goes back to where it was found.
            if at != *now {
                let _ = fs::rename(&at, now);
            }
            continue;
        }
        let moved = if exists(before) {
            Err(Error::AlreadyExists(before.clone()))
        } else {
            // The folder it was in may have gone with it, when what was
            // moved was a folder merged into another.
            before
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .map_err(|error| Error::io(before, error))
                .and_then(|()| ops::move_to(&at, before, control))
        };
        match moved {
            Ok(()) => {
                report.done.push(before.clone());
                report.moved.push((now.clone(), before.clone()));
            }
            Err(error) => {
                if at != *now {
                    let _ = fs::rename(&at, now);
                }
                // Stopped part-way through this one, which is where it
                // was still: that is not a thing that went wrong.
                if matches!(error, Error::Cancelled) {
                    report.cancelled = true;
                    continue;
                }
                report.failed.push((now.clone(), error));
            }
        }
        control.item_done();
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn what_was_made_goes_to_the_bin_and_what_was_binned_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let bin = FolderBin::new(dir.path().join("bin"));
        let (a, b) = (dir.path().join("a.txt"), dir.path().join("b"));
        write(&a, "a");
        fs::create_dir(&b).unwrap();
        write(&b.join("inner"), "inner");

        let made = Undo::Discard(vec![a.clone(), b.clone(), dir.path().join("missing")]);
        let report = made.apply(&bin, &Control::new());
        assert_eq!(report.done, [a.clone(), b.clone()]);
        assert_eq!(report.failed.len(), 1);
        assert!(!a.exists() && !b.exists());
        assert_eq!(bin.holds(), [a.clone(), b.clone()]);

        // Something new has taken one's place since: that one stays binned.
        write(&a, "new");
        let binned = Undo::Restore(vec![a.clone(), b.clone()]);
        let report = binned.apply(&bin, &Control::new());
        assert_eq!(report.done, std::slice::from_ref(&b));
        assert!(matches!(report.failed[0].1, Error::AlreadyExists(_)));
        assert_eq!(read(&b.join("inner")), "inner");
        assert_eq!(read(&a), "new");
        assert_eq!(bin.holds(), std::slice::from_ref(&a));

        // The newest of two binned from one path is the one that returns.
        fs::remove_file(&a).unwrap();
        write(&a, "newer");
        bin.discard(&a).unwrap();
        assert!(
            Undo::Restore(vec![a.clone()])
                .apply(&bin, &Control::new())
                .is_clean()
        );
        assert_eq!(read(&a), "newer");
        let again = Undo::Restore(vec![b.clone()]).apply(&bin, &Control::new());
        assert!(
            matches!(again.failed[0].1, Error::Trash(_)),
            "nothing of b is left"
        );
    }

    /// Uses the real desktop trash, so it only runs on request:
    /// `cargo test -p dhd-core -- --ignored the_desktop_trash`. It leaves
    /// nothing behind when it passes.
    #[test]
    #[ignore = "touches the real desktop trash"]
    fn the_desktop_trash_gives_back_what_it_was_given() {
        let name = format!("dhd-undo-test-{}", std::process::id());
        let file = std::env::current_dir().unwrap().join(&name);
        write(&file, "back");
        let bin = DesktopBin;
        bin.discard(&file).unwrap();
        assert!(!file.exists());
        let report = Undo::Restore(vec![file.clone()]).apply(&bin, &Control::new());
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(read(&file), "back");
        fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_step_taken_back_can_be_taken_again() {
        let dir = tempfile::tempdir().unwrap();
        let bin = FolderBin::new(dir.path().join("bin"));
        let control = Control::new();
        let (made, old, new) = (
            dir.path().join("made.txt"),
            dir.path().join("old"),
            dir.path().join("new"),
        );
        write(&made, "made");
        write(&new, "moved");

        // Undoing a creation bins it; redoing brings it back; and round again.
        let undo = Undo::Discard(vec![made.clone()]);
        let redo = undo.inverse(&undo.apply(&bin, &control)).unwrap();
        assert!(!made.exists());
        assert_eq!(redo, Undo::Restore(vec![made.clone()]));
        let undo = redo.inverse(&redo.apply(&bin, &control)).unwrap();
        assert_eq!(read(&made), "made");
        assert_eq!(undo, Undo::Discard(vec![made.clone()]));

        // Undoing a rename puts the old name back; redoing, the new one.
        let undo = Undo::MoveBack(vec![(new.clone(), old.clone())]);
        let redo = undo.inverse(&undo.apply(&bin, &control)).unwrap();
        assert!(old.exists() && !new.exists());
        assert_eq!(redo, Undo::MoveBack(vec![(old.clone(), new.clone())]));
        assert!(redo.apply(&bin, &control).is_clean());
        assert!(new.exists() && !old.exists());

        // A step that managed nothing has nothing to take again.
        let nothing = Undo::Restore(vec![dir.path().join("never")]);
        assert_eq!(nothing.inverse(&nothing.apply(&bin, &control)), None);
    }

    #[test]
    fn what_was_moved_goes_back() {
        let dir = tempfile::tempdir().unwrap();
        let bin = FolderBin::new(dir.path().join("bin"));
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        fs::create_dir(&from).unwrap();
        fs::create_dir(&to).unwrap();
        write(&from.join("one"), "1");
        write(&from.join("two"), "2");
        write(&to.join("two"), "already here");

        let sources = [from.join("one"), from.join("two")];
        let report = ops::move_into(&sources, &to, &Control::new());
        // The second was given a spare name beside the one already there.
        assert_eq!(
            report.moved,
            [
                (from.join("one"), to.join("one")),
                (from.join("two"), to.join("two (1)"))
            ]
        );
        let undo = Undo::of_moves(&report).unwrap();
        assert_eq!(undo.len(), 2);

        // One's old place is taken by now: it stays, the other goes back.
        write(&from.join("one"), "squatter");
        let report = undo.apply(&bin, &Control::new());
        assert_eq!(report.done, [from.join("two")]);
        assert!(matches!(report.failed[0].1, Error::AlreadyExists(_)));
        assert_eq!(read(&from.join("two")), "2");
        assert_eq!(read(&to.join("two")), "already here");
        assert_eq!(read(&to.join("one")), "1");
        assert!(Undo::of_moves(&Report::default()).is_none());
    }

    #[test]
    fn swapped_and_shifted_names_go_back() {
        let dir = tempfile::tempdir().unwrap();
        let bin = FolderBin::new(dir.path().join("bin"));
        let at = |name: &str| dir.path().join(name);
        // As after renaming a to b, b to a, and c to d, d to e.
        write(&at("a"), "was b");
        write(&at("b"), "was a");
        write(&at("d"), "was c");
        write(&at("e"), "was d");
        let undo = Undo::MoveBack(vec![
            (at("b"), at("a")),
            (at("a"), at("b")),
            (at("e"), at("d")),
            (at("d"), at("c")),
        ]);
        let report = undo.apply(&bin, &Control::new());
        assert!(report.is_clean(), "{:?}", report.failed);
        assert_eq!(read(&at("a")), "was a");
        assert_eq!(read(&at("b")), "was b");
        assert_eq!(read(&at("c")), "was c");
        assert_eq!(read(&at("d")), "was d");
        assert!(!at("e").exists());
        let left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(left.len(), 4, "no spare names left behind: {left:?}");
    }

    #[test]
    fn the_bin_can_be_looked_into_emptied_and_put_back_from() {
        let dir = tempfile::tempdir().unwrap();
        let bin = FolderBin::new(dir.path().join("bin"));
        let (a, b, c) = (
            dir.path().join("a.txt"),
            dir.path().join("b.txt"),
            dir.path().join("c.txt"),
        );
        for path in [&a, &b, &c] {
            write(path, "x");
            bin.discard(path).unwrap();
        }
        assert_eq!(bin.home(), dir.path().join("bin"));
        let listed = bin.list().unwrap();
        let from: Vec<&PathBuf> = listed.iter().map(|item| &item.from).collect();
        assert_eq!(from, [&a, &b, &c]);
        assert!(
            listed
                .iter()
                .all(|item| item.kept.exists() && item.when.is_some())
        );

        // One goes back, by where it is kept.
        let back = bin.put_back(&[listed[1].kept.clone()]);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].as_ref().unwrap(), &b);
        assert!(b.exists());
        // One that would land on something stays in the bin.
        write(&a, "in the way");
        assert!(matches!(
            bin.put_back(&[listed[0].kept.clone()])[0],
            Err(Error::AlreadyExists(_))
        ));
        assert_eq!(bin.list().unwrap().len(), 2);

        // One goes for good, and asking twice says it has gone.
        let gone = bin.purge(&[listed[2].kept.clone()]);
        assert!(gone[0].is_ok() && !listed[2].kept.exists());
        assert!(bin.purge(&[listed[2].kept.clone()])[0].is_err());
        assert_eq!(bin.holds(), std::slice::from_ref(&a));
    }

    #[test]
    fn what_a_stopped_step_did_not_get_to_is_the_rest_of_it() {
        let path = |name: &str| PathBuf::from("/somewhere").join(name);
        let refused = || Error::Trash("no".into());

        // Of three to put back: one went, one failed, one was not reached.
        let step = Undo::MoveBack(vec![
            (path("now/a"), path("was/a")),
            (path("now/b"), path("was/b")),
            (path("now/c"), path("was/c")),
        ]);
        let report = Report {
            cancelled: true,
            done: vec![path("was/a")],
            failed: vec![(path("now/b"), refused())],
            ..Report::default()
        };
        assert_eq!(
            step.rest(&report),
            Some(Undo::MoveBack(vec![(path("now/c"), path("was/c"))]))
        );

        let step = Undo::Discard(vec![path("a"), path("b")]);
        let report = Report {
            done: vec![path("a")],
            ..Report::default()
        };
        assert_eq!(step.rest(&report), Some(Undo::Discard(vec![path("b")])));
        let all = Report {
            done: vec![path("a"), path("b")],
            ..Report::default()
        };
        assert_eq!(step.rest(&all), None);

        // The bin gave nothing back yet: all of that is still to do.
        let step = Undo::Swap {
            discard: vec![path("made")],
            restore: vec![path("archive.zip")],
        };
        let report = Report {
            cancelled: true,
            done: vec![path("made")],
            ..Report::default()
        };
        assert_eq!(
            step.rest(&report),
            Some(Undo::Swap {
                discard: vec![],
                restore: vec![path("archive.zip")],
            })
        );
    }
}
