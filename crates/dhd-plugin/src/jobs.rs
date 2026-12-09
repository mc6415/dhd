//! Programs a plugin started with `dhd.job` and left running: what they
//! print is handed to the plugin a line at a time, as it comes, and they
//! can be stopped.
//!
//! Each program has threads of its own here that read what it prints and
//! wait for it to end. Lua collects from them between requests, so nothing
//! of a plugin's ever runs off Lua's own thread.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::Effect;

/// How many may run at once.
pub const AT_ONCE: usize = 8;
/// The longest line handed over whole. What is past it is dropped.
const LINE_LIMIT: usize = 4 * 1024 * 1024;
/// How much may wait to be handed over before the program is made to wait
/// too.
const WAITING_LIMIT: usize = 8 * 1024 * 1024;
/// The most kept of what a program printed as errors.
const ERRORS_LIMIT: u64 = 64 * 1024;
/// How long a program told to stop has to do so before it is killed.
const STOP_GRACE: Duration = Duration::from_secs(2);
/// How long what a program printed last is waited for once it has ended.
/// Something it started may still hold its output open.
const LAST_WORDS: Duration = Duration::from_millis(300);
/// How often a running program is looked at.
const LOOK: Duration = Duration::from_millis(20);

/// A key the output of a job answers to, and what it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobKey {
    pub key: String,
    pub title: String,
}

/// News of the programs plugins have running, for the front end, in the
/// order it happened. Collected with [`crate::Host::updates`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// A plugin started a program.
    Started {
        id: u64,
        /// What it is called where running things are listed.
        title: String,
        /// The plugin asked for its output to be put on show.
        show: bool,
        /// What there is to show before it has printed anything.
        text: String,
        keys: Vec<JobKey>,
    },
    /// More to show of what it has to say.
    Output { id: u64, text: String },
    /// All there is to show of it from now on, in place of what there
    /// was.
    Rewrite { id: u64, text: String },
    /// The plugin gave its output other keys to answer to, in place of
    /// those it had.
    Keys { id: u64, keys: Vec<JobKey> },
    /// What the plugin asked for while it was handed the output.
    Effects(Vec<Effect>),
    /// It ended. `code` is its exit code, where it was not a signal that
    /// ended it.
    Ended {
        id: u64,
        code: Option<i32>,
        stopped: bool,
    },
}

/// How a program ended.
pub(crate) struct End {
    pub code: Option<i32>,
    pub stopped: bool,
    pub errors: Vec<u8>,
}

/// What a program has printed that Lua has not collected yet.
#[derive(Default)]
struct Waiting {
    lines: VecDeque<Vec<u8>>,
    bytes: usize,
    /// It has printed all it is going to.
    closed: bool,
    end: Option<End>,
    /// Nobody will collect any more.
    dropped: bool,
}

/// One running program.
pub(crate) struct Running {
    child: Mutex<Child>,
    /// When it was told to stop, and whether it has been killed since.
    stopping: Mutex<Option<(Instant, bool)>>,
    waiting: Mutex<Waiting>,
    /// Told when there is room for more lines.
    room: Condvar,
}

/// A lock, whatever happened to the last thread to hold it.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Running {
    /// Sends a signal to the program and to everything it started, if it
    /// is still there to get it.
    fn signal(&self, signal: libc::c_int) {
        let mut child = locked(&self.child);
        // Until it has been waited for, its number cannot have passed to
        // another program.
        if let Ok(None) = child.try_wait() {
            // It leads a group of its own, which has its number.
            // SAFETY: `killpg` only takes two numbers.
            unsafe {
                libc::killpg(child.id() as libc::pid_t, signal);
            }
        }
    }

    /// Asks it to stop. It is killed if it has not, a little later.
    pub fn stop(&self) {
        let mut stopping = locked(&self.stopping);
        if stopping.is_none() {
            *stopping = Some((Instant::now(), false));
            drop(stopping);
            self.signal(libc::SIGTERM);
        }
    }

    /// Stops it at once, and whatever it started.
    fn kill(&self) {
        *locked(&self.stopping) = Some((Instant::now(), true));
        self.signal(libc::SIGKILL);
        let mut waiting = locked(&self.waiting);
        waiting.dropped = true;
        self.room.notify_all();
    }

    /// Takes up to `most` of the lines waiting; and how it ended, once it
    /// has and no line is left.
    pub fn collect(&self, most: usize) -> (Vec<Vec<u8>>, Option<End>) {
        let mut waiting = locked(&self.waiting);
        let count = most.min(waiting.lines.len());
        let lines: Vec<Vec<u8>> = waiting.lines.drain(..count).collect();
        waiting.bytes -= lines.iter().map(Vec::len).sum::<usize>();
        let end = if waiting.lines.is_empty() {
            waiting.end.take()
        } else {
            None
        };
        if end.is_some() {
            waiting.dropped = true;
        }
        self.room.notify_all();
        (lines, end)
    }
}

/// What the plugins' thread and the handles to it share: the programs that
/// are running, and the news the front end has not collected.
#[derive(Default)]
pub(crate) struct Shared {
    running: Mutex<HashMap<u64, Arc<Running>>>,
    updates: Mutex<Vec<Update>>,
    /// The number the last job went out under.
    last: Mutex<u64>,
}

impl Shared {
    pub fn get(&self, id: u64) -> Option<Arc<Running>> {
        locked(&self.running).get(&id).cloned()
    }

    pub fn forget(&self, id: u64) {
        locked(&self.running).remove(&id);
    }

    /// Leaves news for the front end, which collects all of it or none.
    pub fn tell(&self, news: impl IntoIterator<Item = Update>) {
        let mut updates = locked(&self.updates);
        for update in news {
            // Of one rewriting straight after another, only the last is
            // worth collecting.
            if let (Update::Rewrite { id, .. }, Some(Update::Rewrite { id: last, .. })) =
                (&update, updates.last())
                && id == last
            {
                updates.pop();
            }
            updates.push(update);
        }
    }

    pub fn updates(&self) -> Vec<Update> {
        std::mem::take(&mut locked(&self.updates))
    }

    /// Asks a job to stop. Says whether there was one to ask.
    pub fn stop(&self, id: u64) -> bool {
        match self.get(id) {
            Some(running) => {
                running.stop();
                true
            }
            None => false,
        }
    }

    /// Stops everything at once: there is nobody left to hear of it.
    pub fn kill_all(&self) {
        let running: Vec<Arc<Running>> = locked(&self.running).drain().map(|(_, r)| r).collect();
        for running in running {
            running.kill();
        }
    }

    /// Starts a program, with `input` to read if it is given any. Gives
    /// back the number it runs under.
    pub fn start(&self, mut command: Command, input: Option<Vec<u8>>) -> Result<u64, String> {
        if locked(&self.running).len() >= AT_ONCE {
            return Err(format!("{AT_ONCE} are running already"));
        }
        let program = command.get_program().to_string_lossy().into_owned();
        let mut child = command
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // A group of its own, so that stopping it stops what it
            // started as well.
            .process_group(0)
            .spawn()
            .map_err(|error| format!("{program}: {error}"))?;

        let (stdin, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let running = Arc::new(Running {
            child: Mutex::new(child),
            stopping: Mutex::new(None),
            waiting: Mutex::new(Waiting::default()),
            room: Condvar::new(),
        });

        if let (Some(mut stdin), Some(input)) = (stdin, input) {
            thread::spawn(move || {
                let _ = stdin.write_all(&input);
            });
        }
        if let Some(stdout) = stdout {
            let running = running.clone();
            thread::spawn(move || read_lines(stdout, &running));
        } else {
            locked(&running.waiting).closed = true;
        }
        let errors = Arc::new(Mutex::new(Vec::new()));
        if let Some(stderr) = stderr {
            let errors = errors.clone();
            thread::spawn(move || read_errors(stderr, &errors));
        }
        {
            let running = running.clone();
            thread::spawn(move || mind(&running, &errors));
        }

        let id = {
            let mut last = locked(&self.last);
            *last += 1;
            *last
        };
        locked(&self.running).insert(id, running);
        Ok(id)
    }
}

/// Reads what the program prints into lines, for as long as anybody wants
/// them.
fn read_lines(stdout: impl Read, running: &Running) {
    let mut reader = BufReader::new(stdout);
    while let Ok(Some(line)) = read_line(&mut reader) {
        let mut waiting = locked(&running.waiting);
        // Lua is behind: the program waits, as it would on a full pipe.
        while waiting.bytes > WAITING_LIMIT && !waiting.dropped {
            waiting = running
                .room
                .wait_timeout(waiting, Duration::from_millis(200))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        if waiting.dropped {
            return;
        }
        waiting.bytes += line.len();
        waiting.lines.push_back(line);
    }
    locked(&running.waiting).closed = true;
}

/// The next line, without its ending. A line longer than can be kept is cut
/// short. `None` at the end.
fn read_line(reader: &mut impl BufRead) -> std::io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let mut any = false;
    loop {
        let buffer = match reader.fill_buf() {
            Ok(buffer) => buffer,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if buffer.is_empty() {
            break;
        }
        any = true;
        let (piece, used, ended) = match buffer.iter().position(|byte| *byte == b'\n') {
            Some(at) => (&buffer[..at], at + 1, true),
            None => (buffer, buffer.len(), false),
        };
        let room = LINE_LIMIT.saturating_sub(line.len());
        line.extend_from_slice(&piece[..piece.len().min(room)]);
        reader.consume(used);
        if ended {
            break;
        }
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Ok(any.then_some(line))
}

/// Keeps the first of what the program prints as errors, and reads the
/// rest so that it never stalls on a full pipe.
fn read_errors(mut stderr: impl Read, errors: &Mutex<Vec<u8>>) {
    let mut buffer = [0u8; 8192];
    loop {
        match stderr.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                let mut errors = locked(errors);
                let room = (ERRORS_LIMIT as usize).saturating_sub(errors.len());
                errors.extend_from_slice(&buffer[..count.min(room)]);
            }
        }
    }
}

/// Waits for the program to end, killing it if it was told to stop and
/// has not, and writes down how it went.
fn mind(running: &Running, errors: &Mutex<Vec<u8>>) {
    let status = loop {
        match locked(&running.child).try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        let overdue = {
            let mut stopping = locked(&running.stopping);
            match &mut *stopping {
                Some((since, killed)) if !*killed && since.elapsed() >= STOP_GRACE => {
                    *killed = true;
                    true
                }
                _ => false,
            }
        };
        if overdue {
            running.signal(libc::SIGKILL);
        }
        thread::sleep(LOOK);
    };

    // What it printed last may still be on its way.
    let ended = Instant::now();
    while !locked(&running.waiting).closed && ended.elapsed() < LAST_WORDS {
        thread::sleep(LOOK);
    }
    let end = End {
        code: status.and_then(|status| status.code()),
        stopped: locked(&running.stopping).is_some(),
        errors: std::mem::take(&mut locked(errors)),
    };
    locked(&running.waiting).end = Some(end);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_without_their_endings_and_cut_when_too_long() {
        let long = "x".repeat(LINE_LIMIT + 10);
        let text = format!("one\r\ntwo\n\n{long}\nlast");
        let mut reader = BufReader::with_capacity(7, text.as_bytes());
        let mut lines = Vec::new();
        while let Some(line) = read_line(&mut reader).unwrap() {
            lines.push(line);
        }
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0], b"one");
        assert_eq!(lines[1], b"two");
        assert_eq!(lines[2], b"");
        assert_eq!(lines[3].len(), LINE_LIMIT);
        assert_eq!(lines[4], b"last");
    }
}
