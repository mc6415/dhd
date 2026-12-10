//! Making and unpacking archives with `bsdtar` (libarchive), which reads
//! and writes nearly every format in one tool.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use crate::error::{Error, Result};
use crate::ops::{Control, Report, each, unique_destination};
use crate::undo::Bin;

/// Name endings of the archives that can be unpacked, longest first so
/// `.tar.gz` is found before `.gz` could be.
const READABLE: [&str; 20] = [
    ".tar.bz2", ".tar.zst", ".tar.lz4", ".tar.gz", ".tar.xz", ".tar.lz", ".tbz2", ".tzst", ".cpio",
    ".tar", ".tgz", ".txz", ".zip", ".jar", ".iso", ".deb", ".rpm", ".cab", ".rar", ".7z",
];

/// Name endings an archive can be made with. The ending picks the format.
pub const WRITABLE: [&str; 8] = [
    ".zip", ".7z", ".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tar.xz", ".tar.zst",
];

/// The name without its archive ending (`backup.tar.gz` → `backup`), or
/// `None` when the name is not that of an archive.
pub fn stem(name: &str) -> Option<&str> {
    strip(name, &READABLE)
}

/// Whether a name ends like an archive's.
pub fn is_archive(name: &str) -> bool {
    let lower = name.to_lowercase();
    READABLE.iter().any(|ending| lower.ends_with(ending))
}

/// Archives that are something else first: a program, a disc, a package.
/// They can be unpacked and looked into, but opening one is for what the
/// desktop does with it: running it, mounting it, installing it.
const SOMETHING_ELSE: [&str; 4] = [".jar", ".iso", ".deb", ".rpm"];

/// Whether opening something of this name should go inside it, as into a
/// folder: an archive that is nothing but an archive.
pub fn opens_as_folder(name: &str) -> bool {
    let lower = name.to_lowercase();
    is_archive(name) && !SOMETHING_ELSE.iter().any(|ending| lower.ends_with(ending))
}

fn strip<'a>(name: &'a str, endings: &[&str]) -> Option<&'a str> {
    let lower = name.to_lowercase();
    endings
        .iter()
        .find(|ending| lower.ends_with(**ending))
        // Lower-casing can change how long a name is; ASCII endings cannot.
        .map(|ending| &name[..name.len() - ending.len()])
        .filter(|stem| !stem.is_empty())
}

fn name_of(path: &Path) -> Result<String> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| Error::InvalidName(path.to_string_lossy().into_owned()))
}

/// Unpacks an archive beside itself and returns what appeared.
///
/// The contents go into a new folder named after the archive, so nothing
/// already there is touched and an archive of loose files does not scatter
/// them. An archive that holds a single file or folder is unpacked to just
/// that, without a folder around it. Stopping, or a failure, leaves nothing
/// behind.
pub fn extract(archive: &Path, control: &Control) -> Result<PathBuf> {
    let name = name_of(archive)?;
    let Some(stem) = stem(&name) else {
        return Err(Error::Tool(format!("{name} is not an archive")));
    };
    let parent = archive.parent().unwrap_or(Path::new("/"));

    let folder = unique_destination(parent, stem);
    fs::create_dir(&folder).map_err(|error| Error::io(&folder, error))?;
    let mut command = Command::new("bsdtar");
    command.arg("-xf").arg(archive).arg("-C").arg(&folder);
    if let Err(error) = run(command, control, None) {
        let _ = fs::remove_dir_all(&folder);
        return Err(error);
    }

    // One thing inside: lift it out and drop the folder around it.
    let mut inside = fs::read_dir(&folder)
        .map_err(|error| Error::io(&folder, error))?
        .flatten();
    if let (Some(only), None) = (inside.next(), inside.next()) {
        let aside = unique_destination(parent, format!(".{stem}.dhd-extract"));
        let lifted = fs::rename(&folder, &aside).and_then(|()| {
            let only_name = only.file_name();
            let target = unique_destination(parent, &only_name);
            fs::rename(aside.join(&only_name), &target)?;
            fs::remove_dir(&aside)?;
            Ok(target)
        });
        return lifted.map_err(|error| Error::io(&folder, error));
    }
    Ok(folder)
}

/// Moves `from` to `to` without replacing anything: folders that are on
/// both sides are gone into, and whatever else is already there is left as
/// it is and noted in `left_out`.
fn merge(from: &Path, to: &Path, left_out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let Ok(there) = fs::symlink_metadata(to) else {
        return fs::rename(from, to);
    };
    if there.is_dir() && fs::symlink_metadata(from)?.is_dir() {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            merge(&entry.path(), &to.join(entry.file_name()), left_out)?;
        }
    } else {
        left_out.push(to.to_path_buf());
    }
    Ok(())
}

/// Unpacks an archive's contents straight into `folder`, which is made if it
/// is not there. Nothing already in the folder is replaced; what would have
/// replaced something is returned instead of being unpacked.
pub fn extract_into(archive: &Path, folder: &Path, control: &Control) -> Result<Vec<PathBuf>> {
    let made = fs::symlink_metadata(folder).is_err();
    fs::create_dir_all(folder).map_err(|error| Error::io(folder, error))?;
    // Unpacked beside where it is going, then moved in piece by piece, so
    // that nothing in the folder can be overwritten.
    let staging = unique_destination(folder, ".dhd-extract");
    let unpacked = fs::create_dir(&staging)
        .map_err(|error| Error::io(&staging, error))
        .and_then(|()| {
            let mut command = Command::new("bsdtar");
            command.arg("-xf").arg(archive).arg("-C").arg(&staging);
            run(command, control, None)
        })
        .and_then(|()| {
            let mut left_out = Vec::new();
            let entries = fs::read_dir(&staging).map_err(|error| Error::io(&staging, error))?;
            for entry in entries.flatten() {
                let target = folder.join(entry.file_name());
                merge(&entry.path(), &target, &mut left_out)
                    .map_err(|error| Error::io(&target, error))?;
            }
            Ok(left_out)
        });
    let _ = fs::remove_dir_all(&staging);
    if unpacked.is_err() && made {
        // Only goes if nothing reached it.
        let _ = fs::remove_dir(folder);
    }
    unpacked
}

/// Unpacks archives into a folder of one's choosing. One archive's contents
/// go straight into `folder`; each of several gets a folder of its own
/// there, named after it. `done` holds the folders filled, `skipped` what
/// was already there and so was not unpacked.
pub fn extract_to(archives: &[PathBuf], folder: &Path, control: &Control) -> Report {
    let several = archives.len() > 1;
    each(archives, control, |archive, report| {
        let target = if several {
            let name = name_of(archive)?;
            let Some(stem) = stem(&name) else {
                return Err(Error::Tool(format!("{name} is not an archive")));
            };
            fs::create_dir_all(folder).map_err(|error| Error::io(folder, error))?;
            unique_destination(folder, stem)
        } else {
            folder.to_path_buf()
        };
        let left_out = extract_into(archive, &target, control)?;
        report.skipped.extend(left_out);
        report.done.push(target);
        Ok(())
    })
}

/// Unpacks several archives, one after another. `done` holds what appeared.
pub fn extract_all(archives: &[PathBuf], control: &Control) -> Report {
    each(archives, control, |archive, report| {
        report.done.push(extract(archive, control)?);
        Ok(())
    })
}

/// Unpacks several archives as [`extract_all`] does, and puts each one that
/// came out whole in the bin. An archive that could not be unpacked, or was
/// stopped part way, stays where it is. `done` holds what appeared; the
/// second answer is the archives that went to the bin.
pub fn extract_and_bin(
    archives: &[PathBuf],
    bin: &dyn Bin,
    control: &Control,
) -> (Report, Vec<PathBuf>) {
    let mut binned = Vec::new();
    let report = each(archives, control, |archive, report| {
        report.done.push(extract(archive, control)?);
        bin.discard(archive)?;
        binned.push(archive.to_path_buf());
        Ok(())
    });
    (report, binned)
}

/// Packs `sources`, which must share a folder, into a new archive. The
/// archive's name decides its format; see [`WRITABLE`]. Never replaces an
/// existing file. Stopping, or a failure, removes the unfinished archive.
pub fn create(sources: &[PathBuf], archive: &Path, control: &Control) -> Result<PathBuf> {
    let name = name_of(archive)?;
    if strip(&name, &WRITABLE).is_none() {
        return Err(Error::Tool(format!(
            "End the archive's name with one of: {}",
            WRITABLE.join(" ")
        )));
    }
    if fs::symlink_metadata(archive).is_ok() {
        return Err(Error::AlreadyExists(archive.to_path_buf()));
    }
    let Some(parent) = sources.first().and_then(|source| source.parent()) else {
        return Err(Error::Tool("Nothing to put in the archive".into()));
    };
    if sources.iter().any(|source| source.parent() != Some(parent)) {
        return Err(Error::Tool(
            "Everything in an archive must come from one folder".into(),
        ));
    }

    let mut command = Command::new("bsdtar");
    // -a: pick the format from the archive's name. Names are given relative
    // to their folder so the archive holds `photos/…`, not `/home/…`.
    command
        .arg("-a")
        .arg("-cf")
        .arg(archive)
        .arg("-C")
        .arg(parent)
        .arg("--");
    for source in sources {
        let name = name_of(source)?;
        // A leading @ would make bsdtar read the name as another archive.
        if name.starts_with('@') {
            command.arg(format!("./{name}"));
        } else {
            command.arg(name);
        }
    }
    match run(command, control, Some(archive)) {
        Ok(()) => Ok(archive.to_path_buf()),
        Err(error) => {
            let _ = fs::remove_file(archive);
            Err(error)
        }
    }
}

/// Has a program wait where it is, or go on: what the shell's `ctrl+z` and
/// `fg` do.
fn hold(child: &std::process::Child, wait: bool) {
    use rustix::process::{Pid, Signal, kill_process};

    let signal = if wait { Signal::STOP } else { Signal::CONT };
    if let Some(pid) = Pid::from_raw(child.id() as i32) {
        let _ = kill_process(pid, signal);
    }
}

/// Runs bsdtar to its end, killing it if the operation is stopped, and
/// having it wait while the operation is paused. The size
/// of `growing`, when given, is reported as progress.
pub(crate) fn run(mut command: Command, control: &Control, growing: Option<&Path>) -> Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => {
                Error::Tool("Install bsdtar (libarchive) to work with archives".into())
            }
            _ => Error::Tool(format!("bsdtar: {error}")),
        })?;

    // Keep the start of what it complains about and let the rest drain, so
    // it never stalls on a full pipe.
    let mut complaints = child.stderr.take().expect("stderr is piped");
    let reader = thread::spawn(move || {
        let mut kept = Vec::new();
        let _ = complaints.by_ref().take(64 * 1024).read_to_end(&mut kept);
        let _ = io::copy(&mut complaints, &mut io::sink());
        kept
    });

    // Whether bsdtar has been told to wait, for the operation being paused.
    let mut held = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if control.is_cancelled() => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Cancelled);
            }
            Ok(None) => {
                if control.is_paused() != held {
                    held = !held;
                    hold(&child, held);
                }
                if let Some(size) = growing.and_then(|path| fs::metadata(path).ok()) {
                    control.set_bytes(size.len());
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(Error::Tool(format!("bsdtar: {error}"))),
        }
    };
    if status.success() {
        return Ok(());
    }

    let complaints = reader.join().unwrap_or_default();
    let complaints = String::from_utf8_lossy(&complaints);
    // The last line is the summary ("Error exit delayed from previous
    // errors"); the first says what actually went wrong.
    let reason = complaints
        .lines()
        .map(|line| line.trim().trim_start_matches("bsdtar: "))
        .find(|line| !line.is_empty())
        .unwrap_or("bsdtar failed");
    Err(Error::Tool(reason.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("photos/2026")).unwrap();
        fs::write(root.join("photos/2026/gate.txt"), "chevron seven").unwrap();
        fs::write(root.join("photos/readme"), "pictures").unwrap();
        fs::write(root.join("notes.txt"), "dial home").unwrap();
        fs::write(root.join("@odd"), "at sign").unwrap();
        fs::write(root.join("-dash"), "dash").unwrap();
        (dir, root)
    }

    #[test]
    fn the_program_waits_while_the_operation_is_paused() {
        use std::sync::Arc;
        use std::time::Instant;

        // A program that would be done in a moment, were it let run.
        let mut brief = Command::new("sh");
        brief.args(["-c", "sleep 0.1"]);
        let control = Arc::new(Control::new());
        control.pause();
        let began = Instant::now();
        let running = thread::spawn({
            let control = control.clone();
            move || run(brief, &control, None)
        });
        thread::sleep(Duration::from_millis(600));
        assert!(!running.is_finished(), "it ran on while paused");
        control.resume();
        running.join().unwrap().unwrap();
        assert!(began.elapsed() >= Duration::from_millis(600));

        // Stopped while paused, it is done away with all the same.
        let mut long = Command::new("sh");
        long.args(["-c", "sleep 30"]);
        let control = Arc::new(Control::new());
        control.pause();
        let running = thread::spawn({
            let control = control.clone();
            move || run(long, &control, None)
        });
        thread::sleep(Duration::from_millis(150));
        control.cancel();
        assert!(matches!(running.join().unwrap(), Err(Error::Cancelled)));
        assert!(began.elapsed() < Duration::from_secs(10));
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
    fn archive_names_are_recognised_by_their_ending() {
        assert_eq!(stem("backup.tar.gz"), Some("backup"));
        assert_eq!(stem("Backup.TAR.GZ"), Some("Backup"));
        assert_eq!(stem("a.b.zip"), Some("a.b"));
        assert_eq!(stem("disc.iso"), Some("disc"));
        assert_eq!(stem("notes.txt"), None);
        assert_eq!(
            stem("notes.gz"),
            None,
            "a lone compressed file is not an archive"
        );
        assert_eq!(stem(".zip"), None);
        assert_eq!(stem("zip"), None);
    }

    #[test]
    fn every_offered_format_round_trips() {
        let (_dir, root) = tree();
        let sources = [root.join("photos"), root.join("notes.txt")];
        for ending in WRITABLE {
            let archive = root.join(format!("pack{ending}"));
            let control = Control::new();
            let made = create(&sources, &archive, &control).unwrap_or_else(|error| {
                panic!("{ending}: {error}");
            });
            assert_eq!(made, archive);
            assert!(fs::metadata(&archive).unwrap().len() > 0);

            let out = extract(&archive, &control).unwrap();
            assert_eq!(out, root.join("pack"), "{ending}");
            assert_eq!(listing(&out), ["notes.txt", "photos"]);
            assert_eq!(
                fs::read_to_string(out.join("photos/2026/gate.txt")).unwrap(),
                "chevron seven"
            );
            fs::remove_dir_all(&out).unwrap();
            fs::remove_file(&archive).unwrap();
        }
    }

    #[test]
    fn a_single_item_is_unpacked_without_a_folder_around_it() {
        let (_dir, root) = tree();
        let control = Control::new();
        let archive = create(&[root.join("photos")], &root.join("pictures.zip"), &control).unwrap();

        // `photos` is taken, so the copy gets a number; no `pictures` folder.
        let out = extract(&archive, &control).unwrap();
        assert_eq!(out, root.join("photos (1)"));
        assert_eq!(listing(&out), ["2026", "readme"]);
        assert!(!root.join("pictures").exists());
        assert!(
            listing(&root)
                .iter()
                .all(|name| !name.contains("dhd-extract"))
        );

        // The same when the one item has the archive's own name.
        fs::remove_dir_all(root.join("photos")).unwrap();
        fs::rename(&out, root.join("pictures")).unwrap();
        let archive = create(&[root.join("pictures")], &root.join("x.tar"), &control).unwrap();
        fs::rename(&archive, root.join("pictures.tar")).unwrap();
        fs::remove_dir_all(root.join("pictures")).unwrap();
        let out = extract(&root.join("pictures.tar"), &control).unwrap();
        assert_eq!(out, root.join("pictures"));
        assert_eq!(listing(&out), ["2026", "readme"]);
    }

    #[test]
    fn awkward_names_are_packed_as_files() {
        let (_dir, root) = tree();
        let control = Control::new();
        let sources = [root.join("@odd"), root.join("-dash")];
        let archive = create(&sources, &root.join("odd.tar.gz"), &control).unwrap();
        let out = extract(&archive, &control).unwrap();
        assert_eq!(listing(&out), ["-dash", "@odd"]);
        assert_eq!(fs::read_to_string(out.join("@odd")).unwrap(), "at sign");
    }

    #[test]
    fn nothing_is_replaced_and_nothing_is_left_after_a_failure() {
        let (_dir, root) = tree();
        let control = Control::new();
        let notes = [root.join("notes.txt")];

        let unknown = create(&notes, &root.join("notes.rar"), &control).unwrap_err();
        assert!(
            unknown
                .to_string()
                .starts_with("End the archive's name with one of: .zip")
        );
        let taken = create(&notes, &root.join("notes.txt"), &control);
        assert!(taken.is_err());
        fs::write(root.join("there.zip"), "mine").unwrap();
        let exists = create(&notes, &root.join("there.zip"), &control).unwrap_err();
        assert!(matches!(exists, Error::AlreadyExists(_)));
        assert_eq!(fs::read_to_string(root.join("there.zip")).unwrap(), "mine");

        let elsewhere = [root.join("notes.txt"), root.join("photos/readme")];
        assert!(create(&elsewhere, &root.join("mix.zip"), &control).is_err());
        let missing = create(&[root.join("gone")], &root.join("gone.zip"), &control);
        assert!(missing.is_err());
        assert!(
            !root.join("gone.zip").exists(),
            "the unfinished archive is removed"
        );

        // `there.zip` is not really an archive.
        let before = listing(&root);
        let broken = extract(&root.join("there.zip"), &control).unwrap_err();
        assert!(matches!(broken, Error::Tool(_)), "{broken}");
        assert!(!broken.to_string().contains('\n'));
        assert_eq!(listing(&root), before, "no empty folder is left");
        assert!(extract(&root.join("notes.txt"), &control).is_err());

        let stopped = Control::new();
        stopped.cancel();
        let archive = root.join("stopped.zip");
        assert!(matches!(
            create(&notes, &archive, &stopped),
            Err(Error::Cancelled)
        ));
        assert!(!archive.exists());
    }
}

#[cfg(test)]
mod extract_to_tests {
    use super::*;

    /// An archive holding `docs/a.txt`, `docs/b.txt` and `top.txt`.
    fn sample(dir: &Path) -> PathBuf {
        let source = dir.join("source");
        fs::create_dir_all(source.join("docs")).unwrap();
        fs::write(source.join("docs/a.txt"), "new a").unwrap();
        fs::write(source.join("docs/b.txt"), "new b").unwrap();
        fs::write(source.join("top.txt"), "new top").unwrap();
        let archive = dir.join("sample.tar.gz");
        let sources = [source.join("docs"), source.join("top.txt")];
        create(&sources, &archive, &Control::default()).unwrap();
        archive
    }

    #[test]
    fn contents_go_straight_into_the_chosen_folder() {
        let dir = tempfile::tempdir().unwrap();
        let archive = sample(dir.path());
        let out = dir.path().join("deep/er/out");

        let report = extract_to(&[archive], &out, &Control::default());
        assert!(report.is_clean() && report.skipped.is_empty());
        assert_eq!(report.done, std::slice::from_ref(&out));
        assert_eq!(fs::read_to_string(out.join("docs/a.txt")).unwrap(), "new a");
        assert_eq!(fs::read_to_string(out.join("top.txt")).unwrap(), "new top");
        let mut names: Vec<_> = fs::read_dir(&out)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["docs", "top.txt"], "nothing else is left behind");
    }

    #[test]
    fn nothing_already_there_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let archive = sample(dir.path());
        let out = dir.path().join("out");
        fs::create_dir_all(out.join("docs")).unwrap();
        fs::write(out.join("docs/a.txt"), "mine").unwrap();
        fs::write(out.join("docs/keep.txt"), "mine too").unwrap();
        fs::create_dir(out.join("top.txt")).unwrap();

        let report = extract_to(&[archive], &out, &Control::default());
        assert!(report.is_clean());
        let mut skipped = report.skipped.clone();
        skipped.sort();
        assert_eq!(skipped, [out.join("docs/a.txt"), out.join("top.txt")]);
        assert_eq!(fs::read_to_string(out.join("docs/a.txt")).unwrap(), "mine");
        assert_eq!(
            fs::read_to_string(out.join("docs/keep.txt")).unwrap(),
            "mine too"
        );
        assert_eq!(fs::read_to_string(out.join("docs/b.txt")).unwrap(), "new b");
        assert!(out.join("top.txt").is_dir());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
    }

    #[test]
    fn several_archives_each_get_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let first = sample(dir.path());
        let second = dir.path().join("other.zip");
        create(
            &[dir.path().join("source/top.txt")],
            &second,
            &Control::default(),
        )
        .unwrap();
        let out = dir.path().join("out");
        fs::create_dir_all(out.join("sample")).unwrap();

        let report = extract_to(&[first, second], &out, &Control::default());
        assert!(report.is_clean() && report.skipped.is_empty());
        // A name that is taken gets a number rather than being filled.
        assert_eq!(report.done.len(), 2);
        assert_ne!(report.done[0], out.join("sample"));
        assert!(report.done[0].join("docs/b.txt").is_file());
        assert_eq!(report.done[1], out.join("other"));
        assert!(out.join("other/top.txt").is_file());
        assert_eq!(fs::read_dir(out.join("sample")).unwrap().count(), 0);
    }

    #[test]
    fn a_bad_archive_leaves_no_folder_behind() {
        let dir = tempfile::tempdir().unwrap();
        let broken = dir.path().join("broken.zip");
        fs::write(&broken, "not an archive").unwrap();
        let out = dir.path().join("out");

        let report = extract_to(std::slice::from_ref(&broken), &out, &Control::default());
        assert_eq!(report.failed.len(), 1);
        assert!(report.done.is_empty());
        assert!(!out.exists());

        // A folder that was there stays, without the leftovers.
        fs::create_dir(&out).unwrap();
        fs::write(out.join("mine.txt"), "").unwrap();
        extract_to(&[broken], &out, &Control::default());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 1);
    }
}

#[cfg(test)]
mod extract_and_bin_tests {
    use super::*;
    use crate::undo::{FolderBin, Undo};

    fn packed(dir: &Path, name: &str) -> PathBuf {
        let source = dir.join(format!("{name}-source"));
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("a.txt"), "a").unwrap();
        fs::write(source.join("b.txt"), "b").unwrap();
        let archive = dir.join(format!("{name}.zip"));
        let sources = [source.join("a.txt"), source.join("b.txt")];
        create(&sources, &archive, &Control::default()).unwrap();
        archive
    }

    #[test]
    fn a_package_or_a_disc_is_not_opened_as_a_folder() {
        for name in ["a.zip", "b.tar.gz", "c.7z", "D.RAR", "e.tar.zst"] {
            assert!(opens_as_folder(name), "{name}");
        }
        for name in ["app.jar", "disc.iso", "tool.deb", "tool.rpm", "notes.txt"] {
            assert!(!opens_as_folder(name), "{name}");
        }
        assert!(is_archive("disc.iso"));
    }

    #[test]
    fn an_archive_that_came_out_goes_to_the_bin_and_one_that_did_not_stays() {
        let dir = tempfile::tempdir().unwrap();
        let bin = FolderBin::new(dir.path().join(".bin"));
        let good = packed(dir.path(), "good");
        let bad = dir.path().join("bad.zip");
        fs::write(&bad, "this is not a zip file at all").unwrap();

        let archives = [good.clone(), bad.clone()];
        let (report, binned) = extract_and_bin(&archives, &bin, &Control::default());
        assert_eq!(report.done, [dir.path().join("good")]);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(binned, std::slice::from_ref(&good));
        assert!(!good.exists(), "the archive that came out is in the bin");
        assert!(bad.exists(), "the one that did not is left alone");
        assert!(
            !dir.path().join("bad").exists(),
            "and leaves nothing behind"
        );
        assert_eq!(bin.holds(), std::slice::from_ref(&good));

        // Taking it back swaps them: the folder goes, the archive returns.
        let undo = Undo::Swap {
            discard: report.done.clone(),
            restore: binned,
        };
        let back = undo.apply(&bin, &Control::default());
        assert!(back.is_clean());
        assert!(good.is_file() && !dir.path().join("good").exists());

        // And doing it again swaps them once more.
        let redo = undo.inverse(&back).unwrap();
        assert_eq!(
            redo,
            Undo::Swap {
                discard: vec![good.clone()],
                restore: vec![dir.path().join("good")],
            }
        );
        assert!(redo.apply(&bin, &Control::default()).is_clean());
        assert!(!good.exists());
        assert_eq!(
            fs::read_to_string(dir.path().join("good/a.txt")).unwrap(),
            "a"
        );
    }
}
