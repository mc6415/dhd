//! Small pictures of files for a grid, kept where the desktop keeps them.
//!
//! The freedesktop thumbnail store is a folder, `~/.cache/thumbnails`, that
//! file managers and picture viewers share. A file's thumbnail is a PNG
//! named after the MD5 of the file's address (`file:///home/…`), in a
//! folder for its size, and says inside itself which file it is of and when
//! that file was last changed. One made by another program is used here,
//! and one made here is found by the others.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::preview::{self, Picture};

/// The sizes the store has. A thumbnail fits a square of this many pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Size {
    Normal,
    Large,
    XLarge,
}

impl Size {
    /// The smallest size that stays sharp when shown `side` pixels across,
    /// on a screen that may have two real pixels to each of those.
    pub fn for_side(side: u32) -> Self {
        match side.saturating_mul(2) {
            0..=128 => Self::Normal,
            129..=256 => Self::Large,
            _ => Self::XLarge,
        }
    }

    pub fn pixels(self) -> u32 {
        match self {
            Self::Normal => 128,
            Self::Large => 256,
            Self::XLarge => 512,
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Large => "large",
            Self::XLarge => "x-large",
        }
    }
}

/// A file's address as the store spells it: `file://` and the path, with
/// whatever is not plain written as `%` and two hex digits.
pub fn uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        let plain = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'/' | b'-'
                    | b'.'
                    | b'_'
                    | b'~'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b':'
                    | b'@'
            );
        if plain {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// MD5, which the store names its files by. Nothing here leans on it for
/// safety: it is only a way of making a name.
fn md5(input: &[u8]) -> [u8; 16] {
    const SHIFTS: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let sines: Vec<u32> = (0..64)
        .map(|i| ((i as f64 + 1.0).sin().abs() * 4_294_967_296.0) as u32)
        .collect();
    let mut state: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];

    let mut message = input.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((input.len() as u64).wrapping_mul(8)).to_le_bytes());

    for block in message.as_chunks::<64>().0 {
        let words: Vec<u32> = block
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect();
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (mixed, word) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let turned = a
                .wrapping_add(mixed)
                .wrapping_add(sines[i])
                .wrapping_add(words[word])
                .rotate_left(SHIFTS[i]);
            (a, d, c, b) = (d, c, b, b.wrapping_add(turned));
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }
    let mut digest = [0u8; 16];
    for (index, word) in state.iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    digest
}

/// Where in the store the thumbnail of a file is kept.
pub fn place(store: &Path, path: &Path, size: Size) -> PathBuf {
    let name: String = md5(uri(path).as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    store.join(size.folder()).join(format!("{name}.png"))
}

/// When a file was last changed, in whole seconds, as the store notes it.
fn stamp(path: &Path) -> Option<u64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let since = modified.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(since.as_secs())
}

/// The thumbnail the store has for a file, if it has one and the file has
/// not changed since it was made.
pub fn kept(store: &Path, path: &Path, size: Size) -> Option<Picture> {
    let at = place(store, path, size);
    let reader = png::Decoder::new(BufReader::new(File::open(&at).ok()?))
        .read_info()
        .ok()?;
    let noted = |keyword: &str| {
        reader
            .info()
            .uncompressed_latin1_text
            .iter()
            .find(|chunk| chunk.keyword == keyword)
            .map(|chunk| chunk.text.clone())
    };
    if noted("Thumb::URI")? != uri(path) || noted("Thumb::MTime")? != stamp(path)?.to_string() {
        return None;
    }
    drop(reader);
    let decoded = image::open(&at).ok()?.to_rgba8();
    Some(Picture {
        width: decoded.width(),
        height: decoded.height(),
        rgba: decoded.into_raw(),
        original: None,
    })
}

/// Puts a file's thumbnail in the store, for this program and the others
/// that use it. Written under another name and then renamed, so that no
/// one reads half of it.
pub fn keep(store: &Path, path: &Path, size: Size, picture: &Picture) -> std::io::Result<()> {
    let at = place(store, path, size);
    let folder = at.parent().expect("it is in a folder of the store");
    // Private, as the store asks: thumbnails show what the files show.
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    let unfinished = folder.join(format!(
        ".dhd-{}-{}",
        std::process::id(),
        at.file_name().unwrap_or_default().to_string_lossy()
    ));
    let written = (|| {
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&unfinished)?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), picture.width, picture.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let stamp = stamp(path).ok_or_else(|| std::io::Error::other("the file has gone"))?;
        for (keyword, text) in [
            ("Thumb::URI", uri(path)),
            ("Thumb::MTime", stamp.to_string()),
            ("Software", "DHD".to_string()),
        ] {
            encoder
                .add_text_chunk(keyword.to_string(), text)
                .map_err(std::io::Error::other)?;
        }
        let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
        writer
            .write_image_data(&picture.rgba)
            .map_err(std::io::Error::other)?;
        writer.finish().map_err(std::io::Error::other)?;
        fs::rename(&unfinished, &at)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&unfinished);
    }
    written
}

/// The thumbnail of a file: the store's if it has one that is still true,
/// else one made now and put in the store. `None` for a file that has no
/// picture to show. With no store, one is made each time.
pub fn of(store: Option<&Path>, path: &Path, size: Size) -> Option<Picture> {
    // What is in the store is not given thumbnails of its own.
    let store = store.filter(|store| !path.starts_with(store));
    if let Some(found) = store.and_then(|store| kept(store, path, size)) {
        return Some(found);
    }
    let made = preview::thumbnail(path, size.pixels())?;
    if let Some(store) = store {
        // Not being able to keep it costs only the making of it again.
        let _ = keep(store, path, size, &made);
    }
    Some(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: [u8; 16]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn md5_gives_the_known_answers() {
        assert_eq!(hex(md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(md5(b"The quick brown fox jumps over the lazy dog")),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
        // Long enough to need a second block, and a third.
        assert_eq!(
            hex(md5(
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            )),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    #[test]
    fn an_address_is_spelt_as_the_store_spells_it() {
        assert_eq!(
            uri(Path::new("/home/ada/Pictures/a b/café #1.png")),
            "file:///home/ada/Pictures/a%20b/caf%C3%A9%20%231.png"
        );
        // The example in the specification.
        assert_eq!(
            hex(md5(uri(Path::new("/home/jens/photos/me.png")).as_bytes())),
            "c6ee772d9e49320e97ec29a7eb5b1697"
        );
        let store = Path::new("/cache/thumbnails");
        assert_eq!(
            place(store, Path::new("/home/jens/photos/me.png"), Size::Normal),
            store.join("normal/c6ee772d9e49320e97ec29a7eb5b1697.png")
        );
        assert_eq!(Size::for_side(48), Size::Normal);
        assert_eq!(Size::for_side(96), Size::Large);
        assert_eq!(Size::for_side(160), Size::XLarge);
    }

    fn picture_file(at: &Path, width: u32, height: u32) {
        let mut pixels = image::RgbaImage::new(width, height);
        for (x, y, pixel) in pixels.enumerate_pixels_mut() {
            *pixel = image::Rgba([(x % 256) as u8, (y % 256) as u8, 120, 255]);
        }
        pixels.save(at).unwrap();
    }

    #[test]
    fn a_thumbnail_is_made_once_and_made_again_when_the_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("thumbnails");
        let photo = dir.path().join("photo.png");
        picture_file(&photo, 600, 300);

        assert!(kept(&store, &photo, Size::Normal).is_none());
        let made = of(Some(&store), &photo, Size::Normal).unwrap();
        assert_eq!((made.width, made.height), (128, 64));
        let at = place(&store, &photo, Size::Normal);
        assert!(at.is_file());
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&at).unwrap().permissions().mode() & 0o777,
            0o600
        );

        // Found the next time, as it was made.
        let found = kept(&store, &photo, Size::Normal).unwrap();
        assert_eq!((found.width, found.height), (128, 64));
        assert_eq!(found.rgba, made.rgba);
        // A size is its own thumbnail.
        assert!(kept(&store, &photo, Size::Large).is_none());

        // Changed since: what is kept is no longer of this file.
        picture_file(&photo, 300, 600);
        let earlier = SystemTime::now() - std::time::Duration::from_secs(90);
        File::options()
            .write(true)
            .open(&photo)
            .unwrap()
            .set_modified(earlier)
            .unwrap();
        assert!(kept(&store, &photo, Size::Normal).is_none());
        let again = of(Some(&store), &photo, Size::Normal).unwrap();
        assert_eq!((again.width, again.height), (64, 128));
        assert!(kept(&store, &photo, Size::Normal).is_some());

        // Nothing is left half written.
        let strays: Vec<_> = fs::read_dir(store.join("normal"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name.to_string_lossy().starts_with('.'))
            .collect();
        assert!(strays.is_empty());
    }

    #[test]
    fn what_has_no_picture_has_no_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("thumbnails");
        let notes = dir.path().join("notes.txt");
        fs::write(&notes, "words").unwrap();
        assert!(of(Some(&store), &notes, Size::Normal).is_none());
        let broken = dir.path().join("broken.png");
        fs::write(&broken, "not a picture").unwrap();
        assert!(of(Some(&store), &broken, Size::Normal).is_none());
        assert!(!store.join("normal").exists());

        // With no store one is made all the same, and kept nowhere.
        let photo = dir.path().join("photo.png");
        picture_file(&photo, 40, 20);
        let made = of(None, &photo, Size::Normal).unwrap();
        assert_eq!((made.width, made.height), (40, 20));
        // And a thumbnail in the store gets none of its own there.
        let inside = store.join("large/x.png");
        fs::create_dir_all(inside.parent().unwrap()).unwrap();
        picture_file(&inside, 30, 30);
        assert!(of(Some(&store), &inside, Size::Normal).is_some());
        assert!(!store.join("normal").exists());
    }
}
