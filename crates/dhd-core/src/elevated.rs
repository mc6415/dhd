//! Doing one operation as the administrator.
//!
//! The window never runs as root. When something is refused for want of
//! permission, that one operation can be handed to a small helper program
//! that polkit starts as root after asking for the password (`pkexec`).
//! The request goes to the helper on its input, and what came of it comes
//! back on its output, a line at a time:
//!
//! ```text
//! dhd-root 1              the helper answers with how far it has got
//! copy keep                 p 3 1048576 4194304
//! to /etc/thing             done /etc/thing/a.conf
//! path /home/ada/a.conf     failed /etc/thing/b.conf<tab>why
//! go                        end
//! ```
//!
//! After `go`, a line saying `stop`, or the input closing, asks the helper
//! to stop. Paths are written with anything that is not plain ASCII as `%`
//! and two hex digits, so that a line is always one path.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::ops::{self, Clash, Control, Report};
use crate::undo::{Bin, Binned};
use crate::{Error, Result};

/// The first line of a request: what speaks, and which form of it.
const GREETING: &str = "dhd-root 1";

/// One operation for the helper to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// `keep_both` puts a thing whose name is taken beside what is there,
    /// under a numbered name; without it, such a thing is left where it
    /// was. Nothing is ever replaced this way: what was replaced would
    /// have nowhere to go but away for good.
    Copy {
        sources: Vec<PathBuf>,
        dest: PathBuf,
        keep_both: bool,
    },
    Move {
        sources: Vec<PathBuf>,
        dest: PathBuf,
        keep_both: bool,
    },
    Delete(Vec<PathBuf>),
    Rename {
        path: PathBuf,
        name: String,
    },
    /// Makes a file, or a folder, called `name` in `parent`.
    Create {
        parent: PathBuf,
        name: String,
        folder: bool,
    },
}

/// The bin the helper has: none. It is root, and its bin would be root's.
#[derive(Debug)]
struct NoBin;

impl Bin for NoBin {
    fn discard(&self, path: &Path) -> Result<()> {
        Err(Error::Trash(format!(
            "{} is not replaced as administrator",
            path.display()
        )))
    }
    fn restore(&self, paths: &[PathBuf]) -> Vec<Result<()>> {
        paths
            .iter()
            .map(|_| Err(Error::Trash("there is no bin here".to_string())))
            .collect()
    }
    fn home(&self) -> PathBuf {
        PathBuf::from("/nonexistent/dhd-root/bin")
    }
    fn list(&self) -> Result<Vec<Binned>> {
        Ok(Vec::new())
    }
    fn put_back(&self, kept: &[PathBuf]) -> Vec<Result<PathBuf>> {
        kept.iter()
            .map(|_| Err(Error::Trash("there is no bin here".to_string())))
            .collect()
    }
    fn purge(&self, kept: &[PathBuf]) -> Vec<Result<()>> {
        kept.iter()
            .map(|_| Err(Error::Trash("there is no bin here".to_string())))
            .collect()
    }
}

fn clash(keep_both: bool) -> Clash {
    if keep_both {
        Clash::KeepBoth
    } else {
        Clash::Skip
    }
}

impl Request {
    /// What the request is about, first: for saying where a failure of the
    /// whole of it belongs.
    pub fn first_path(&self) -> &Path {
        match self {
            Self::Copy { sources, dest, .. } | Self::Move { sources, dest, .. } => {
                sources.first().unwrap_or(dest)
            }
            Self::Delete(paths) => paths.first().map_or(Path::new("/"), PathBuf::as_path),
            Self::Rename { path, .. } => path,
            Self::Create { parent, .. } => parent,
        }
    }

    /// How many things it is asked to deal with.
    pub fn total(&self) -> usize {
        match self {
            Self::Copy { sources, .. } | Self::Move { sources, .. } => sources.len(),
            Self::Delete(paths) => paths.len(),
            Self::Rename { .. } | Self::Create { .. } => 1,
        }
    }

    /// Does it, in this process and as whoever this process is.
    pub fn perform(&self, control: &Control) -> Report {
        match self {
            Self::Copy {
                sources,
                dest,
                keep_both,
            } => ops::copy_into_with(sources, dest, clash(*keep_both), &NoBin, control),
            Self::Move {
                sources,
                dest,
                keep_both,
            } => ops::move_into_with(sources, dest, clash(*keep_both), &NoBin, control),
            Self::Delete(paths) => ops::delete(paths, control),
            Self::Rename { path, name } => {
                let mut report = Report::default();
                match ops::rename(path, name) {
                    Ok(now) => {
                        report.moved.push((path.clone(), now.clone()));
                        report.done.push(now);
                    }
                    Err(error) => report.failed.push((path.clone(), error)),
                }
                report
            }
            Self::Create {
                parent,
                name,
                folder,
            } => {
                let mut report = Report::default();
                match ops::create(parent, name, *folder) {
                    Ok(created) => {
                        report.made.push(created.top);
                        report.done.push(created.path);
                    }
                    Err(error) => report.failed.push((parent.clone(), error)),
                }
                report
            }
        }
    }

    fn write(&self, out: &mut impl Write) -> std::io::Result<()> {
        writeln!(out, "{GREETING}")?;
        let keeping = |keep_both: &bool| if *keep_both { "keep" } else { "skip" };
        match self {
            Self::Copy {
                sources,
                dest,
                keep_both,
            } => {
                writeln!(out, "copy {}", keeping(keep_both))?;
                writeln!(out, "to {}", escape(dest.as_os_str().as_encoded_bytes()))?;
                write_paths(out, sources)?;
            }
            Self::Move {
                sources,
                dest,
                keep_both,
            } => {
                writeln!(out, "move {}", keeping(keep_both))?;
                writeln!(out, "to {}", escape(dest.as_os_str().as_encoded_bytes()))?;
                write_paths(out, sources)?;
            }
            Self::Delete(paths) => {
                writeln!(out, "delete")?;
                write_paths(out, paths)?;
            }
            Self::Rename { path, name } => {
                writeln!(out, "rename")?;
                writeln!(out, "name {}", escape(name.as_bytes()))?;
                write_paths(out, std::slice::from_ref(path))?;
            }
            Self::Create {
                parent,
                name,
                folder,
            } => {
                writeln!(out, "create {}", if *folder { "folder" } else { "file" })?;
                writeln!(out, "name {}", escape(name.as_bytes()))?;
                write_paths(out, std::slice::from_ref(parent))?;
            }
        }
        writeln!(out, "go")?;
        out.flush()
    }

    /// Reads a request, up to and with its `go`. Anything not understood
    /// is refused whole: the helper does nothing it was not plainly asked.
    fn read(input: &mut impl BufRead) -> std::result::Result<Self, String> {
        let mut lines = input.lines();
        let mut next = || match lines.next() {
            Some(Ok(line)) => Ok(line),
            Some(Err(error)) => Err(format!("the request could not be read: {error}")),
            None => Err("the request ended early".to_string()),
        };
        if next()? != GREETING {
            return Err("not a request this helper understands".to_string());
        }
        let what = next()?;
        let (mut dest, mut name, mut paths) = (None, None, Vec::new());
        loop {
            let line = next()?;
            if line == "go" {
                break;
            }
            let (key, value) = line
                .split_once(' ')
                .ok_or_else(|| format!("not understood: {line:?}"))?;
            let value = unescape(value).ok_or_else(|| format!("not understood: {line:?}"))?;
            match key {
                "to" => dest = Some(path_from(value)?),
                "path" => paths.push(path_from(value)?),
                "name" => {
                    name = Some(String::from_utf8(value).map_err(|_| "a name is not text")?);
                }
                _ => return Err(format!("not understood: {line:?}")),
            }
        }
        let one = |paths: Vec<PathBuf>| match <[PathBuf; 1]>::try_from(paths) {
            Ok([path]) => Ok(path),
            Err(_) => Err("that takes one path".to_string()),
        };
        let some = |paths: Vec<PathBuf>| match paths.is_empty() {
            true => Err("nothing to do it to".to_string()),
            false => Ok(paths),
        };
        let keep = |word: &str| match word {
            "keep" => Ok(true),
            "skip" => Ok(false),
            other => Err(format!("not understood: {other:?}")),
        };
        let missing = |what: &str| format!("the request names no {what}");
        match what.split_once(' ').unwrap_or((&what, "")) {
            ("copy", word) => Ok(Self::Copy {
                sources: some(paths)?,
                dest: dest.ok_or_else(|| missing("folder to go to"))?,
                keep_both: keep(word)?,
            }),
            ("move", word) => Ok(Self::Move {
                sources: some(paths)?,
                dest: dest.ok_or_else(|| missing("folder to go to"))?,
                keep_both: keep(word)?,
            }),
            ("delete", "") => Ok(Self::Delete(some(paths)?)),
            ("rename", "") => Ok(Self::Rename {
                path: one(paths)?,
                name: name.ok_or_else(|| missing("name"))?,
            }),
            ("create", kind @ ("folder" | "file")) => Ok(Self::Create {
                parent: one(paths)?,
                name: name.ok_or_else(|| missing("name"))?,
                folder: kind == "folder",
            }),
            _ => Err(format!("not understood: {what:?}")),
        }
    }
}

fn write_paths(out: &mut impl Write, paths: &[PathBuf]) -> std::io::Result<()> {
    for path in paths {
        writeln!(out, "path {}", escape(path.as_os_str().as_encoded_bytes()))?;
    }
    Ok(())
}

/// Only whole paths from the root: the helper has no folder of its own to
/// read others against.
fn path_from(bytes: Vec<u8>) -> std::result::Result<PathBuf, String> {
    use std::os::unix::ffi::OsStringExt;
    let path = PathBuf::from(std::ffi::OsString::from_vec(bytes));
    match path.is_absolute() {
        true => Ok(path),
        false => Err(format!("{} is not a whole path", path.display())),
    }
}

fn escape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        if (0x21..=0x7e).contains(&byte) && byte != b'%' {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn unescape(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let pair = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&pair).ok()?, 16).ok()?);
        } else {
            out.push(byte);
        }
    }
    Some(out)
}

fn write_report(out: &mut impl Write, report: &Report) -> std::io::Result<()> {
    let path = |path: &Path| escape(path.as_os_str().as_encoded_bytes());
    for done in &report.done {
        writeln!(out, "done {}", path(done))?;
    }
    for (from, to) in &report.moved {
        writeln!(out, "moved {}\t{}", path(from), path(to))?;
    }
    for skipped in &report.skipped {
        writeln!(out, "skipped {}", path(skipped))?;
    }
    for made in &report.made {
        writeln!(out, "made {}", path(made))?;
    }
    for (failed, error) in &report.failed {
        writeln!(
            out,
            "failed {}\t{}",
            path(failed),
            escape(error.to_string().as_bytes())
        )?;
    }
    if report.cancelled {
        writeln!(out, "cancelled")?;
    }
    writeln!(out, "end")?;
    out.flush()
}

/// The helper's whole work: reads one request from `input`, does it, and
/// writes what came of it to `output`. Returns whether it was understood.
pub fn serve(input: impl Read + Send + 'static, mut output: impl Write + Send) -> bool {
    let mut input = BufReader::new(input);
    let request = match Request::read(&mut input) {
        Ok(request) => request,
        Err(why) => {
            let _ = writeln!(output, "refused {}", escape(why.as_bytes()));
            let _ = output.flush();
            return false;
        }
    };
    let control = std::sync::Arc::new(Control::new());
    // Asked to stop, or whoever asked has gone: either way, stop.
    std::thread::spawn({
        let control = control.clone();
        move || {
            let mut line = String::new();
            loop {
                line.clear();
                match input.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if line.trim() == "stop" => break,
                    Ok(_) => {}
                }
            }
            control.cancel();
        }
    });
    let finished = AtomicBool::new(false);
    let report = std::thread::scope(|scope| {
        // How far it has got, said whenever that changes.
        let teller = scope.spawn(|| {
            let mut said = (0, 0, 0);
            let output = &mut output;
            loop {
                // Looked at first, so that the last word is the last count.
                let last = finished.load(Ordering::Relaxed);
                // Items done, bytes written, and bytes to write in all:
                // nought until that has been added up, or if it cannot be.
                let now = (
                    control.items_done(),
                    control.bytes_done(),
                    control.bytes_total().unwrap_or(0),
                );
                if now != said {
                    said = now;
                    if writeln!(output, "p {} {} {}", now.0, now.1, now.2)
                        .and_then(|()| output.flush())
                        .is_err()
                    {
                        // No one is listening any more.
                        control.cancel();
                        break;
                    }
                }
                if last {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let report = request.perform(&control);
        finished.store(true, Ordering::Relaxed);
        let _ = teller.join();
        report
    });
    write_report(&mut output, &report).is_ok()
}

/// Has the helper do `request`, started by `command` (`pkexec` and the
/// helper, outside of tests), and waits for what came of it. `control` is
/// kept in step with the helper's progress, and stopping it stops the
/// helper.
pub fn ask(mut command: Command, request: &Request, control: &Control) -> Report {
    let whole = |why: String| {
        let mut report = Report::default();
        report
            .failed
            .push((request.first_path().to_path_buf(), Error::Tool(why)));
        report
    };
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = match command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return whole(format!(
                "{program} was not found: doing things as administrator needs polkit"
            ));
        }
        Err(error) => return whole(format!("{program} could not be started: {error}")),
    };
    let mut stdin = child.stdin.take().expect("its input is a pipe");
    let stdout = child.stdout.take().expect("its output is a pipe");
    let mut stderr = child.stderr.take().expect("its errors are a pipe");

    let finished = AtomicBool::new(false);
    let mut report = Report::default();
    let mut ended = false;
    let mut refused = None;
    let said = std::thread::scope(|scope| {
        // The input stays open while the helper works: closing it is a
        // way of telling it to stop.
        scope.spawn(|| {
            if request.write(&mut stdin).is_err() {
                return;
            }
            while !finished.load(Ordering::Relaxed) {
                if control.is_cancelled() {
                    let _ = writeln!(stdin, "stop").and_then(|()| stdin.flush());
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            while !finished.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let complaints = scope.spawn(|| {
            let mut said = String::new();
            let _ = stderr.read_to_string(&mut said);
            said
        });
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let (key, value) = line.split_once(' ').unwrap_or((&line, ""));
            let fields: Option<Vec<Vec<u8>>> = value.split('\t').map(unescape).collect();
            let Some(fields) = fields else { continue };
            let path = |index: usize| {
                use std::os::unix::ffi::OsStringExt;
                fields
                    .get(index)
                    .map(|bytes| PathBuf::from(std::ffi::OsString::from_vec(bytes.clone())))
            };
            match (key, path(0), path(1)) {
                ("p", _, _) => {
                    let mut numbers = value.split(' ').map(str::parse::<u64>);
                    if let (Some(Ok(items)), Some(Ok(bytes))) = (numbers.next(), numbers.next()) {
                        control.set_items(items as usize);
                        control.set_bytes(bytes);
                        // An older helper says nothing of the whole.
                        if let Some(Ok(total)) = numbers.next() {
                            control.set_total(total);
                        }
                    }
                }
                ("done", Some(path), _) => report.done.push(path),
                ("moved", Some(from), Some(to)) => report.moved.push((from, to)),
                ("skipped", Some(path), _) => report.skipped.push(path),
                ("made", Some(path), _) => report.made.push(path),
                ("failed", Some(path), _) => {
                    let why = fields.get(1).cloned().unwrap_or_default();
                    report.failed.push((
                        path,
                        Error::Tool(String::from_utf8_lossy(&why).into_owned()),
                    ));
                }
                ("refused", _, _) => {
                    refused = Some(String::from_utf8_lossy(&fields[0]).into_owned());
                }
                ("cancelled", _, _) => report.cancelled = true,
                ("end", _, _) => ended = true,
                _ => {}
            }
        }
        finished.store(true, Ordering::Relaxed);
        complaints.join().unwrap_or_default()
    });
    let status = child.wait();
    if ended {
        return report;
    }
    // It never got to the end: say why, as far as can be told.
    let why = match (refused, status.ok().and_then(|status| status.code())) {
        (Some(why), _) => format!("The helper refused: {why}"),
        // What pkexec answers with when the question was dismissed.
        (None, Some(126)) => "Not done: the password was not given".to_string(),
        (None, Some(127)) => {
            "Not done: it was not authorised. Is a polkit agent running?".to_string()
        }
        (None, _) => match said.lines().last() {
            Some(last) => format!("The helper stopped: {last}"),
            None => "The helper stopped before it was done".to_string(),
        },
    };
    report
        .failed
        .push((request.first_path().to_path_buf(), Error::Tool(why)));
    report
}

/// Whether something failed for want of permission, which doing it as
/// administrator would get past.
pub fn is_denied(error: &Error) -> bool {
    matches!(error, Error::Io { source, .. } if source.kind() == std::io::ErrorKind::PermissionDenied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn round_trip(request: &Request) -> Request {
        let mut wire = Vec::new();
        request.write(&mut wire).unwrap();
        Request::read(&mut wire.as_slice()).unwrap()
    }

    #[test]
    fn a_request_comes_out_as_it_went_in() {
        use std::os::unix::ffi::OsStringExt;
        let odd = PathBuf::from(std::ffi::OsString::from_vec(
            b"/tmp/a b/100%\tcaf\xc3\xa9\n\xff".to_vec(),
        ));
        for request in [
            Request::Copy {
                sources: vec![odd.clone(), PathBuf::from("/etc/hosts")],
                dest: PathBuf::from("/srv/a b"),
                keep_both: true,
            },
            Request::Move {
                sources: vec![odd.clone()],
                dest: PathBuf::from("/srv"),
                keep_both: false,
            },
            Request::Delete(vec![odd.clone(), PathBuf::from("/x")]),
            Request::Rename {
                path: odd.clone(),
                name: "new name\t%.txt".to_string(),
            },
            Request::Create {
                parent: PathBuf::from("/etc"),
                name: "a/b c".to_string(),
                folder: true,
            },
            Request::Create {
                parent: PathBuf::from("/etc"),
                name: "x".to_string(),
                folder: false,
            },
        ] {
            assert_eq!(round_trip(&request), request);
        }
    }

    #[test]
    fn what_is_not_plainly_a_request_is_refused() {
        let refuse = |text: &str| Request::read(&mut text.as_bytes()).unwrap_err();
        refuse("");
        refuse("dhd-root 2\ndelete\npath /x\ngo\n");
        refuse("dhd-root 1\ndelete\npath /x\n");
        refuse("dhd-root 1\ndelete\ngo\n");
        refuse("dhd-root 1\ndelete\npath relative/x\ngo\n");
        refuse("dhd-root 1\nformat\npath /x\ngo\n");
        refuse("dhd-root 1\ncopy replace\nto /y\npath /x\ngo\n");
        refuse("dhd-root 1\ncopy keep\npath /x\ngo\n");
        refuse("dhd-root 1\nrename\npath /x\ngo\n");
        refuse("dhd-root 1\nrename\nname y\npath /x\npath /z\ngo\n");
        refuse("dhd-root 1\ndelete\npath /x\nrm -rf /\ngo\n");
        refuse("dhd-root 1\ndelete\npath /x%Z\ngo\n");
    }

    /// Serves a request in this process, over real pipes, and returns the
    /// helper's side of the talk.
    fn served(request: &str) -> String {
        let (reader, mut writer) = std::io::pipe().unwrap();
        writer.write_all(request.as_bytes()).unwrap();
        let mut said = Vec::new();
        serve(reader, &mut said);
        drop(writer);
        String::from_utf8(said).unwrap()
    }

    #[test]
    fn the_helper_does_what_it_is_asked_and_says_what_came_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("a.txt"), "a").unwrap();
        fs::create_dir(root.join("into")).unwrap();
        let path = |name: &str| escape(root.join(name).as_os_str().as_encoded_bytes());

        let said = served(&format!(
            "dhd-root 1\ncopy keep\nto {}\npath {}\npath {}\ngo\n",
            path("into"),
            path("a.txt"),
            path("missing.txt"),
        ));
        assert_eq!(fs::read_to_string(root.join("into/a.txt")).unwrap(), "a");
        let lines: Vec<&str> = said
            .lines()
            .filter(|line| !line.starts_with("p "))
            .collect();
        assert_eq!(lines[0], format!("done {}", path("into/a.txt")));
        assert_eq!(lines[1], format!("made {}", path("into/a.txt")));
        assert!(lines[2].starts_with(&format!("failed {}\t", path("missing.txt"))));
        assert_eq!(lines[3], "end");

        let said = served(&format!(
            "dhd-root 1\ncreate folder\nname new%20one\npath {}\ngo\n",
            path("into")
        ));
        assert!(root.join("into/new one").is_dir(), "{said}");
        let said = served(&format!(
            "dhd-root 1\nrename\nname b.txt\npath {}\ngo\n",
            path("a.txt")
        ));
        assert!(root.join("b.txt").is_file(), "{said}");
        assert!(said.contains(&format!("moved {}\t{}", path("a.txt"), path("b.txt"))));
        let said = served(&format!("dhd-root 1\ndelete\npath {}\ngo\n", path("into")));
        assert!(!root.join("into").exists(), "{said}");

        // Nothing is done for a request that is not understood.
        let said = served(&format!("dhd-root 1\nshred\npath {}\ngo\n", path("b.txt")));
        assert!(said.starts_with("refused "), "{said}");
        assert!(root.join("b.txt").is_file());
    }

    #[test]
    fn a_helper_that_never_answers_is_a_failure_that_says_why() {
        let request = Request::Delete(vec![PathBuf::from("/nonexistent/dhd/x")]);
        let control = Control::new();

        let report = ask(Command::new("/nonexistent/dhd/pkexec"), &request, &control);
        let (path, error) = &report.failed[0];
        assert_eq!(path, Path::new("/nonexistent/dhd/x"));
        assert!(error.to_string().contains("was not found"), "{error}");

        // As pkexec ends when its question is dismissed.
        let mut dismissed = Command::new("sh");
        dismissed.args(["-c", "exit 126"]);
        let report = ask(dismissed, &request, &control);
        assert_eq!(
            report.failed[0].1.to_string(),
            "Not done: the password was not given"
        );

        // One that falls over half way.
        let mut broken = Command::new("sh");
        broken.args(["-c", "echo done /x; echo it broke >&2; exit 1"]);
        let report = ask(broken, &request, &control);
        assert_eq!(report.done, [PathBuf::from("/x")]);
        assert_eq!(
            report.failed[0].1.to_string(),
            "The helper stopped: it broke"
        );
    }
}
