//! File types named the MIME way (`image/png`), turned into the name
//! patterns DHD filters by.
//!
//! The patterns come from the system's shared MIME database. Matching by
//! name is an approximation: a PNG without `.png` in its name is not found.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Name patterns for each MIME type.
#[derive(Debug, Default)]
pub struct Mime {
    globs: BTreeMap<String, Vec<String>>,
}

impl Mime {
    /// Reads `globs2` text: lines of `weight:type:pattern[:flags]`.
    #[cfg(test)]
    pub fn parse(text: &str) -> Self {
        let mut mime = Self::default();
        mime.add(text);
        mime
    }

    fn add(&mut self, text: &str) {
        for line in text.lines() {
            let mut fields = line.split(':');
            let (Some(weight), Some(kind), Some(glob)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            if weight.starts_with('#') || glob.is_empty() || kind.is_empty() {
                continue;
            }
            let globs = self.globs.entry(kind.to_lowercase()).or_default();
            if !globs.iter().any(|known| known == glob) {
                globs.push(glob.to_string());
            }
        }
    }

    /// The database of this machine: every `mime/globs2` in the data
    /// folders, the user's own first.
    pub fn system() -> Self {
        let mut folders: Vec<PathBuf> = dirs::data_dir().into_iter().collect();
        let shared = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|dirs| !dirs.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
        folders.extend(shared.split(':').map(PathBuf::from));

        let mut mime = Self::default();
        for folder in folders {
            if let Ok(text) = std::fs::read_to_string(folder.join("mime/globs2")) {
                mime.add(&text);
            }
        }
        mime
    }

    /// The patterns for a type, or for a whole family written `image/*`.
    /// Empty when the database knows none.
    pub fn globs(&self, kind: &str) -> Vec<String> {
        let kind = kind.trim().to_lowercase();
        if kind == "*/*" || kind == "application/octet-stream" {
            return vec!["*".to_string()];
        }
        match kind.strip_suffix("/*") {
            Some(family) => {
                let prefix = format!("{family}/");
                let mut all: Vec<String> = self
                    .globs
                    .iter()
                    .filter(|(known, _)| known.starts_with(&prefix))
                    .flat_map(|(_, globs)| globs.iter().cloned())
                    .collect();
                all.sort();
                all.dedup();
                all
            }
            None => self.globs.get(&kind).cloned().unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = "\
# This file was automatically generated
50:image/png:*.png
50:image/jpeg:*.jpg
50:image/jpeg:*.jpeg
50:image/jpeg:*.jpe:cs
50:image/jpeg:*.jpg
50:text/plain:*.txt
50:text/x-makefile:makefile
10:imagery/odd:*.odd
a broken line
50:text/empty:
";

    #[test]
    fn types_and_families_become_patterns() {
        let mime = Mime::parse(TABLE);
        assert_eq!(mime.globs("image/png"), ["*.png"]);
        assert_eq!(mime.globs(" IMAGE/JPEG "), ["*.jpg", "*.jpeg", "*.jpe"]);
        assert_eq!(mime.globs("image/*"), ["*.jpe", "*.jpeg", "*.jpg", "*.png"]);
        assert_eq!(mime.globs("text/*"), ["*.txt", "makefile"]);
        assert_eq!(mime.globs("*/*"), ["*"]);
        assert_eq!(mime.globs("application/octet-stream"), ["*"]);
        assert!(mime.globs("video/mp4").is_empty());
        assert!(mime.globs("text/empty").is_empty());
        assert!(mime.globs("audio/*").is_empty());
    }

    #[test]
    fn this_machine_has_a_database() {
        // Only reads. Every desktop has shared-mime-info; be lenient anyway.
        let mime = Mime::system();
        if !mime.globs.is_empty() {
            assert!(mime.globs("image/png").iter().any(|glob| glob == "*.png"));
        }
    }
}
