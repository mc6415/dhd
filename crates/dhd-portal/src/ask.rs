//! One request for a dialog, turned into a `dhd --pick` command line, and
//! what DHD printed turned into the answer. Nothing here talks to D-Bus.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use crate::mime::Mime;

/// What is being chosen, in the words `dhd --pick` uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Files,
    Folder,
    Folders,
    Save,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Files => "files",
            Kind::Folder => "folder",
            Kind::Folders => "folders",
            Kind::Save => "save",
        }
    }
}

/// A file type as the portal sends it: a name and patterns, each either a
/// name pattern (0) or a MIME type (1).
pub type Filter = (String, Vec<(u32, String)>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub kind: Kind,
    pub title: String,
    pub accept: Option<String>,
    pub filters: Vec<Filter>,
    pub current_filter: Option<Filter>,
    /// Where to start.
    pub folder: Option<PathBuf>,
    /// The name offered when saving.
    pub name: Option<String>,
}

impl Ask {
    pub fn new(kind: Kind, title: &str) -> Self {
        Self {
            kind,
            title: title.to_string(),
            accept: None,
            filters: Vec::new(),
            current_filter: None,
            folder: None,
            name: None,
        }
    }

    /// The arguments for `dhd`.
    pub fn arguments(&self, mime: &Mime) -> Vec<OsString> {
        let mut arguments: Vec<OsString> = vec!["--pick".into(), self.kind.word().into()];
        arguments.push("--print0".into());
        if !self.title.trim().is_empty() {
            arguments.extend(["--title".into(), self.title.trim().into()]);
        }
        if let Some(accept) = self.accept.as_deref().map(clean_label)
            && !accept.is_empty()
        {
            arguments.extend(["--accept".into(), accept.into()]);
        }

        // Folders have no file types.
        if !matches!(self.kind, Kind::Folder | Kind::Folders) {
            let mut filters = self.filters.clone();
            let current = self.current_filter.as_ref().map(|current| {
                filters
                    .iter()
                    .position(|filter| filter == current)
                    .unwrap_or_else(|| {
                        filters.insert(0, current.clone());
                        0
                    })
            });
            for filter in &filters {
                arguments.extend(["--filter".into(), filter_argument(filter, mime).into()]);
            }
            if let Some(index) = current.filter(|index| *index > 0) {
                arguments.extend(["--filter-index".into(), index.to_string().into()]);
            }
        }

        if let (Kind::Save, Some(name)) = (self.kind, &self.name) {
            // Only the last part: a name, never a way out of the folder.
            if let Some(name) = Path::new(name).file_name() {
                arguments.extend(["--name".into(), name.to_os_string()]);
            }
        }
        if let Some(folder) = &self.folder {
            arguments.push(folder.clone().into_os_string());
        }
        arguments
    }
}

/// Button labels mark their shortcut letter with an underscore (`_Open`).
fn clean_label(label: &str) -> String {
    label
        .replace("__", "\u{0}")
        .replace('_', "")
        .replace('\u{0}', "_")
        .trim()
        .to_string()
}

/// `Name:pattern,pattern` as `dhd --filter` reads it.
fn filter_argument((name, patterns): &Filter, mime: &Mime) -> String {
    let mut globs: Vec<String> = Vec::new();
    for (kind, pattern) in patterns {
        let found = match kind {
            0 => vec![pattern.trim().to_string()],
            _ => mime.globs(pattern),
        };
        for glob in found {
            // The two characters the argument is divided by cannot be in a
            // pattern.
            if !glob.is_empty() && !glob.contains([',', ':']) && !globs.contains(&glob) {
                globs.push(glob);
            }
        }
    }
    // A type nothing is known about must not hide every file.
    if globs.is_empty() {
        globs.push("*".to_string());
    }
    let globs = globs.join(",");
    match name.trim() {
        "" => globs,
        name => format!("{name}:{globs}"),
    }
}

/// A folder as the portal sends it: bytes with a NUL at the end.
pub fn path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    let bytes = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
    let path = PathBuf::from(OsString::from_vec(bytes.to_vec()));
    path.is_absolute().then_some(path)
}

/// The paths `dhd --print0` printed.
pub fn paths_from_output(output: &[u8]) -> Vec<PathBuf> {
    output
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(OsString::from_vec(path.to_vec())))
        .collect()
}

/// `file://` and the path, with everything but plain characters escaped.
pub fn uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' => {
                uri.push(*byte as char)
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

/// The path a `file://` address names, or nothing for any other kind of
/// address. A host is allowed only when it is this machine.
pub fn path_from_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(rest.len());
    let mut raw = rest.bytes();
    while let Some(byte) = raw.next() {
        if byte == b'%' {
            let pair = [raw.next()?, raw.next()?];
            let pair = std::str::from_utf8(&pair).ok()?;
            bytes.push(u8::from_str_radix(pair, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_turned_back_into_paths() {
        let odd = Path::new("/tmp/a b/caf\u{e9} #1.txt");
        assert_eq!(path_from_uri(&uri(odd)).as_deref(), Some(odd));
        assert_eq!(
            path_from_uri("file://localhost/etc/hosts").as_deref(),
            Some(Path::new("/etc/hosts"))
        );
        for not_a_path in [
            "sftp://host/x",
            "file://elsewhere/x",
            "file:///a%2",
            "/plain/path",
        ] {
            assert_eq!(path_from_uri(not_a_path), None, "{not_a_path}");
        }
    }

    fn text(arguments: &[OsString]) -> Vec<String> {
        arguments
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect()
    }

    fn mime() -> Mime {
        Mime::parse("50:image/png:*.png\n50:image/jpeg:*.jpg\n50:odd/type:a,b\n")
    }

    #[test]
    fn a_plain_request_is_a_short_command() {
        let ask = Ask::new(Kind::File, "  ");
        assert_eq!(
            text(&ask.arguments(&mime())),
            ["--pick", "file", "--print0"]
        );
    }

    #[test]
    fn everything_asked_for_is_passed_on() {
        let images: Filter = (
            "Images".into(),
            vec![
                (1, "image/png".into()),
                (0, "*.webp".into()),
                (1, "image/*".into()),
            ],
        );
        let all: Filter = ("All files".into(), vec![(0, "*".into())]);
        let mut ask = Ask::new(Kind::Files, "Attach");
        ask.accept = Some("_Attach".into());
        ask.filters = vec![images.clone(), all.clone()];
        ask.current_filter = Some(all.clone());
        ask.folder = Some("/srv/files".into());
        ask.name = Some("ignored when opening".into());
        assert_eq!(
            text(&ask.arguments(&mime())),
            [
                "--pick",
                "files",
                "--print0",
                "--title",
                "Attach",
                "--accept",
                "Attach",
                "--filter",
                "Images:*.png,*.webp,*.jpg",
                "--filter",
                "All files:*",
                "--filter-index",
                "1",
                "/srv/files",
            ]
        );

        // A current filter that is not in the list goes first.
        ask.filters = vec![images];
        let arguments = text(&ask.arguments(&mime()));
        assert_eq!(
            arguments[7..11],
            [
                "--filter",
                "All files:*",
                "--filter",
                "Images:*.png,*.webp,*.jpg"
            ]
        );
        assert!(!arguments.contains(&"--filter-index".to_string()));

        // Folders are not filtered.
        ask.kind = Kind::Folder;
        assert!(!text(&ask.arguments(&mime())).contains(&"--filter".to_string()));
    }

    #[test]
    fn saving_offers_a_name() {
        let mut ask = Ask::new(Kind::Save, "Save as");
        ask.name = Some("../../etc/draft.txt".into());
        ask.filters = vec![
            (String::new(), vec![(1, "video/unknown".into())]),
            (
                "Odd".into(),
                vec![(1, "odd/type".into()), (0, "a:b".into())],
            ),
        ];
        assert_eq!(
            text(&ask.arguments(&mime())),
            [
                "--pick",
                "save",
                "--print0",
                "--title",
                "Save as",
                "--filter",
                "*",
                "--filter",
                "Odd:*",
                "--name",
                "draft.txt",
            ]
        );
    }

    #[test]
    fn labels_lose_their_shortcut_marks() {
        assert_eq!(clean_label("_Open"), "Open");
        assert_eq!(clean_label("Save _As"), "Save As");
        assert_eq!(clean_label("snake__case"), "snake_case");
    }

    #[test]
    fn paths_and_addresses_are_converted() {
        assert_eq!(
            path_from_bytes(b"/home/me/docs\0"),
            Some("/home/me/docs".into())
        );
        assert_eq!(path_from_bytes(b"/home/me"), Some("/home/me".into()));
        assert_eq!(path_from_bytes(b"relative\0"), None);
        assert_eq!(path_from_bytes(b""), None);

        assert_eq!(
            paths_from_output(b"/a b\0/c\nd\0"),
            [PathBuf::from("/a b"), PathBuf::from("/c\nd")]
        );
        assert!(paths_from_output(b"").is_empty());

        assert_eq!(
            uri(Path::new("/home/me/a-b_c.txt")),
            "file:///home/me/a-b_c.txt"
        );
        assert_eq!(
            uri(Path::new("/a b/100%/é#?")),
            "file:///a%20b/100%25/%C3%A9%23%3F"
        );
        let odd = PathBuf::from(OsString::from_vec(b"/x/\xff".to_vec()));
        assert_eq!(uri(&odd), "file:///x/%FF");
    }
}
