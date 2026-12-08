//! Picker mode: the file manager standing in for an Open or Save dialog.
//! Started with `--pick`, it ends by handing back the paths that were
//! chosen instead of opening them.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use dhd_core::glob;

/// What is being asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Files,
    Folder,
    Folders,
    /// A place and a name to save under.
    Save,
}

impl Kind {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "file" => Kind::File,
            "files" => Kind::Files,
            "folder" => Kind::Folder,
            "folders" => Kind::Folders,
            "save" => Kind::Save,
            _ => return None,
        })
    }

    /// Folders are chosen, so files are not shown.
    pub fn folders(self) -> bool {
        matches!(self, Kind::Folder | Kind::Folders)
    }

    pub fn multiple(self) -> bool {
        matches!(self, Kind::Files | Kind::Folders)
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::File => "Open file",
            Kind::Files => "Open files",
            Kind::Folder => "Choose folder",
            Kind::Folders => "Choose folders",
            Kind::Save => "Save file",
        }
    }
}

/// A named set of name patterns: "Images" for `*.png` and `*.jpg`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    pub name: String,
    pub globs: Vec<String>,
}

impl Filter {
    /// Reads `Images:*.png,*.jpg`. Without a name, the patterns serve as one.
    pub fn parse(text: &str) -> Result<Self, String> {
        let (name, globs) = match text.rsplit_once(':') {
            Some((name, globs)) => (name.trim(), globs),
            None => ("", text),
        };
        let globs: Vec<String> = globs
            .split(',')
            .map(str::trim)
            .filter(|glob| !glob.is_empty())
            .map(str::to_string)
            .collect();
        if globs.is_empty() {
            return Err(format!(
                "--filter {text:?} has no patterns; write it like \"Images:*.png,*.jpg\""
            ));
        }
        Ok(Self {
            name: if name.is_empty() {
                globs.join(", ")
            } else {
                name.to_string()
            },
            globs,
        })
    }

    pub fn matches(&self, name: &str) -> bool {
        self.globs
            .iter()
            .any(|pattern| glob::matches(pattern, name))
    }
}

/// Where the outcome is left for `main` to print once the window has
/// closed. `None` means cancelled.
pub type Outcome = Arc<Mutex<Option<Vec<PathBuf>>>>;

#[derive(Debug, Clone)]
pub struct Pick {
    pub kind: Kind,
    /// What the asking application calls the dialog.
    pub title: Option<String>,
    pub filters: Vec<Filter>,
    /// Which of `filters` is in force.
    pub filter: usize,
    /// The name offered when saving.
    pub name: String,
    /// What the asking application calls the button that accepts.
    pub accept: Option<String>,
    pub outcome: Outcome,
}

impl Pick {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            title: None,
            filters: Vec::new(),
            filter: 0,
            name: String::new(),
            accept: None,
            outcome: Outcome::default(),
        }
    }

    pub fn title(&self) -> &str {
        self.title.as_deref().unwrap_or(self.kind.title())
    }

    pub fn accept(&self) -> &str {
        self.accept.as_deref().unwrap_or(match self.kind {
            Kind::File | Kind::Files => "Open",
            Kind::Folder | Kind::Folders => "Choose",
            Kind::Save => "Save",
        })
    }

    pub fn active_filter(&self) -> Option<&Filter> {
        self.filters.get(self.filter)
    }

    /// Whether an entry belongs in the list: folders always do, files when
    /// files are wanted and the filter lets them through.
    pub fn shows(&self, name: &str, is_dir: bool) -> bool {
        is_dir
            || (!self.kind.folders()
                && self
                    .active_filter()
                    .is_none_or(|filter| filter.matches(name)))
    }

    pub fn chosen(&self) -> Option<Vec<PathBuf>> {
        self.outcome.lock().unwrap().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_are_read_from_the_command_line() {
        let images = Filter::parse("Images: *.png, *.JPG ,").unwrap();
        assert_eq!(images.name, "Images");
        assert_eq!(images.globs, ["*.png", "*.JPG"]);
        assert!(images.matches("gate.png") && images.matches("gate.jpg"));
        assert!(!images.matches("gate.gif"));

        let bare = Filter::parse("*.txt,*.md").unwrap();
        assert_eq!(bare.name, "*.txt, *.md");
        assert_eq!(
            Filter::parse("C: drive files:*.c").unwrap().name,
            "C: drive files"
        );
        assert!(Filter::parse("Nothing:").is_err());
        assert!(Filter::parse("").is_err());
    }

    #[test]
    fn what_is_shown_depends_on_what_is_asked_for() {
        let mut pick = Pick::new(Kind::File);
        assert!(pick.shows("anything", false), "no filter shows every file");
        pick.filters = vec![
            Filter::parse("Text:*.txt").unwrap(),
            Filter::parse("All:*").unwrap(),
        ];
        assert!(pick.shows("a.txt", false) && !pick.shows("a.png", false));
        assert!(pick.shows("a.png", true), "folders are always shown");
        pick.filter = 1;
        assert!(pick.shows("a.png", false));

        let folders = Pick::new(Kind::Folders);
        assert!(folders.shows("docs", true) && !folders.shows("a.txt", false));
        assert_eq!(folders.title(), "Choose folders");
        assert_eq!(Kind::parse("save"), Some(Kind::Save));
        assert_eq!(Kind::parse("nonsense"), None);
    }
}
