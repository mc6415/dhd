//! The applications that can open a file, for "Open with".
//!
//! Everything is read from where the desktop keeps it: the shared MIME
//! database (`mime/globs2`, `mime/subclasses`) says what kind of file a name
//! is, `applications/mimeinfo.cache` and `mimeapps.list` say which
//! applications take that kind and which is preferred, and each
//! application's `.desktop` file gives its name and how to start it.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::glob;

/// Where the desktop's lists are looked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sources {
    /// Data folders, the user's own first: each may hold `mime/` and
    /// `applications/`.
    pub data_dirs: Vec<PathBuf>,
    /// `mimeapps.list` files, the one that wins first.
    pub mimeapps: Vec<PathBuf>,
}

impl Sources {
    /// This machine's, from the environment.
    pub fn system() -> Self {
        let mut data_dirs: Vec<PathBuf> = dirs::data_dir().into_iter().collect();
        let shared = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|dirs| !dirs.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
        data_dirs.extend(shared.split(':').map(PathBuf::from));

        // The desktop's own list comes before the plain one: kde-mimeapps.list.
        let desktops: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .split(':')
            .filter(|name| !name.is_empty())
            .map(str::to_lowercase)
            .collect();
        let mut mimeapps = Vec::new();
        let mut folders: Vec<PathBuf> = dirs::config_dir().into_iter().collect();
        folders.extend(data_dirs.iter().map(|dir| dir.join("applications")));
        for folder in folders {
            for desktop in &desktops {
                mimeapps.push(folder.join(format!("{desktop}-mimeapps.list")));
            }
            mimeapps.push(folder.join("mimeapps.list"));
        }
        Self {
            data_dirs,
            mimeapps,
        }
    }
}

/// An application that can be started on files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// The name of its `.desktop` file.
    pub id: String,
    pub name: String,
    /// How to start it, as its `.desktop` file writes it.
    pub exec: String,
    /// It is the one a double click would use.
    pub is_default: bool,
    /// It says it takes this kind of file.
    pub handles: bool,
}

/// The kind of file a name is, as a MIME type, going by the name alone.
pub fn mime_type(path: &Path, is_dir: bool, sources: &Sources) -> String {
    if is_dir {
        return "inode/directory".to_string();
    }
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    MimeDb::load(sources).kind_of(&name).to_string()
}

/// The shared MIME database's name patterns, read once and kept, for
/// telling the kinds of many files.
#[derive(Debug, Clone, Default)]
pub struct MimeDb {
    /// Whole names, lower-cased: `makefile`.
    exact: HashMap<String, (u32, String)>,
    /// Name endings without the dot, lower-cased: `tar.gz`.
    endings: HashMap<String, (u32, String)>,
    /// Every other pattern: `readme*`.
    globs: Vec<(String, u32, String)>,
    /// The icon a kind shares with others like it: `text/x-rust` has
    /// `text-x-script`'s.
    generic_icons: HashMap<String, String>,
}

impl MimeDb {
    pub fn load(sources: &Sources) -> Self {
        let mut db = Self::default();
        // Among patterns of one weight, the first folder's wins.
        let heavier =
            |known: Option<&(u32, String)>, weight: u32| known.is_none_or(|(old, _)| weight > *old);
        for dir in &sources.data_dirs {
            let text = fs::read_to_string(dir.join("mime/globs2")).unwrap_or_default();
            for line in text.lines() {
                let mut fields = line.split(':');
                let (Some(weight), Some(kind), Some(pattern)) =
                    (fields.next(), fields.next(), fields.next())
                else {
                    continue;
                };
                let Ok(weight) = weight.parse::<u32>() else {
                    continue;
                };
                let pattern = pattern.to_lowercase();
                let wild = |text: &str| text.contains(['*', '?', '[']);
                match pattern.strip_prefix("*.") {
                    Some(ending) if !wild(ending) => {
                        if heavier(db.endings.get(ending), weight) {
                            db.endings
                                .insert(ending.to_string(), (weight, kind.to_string()));
                        }
                    }
                    _ if !wild(&pattern) => {
                        if heavier(db.exact.get(&pattern), weight) {
                            db.exact.insert(pattern, (weight, kind.to_string()));
                        }
                    }
                    _ => db.globs.push((pattern, weight, kind.to_string())),
                }
            }
            let text = fs::read_to_string(dir.join("mime/generic-icons")).unwrap_or_default();
            for line in text.lines() {
                if let Some((kind, icon)) = line.split_once(':') {
                    db.generic_icons
                        .entry(kind.to_string())
                        .or_insert_with(|| icon.trim().to_string());
                }
            }
        }
        db
    }

    /// The kind of file a name is. The heaviest pattern that fits wins;
    /// among equals, the longest.
    pub fn kind_of(&self, name: &str) -> &str {
        let name = name.to_lowercase();
        let mut found: Vec<(u32, usize, &str)> = Vec::new();
        if let Some((weight, kind)) = self.exact.get(&name) {
            found.push((*weight, name.len(), kind));
        }
        // Every ending after a dot that is not the first character:
        // `a.tar.gz` has `tar.gz` and `gz`.
        for (at, _) in name.match_indices('.').filter(|(at, _)| *at > 0) {
            let ending = &name[at + 1..];
            if let Some((weight, kind)) = self.endings.get(ending) {
                found.push((*weight, ending.len() + 2, kind));
            }
        }
        for (pattern, weight, kind) in &self.globs {
            if glob::matches(pattern, &name) {
                found.push((*weight, pattern.len(), kind));
            }
        }
        found
            .into_iter()
            .max_by_key(|(weight, length, _)| (*weight, *length))
            .map_or("application/octet-stream", |(_, _, kind)| kind)
    }

    /// The names an icon theme may have a kind's icon under, the most
    /// particular first: its own, the one it shares, its family's.
    pub fn icon_names(&self, kind: &str) -> Vec<String> {
        let mut names = vec![kind.replace('/', "-")];
        if let Some(shared) = self.generic_icons.get(kind) {
            names.push(shared.clone());
        }
        if let Some((family, _)) = kind.split_once('/') {
            names.push(format!("{family}-x-generic"));
        }
        names.dedup();
        names
    }
}

/// A kind of file and the more general kinds it is one of, nearest first:
/// `text/x-rust`, `text/plain`.
fn with_parents(kind: &str, sources: &Sources) -> Vec<String> {
    let mut kinds = vec![kind.to_string()];
    let mut subclasses: Vec<(String, String)> = Vec::new();
    for dir in &sources.data_dirs {
        if let Ok(text) = fs::read_to_string(dir.join("mime/subclasses")) {
            subclasses.extend(text.lines().filter_map(|line| {
                let (child, parent) = line.split_once(char::is_whitespace)?;
                Some((child.to_string(), parent.trim().to_string()))
            }));
        }
    }
    let mut next = 0;
    while next < kinds.len() && kinds.len() < 16 {
        let parents: Vec<String> = subclasses
            .iter()
            .filter(|(child, _)| *child == kinds[next])
            .map(|(_, parent)| parent.clone())
            .collect();
        for parent in parents {
            if !kinds.contains(&parent) {
                kinds.push(parent);
            }
        }
        next += 1;
    }
    // Every kind of text is text, whether or not the database says so.
    if kind.starts_with("text/") && !kinds.iter().any(|kind| kind == "text/plain") {
        kinds.push("text/plain".to_string());
    }
    kinds
}

/// The values of `key=a;b;` lines under a `[group]` of an ini-like file.
fn listed(text: &str, group: &str, key: &str) -> Vec<String> {
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == format!("[{group}]");
        } else if inside
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return value
                .split(';')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .collect();
        }
    }
    Vec::new()
}

/// What a `.desktop` file says, if it describes an application that can be
/// started on a file from here. `listing` is for the list of every
/// application, which leaves out the ones that ask not to be shown.
fn desktop_entry(id: &str, path: &Path, listing: bool) -> Option<App> {
    let text = fs::read_to_string(path).ok()?;
    let mut inside = false;
    let (mut name, mut exec) = (None, None);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
            continue;
        }
        if !inside {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "Name" => name = Some(value.to_string()),
            "Exec" => exec = Some(value.to_string()),
            "Type" if value != "Application" => return None,
            "Hidden" if value == "true" => return None,
            // One that runs in a terminal would need a terminal opening.
            "Terminal" if value == "true" => return None,
            "NoDisplay" if value == "true" && listing => return None,
            _ => {}
        }
    }
    Some(App {
        id: id.to_string(),
        name: name?,
        exec: exec?,
        is_default: false,
        handles: false,
    })
}

/// The applications for a file: the ones that take its kind first, the
/// preferred one at the head, then every other application by name.
pub fn for_file(path: &Path, is_dir: bool, sources: &Sources) -> Vec<App> {
    let kinds = with_parents(&mime_type(path, is_dir, sources), sources);
    let lists: Vec<String> = sources
        .mimeapps
        .iter()
        .filter_map(|file| fs::read_to_string(file).ok())
        .collect();
    let caches: Vec<String> = sources
        .data_dirs
        .iter()
        .filter_map(|dir| fs::read_to_string(dir.join("applications/mimeinfo.cache")).ok())
        .collect();

    // In order of preference, the nearest kind first.
    let mut default: Option<String> = None;
    let mut wanted: Vec<String> = Vec::new();
    let mut removed: HashSet<String> = HashSet::new();
    for kind in &kinds {
        for list in &lists {
            let chosen = listed(list, "Default Applications", kind);
            if default.is_none() && kind == &kinds[0] {
                default = chosen.first().cloned();
            }
            wanted.extend(chosen);
            wanted.extend(listed(list, "Added Associations", kind));
            removed.extend(listed(list, "Removed Associations", kind));
        }
        for cache in &caches {
            wanted.extend(listed(cache, "MIME Cache", kind));
        }
    }

    let find = |id: &str, listing: bool| {
        sources.data_dirs.iter().find_map(|dir| {
            let path = dir.join("applications").join(id);
            path.is_file()
                .then(|| desktop_entry(id, &path, listing))
                .flatten()
        })
    };
    let mut apps: Vec<App> = Vec::new();
    for id in wanted {
        if removed.contains(&id) || apps.iter().any(|app| app.id == id) {
            continue;
        }
        if let Some(mut app) = find(&id, false) {
            app.handles = true;
            apps.push(app);
        }
    }
    // The preferred one leads, or failing a stated preference, the first.
    let lead = default
        .and_then(|id| apps.iter().position(|app| app.id == id))
        .unwrap_or(0);
    if let Some(app) = apps.get_mut(lead) {
        app.is_default = true;
        let app = apps.remove(lead);
        apps.insert(0, app);
    }

    // Then everything else that is installed, so any application can be
    // tried.
    let mut others: Vec<App> = Vec::new();
    for dir in &sources.data_dirs {
        let Ok(entries) = fs::read_dir(dir.join("applications")) else {
            continue;
        };
        for entry in entries.flatten() {
            let Some(id) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if !id.ends_with(".desktop") || apps.iter().chain(&others).any(|app| app.id == id) {
                continue;
            }
            // Only ones that take files at all.
            if let Some(app) = desktop_entry(&id, &entry.path(), true)
                && app.exec.contains('%')
            {
                others.push(app);
            }
        }
    }
    others.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    apps.extend(others);
    apps
}

/// Splits an `Exec` line into words, as the desktop entry rules have it:
/// spaces part words, double quotes keep them together, a backslash inside
/// quotes takes the next character as it is.
fn words(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut started = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => {
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            }
            c if c.is_whitespace() && !quoted => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => word.push(c),
        }
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    words
}

/// The command that starts an application on nothing: its `Exec` line
/// without the places it leaves for files.
pub fn command(exec: &str) -> Vec<OsString> {
    words(exec)
        .into_iter()
        .filter(|word| {
            !matches!(
                word.as_str(),
                "%f" | "%F"
                    | "%u"
                    | "%U"
                    | "%i"
                    | "%c"
                    | "%k"
                    | "%d"
                    | "%D"
                    | "%n"
                    | "%N"
                    | "%v"
                    | "%m"
            )
        })
        .map(|word| {
            word.replace("%f", "")
                .replace("%u", "")
                .replace("%%", "%")
                .into()
        })
        .collect()
}

/// The commands that start an application on some files: one command with
/// them all when it takes a list (`%F`, `%U`), else one for each file.
pub fn commands(exec: &str, files: &[PathBuf]) -> Vec<Vec<OsString>> {
    let words = words(exec);
    if words.is_empty() || files.is_empty() {
        return Vec::new();
    }
    let takes_list = words.iter().any(|word| word == "%F" || word == "%U");
    let takes_any = words.iter().any(|word| {
        ["%f", "%F", "%u", "%U"]
            .iter()
            .any(|code| word.contains(code))
    });

    let build = |files: &[PathBuf]| {
        let mut command: Vec<OsString> = Vec::new();
        for word in &words {
            match word.as_str() {
                "%F" | "%U" => command.extend(files.iter().map(|file| file.clone().into())),
                "%f" | "%u" => command.extend(files.first().map(|file| file.clone().into())),
                // The icon, the translated name and the entry's own path:
                // nothing a file needs.
                "%i" | "%c" | "%k" => {}
                word => {
                    let first = files
                        .first()
                        .map(|file| file.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    command.push(
                        word.replace("%f", &first)
                            .replace("%u", &first)
                            .replace("%%", "%")
                            .into(),
                    );
                }
            }
        }
        // One that names no place for files is given them at the end.
        if !takes_any {
            command.extend(files.iter().map(|file| file.clone().into()));
        }
        command
    };

    if takes_list || !takes_any {
        vec![build(files)]
    } else {
        files
            .iter()
            .map(|file| build(std::slice::from_ref(file)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data folder with a small MIME database and four applications.
    fn desk() -> (tempfile::TempDir, Sources) {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("share");
        let apps = data.join("applications");
        fs::create_dir_all(data.join("mime")).unwrap();
        fs::create_dir_all(&apps).unwrap();
        fs::write(
            data.join("mime/globs2"),
            "# comment\n50:image/png:*.png\n50:text/x-rust:*.rs\n50:text/x-makefile:makefile\n\
             50:application/gzip:*.gz\n60:application/x-compressed-tar:*.tar.gz\n\
             50:text/x-readme:readme*\n",
        )
        .unwrap();
        fs::write(data.join("mime/subclasses"), "text/x-rust text/plain\n").unwrap();
        fs::write(
            data.join("mime/generic-icons"),
            "text/x-rust:text-x-script\n",
        )
        .unwrap();
        fs::write(
            apps.join("mimeinfo.cache"),
            "[MIME Cache]\nimage/png=viewer.desktop;paint.desktop;gone.desktop;\n\
             text/plain=editor.desktop;\ntext/x-rust=ide.desktop;\n",
        )
        .unwrap();
        let entry = |id: &str, body: &str| {
            fs::write(
                apps.join(id),
                format!("[Desktop Entry]\nType=Application\n{body}"),
            )
            .unwrap();
        };
        entry("viewer.desktop", "Name=Viewer\nExec=viewer %U\n");
        entry(
            "paint.desktop",
            "Name=Paint\nName[de]=Malen\nExec=paint --new-window %f\n\n[Desktop Action New]\nName=New\nExec=paint --blank\n",
        );
        entry(
            "editor.desktop",
            "Name=Editor\nExec=editor %F\nNoDisplay=true\n",
        );
        entry(
            "ide.desktop",
            "Name=IDE\nExec=\"/opt/my ide/run\" --file=%f\n",
        );
        entry(
            "shell.desktop",
            "Name=Shell\nExec=shell %f\nTerminal=true\n",
        );
        entry("settings.desktop", "Name=Settings\nExec=settings\n");
        entry("zip.desktop", "Name=archiver\nExec=zip %F\n");
        let list = dir.path().join("mimeapps.list");
        fs::write(
            &list,
            "[Default Applications]\nimage/png=paint.desktop;\n\n[Removed Associations]\ntext/plain=nothing.desktop;\n",
        )
        .unwrap();
        (
            dir,
            Sources {
                data_dirs: vec![data],
                mimeapps: vec![list],
            },
        )
    }

    #[test]
    fn kinds_of_file_are_told_by_name() {
        let (_dir, sources) = desk();
        let kind = |name: &str| mime_type(Path::new(name), false, &sources);
        assert_eq!(kind("/a/Photo.PNG"), "image/png");
        assert_eq!(kind("main.rs"), "text/x-rust");
        assert_eq!(kind("Makefile"), "text/x-makefile");
        assert_eq!(kind("README.first"), "text/x-readme");
        assert_eq!(kind("backup.tar.gz"), "application/x-compressed-tar");
        assert_eq!(kind("notes.gz"), "application/gzip");
        assert_eq!(
            kind(".png"),
            "application/octet-stream",
            "a name, not an ending"
        );
        assert_eq!(kind("mystery"), "application/octet-stream");
        assert_eq!(
            mime_type(Path::new("x.png"), true, &sources),
            "inode/directory"
        );
        // Read once, the database answers the same, and names icons.
        let db = MimeDb::load(&sources);
        assert_eq!(db.kind_of("Backup.TAR.GZ"), "application/x-compressed-tar");
        assert_eq!(db.kind_of("x.unknown.gz"), "application/gzip");
        assert_eq!(db.kind_of("readme"), "text/x-readme");
        assert_eq!(db.kind_of(".gz"), "application/octet-stream");
        assert_eq!(
            db.icon_names("text/x-rust"),
            ["text-x-rust", "text-x-script", "text-x-generic"]
        );
        assert_eq!(db.icon_names("image/png"), ["image-png", "image-x-generic"]);
        assert_eq!(
            with_parents("text/x-rust", &sources),
            ["text/x-rust", "text/plain"]
        );
        assert_eq!(
            with_parents("text/x-readme", &sources),
            ["text/x-readme", "text/plain"]
        );
    }

    #[test]
    fn applications_for_a_file_lead_with_the_preferred_one() {
        let (_dir, sources) = desk();
        let names = |file: &str| -> Vec<String> {
            for_file(Path::new(file), false, &sources)
                .into_iter()
                .map(|app| {
                    format!(
                        "{}{}{}",
                        app.name,
                        if app.is_default { "*" } else { "" },
                        if app.handles { "" } else { "?" }
                    )
                })
                .collect()
        };
        // The stated default first, then the others that take the kind,
        // then the rest that take files at all. One that is not installed,
        // one for a terminal and one that takes no files are left out.
        assert_eq!(names("a.png"), ["Paint*", "Viewer", "archiver?", "IDE?"]);
        // No stated default: the first that takes the kind. The general
        // kind's applications follow the particular one's.
        assert_eq!(
            names("main.rs"),
            ["IDE*", "Editor", "archiver?", "Paint?", "Viewer?"]
        );
        assert_eq!(names("mystery"), ["archiver?", "IDE?", "Paint?", "Viewer?"]);
        assert!(for_file(Path::new("x"), false, &Sources::default()).is_empty());
    }

    #[test]
    fn commands_are_built_from_exec_lines() {
        let files = [PathBuf::from("/a/one two.png"), PathBuf::from("/a/b.png")];
        let text = |commands: Vec<Vec<OsString>>| -> Vec<Vec<String>> {
            commands
                .into_iter()
                .map(|command| {
                    command
                        .into_iter()
                        .map(|word| word.to_string_lossy().into_owned())
                        .collect()
                })
                .collect()
        };
        // A list is taken in one go.
        assert_eq!(
            text(commands("viewer %U", &files)),
            [["viewer", "/a/one two.png", "/a/b.png"]]
        );
        // One file at a time otherwise.
        assert_eq!(
            text(commands("paint --new-window %f", &files)),
            [
                ["paint", "--new-window", "/a/one two.png"],
                ["paint", "--new-window", "/a/b.png"]
            ]
        );
        // Quotes, codes inside words, and the codes that mean nothing here.
        assert_eq!(
            text(commands(
                r#""/opt/my ide/run" --file=%f %i %c --ratio 50%% "a \"b\"""#,
                &files[..1]
            )),
            [[
                "/opt/my ide/run",
                "--file=/a/one two.png",
                "--ratio",
                "50%",
                "a \"b\""
            ]]
        );
        // No place named for files: they go at the end.
        assert_eq!(
            text(commands("plain --flag", &files)),
            [["plain", "--flag", "/a/one two.png", "/a/b.png"]]
        );
        assert!(commands("", &files).is_empty());
        assert!(commands("viewer %U", &[]).is_empty());
    }
}
