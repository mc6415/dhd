//! What is running, shown by the desktop while the window is out of sight:
//! on Plasma a job in its notifications, as Dolphin's copies are, and
//! elsewhere a notification with a bar.
//!
//! The showing is done by `dhd-portal --progress`, started from here the
//! first time there is something to show and written to from then on: a
//! line a second for each operation, and one when it ends. Plasma keeps a
//! job on show only while whoever asked for it stays on the bus, so this
//! cannot be a command a time, as notifications are; and going through
//! that program keeps the file manager itself free of D-Bus. It writes
//! back when the desktop's own stop button is pressed, and the operation
//! is stopped here.
//!
//! The lines are described in `dhd-portal`'s `progress.rs`.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use dhd_core::Control;

/// What the program says first, before which nothing it writes counts.
const GREETING: &str = "dhd-progress 1";

/// It has been started and has said nothing yet.
const WAITING: u8 = 0;
/// It has said who it is.
const UP: u8 = 1;
/// It has ended, or was never what it should be.
const GONE: u8 = 2;

/// How one operation is going.
#[derive(Debug, Clone)]
pub struct Figures<'a> {
    pub id: u64,
    /// How far along it is, from nought to one, where that can be told.
    pub fraction: Option<f32>,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    /// Bytes a second.
    pub speed: Option<u64>,
    pub items_done: usize,
    pub items_total: usize,
    pub elapsed: Duration,
    /// What it is doing, in a word: "Copying".
    pub verb: &'a str,
    /// How it is going, in a line, for a desktop that is not given the
    /// figures.
    pub info: &'a str,
    /// The folder things are going to, if there is one.
    pub dest: Option<&'a Path>,
}

/// How an operation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Done,
    Failed,
    Stopped,
}

/// Text as one field of a line: nothing in it can end the field or the
/// line.
fn field(text: &str) -> String {
    text.replace(['\t', '\n', '\r'], " ")
}

/// The line that says how an operation is going.
pub fn job_line(figures: &Figures<'_>) -> String {
    let percent = figures.fraction.map_or("-".to_string(), |fraction| {
        ((fraction.clamp(0.0, 1.0) * 100.0) as u32).to_string()
    });
    let dest = figures
        .dest
        .map(|dest| dest.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!(
        "job\t{}\t{percent}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        figures.id,
        figures.bytes_done,
        figures.bytes_total.unwrap_or(0),
        figures.speed.unwrap_or(0),
        figures.items_done,
        figures.items_total,
        figures.elapsed.as_millis(),
        field(figures.verb),
        field(figures.info),
        field(&dest),
    )
}

/// The line that says an operation has ended, and how.
pub fn end_line(id: u64, how: How, heading: &str, message: &str) -> String {
    let how = match how {
        How::Done => "done",
        How::Failed => "failed",
        How::Stopped => "stopped",
    };
    format!("end\t{id}\t{how}\t{}\t{}", field(heading), field(message))
}

/// The program that shows operations to the desktop, while it runs.
#[derive(Debug)]
pub struct Outside {
    lines: mpsc::Sender<String>,
    /// The operations it may be asked to stop.
    controls: Arc<Mutex<HashMap<u64, Arc<Control>>>>,
    state: Arc<AtomicU8>,
}

impl Outside {
    /// Where `dhd-portal` is: beside this program first, so that a build
    /// that was not installed uses its own.
    #[cfg_attr(test, allow(dead_code))]
    pub fn program() -> Option<PathBuf> {
        let beside = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("dhd-portal")));
        beside
            .into_iter()
            .chain([
                PathBuf::from("/usr/lib/dhd/dhd-portal"),
                PathBuf::from("/usr/bin/dhd-portal"),
            ])
            .find(|program| program.is_file())
    }

    /// Starts the program, given as a command and its arguments.
    pub fn start(command: &[OsString]) -> Option<Self> {
        let (program, arguments) = command.split_first()?;
        let mut child = Command::new(program)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut input = child.stdin.take()?;
        let output = child.stdout.take()?;

        let controls: Arc<Mutex<HashMap<u64, Arc<Control>>>> = Arc::default();
        let state = Arc::new(AtomicU8::new(WAITING));
        let (lines, waiting) = mpsc::channel::<String>();

        // Written from a thread of its own: a program that has stopped
        // reading must not hold the window up.
        std::thread::spawn(move || {
            for line in waiting {
                if writeln!(input, "{line}")
                    .and_then(|()| input.flush())
                    .is_err()
                {
                    break;
                }
            }
            // Dropping its input is what tells the program to go.
        });

        std::thread::spawn({
            let controls = controls.clone();
            let state = state.clone();
            move || {
                for line in BufReader::new(output).lines() {
                    let Ok(line) = line else { break };
                    if state.load(Ordering::Relaxed) == WAITING {
                        if !line.starts_with(GREETING) {
                            break;
                        }
                        state.store(UP, Ordering::Relaxed);
                        continue;
                    }
                    let stop = line
                        .strip_prefix("stop\t")
                        .and_then(|id| id.parse::<u64>().ok());
                    if let Some(id) = stop
                        && let Ok(controls) = controls.lock()
                        && let Some(control) = controls.get(&id)
                    {
                        control.cancel();
                    }
                }
                state.store(GONE, Ordering::Relaxed);
                let _ = child.kill();
                let _ = child.wait();
            }
        });

        Some(Self {
            lines,
            controls,
            state,
        })
    }

    /// Whether the program has ended, or never was what it should be:
    /// nothing said to it now is shown.
    pub fn is_gone(&self) -> bool {
        self.state.load(Ordering::Relaxed) == GONE
    }

    /// Hands the program a line. False if there is no one to hand it to.
    pub fn tell(&self, line: String) -> bool {
        !self.is_gone() && self.lines.send(line).is_ok()
    }

    /// Lets the desktop's stop button stop this operation.
    pub fn watch(&self, id: u64, control: Arc<Control>) {
        if let Ok(mut controls) = self.controls.lock() {
            controls.insert(id, control);
        }
    }

    /// The operation is over: there is nothing left of it to stop.
    pub fn forget(&self, id: u64) {
        if let Ok(mut controls) = self.controls.lock() {
            controls.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn figures<'a>() -> Figures<'a> {
        Figures {
            id: 7,
            fraction: Some(0.54),
            bytes_done: 2254857830,
            bytes_total: Some(4187593113),
            speed: Some(88080384),
            items_done: 3,
            items_total: 12,
            elapsed: Duration::from_secs(26),
            verb: "Copying",
            info: "3 of 12 · 2.1 of 3.9 GiB",
            dest: Some(Path::new("/mnt/back up")),
        }
    }

    #[test]
    fn lines_are_written_as_the_program_reads_them() {
        // Letter for letter the line in dhd-portal's own tests: the two
        // programs share no code, only this.
        assert_eq!(
            job_line(&figures()),
            "job\t7\t54\t2254857830\t4187593113\t88080384\t3\t12\t26000\tCopying\t\
             3 of 12 · 2.1 of 3.9 GiB\t/mnt/back up"
        );

        // What is not known is said to be not known, and a name cannot
        // break the line it is in.
        let unknown = Figures {
            fraction: None,
            bytes_total: None,
            speed: None,
            dest: None,
            info: "odd\tname\nhere",
            ..figures()
        };
        assert_eq!(
            job_line(&unknown),
            "job\t7\t-\t2254857830\t0\t0\t3\t12\t26000\tCopying\todd name here\t"
        );

        assert_eq!(
            end_line(
                7,
                How::Failed,
                "Copying finished with problems",
                "No room\nleft"
            ),
            "end\t7\tfailed\tCopying finished with problems\tNo room left"
        );
        assert_eq!(end_line(8, How::Done, "Done", "x"), "end\t8\tdone\tDone\tx");
        assert_eq!(end_line(9, How::Stopped, "", ""), "end\t9\tstopped\t\t");
    }

    /// Waits for something that another thread brings about.
    fn eventually(what: &str, mut happened: impl FnMut() -> bool) {
        for _ in 0..500 {
            if happened() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("{what}");
    }

    #[test]
    fn the_desktops_stop_button_stops_the_operation() {
        let dir = tempfile::tempdir().unwrap();
        let heard = dir.path().join("heard");
        // A stand-in for the program: it says who it is, writes down what
        // it is told, and asks for operation 3 to be stopped.
        let script = dir.path().join("program");
        std::fs::write(
            &script,
            format!(
                "printf 'dhd-progress 1\\tplasma\\n'\n\
                 read -r line; printf '%s\\n' \"$line\" > '{0}.part'; mv '{0}.part' '{0}'\n\
                 printf 'stop\\t4\\nnonsense\\nstop\\t3\\n'\n\
                 cat > /dev/null\n",
                heard.display()
            ),
        )
        .unwrap();

        let outside = Outside::start(&["/bin/sh".into(), script.into()]).unwrap();
        let (wanted, other) = (Arc::new(Control::new()), Arc::new(Control::new()));
        outside.watch(3, wanted.clone());
        outside.watch(5, other.clone());
        assert!(outside.tell(job_line(&figures())));

        eventually("the operation was not stopped", || wanted.is_cancelled());
        assert!(!other.is_cancelled());
        assert_eq!(
            std::fs::read_to_string(&heard).unwrap().trim_end(),
            job_line(&figures())
        );
        assert!(!outside.is_gone());
    }

    #[test]
    fn a_program_that_is_not_the_one_is_not_talked_to() {
        // It says the wrong thing first, or nothing at all.
        let wrong = Outside::start(&["/bin/sh".into(), "-c".into(), "echo hello; cat".into()]);
        let wrong = wrong.unwrap();
        eventually("it was still trusted", || wrong.is_gone());
        assert!(!wrong.tell("job".to_string()));

        let silent = Outside::start(&["/bin/sh".into(), "-c".into(), "exit 0".into()]).unwrap();
        eventually("it was still waited for", || silent.is_gone());

        assert!(Outside::start(&["/nowhere/dhd-portal".into()]).is_none());
        assert!(Outside::start(&[]).is_none());
    }
}
