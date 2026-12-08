//! The preview pane's state: what is on show, what is being loaded, and a
//! few recent previews kept for going back and forth.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use dhd_core::highlight::{self, Span};
use dhd_core::preview::Preview;
use dhd_core::{Entry, Name};
use iced::widget::image::Handle;

/// Recent previews kept ready. Pictures are a few megabytes each, so not
/// many.
const CACHE_SIZE: usize = 8;

/// Identifies one state of one entry: a preview is stale once the file has
/// been changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub path: PathBuf,
    modified: Option<SystemTime>,
    size: u64,
}

impl Key {
    pub fn of(entry: &Entry) -> Self {
        Self {
            path: entry.path.clone(),
            modified: entry.modified,
            size: entry.size,
        }
    }
}

/// A preview in the form the view draws.
#[derive(Debug, Clone)]
pub enum Content {
    Directory {
        names: Vec<Name>,
        total: usize,
    },
    /// The start of a text file, or the paths in an archive.
    Text(String),
    /// The start of a file of code, coloured line by line.
    Code {
        lines: Vec<Vec<Span>>,
        truncated: bool,
    },
    Picture {
        handle: Handle,
        /// The size of the original file's picture, if it is one.
        original: Option<(u32, u32)>,
    },
    Nothing(String),
}

impl Content {
    /// Turns a preview into what the view draws. Text that is code is
    /// coloured with the named theme, going by the file's name; that takes a
    /// moment, so this belongs off the UI thread too.
    pub fn new(preview: Preview, file_name: &str, syntax_theme: &str) -> Self {
        let joined = |mut lines: Vec<String>, truncated: bool| {
            if truncated {
                lines.push("…".to_string());
            }
            Content::Text(lines.join("\n"))
        };
        match preview {
            Preview::Directory { names, total } => Content::Directory { names, total },
            Preview::Text { lines, truncated } => {
                match highlight::highlight(file_name, &lines, syntax_theme) {
                    Some(lines) => Content::Code { lines, truncated },
                    None => joined(lines, truncated),
                }
            }
            Preview::Archive { paths, truncated } => joined(paths, truncated),
            Preview::Picture(picture) => Content::Picture {
                handle: Handle::from_rgba(picture.width, picture.height, picture.rgba),
                original: picture.original,
            },
            Preview::Nothing(reason) => Content::Nothing(reason),
        }
    }
}

#[derive(Debug, Default)]
pub struct Previews {
    shown: Option<(Key, Arc<Content>)>,
    /// One preview is loaded at a time; the newest request waits its turn.
    loading: Option<Key>,
    cache: VecDeque<(Key, Arc<Content>)>,
}

impl Previews {
    /// The preview for an entry, if it is the one on show.
    pub fn content_for(&self, entry: &Entry) -> Option<&Content> {
        self.shown
            .as_ref()
            .filter(|(key, _)| *key == Key::of(entry))
            .map(|(_, content)| content.as_ref())
    }

    /// Says which entry the pane should show now. Returns the key to load
    /// when a load should start; `None` when the preview is already here, or
    /// another load has to finish first.
    pub fn want(&mut self, entry: Option<&Entry>) -> Option<Key> {
        let Some(entry) = entry else {
            self.shown = None;
            return None;
        };
        let key = Key::of(entry);
        if self.shown.as_ref().is_some_and(|(shown, _)| *shown == key) {
            return None;
        }
        if let Some(cached) = self.cache.iter().find(|(cached, _)| *cached == key) {
            self.shown = Some(cached.clone());
            return None;
        }
        if self.loading.is_some() {
            return None;
        }
        self.loading = Some(key.clone());
        Some(key)
    }

    /// Takes in a finished load. Call [`want`](Self::want) again afterwards:
    /// the cursor may have moved on meanwhile.
    pub fn loaded(&mut self, key: Key, content: Arc<Content>) {
        self.loading = None;
        self.cache.retain(|(cached, _)| cached.path != key.path);
        if self.cache.len() == CACHE_SIZE {
            self.cache.pop_front();
        }
        self.cache.push_back((key, content));
    }

    /// Forgets every preview, for when settings that shape them change.
    /// A load in flight still finishes, and is then asked for again.
    pub fn clear(&mut self) {
        self.shown = None;
        self.cache.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, size: u64) -> Entry {
        Entry {
            path: PathBuf::from("/tmp").join(name),
            name: name.to_string(),
            is_dir: false,
            is_symlink: false,
            link_target: None,
            size,
            modified: None,
            mode: 0o644,
            hidden: false,
        }
    }

    fn text(content: &str) -> Arc<Content> {
        Arc::new(Content::Text(content.to_string()))
    }

    #[test]
    fn one_load_at_a_time_and_the_newest_request_wins() {
        let mut previews = Previews::default();
        let (a, b, c) = (entry("a", 1), entry("b", 1), entry("c", 1));

        let first = previews.want(Some(&a)).expect("nothing is loading yet");
        assert_eq!(first, Key::of(&a));
        // The cursor runs on while the first load is out.
        assert_eq!(previews.want(Some(&b)), None);
        assert_eq!(previews.want(Some(&c)), None);
        assert!(previews.content_for(&c).is_none());

        previews.loaded(first, text("a"));
        assert!(previews.content_for(&c).is_none(), "a's preview is not c's");
        assert_eq!(previews.want(Some(&c)), Some(Key::of(&c)), "b is skipped");
        previews.loaded(Key::of(&c), text("c"));
        assert_eq!(previews.want(Some(&c)), None);
        assert!(matches!(previews.content_for(&c), Some(Content::Text(t)) if t == "c"));
    }

    #[test]
    fn recent_previews_come_from_the_cache_until_the_file_changes() {
        let mut previews = Previews::default();
        let a = entry("a", 1);
        let key = previews.want(Some(&a)).unwrap();
        previews.loaded(key, text("old"));
        assert_eq!(previews.want(Some(&a)), None);

        let b = entry("b", 1);
        let key = previews.want(Some(&b)).unwrap();
        previews.loaded(key, text("b"));
        assert_eq!(previews.want(Some(&b)), None);
        assert_eq!(previews.want(Some(&a)), None, "a is still to hand");
        assert!(previews.content_for(&a).is_some());

        let grown = entry("a", 2);
        let key = previews.want(Some(&grown)).expect("a changed size");
        previews.loaded(key, text("new"));
        previews.want(Some(&grown));
        assert!(matches!(previews.content_for(&grown), Some(Content::Text(t)) if t == "new"));
        assert!(previews.content_for(&a).is_none());
        assert_eq!(previews.cache.len(), 2, "the old state of a is dropped");
    }

    #[test]
    fn the_cache_is_bounded_and_can_be_cleared() {
        let mut previews = Previews::default();
        for n in 0..CACHE_SIZE + 3 {
            let e = entry(&format!("f{n}"), 1);
            let key = previews.want(Some(&e)).unwrap();
            previews.loaded(key, text("x"));
        }
        assert_eq!(previews.cache.len(), CACHE_SIZE);

        previews.clear();
        assert!(previews.cache.is_empty());
        assert!(previews.want(Some(&entry("f0", 1))).is_some());

        previews.want(None);
        assert!(previews.shown.is_none());
    }
}
