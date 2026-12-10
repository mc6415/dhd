//! A program a plugin left running with `dhd.job`, as the window knows it:
//! what it is called, how it is doing, what it has had to say so far, and
//! the keys its output answers to.

use std::time::{Duration, Instant};

use dhd_config::{Chord, KeyName};

/// The scrolling text of the output on show.
pub const OUTPUT_ID: &str = "output";

/// The most kept of what one has had to say. Past it, the oldest goes.
const TEXT_LIMIT: usize = 512 * 1024;
/// What is written where the oldest went.
const CUT: &str = "[…]\n";

/// How one is doing, or how it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Running,
    Done,
    /// It ended saying it had failed, with this exit code where there was
    /// one.
    Failed(Option<i32>),
    Stopped,
}

/// A key the output answers to, given by the plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    /// Its place among the keys the plugin gave, by which the plugin
    /// knows it.
    pub index: usize,
    pub chord: Chord,
    pub title: String,
}

#[derive(Debug)]
pub struct Errand {
    /// The window's own number for it.
    pub id: u64,
    /// The number the plugins know it by, for as long as they are the
    /// plugins that started it: loaded again, they count from one again.
    pub job: Option<u64>,
    pub title: String,
    /// What it has had to say so far.
    pub text: String,
    pub keys: Vec<Key>,
    pub how: How,
    started: Instant,
    /// How long it ran, once it has ended.
    took: Option<Duration>,
    /// It has been told to stop, and has yet to.
    pub stopping: bool,
    /// The end of what it says is kept in sight as more comes.
    pub follow: bool,
    /// For the account of one of DHD's own operations, which is kept to be
    /// read as a program's output is: what is said of it in place of how
    /// it ran, such as "2 failed, 5 left out".
    note: Option<String>,
}

impl Errand {
    pub fn new(id: u64, job: u64, title: String, text: String, keys: Vec<Key>) -> Self {
        let mut errand = Self {
            id,
            job: Some(job),
            title,
            text: String::new(),
            keys,
            how: How::Running,
            started: Instant::now(),
            took: None,
            stopping: false,
            follow: true,
            note: None,
        };
        errand.add(&text);
        errand
    }

    /// All that one of DHD's own operations left out or failed on, to be
    /// read as a program's output is. No plugin knows of it, and it was
    /// over before it was written.
    pub fn account(id: u64, title: String, note: String, text: &str, failed: bool) -> Self {
        let mut errand = Self {
            id,
            job: None,
            title,
            text: String::new(),
            keys: Vec::new(),
            how: if failed { How::Failed(None) } else { How::Done },
            started: Instant::now(),
            took: Some(Duration::ZERO),
            stopping: false,
            follow: false,
            note: Some(note),
        };
        errand.add(text);
        errand
    }

    /// Whether this is the account of an operation, not what a program
    /// said.
    pub fn is_account(&self) -> bool {
        self.note.is_some()
    }

    pub fn running(&self) -> bool {
        self.how == How::Running
    }

    /// Adds to what it has said. Of more than can be kept, the oldest
    /// lines go.
    pub fn add(&mut self, text: &str) {
        self.text.push_str(text);
        if self.text.len() <= TEXT_LIMIT {
            return;
        }
        // Three quarters are kept, so that this is not done for every
        // line once it is full.
        let mut from = self.text.len() - TEXT_LIMIT / 4 * 3;
        while !self.text.is_char_boundary(from) {
            from += 1;
        }
        // From the start of a line, where there is one.
        if let Some(line) = self.text[from..].find('\n') {
            from += line + 1;
        }
        self.text.replace_range(..from, CUT);
    }

    /// Puts this in place of all it has said.
    pub fn rewrite(&mut self, text: &str) {
        self.text.clear();
        self.add(text);
    }

    /// Notes that it ended, and how.
    pub fn end(&mut self, code: Option<i32>, stopped: bool) {
        self.took = Some(self.started.elapsed());
        self.stopping = false;
        self.how = match (stopped, code) {
            (true, _) => How::Stopped,
            (false, Some(0)) => How::Done,
            (false, code) => How::Failed(code),
        };
    }

    /// How long it has run, or ran.
    pub fn ran(&self) -> Duration {
        self.took.unwrap_or_else(|| self.started.elapsed())
    }

    /// How it is doing, in a few words.
    pub fn state(&self) -> String {
        if let Some(note) = &self.note {
            return note.clone();
        }
        let ran = crate::format::duration(self.ran().as_secs());
        match self.how {
            How::Running if self.stopping => "Stopping…".to_string(),
            How::Running => format!("Working… {ran}"),
            How::Done => format!("Done in {ran}"),
            How::Stopped => "Stopped".to_string(),
            How::Failed(Some(code)) => format!("Failed, with code {code}"),
            How::Failed(None) => "Failed".to_string(),
        }
    }

    /// How it ended, in a word, for a notification.
    pub fn ending(&self) -> &'static str {
        match self.how {
            How::Running => "Working",
            How::Done => "Done",
            How::Stopped => "Stopped",
            How::Failed(_) => "Failed",
        }
    }

    /// Where the moving piece of its bar is, from one end to the other
    /// and back.
    pub fn phase(&self) -> f32 {
        let turn = self.started.elapsed().as_secs_f32() / 1.2 % 2.0;
        if turn < 1.0 { turn } else { 2.0 - turn }
    }
}

/// Whether the output keeps this key for itself: to move through the text,
/// copy it, stop the program or put the output away.
pub fn own_key(chord: &Chord) -> bool {
    if chord.alt {
        return false;
    }
    if chord.ctrl {
        return chord.key == KeyName::Char('c');
    }
    matches!(
        chord.key,
        KeyName::Escape
            | KeyName::Up
            | KeyName::Down
            | KeyName::PageUp
            | KeyName::PageDown
            | KeyName::Home
            | KeyName::End
            | KeyName::Space
            | KeyName::Char('q' | 'j' | 'k' | 'g' | 'G' | 'y')
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_of_too_much_goes_a_line_at_a_time() {
        let mut errand = Errand::new(1, 1, "Long".into(), String::new(), Vec::new());
        let line = "é".repeat(499) + "\n";
        for _ in 0..TEXT_LIMIT / line.len() + 1 {
            errand.add(&line);
        }
        assert!(errand.text.len() <= TEXT_LIMIT);
        assert!(errand.text.len() >= TEXT_LIMIT / 2);
        let mut lines = errand.text.lines();
        assert_eq!(lines.next(), Some("[…]"));
        assert!(lines.all(|kept| kept.chars().count() == 499));
    }

    #[test]
    fn how_it_ended_is_told_from_its_exit_code() {
        let ended = |code, stopped| {
            let mut errand = Errand::new(1, 1, "It".into(), "so far".into(), Vec::new());
            assert!(errand.running() && errand.text == "so far");
            errand.end(code, stopped);
            (errand.how, errand.state())
        };
        assert_eq!(ended(Some(0), false).0, How::Done);
        assert_eq!(
            ended(Some(2), false),
            (How::Failed(Some(2)), "Failed, with code 2".to_string())
        );
        assert_eq!(
            ended(None, false),
            (How::Failed(None), "Failed".to_string())
        );
        assert_eq!(ended(Some(0), true), (How::Stopped, "Stopped".to_string()));
    }

    #[test]
    fn the_output_keeps_the_keys_it_needs() {
        for (key, own) in [
            ("esc", true),
            ("q", true),
            ("j", true),
            ("G", true),
            ("ctrl+c", true),
            ("pagedown", true),
            ("a", false),
            ("enter", false),
            ("t", false),
            ("ctrl+j", false),
            ("alt+q", false),
        ] {
            assert_eq!(own_key(&Chord::parse(key).unwrap()), own, "{key}");
        }
    }
}
