//! Paths typed by hand: `~/Dev/project`, `/etc`, `../sibling`.

use std::fs;
use std::path::{Component, Path, PathBuf};

/// Turns what was typed into a path. `~` is the home folder; anything that
/// does not start at the root is taken from `cwd`. `.` and `..` are worked
/// out here, so the result reads as the place it is.
pub fn resolve(typed: &str, cwd: &Path, home: Option<&Path>) -> PathBuf {
    let typed = typed.trim();
    let joined = match (typed.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home.to_path_buf(),
        (Some(rest), Some(home)) if rest.starts_with('/') => {
            home.join(rest.trim_start_matches('/'))
        }
        _ => cwd.join(typed),
    };

    let mut path = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                path.pop();
            }
            other => path.push(other),
        }
    }
    path
}

/// What Tab makes of a half-typed path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    /// The text to go on with: as typed, with the last part filled in as far
    /// as the folders there agree.
    pub text: String,
    /// The folders the last part could still become, in name order.
    pub candidates: Vec<String>,
}

/// Fills in the last part of a typed path from the folders that are there.
/// Capitals are only ignored when nothing matches with them. Hidden folders
/// are offered once a dot has been typed.
pub fn complete(typed: &str, cwd: &Path, home: Option<&Path>) -> Completion {
    let typed = typed.trim_start();
    if typed == "~" {
        return Completion {
            text: "~/".to_string(),
            candidates: Vec::new(),
        };
    }
    // Everything up to the last slash stays as it was typed.
    let (kept, start) = match typed.rfind('/') {
        Some(slash) => typed.split_at(slash + 1),
        None => ("", typed),
    };
    let folder = resolve(if kept.is_empty() { "." } else { kept }, cwd, home);

    let mut names: Vec<String> = fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| start.starts_with('.') || !name.starts_with('.'))
        .collect();
    names.sort();

    let exact: Vec<String> = names
        .iter()
        .filter(|name| name.starts_with(start))
        .cloned()
        .collect();
    let candidates = if exact.is_empty() {
        let start = start.to_lowercase();
        names
            .into_iter()
            .filter(|name| name.to_lowercase().starts_with(&start))
            .collect()
    } else {
        exact
    };

    let text = match candidates.as_slice() {
        [] => typed.to_string(),
        [only] => format!("{kept}{only}/"),
        [first, rest @ ..] => {
            // As far as every candidate agrees, capitals included: filling
            // in one folder's capitals would leave the others behind.
            let shared = rest.iter().fold(first.chars().count(), |shared, name| {
                first
                    .chars()
                    .zip(name.chars())
                    .take(shared)
                    .take_while(|(a, b)| a == b)
                    .count()
            });
            let agreed: String = first.chars().take(shared).collect();
            // Never shorter than what was typed.
            if shared >= start.chars().count() {
                format!("{kept}{agreed}")
            } else {
                typed.to_string()
            }
        }
    };
    Completion { text, candidates }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_paths_are_resolved() {
        let cwd = Path::new("/srv/files");
        let home = Some(Path::new("/home/me"));
        let at = |typed| resolve(typed, cwd, home);

        assert_eq!(at("~"), Path::new("/home/me"));
        assert_eq!(at(" ~/Dev/NUFC "), Path::new("/home/me/Dev/NUFC"));
        assert_eq!(at("~//Dev/"), Path::new("/home/me/Dev"));
        assert_eq!(at("/etc/ssh"), Path::new("/etc/ssh"));
        assert_eq!(at("photos/2026"), Path::new("/srv/files/photos/2026"));
        assert_eq!(at("../other/./x"), Path::new("/srv/other/x"));
        assert_eq!(at("../../../.."), Path::new("/"));
        assert_eq!(at(""), cwd);
        assert_eq!(at("."), cwd);
        // Only a tilde on its own is home; these are ordinary names.
        assert_eq!(at("~backup"), Path::new("/srv/files/~backup"));
        assert_eq!(at("a~/b"), Path::new("/srv/files/a~/b"));
        // With no home folder known, a tilde is a name too.
        assert_eq!(resolve("~/x", cwd, None), Path::new("/srv/files/~/x"));
    }

    #[test]
    fn half_typed_paths_are_completed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for folder in [
            "Dev/NUFC",
            "Dev/nufc-old",
            "Dev/notes",
            "Documents",
            ".config",
            "music",
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("Dockerfile"), "").unwrap();
        let home = Some(root);
        let at = |typed: &str| complete(typed, Path::new("/"), home);
        let text = |typed: &str| at(typed).text;

        assert_eq!(text("~"), "~/");
        assert_eq!(text("~/mu"), "~/music/");
        assert_eq!(text("~/Dev/no"), "~/Dev/notes/");
        // Files are not places to go to.
        assert_eq!(at("~/Do").candidates, ["Documents"]);
        assert_eq!(text("~/Do"), "~/Documents/");

        // Several folders: as far as they agree, and the list of them.
        let several = at("~/D");
        assert_eq!(several.candidates, ["Dev", "Documents"]);
        assert_eq!(several.text, "~/D");
        let nufc = at("~/Dev/N");
        assert_eq!(nufc.text, "~/Dev/NUFC/", "capitals as typed win");
        let lower = at("~/Dev/nu");
        assert_eq!(lower.text, "~/Dev/nufc-old/");
        // Capitals are ignored only when nothing matches with them.
        assert_eq!(text("~/dev/"), "~/dev/");
        assert_eq!(text("~/de"), "~/Dev/");
        assert_eq!(at("~/Dev/NO").text, "~/Dev/notes/");
        assert_eq!(at("~/Dev/").candidates, ["NUFC", "notes", "nufc-old"]);
        assert_eq!(text("~/Dev/"), "~/Dev/");
        // Typed in small letters where two folders differ only in capitals:
        // both stay on offer.
        let both = at("~/Dev/NUF");
        assert_eq!(both.candidates, ["NUFC"]);
        fs::create_dir(root.join("Dev/Nufc-new")).unwrap();
        let both = at("~/Dev/nUf");
        assert_eq!(both.candidates, ["NUFC", "Nufc-new", "nufc-old"]);
        assert_eq!(both.text, "~/Dev/nUf");
        fs::remove_dir(root.join("Dev/Nufc-new")).unwrap();

        // Hidden folders want their dot.
        assert_eq!(at("~/").candidates, ["Dev", "Documents", "music"]);
        assert_eq!(text("~/.c"), "~/.config/");

        // Nothing there: left as typed.
        let none = at("~/zz");
        assert_eq!((none.text.as_str(), none.candidates.len()), ("~/zz", 0));
        assert_eq!(text("~/no/such/fo"), "~/no/such/fo");

        // Relative to the folder being shown.
        let relative = complete("NU", &root.join("Dev"), None);
        assert_eq!(relative.text, "NUFC/");
        let up = complete("../mu", &root.join("Dev"), None);
        assert_eq!(up.text, "../music/");
    }
}
