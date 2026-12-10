//! SHA-256 of files: what a download page prints beside an image for you to
//! check the download against.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::ops::Control;

/// How much of a file is read at a time: between each, the operation can be
/// paused or stopped.
const PIECE: usize = 1024 * 1024;

/// The checksums of some files.
#[derive(Debug, Default)]
pub struct Sums {
    /// Each file and its SHA-256, in small hexadecimal letters, in the
    /// order they were asked for.
    pub done: Vec<(PathBuf, String)>,
    /// What could not be read, and why.
    pub failed: Vec<(PathBuf, Error)>,
    /// Stopped before the end.
    pub cancelled: bool,
}

/// The SHA-256 of one file, counting what is read into `control`.
pub fn sha256(path: &Path, control: &Control) -> Result<String> {
    use std::os::unix::fs::OpenOptionsExt;

    // Never a pipe, which would be waited on for as long as nobody writes
    // to it, with no stopping it: asked first, and opened so as not to
    // wait should it have become one since.
    let meta = std::fs::metadata(path).map_err(|error| Error::io(path, error))?;
    if !meta.is_file() {
        return Err(Error::Tool(format!(
            "{}: only a file has a checksum",
            path.display()
        )));
    }
    let mut file = File::options()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(path)
        .map_err(|error| Error::io(path, error))?;
    let mut hasher = Sha256::new();
    let mut piece = vec![0u8; PIECE];
    loop {
        if control.stopped() {
            return Err(Error::Cancelled);
        }
        let read = match file.read(&mut piece) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(Error::io(path, error)),
        };
        hasher.update(&piece[..read]);
        control.add_bytes(read as u64);
    }
    let sum = hasher.finalize();
    Ok(sum.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The SHA-256 of each of these files. A folder has none, and is said so.
pub fn of(paths: &[PathBuf], control: &Control) -> Sums {
    let mut sums = Sums::default();
    // How much there is to read, for a share of it to be shown.
    let whole: u64 = paths
        .iter()
        .filter_map(|path| std::fs::metadata(path).ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum();
    control.set_total(whole);
    for path in paths {
        if control.stopped() {
            sums.cancelled = true;
            break;
        }
        control.set_doing(path);
        if path.is_dir() {
            let why = Error::Tool(format!(
                "{}: a folder has no checksum, only the files in it",
                path.display()
            ));
            sums.failed.push((path.clone(), why));
        } else {
            match sha256(path, control) {
                Ok(sum) => sums.done.push((path.clone(), sum)),
                Err(Error::Cancelled) => {
                    sums.cancelled = true;
                    break;
                }
                Err(error) => sums.failed.push((path.clone(), error)),
            }
        }
        control.item_done();
    }
    sums
}

/// What was typed or pasted as a checksum to check against, made plain:
/// without spaces, in small letters, and without the file name some pages
/// print after it. Nothing if it is not a SHA-256 at all.
pub fn wanted(typed: &str) -> Option<String> {
    let first = typed.split_whitespace().next()?.to_ascii_lowercase();
    (first.len() == 64 && first.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn files_have_the_checksums_they_are_known_to_have() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("empty"), "").unwrap();
        fs::write(root.join("abc"), "abc").unwrap();
        // Longer than is read at once: a million and a bit of the letter a.
        fs::write(root.join("long"), vec![b'a'; 1_000_000]).unwrap();
        fs::create_dir(root.join("folder")).unwrap();
        // A pipe nobody writes to: opened as a file is, it would be waited
        // on for good.
        rustix::fs::mknodat(
            rustix::fs::CWD,
            root.join("pipe"),
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::from_raw_mode(0o600),
            0,
        )
        .unwrap();
        let (tell, told) = std::sync::mpsc::channel();
        let pipe = root.join("pipe");
        std::thread::spawn(move || {
            let _ = tell.send(of(&[pipe], &Control::new()));
        });
        let piped = told
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("it waited on a pipe");
        assert!(piped.done.is_empty());
        assert!(
            piped.failed[0]
                .1
                .to_string()
                .contains("only a file has a checksum")
        );

        let control = Control::new();
        let paths = [
            root.join("abc"),
            root.join("folder"),
            root.join("missing"),
            root.join("empty"),
            root.join("long"),
        ];
        let sums = of(&paths, &control);
        assert!(!sums.cancelled);
        assert_eq!(
            sums.done,
            [
                (root.join("abc"), ABC.to_string()),
                (root.join("empty"), EMPTY.to_string()),
                (
                    root.join("long"),
                    "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0".to_string()
                ),
            ]
        );
        let failed: Vec<_> = sums.failed.iter().map(|(path, _)| path.clone()).collect();
        assert_eq!(failed, [root.join("folder"), root.join("missing")]);
        assert!(
            sums.failed[0]
                .1
                .to_string()
                .contains("a folder has no checksum")
        );
        // All of it was counted, of all there was to read.
        assert_eq!(control.bytes_done(), 1_000_003);
        assert_eq!(control.bytes_total(), Some(1_000_003));
        assert_eq!(control.items_done(), 5);
    }

    #[test]
    fn working_out_a_checksum_can_be_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("big");
        fs::write(&big, vec![7u8; 3 * PIECE]).unwrap();
        // Stopped at the second look, with one piece read.
        let control = Control::stopping_at(3);
        let sums = of(&[big.clone(), big], &control);
        assert!(sums.cancelled);
        assert!(sums.done.is_empty() && sums.failed.is_empty());
        assert!(control.bytes_done() < 3 * PIECE as u64);
    }

    #[test]
    fn what_is_pasted_to_check_against_is_made_plain() {
        assert_eq!(wanted(ABC).as_deref(), Some(ABC));
        // As a page prints it, or `sha256sum` does: in capitals, with
        // space about it, with the name after.
        let printed = format!("  {}  ubuntu.iso\n", ABC.to_uppercase());
        assert_eq!(wanted(&printed).as_deref(), Some(ABC));
        assert_eq!(wanted(""), None);
        assert_eq!(wanted("abc123"), None);
        assert_eq!(wanted(&ABC.replace('a', "g")), None);
        // An MD5 is not one.
        assert_eq!(wanted("900150983cd24fb0d6963f7d28e17f72"), None);
    }
}
