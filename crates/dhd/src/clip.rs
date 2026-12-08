//! Files on the desktop's clipboard, so that what is copied here can be
//! pasted in another file manager, and the other way about.
//!
//! The clipboard is reached over a connection of its own, by the protocol
//! clipboard managers use (`ext-data-control`, or wlroots' older one), and
//! not through the window: nothing that goes wrong here can take the
//! window with it, and nothing has to have the keyboard. Where the
//! compositor has neither protocol, copying and pasting stay inside DHD.
//!
//! Files travel as other file managers expect them:
//!
//! - `text/uri-list`: one `file://` address a line. Everyone reads this.
//! - `x-special/gnome-copied-files`: `copy` or `cut` on the first line, the
//!   addresses on the rest. GNOME's, and what says which it was.
//! - `application/x-kde-cutselection`: `1` when it was a cut. KDE's.
//! - plain text: the paths, for a paste into a terminal or an editor.

use std::path::PathBuf;

use crate::dnd::{paths_from_uri_list, uri_list};

const URI_LIST: &str = "text/uri-list";
const GNOME: &str = "x-special/gnome-copied-files";
const KDE_CUT: &str = "application/x-kde-cutselection";

/// Files that were copied or cut, here or in another program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub paths: Vec<PathBuf>,
    /// They were cut: a paste moves them.
    pub cut: bool,
}

/// What GNOME's file manager puts on the clipboard for these.
pub fn gnome(files: &Files) -> String {
    let mut text = String::from(if files.cut { "cut" } else { "copy" });
    for line in uri_list(&files.paths).lines() {
        text.push('\n');
        text.push_str(line);
    }
    text
}

/// Reads what [`gnome`] writes.
pub fn from_gnome(text: &[u8]) -> Option<Files> {
    let text = String::from_utf8_lossy(text);
    let (first, rest) = text.split_once('\n')?;
    let cut = match first.trim() {
        "cut" => true,
        "copy" => false,
        _ => return None,
    };
    let paths = paths_from_uri_list(rest.as_bytes());
    (!paths.is_empty()).then_some(Files { paths, cut })
}

/// Puts files on the clipboard, in every form above. An error says why
/// they are not there; what was copied is still DHD's own to paste.
#[cfg(not(test))]
pub fn offer(files: &Files) -> Result<(), String> {
    use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};

    let bytes = |text: String| Source::Bytes(text.into_bytes().into_boxed_slice());
    let named = |kind: &str| MimeType::Specific(kind.to_string());
    let plain: Vec<String> = files
        .paths
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    let mut forms = vec![
        MimeSource {
            source: bytes(uri_list(&files.paths)),
            mime_type: named(URI_LIST),
        },
        MimeSource {
            source: bytes(gnome(files)),
            mime_type: named(GNOME),
        },
        MimeSource {
            source: bytes(plain.join("\n")),
            mime_type: MimeType::Text,
        },
    ];
    if files.cut {
        forms.push(MimeSource {
            source: bytes("1".to_string()),
            mime_type: named(KDE_CUT),
        });
    }
    // Answered from a thread of the library's own for as long as these are
    // what the clipboard holds.
    Options::new()
        .copy_multi(forms)
        .map_err(|error| error.to_string())
}

/// The files on the clipboard, if files are what it holds.
#[cfg(not(test))]
pub fn read() -> Option<Files> {
    use wl_clipboard_rs::paste::{ClipboardType, Seat, get_mime_types};

    let kinds = get_mime_types(ClipboardType::Regular, Seat::Unspecified).ok()?;
    if kinds.contains(GNOME)
        && let Some(files) = fetch(GNOME).and_then(|text| from_gnome(&text))
    {
        return Some(files);
    }
    if !kinds.contains(URI_LIST) {
        return None;
    }
    let paths = paths_from_uri_list(&fetch(URI_LIST)?);
    let cut = kinds.contains(KDE_CUT) && fetch(KDE_CUT).is_some_and(|flag| flag.starts_with(b"1"));
    (!paths.is_empty()).then_some(Files { paths, cut })
}

/// Reads one form of what the clipboard holds.
#[cfg(not(test))]
fn fetch(kind: &str) -> Option<Vec<u8>> {
    use std::io::Read;

    use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat, get_contents};

    let (mut pipe, _) = get_contents(
        ClipboardType::Regular,
        Seat::Unspecified,
        MimeType::Specific(kind),
    )
    .ok()?;
    let mut read = Vec::new();
    // Addresses, not contents: anything long is not what was asked for.
    pipe.by_ref()
        .take(4 * 1024 * 1024)
        .read_to_end(&mut read)
        .ok()?;
    Some(read)
}

/// Empties the clipboard: after cut files have been moved, they are no
/// longer where it says.
#[cfg(not(test))]
pub fn clear() {
    use wl_clipboard_rs::copy::{ClipboardType, Seat, clear};

    let _ = clear(ClipboardType::Regular, Seat::All);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_written_as_other_file_managers_read_them() {
        let files = Files {
            paths: vec![PathBuf::from("/home/ada/a b.txt"), PathBuf::from("/tmp/c")],
            cut: true,
        };
        let text = gnome(&files);
        assert_eq!(text, "cut\nfile:///home/ada/a%20b.txt\nfile:///tmp/c");
        assert_eq!(from_gnome(text.as_bytes()), Some(files.clone()));

        let copied = Files {
            cut: false,
            ..files
        };
        assert!(gnome(&copied).starts_with("copy\n"));
        assert_eq!(from_gnome(gnome(&copied).as_bytes()), Some(copied));

        // Windows line endings, as some programs write; and what is not a
        // list of files at all.
        let read = from_gnome(b"copy\r\nfile:///tmp/c\r\n").unwrap();
        assert_eq!(
            (read.paths, read.cut),
            (vec![PathBuf::from("/tmp/c")], false)
        );
        assert_eq!(from_gnome(b"hello\nworld"), None);
        assert_eq!(from_gnome(b"copy"), None);
        assert_eq!(from_gnome(b"cut\nnot an address"), None);
    }
}
