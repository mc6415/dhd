//! Works out what the preview pane should show for an entry: the names in a
//! folder, the start of a text file, a picture, or a reason why there is
//! nothing to show. Everything here blocks; callers run it off the UI thread.
//!
//! Pictures and text are read by this crate. PDFs, videos and archives are
//! handed to programs that are usually installed anyway (`pdftoppm`,
//! `ffmpegthumbnailer`, `bsdtar`); when one is missing the preview says so.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::listing::{ListOptions, Name, list_names};

/// How much of a file or folder a preview takes in.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// Bytes read from the start of a text file.
    pub text_bytes: usize,
    pub text_lines: usize,
    /// Longer lines are cut; a minified file is one enormous line.
    pub line_chars: usize,
    /// Names shown from a folder or an archive.
    pub names: usize,
    /// Pictures are shrunk to fit a square of this many pixels.
    pub picture_side: u32,
    /// How long an outside program may take.
    pub tool_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            text_bytes: 256 * 1024,
            text_lines: 400,
            line_chars: 400,
            names: 500,
            picture_side: 1024,
            tool_timeout: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Preview {
    /// The first names in a folder, and how many it holds in all.
    Directory {
        names: Vec<Name>,
        total: usize,
    },
    /// The start of a text file.
    Text {
        lines: Vec<String>,
        truncated: bool,
    },
    /// The paths inside an archive.
    Archive {
        paths: Vec<String>,
        truncated: bool,
    },
    Picture(Picture),
    /// Nothing to show, and why.
    Nothing(String),
}

/// A decoded picture, already shrunk for display.
#[derive(Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// `width * height` pixels, four bytes each: red, green, blue, alpha.
    pub rgba: Vec<u8>,
    /// The size of the original, when the picture is the file itself rather
    /// than a thumbnail of a document or video.
    pub original: Option<(u32, u32)>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}x{})", self.width, self.height)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Picture,
    /// A picture kept as shapes: an SVG.
    Drawing,
    Pdf,
    Video,
    Archive,
    Unknown,
}

fn kind_of(path: &Path) -> Kind {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);

    if crate::archive::is_archive(&name) {
        return Kind::Archive;
    }
    match extension {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff" | "qoi" => {
            Kind::Picture
        }
        "svg" => Kind::Drawing,
        "pdf" => Kind::Pdf,
        "mkv" | "mp4" | "m4v" | "webm" | "mov" | "avi" | "mpg" | "mpeg" | "wmv" | "flv" | "ogv" => {
            Kind::Video
        }
        _ => Kind::Unknown,
    }
}

/// Whether a file of this name has a picture to show small in a grid: it
/// is a picture or a drawing, or has a first page or a frame to show.
pub fn has_thumbnail(name: &str) -> bool {
    matches!(
        kind_of(Path::new(name)),
        Kind::Picture | Kind::Drawing | Kind::Pdf | Kind::Video
    )
}

/// The picture of a file, shrunk to fit a square of `side` pixels. `None`
/// for a file that has none, or whose picture cannot be read.
pub fn thumbnail(path: &Path, side: u32) -> Option<Picture> {
    // A pipe with a picture's name would be waited on for ever.
    if !fs::metadata(path).is_ok_and(|meta| meta.is_file()) {
        return None;
    }
    let limits = Limits {
        picture_side: side,
        ..Limits::default()
    };
    let made = match kind_of(path) {
        Kind::Picture => picture(path, &limits),
        Kind::Drawing => drawing(path, &limits)?,
        Kind::Pdf => pdf(path, &limits),
        Kind::Video => video(path, &limits),
        Kind::Archive | Kind::Unknown => return None,
    };
    match made {
        Preview::Picture(picture) => Some(picture),
        _ => None,
    }
}

/// Builds the preview for `path`. `options` decides which names of a folder
/// are shown and in what order.
pub fn load(path: &Path, options: &ListOptions, limits: &Limits) -> Preview {
    // Follow symlinks: the preview is of what the link points at.
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Preview::Nothing("Nothing there: a broken link, or it has gone".into());
        }
        Err(error) => return Preview::Nothing(error.to_string()),
    };

    if meta.is_dir() {
        return match list_names(path, options) {
            Ok(mut names) => {
                let total = names.len();
                names.truncate(limits.names);
                Preview::Directory { names, total }
            }
            Err(error) => Preview::Nothing(error.to_string()),
        };
    }
    // Pipes, sockets and devices can block for ever or never end.
    if !meta.is_file() {
        return Preview::Nothing("Not a regular file".into());
    }
    if meta.len() == 0 {
        return Preview::Nothing("Empty file".into());
    }

    match kind_of(path) {
        Kind::Picture => picture(path, limits),
        // One that cannot be drawn is shown as the text it is.
        Kind::Drawing => drawing(path, limits).unwrap_or_else(|| sniff(path, limits)),
        Kind::Pdf => pdf(path, limits),
        Kind::Video => video(path, limits),
        Kind::Archive => archive(path, limits),
        Kind::Unknown => sniff(path, limits),
    }
}

/// For a file whose name says nothing: text if it reads as text, a picture
/// if it starts like one, otherwise nothing.
fn sniff(path: &Path, limits: &Limits) -> Preview {
    let mut bytes = Vec::new();
    let read = File::open(path).and_then(|file| {
        file.take(limits.text_bytes as u64 + 1)
            .read_to_end(&mut bytes)
    });
    if let Err(error) = read {
        return Preview::Nothing(error.to_string());
    }

    if bytes.iter().take(8192).any(|byte| *byte == 0) {
        return if image::guess_format(&bytes).is_ok() {
            picture(path, limits)
        } else {
            Preview::Nothing("Binary file".into())
        };
    }

    let cut_short = bytes.len() > limits.text_bytes;
    bytes.truncate(limits.text_bytes);
    let (lines, more_lines) = text_lines(&String::from_utf8_lossy(&bytes), limits);
    Preview::Text {
        lines,
        truncated: cut_short || more_lines,
    }
}

/// Splits text into display lines: tabs become spaces, other control
/// characters go, and over-long lines are cut. Also says whether lines were
/// left out.
/// Text from somewhere other than a file (a plugin, say) as a preview, cut
/// to the same limits and cleaned the same way.
pub fn text(text: &str, limits: &Limits) -> Preview {
    let (lines, truncated) = text_lines(text, limits);
    Preview::Text { lines, truncated }
}

fn text_lines(text: &str, limits: &Limits) -> (Vec<String>, bool) {
    let mut all = text.lines();
    let lines = all
        .by_ref()
        .take(limits.text_lines)
        .map(|line| {
            let mut shown = String::new();
            for c in line.chars().take(limits.line_chars) {
                match c {
                    '\t' => shown.push_str("    "),
                    c if c.is_control() => {}
                    c => shown.push(c),
                }
            }
            shown
        })
        .collect();
    (lines, all.next().is_some())
}

fn picture(path: &Path, limits: &Limits) -> Preview {
    let decoded = image::ImageReader::open(path)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|error| error.to_string())
        .and_then(|mut reader| {
            reader.limits(decode_limits());
            reader.decode().map_err(|error| error.to_string())
        });
    match decoded {
        Ok(decoded) => {
            let original = Some((decoded.width(), decoded.height()));
            Preview::Picture(shrink(decoded, original, limits))
        }
        Err(error) => Preview::Nothing(format!("Could not read the picture: {error}")),
    }
}

/// Drawings larger than this are shown as text: drawing them could take
/// long, and previews are made one at a time.
const LARGEST_DRAWING: u64 = 4 * 1024 * 1024;

/// Draws an SVG to fit the square pictures are shrunk to. It is shapes, so
/// a small one is drawn larger and stays sharp. `None` when it is not one
/// that can be drawn.
fn drawing(path: &Path, limits: &Limits) -> Option<Preview> {
    use resvg::{tiny_skia, usvg};

    if fs::metadata(path).ok()?.len() > LARGEST_DRAWING {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    // A compressed drawing would be unpacked whole, however large it
    // turned out to be. It is not drawn.
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return None;
    }
    let mut options = usvg::Options {
        // A drawing may name other files to show inside it. They are not
        // read: looking at a file from elsewhere should open that file
        // alone. Pictures written into the drawing itself are shown.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    // Finding the system's fonts takes a moment, and only words need them.
    if bytes.windows(5).any(|window| window == b"<text") {
        options.fontdb_mut().load_system_fonts();
    }
    let tree = usvg::Tree::from_data(&bytes, &options).ok()?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let scale = limits.picture_side as f32 / width.max(height);
    let across = ((width * scale).round() as u32).max(1);
    let down = ((height * scale).round() as u32).max(1);
    let mut pixmap = tiny_skia::Pixmap::new(across, down)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // It is drawn with colour already multiplied by how solid it is;
    // pictures are kept the other way.
    let rgba = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let colour = pixel.demultiply();
            [colour.red(), colour.green(), colour.blue(), colour.alpha()]
        })
        .collect();
    Some(Preview::Picture(Picture {
        width: across,
        height: down,
        rgba,
        original: Some((width.round() as u32, height.round() as u32)),
    }))
}

/// Refuses pictures that would need an unreasonable amount of memory.
fn decode_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(768 * 1024 * 1024);
    limits
}

fn shrink(decoded: image::DynamicImage, original: Option<(u32, u32)>, limits: &Limits) -> Picture {
    let side = limits.picture_side;
    let fitted = if decoded.width() > side || decoded.height() > side {
        decoded.resize(side, side, image::imageops::FilterType::Triangle)
    } else {
        decoded
    };
    let rgba = fitted.to_rgba8();
    Picture {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
        original,
    }
}

/// Decodes a picture that an outside program wrote to its output.
fn picture_from(output: Result<Vec<u8>, ToolError>, tool: &str, limits: &Limits) -> Preview {
    let bytes = match output {
        Ok(bytes) => bytes,
        Err(error) => return Preview::Nothing(error.describe(tool)),
    };
    let mut reader = image::ImageReader::new(io::Cursor::new(bytes));
    reader.limits(decode_limits());
    match reader.with_guessed_format().map(|reader| reader.decode()) {
        Ok(Ok(decoded)) => Preview::Picture(shrink(decoded, None, limits)),
        _ => Preview::Nothing(format!("{tool} gave no picture")),
    }
}

/// The first page, drawn by poppler's `pdftoppm`.
fn pdf(path: &Path, limits: &Limits) -> Preview {
    let mut command = Command::new("pdftoppm");
    command
        .args(["-png", "-singlefile", "-f", "1", "-l", "1", "-scale-to"])
        .arg(limits.picture_side.to_string())
        .arg(path);
    picture_from(run(command, limits.tool_timeout), "pdftoppm", limits)
}

/// A frame from a little way in, picked by `ffmpegthumbnailer`.
fn video(path: &Path, limits: &Limits) -> Preview {
    let mut command = Command::new("ffmpegthumbnailer");
    command
        .arg("-i")
        .arg(path)
        .args(["-o", "/dev/stdout", "-c", "png", "-s"])
        .arg(limits.picture_side.to_string());
    picture_from(
        run(command, limits.tool_timeout),
        "ffmpegthumbnailer",
        limits,
    )
}

/// The paths inside, listed by libarchive's `bsdtar`.
fn archive(path: &Path, limits: &Limits) -> Preview {
    let mut command = Command::new("bsdtar");
    command.arg("-tf").arg(path);
    match run(command, limits.tool_timeout) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            let mut all = text.lines();
            let paths: Vec<String> = all
                .by_ref()
                .take(limits.names)
                .map(|line| line.chars().take(limits.line_chars).collect())
                .collect();
            if paths.is_empty() {
                Preview::Nothing("Empty archive".into())
            } else {
                Preview::Archive {
                    paths,
                    truncated: all.next().is_some(),
                }
            }
        }
        Err(ToolError::Failed) => Preview::Nothing("Could not read the archive".into()),
        Err(error) => Preview::Nothing(error.describe("bsdtar")),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ToolError {
    Missing,
    TimedOut,
    Failed,
}

impl ToolError {
    fn describe(&self, tool: &str) -> String {
        match self {
            ToolError::Missing => format!("Install {tool} to preview this kind of file"),
            ToolError::TimedOut => format!("{tool} took too long"),
            ToolError::Failed => format!("{tool} could not read the file"),
        }
    }
}

/// The most an outside program's output may come to.
const MAX_TOOL_OUTPUT: u64 = 64 * 1024 * 1024;

/// Runs a program and returns what it wrote to its output. The program gets
/// no input and its error messages are dropped. It is killed when it takes
/// longer than `timeout`.
fn run(mut command: Command, timeout: Duration) -> Result<Vec<u8>, ToolError> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => ToolError::Missing,
            _ => ToolError::Failed,
        })?;

    // Read on another thread, so a full pipe cannot stall the program while
    // this one waits for it.
    let output = child.stdout.take().expect("stdout is piped");
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = output.take(MAX_TOOL_OUTPUT).read_to_end(&mut bytes);
        bytes
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(ToolError::TimedOut);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break Err(ToolError::Failed),
        }
    };
    let bytes = reader.join().unwrap_or_default();

    match status {
        Ok(status) if status.success() => Ok(bytes),
        Ok(_) => Err(ToolError::Failed),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(path: &Path) -> Preview {
        load(path, &ListOptions::default(), &Limits::default())
    }

    fn installed(tool: &str) -> bool {
        let found = Command::new(tool)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok();
        if !found {
            eprintln!("skipping: {tool} is not installed");
        }
        found
    }

    fn nothing(preview: Preview) -> String {
        match preview {
            Preview::Nothing(reason) => reason,
            other => panic!("expected nothing, got {other:?}"),
        }
    }

    #[test]
    fn a_folder_previews_as_its_names() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("a.txt"), "a").unwrap();
        fs::write(dir.path().join(".hidden"), "").unwrap();

        let Preview::Directory { names, total } = preview(dir.path()) else {
            panic!("expected a directory");
        };
        let shown: Vec<&str> = names.iter().map(|name| name.name.as_str()).collect();
        assert_eq!(shown, ["sub", "a.txt"]);
        assert_eq!(total, 2);

        let limits = Limits {
            names: 1,
            ..Limits::default()
        };
        let Preview::Directory { names, total } =
            load(dir.path(), &ListOptions::default(), &limits)
        else {
            panic!("expected a directory");
        };
        assert_eq!((names.len(), total), (1, 2));
    }

    #[test]
    fn text_is_cleaned_and_cut_to_the_limits() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes");
        fs::write(&file, "one\r\n\ttwo\x1b[0m\nthree\n").unwrap();
        assert_eq!(
            preview(&file),
            Preview::Text {
                lines: vec!["one".into(), "    two[0m".into(), "three".into()],
                truncated: false
            }
        );

        let limits = Limits {
            text_lines: 2,
            line_chars: 3,
            ..Limits::default()
        };
        fs::write(&file, "abcdef\nghi\njkl\n").unwrap();
        assert_eq!(
            load(&file, &ListOptions::default(), &limits),
            Preview::Text {
                lines: vec!["abc".into(), "ghi".into()],
                truncated: true
            }
        );

        let limits = Limits {
            text_bytes: 4,
            ..Limits::default()
        };
        let Preview::Text { lines, truncated } = load(&file, &ListOptions::default(), &limits)
        else {
            panic!("expected text");
        };
        assert_eq!(lines, ["abcd"]);
        assert!(truncated, "the file is longer than was read");
    }

    #[test]
    fn text_that_is_not_utf8_still_shows() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("latin1.txt");
        fs::write(&file, b"caf\xe9\n").unwrap();
        let Preview::Text { lines, .. } = preview(&file) else {
            panic!("expected text");
        };
        assert_eq!(lines, ["caf\u{fffd}"]);
    }

    #[test]
    fn things_with_nothing_to_show_say_why() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("empty"), "").unwrap();
        fs::write(dir.path().join("blob"), [0u8, 159, 146, 150, 0, 1]).unwrap();
        std::os::unix::fs::symlink("gone", dir.path().join("dangling")).unwrap();
        fs::write(dir.path().join("fake.png"), "not a picture").unwrap();

        assert_eq!(nothing(preview(&dir.path().join("empty"))), "Empty file");
        assert_eq!(nothing(preview(&dir.path().join("blob"))), "Binary file");
        assert!(nothing(preview(&dir.path().join("dangling"))).starts_with("Nothing there"));
        assert!(nothing(preview(&dir.path().join("fake.png"))).starts_with("Could not read"));
    }

    #[test]
    fn a_pipe_is_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let pipe = dir.path().join("pipe");
        let made = Command::new("mkfifo").arg(&pipe).status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("skipping: mkfifo is not available");
            return;
        }
        // Opening a pipe with no writer would block for ever.
        assert_eq!(nothing(preview(&pipe)), "Not a regular file");
    }

    fn save_picture(path: &Path, width: u32, height: u32) {
        let picture = image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255])
        });
        picture.save(path).unwrap();
    }

    #[test]
    fn pictures_are_decoded_and_shrunk_to_fit() {
        let dir = tempfile::tempdir().unwrap();
        let small = dir.path().join("small.png");
        save_picture(&small, 40, 20);
        let Preview::Picture(picture) = preview(&small) else {
            panic!("expected a picture");
        };
        assert_eq!((picture.width, picture.height), (40, 20));
        assert_eq!(picture.rgba.len(), 40 * 20 * 4);
        assert_eq!(picture.original, Some((40, 20)));
        assert_eq!(&picture.rgba[..4], [0, 0, 128, 255]);

        let wide = dir.path().join("wide.jpg");
        image::DynamicImage::ImageRgba8(image::RgbaImage::new(3000, 1500))
            .to_rgb8()
            .save(&wide)
            .unwrap();
        let Preview::Picture(picture) = preview(&wide) else {
            panic!("expected a picture");
        };
        assert_eq!((picture.width, picture.height), (1024, 512));
        assert_eq!(picture.original, Some((3000, 1500)));
    }

    #[test]
    fn drawings_are_drawn_and_what_cannot_be_is_shown_as_text() {
        let dir = tempfile::tempdir().unwrap();
        // Red on the left, half-solid blue on the right, nothing below.
        let drawn = dir.path().join("drawn.svg");
        fs::write(
            &drawn,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20">
                <rect width="20" height="10" fill="#ff0000"/>
                <rect x="20" width="20" height="10" fill="#0000ff" fill-opacity="0.5"/>
            </svg>"##,
        )
        .unwrap();
        let Preview::Picture(picture) = preview(&drawn) else {
            panic!("expected a picture");
        };
        // Shapes, so drawn to fill the square and not left small.
        assert_eq!((picture.width, picture.height), (1024, 512));
        assert_eq!(picture.original, Some((40, 20)));
        let at = |x: usize, y: usize| {
            let start = (y * 1024 + x) * 4;
            picture.rgba[start..start + 4].to_vec()
        };
        assert_eq!(at(100, 100), [255, 0, 0, 255]);
        // Colour is kept apart from how solid it is, as in other pictures.
        let blue = at(900, 100);
        assert_eq!((blue[0], blue[1], blue[2]), (0, 0, 255));
        assert!((126..=129).contains(&blue[3]), "{blue:?}");
        assert_eq!(at(500, 400), [0, 0, 0, 0]);

        // A file the drawing names is not read: looking at one file opens
        // that file alone.
        save_picture(&dir.path().join("other.png"), 8, 8);
        let naming = dir.path().join("naming.svg");
        fs::write(
            &naming,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">
                <image href="other.png" width="8" height="8"/>
            </svg>"##,
        )
        .unwrap();
        let Preview::Picture(picture) = preview(&naming) else {
            panic!("expected a picture");
        };
        assert!(picture.rgba.iter().all(|byte| *byte == 0), "nothing drawn");

        // A compressed one is not unpacked, whatever it would unpack to.
        let packed = dir.path().join("packed.svg");
        fs::write(&packed, [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 1, 2, 3]).unwrap();
        assert!(!matches!(preview(&packed), Preview::Picture(_)));

        // Not a drawing after all: the text it is.
        let broken = dir.path().join("broken.svg");
        fs::write(&broken, "<svg this is not\nfinished").unwrap();
        let Preview::Text { lines, .. } = preview(&broken) else {
            panic!("expected text");
        };
        assert_eq!(lines, ["<svg this is not", "finished"]);
    }

    #[test]
    fn a_picture_without_a_telling_name_is_recognised() {
        let dir = tempfile::tempdir().unwrap();
        save_picture(&dir.path().join("p.png"), 8, 8);
        let unnamed = dir.path().join("mystery");
        fs::rename(dir.path().join("p.png"), &unnamed).unwrap();
        assert!(matches!(preview(&unnamed), Preview::Picture(_)));
    }

    #[test]
    fn archives_list_their_contents() {
        if !installed("bsdtar") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("docs")).unwrap();
        fs::write(dir.path().join("docs/a.txt"), "a").unwrap();
        fs::write(dir.path().join("docs/b.txt"), "b").unwrap();
        let tarball = dir.path().join("docs.tar.gz");
        let made = Command::new("bsdtar")
            .arg("-czf")
            .arg(&tarball)
            .arg("-C")
            .arg(dir.path())
            .arg("docs")
            .status()
            .unwrap();
        assert!(made.success());

        let Preview::Archive {
            mut paths,
            truncated,
        } = preview(&tarball)
        else {
            panic!("expected an archive");
        };
        paths.sort();
        assert_eq!(paths, ["docs/", "docs/a.txt", "docs/b.txt"]);
        assert!(!truncated);

        let broken = dir.path().join("broken.zip");
        fs::write(&broken, "not an archive").unwrap();
        assert_eq!(nothing(preview(&broken)), "Could not read the archive");
    }

    /// A one-page PDF, small enough to write by hand.
    const TINY_PDF: &str = "%PDF-1.1\n\
        1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
        2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
        3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj\n\
        trailer<</Root 1 0 R>>\n%%EOF\n";

    #[test]
    fn a_pdf_previews_as_its_first_page() {
        if !installed("pdftoppm") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("page.pdf");
        fs::write(&file, TINY_PDF).unwrap();

        let Preview::Picture(picture) = preview(&file) else {
            panic!("expected a picture, got {:?}", preview(&file));
        };
        assert_eq!((picture.width, picture.height), (1024, 512));
        assert_eq!(picture.original, None, "a thumbnail, not the file itself");

        fs::write(&file, "not a pdf").unwrap();
        assert_eq!(nothing(preview(&file)), "pdftoppm could not read the file");
    }

    #[test]
    fn a_video_previews_as_a_frame() {
        if !installed("ffmpegthumbnailer") || !installed("ffmpeg") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("clip.mkv");
        let made = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg("testsrc=duration=1:size=320x180:rate=10")
            .arg(&file)
            .status()
            .unwrap();
        assert!(made.success());

        let Preview::Picture(picture) = preview(&file) else {
            panic!("expected a picture, got {:?}", preview(&file));
        };
        assert!(picture.width >= 320 && picture.height >= 180);
        assert_eq!(
            picture.rgba.len() as u32,
            picture.width * picture.height * 4
        );
    }

    #[test]
    fn missing_and_slow_tools_are_reported() {
        let missing = Command::new("dhd-no-such-tool");
        assert_eq!(
            run(missing, Duration::from_secs(1)),
            Err(ToolError::Missing)
        );
        assert_eq!(
            ToolError::Missing.describe("pdftoppm"),
            "Install pdftoppm to preview this kind of file"
        );

        let mut slow = Command::new("sleep");
        slow.arg("30");
        let started = Instant::now();
        assert_eq!(
            run(slow, Duration::from_millis(50)),
            Err(ToolError::TimedOut)
        );
        assert!(started.elapsed() < Duration::from_secs(5), "it was killed");

        let mut fails = Command::new("false");
        fails.arg("x");
        assert_eq!(run(fails, Duration::from_secs(1)), Err(ToolError::Failed));
    }

    #[test]
    fn kinds_come_from_the_name() {
        for (name, kind) in [
            ("Photo.JPG", Kind::Picture),
            ("paper.pdf", Kind::Pdf),
            ("gate-footage.mkv", Kind::Video),
            ("backup.tar.zst", Kind::Archive),
            ("bundle.zip", Kind::Archive),
            ("main.ts", Kind::Unknown),
            ("README", Kind::Unknown),
            (".zip", Kind::Archive),
        ] {
            assert_eq!(kind_of(Path::new(name)), kind, "{name}");
        }
    }

    #[test]
    fn a_pipe_named_as_a_picture_has_no_thumbnail_and_is_not_waited_on() {
        use rustix::fs::{CWD, FileType, Mode, mknodat};

        let dir = tempfile::tempdir().unwrap();
        let pipe = dir.path().join("picture.png");
        mknodat(CWD, &pipe, FileType::Fifo, Mode::from_raw_mode(0o600), 0).unwrap();

        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tell.send(thumbnail(&pipe, 64).is_none());
        });
        let none = told
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("it waited on the pipe");
        assert!(none);
    }
}
