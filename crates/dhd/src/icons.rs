//! The small pictures in the header, the sidebar and the file list.
//!
//! Each is a 16 by 16 line drawing kept here as SVG and tinted where it is
//! used, so they take on the theme's colours.
//!
//! Any of them can be replaced: an `icons` folder beside the config file
//! may hold `<name>.svg` files, named as [`Icon::name`] gives them. They are
//! tinted like the built-in ones, so draw them in one colour. Read once,
//! when DHD starts.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use dhd_core::apps::MimeDb;
use dhd_core::icontheme::{self, IconTheme};
use iced::widget::{image, svg};

/// An icon from the desktop's theme, ready to draw: in its own colours,
/// not the theme's.
#[derive(Debug, Clone)]
pub enum Shown {
    Drawing(svg::Handle),
    Picture(image::Handle),
}

/// The icons of one of the desktop's icon themes, for files, folders and
/// places. Each is looked for when first wanted and kept.
pub struct Desktop {
    /// The theme's name, as its folder has it.
    pub name: String,
    theme: IconTheme,
    kinds: MimeDb,
    found: Mutex<HashMap<String, Option<Shown>>>,
}

impl Desktop {
    /// `setting` is `desktop`, for the theme the desktop is set to, or the
    /// name of a theme. The complaint says what was asked for and is not
    /// there.
    pub fn load(
        setting: &str,
        icons: &icontheme::Sources,
        apps: &dhd_core::apps::Sources,
    ) -> Result<Self, String> {
        let wanted: Vec<String> = if setting == "desktop" {
            // What the desktop says, else the usual themes of the two
            // desktops DHD is for.
            icontheme::desktop_theme(icons)
                .into_iter()
                .chain(["breeze".to_string(), "Adwaita".to_string()])
                .collect()
        } else {
            vec![setting.to_string()]
        };
        for name in wanted {
            if let Some(theme) = IconTheme::load(&name, icons) {
                return Ok(Self {
                    name,
                    theme,
                    kinds: MimeDb::load(apps),
                    found: Mutex::new(HashMap::new()),
                });
            }
        }
        Err(if setting == "desktop" {
            "No icon theme was found for the desktop; using DHD's own icons".to_string()
        } else {
            format!("There is no icon theme called {setting:?}; using DHD's own icons")
        })
    }

    fn get(&self, names: &[&str], size: u32, context: &str) -> Option<Shown> {
        let key = format!("{context}/{size}/{}", names.first()?);
        let mut found = self.found.lock().ok()?;
        if let Some(known) = found.get(&key) {
            return known.clone();
        }
        let shown = self.theme.find(names, size, Some(context)).map(|path| {
            if path.extension().is_some_and(|ending| ending == "svg") {
                Shown::Drawing(svg::Handle::from_path(path))
            } else {
                Shown::Picture(image::Handle::from_path(path))
            }
        });
        found.insert(key, shown.clone());
        shown
    }

    /// The icon for a folder.
    pub fn folder(&self, size: u32) -> Option<Shown> {
        self.get(&["folder"], size, "places")
    }

    /// The icon for a file, going by the kind of file its name says it is.
    pub fn file(&self, name: &str, size: u32) -> Option<Shown> {
        let names = self.kinds.icon_names(self.kinds.kind_of(name));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        self.get(&names, size, "mimetypes")
    }

    /// The theme's own icon for what one of DHD's stands for, where that is
    /// a place or a drive.
    pub fn place(&self, icon: Icon, size: u32) -> Option<Shown> {
        let (names, context): (&[&str], &str) = match icon {
            Icon::Folder => (&["folder"], "places"),
            Icon::Home => (&["user-home", "folder-home"], "places"),
            Icon::Desktop => (&["user-desktop", "folder-desktop"], "places"),
            Icon::Documents => (&["folder-documents"], "places"),
            Icon::Downloads => (&["folder-download", "folder-downloads"], "places"),
            Icon::Music => (&["folder-music"], "places"),
            Icon::Pictures => (&["folder-pictures", "folder-images"], "places"),
            Icon::Videos => (&["folder-videos", "folder-video"], "places"),
            Icon::Network => (
                &["folder-remote", "folder-network", "network-workgroup"],
                "places",
            ),
            Icon::Drive => (&["drive-harddisk", "drive-removable-media"], "devices"),
            Icon::Phone => (&["smartphone", "phone", "multimedia-player"], "devices"),
            Icon::Trash => (&["user-trash"], "places"),
            Icon::Recent => (&["document-open-recent", "folder-recent"], "actions"),
            _ => return None,
        };
        self.get(names, size, context)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Folder,
    File,
    Image,
    Audio,
    Video,
    Archive,
    Code,
    Text,
    Check,
    Home,
    Desktop,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Drive,
    Phone,
    Network,
    Trash,
    Recent,
    Eject,
    Back,
    Forward,
    Up,
    Minimize,
    Maximize,
    Close,
}

const ALL: [Icon; 28] = [
    Icon::Folder,
    Icon::File,
    Icon::Image,
    Icon::Audio,
    Icon::Video,
    Icon::Archive,
    Icon::Code,
    Icon::Text,
    Icon::Check,
    Icon::Home,
    Icon::Desktop,
    Icon::Documents,
    Icon::Downloads,
    Icon::Music,
    Icon::Pictures,
    Icon::Videos,
    Icon::Drive,
    Icon::Phone,
    Icon::Network,
    Icon::Trash,
    Icon::Recent,
    Icon::Eject,
    Icon::Back,
    Icon::Forward,
    Icon::Up,
    Icon::Minimize,
    Icon::Maximize,
    Icon::Close,
];

/// Where replacement icons are looked for. Set once, before any is drawn.
static OVERRIDES: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Names the folder that may hold replacement icons. Only the first call
/// counts.
pub fn look_in(folder: Option<PathBuf>) {
    let _ = OVERRIDES.set(folder);
}

/// A replacement for an icon, if the folder has a readable one.
fn replacement(folder: &Path, icon: Icon) -> Option<Vec<u8>> {
    let bytes = std::fs::read(folder.join(format!("{}.svg", icon.name()))).ok()?;
    // Anything that is not an SVG at all would draw as nothing.
    std::str::from_utf8(&bytes)
        .is_ok_and(|text| text.contains("<svg"))
        .then_some(bytes)
}

impl Icon {
    /// The name a replacement file goes by, without its `.svg`.
    pub fn name(self) -> &'static str {
        match self {
            Icon::Folder => "folder",
            Icon::File => "file",
            Icon::Image => "image",
            Icon::Audio => "audio",
            Icon::Video => "video",
            Icon::Archive => "archive",
            Icon::Code => "code",
            Icon::Text => "text",
            Icon::Check => "check",
            Icon::Home => "home",
            Icon::Desktop => "desktop",
            Icon::Documents => "documents",
            Icon::Downloads => "downloads",
            Icon::Music => "music",
            Icon::Pictures => "pictures",
            Icon::Videos => "videos",
            Icon::Drive => "drive",
            Icon::Phone => "phone",
            Icon::Network => "network",
            Icon::Trash => "trash",
            Icon::Recent => "recent",
            Icon::Eject => "eject",
            Icon::Back => "back",
            Icon::Forward => "forward",
            Icon::Up => "up",
            Icon::Minimize => "minimize",
            Icon::Maximize => "maximize",
            Icon::Close => "close",
        }
    }

    /// The icon for a file, going by the ending of its name.
    pub fn for_file(name: &str) -> Icon {
        let lower = name.to_lowercase();
        let ending = lower.rsplit_once('.').map_or("", |(_, ending)| ending);
        match ending {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "tiff" | "tif" | "avif"
            | "heic" | "ico" | "xcf" | "kra" | "psd" | "raw" | "cr2" | "nef" | "arw" | "dng" => {
                Icon::Image
            }
            "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" | "aac" | "wma" | "aiff" | "mid"
            | "midi" => Icon::Audio,
            "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "wmv" | "flv" | "mpg" | "mpeg"
            | "ogv" => Icon::Video,
            "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "lz4" | "iso"
            | "deb" | "rpm" | "jar" | "cab" | "appimage" => Icon::Archive,
            "rs" | "py" | "js" | "jsx" | "ts" | "tsx" | "c" | "h" | "cpp" | "hpp" | "cc" | "go"
            | "java" | "kt" | "swift" | "rb" | "php" | "lua" | "sh" | "bash" | "zsh" | "fish"
            | "html" | "css" | "scss" | "json" | "toml" | "yaml" | "yml" | "xml" | "sql"
            | "nix" | "zig" | "hs" | "ml" | "ex" | "exs" | "cs" | "vue" | "svelte" | "dart"
            | "el" | "vim" | "kdl" | "ron" | "ini" | "conf" | "cfg" => Icon::Code,
            "txt" | "md" | "markdown" | "rst" | "org" | "pdf" | "doc" | "docx" | "odt" | "rtf"
            | "tex" | "epub" | "log" | "csv" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "odp" => {
                Icon::Text
            }
            _ => match lower.as_str() {
                "makefile" | "dockerfile" | "justfile" | "cmakelists.txt" | "pkgbuild" => {
                    Icon::Code
                }
                "readme" | "license" | "licence" | "copying" | "authors" | "changelog" => {
                    Icon::Text
                }
                _ => Icon::File,
            },
        }
    }

    /// What is drawn, inside the `<svg>` element.
    fn drawing(self) -> &'static str {
        match self {
            // The one solid shape: folders should stand out in a list.
            Icon::Folder => {
                r##"<path fill="#000" stroke="none" d="M1.5 4.1c0-.9.7-1.6 1.6-1.6h2.6c.4 0 .8.2 1.1.5l1 1.1h5.1c.9 0 1.6.7 1.6 1.6v6.2c0 .9-.7 1.6-1.6 1.6H3.100c-.9 0-1.6-.7-1.6-1.6z"/>"##
            }
            Icon::File => {
                r#"<path d="M4.4 1.9h4.3l3.4 3.4v7.800c0 .6-.4 1-1 1H4.4c-.6 0-1-.4-1-1V2.9c0-.6.4-1 1-1z"/><path d="M8.6 2v3.400h3.400"/>"#
            }
            Icon::Image => {
                r#"<rect x="1.900" y="2.900" width="12.200" height="10.200" rx="1.500"/><circle cx="5.600" cy="6.300" r="1"/><path d="M2.400 11.600 6.400 8.500l2.600 2.100 2-1.500 2.600 2.500"/>"#
            }
            Icon::Audio => {
                r#"<path d="M6 11.900V3.600l6.600-1.300v8.200"/><circle cx="4.400" cy="11.900" r="1.600"/><circle cx="11" cy="10.500" r="1.600"/>"#
            }
            Icon::Video => {
                r#"<rect x="1.900" y="3.400" width="12.200" height="9.200" rx="1.500"/><path d="M6.700 6v4l3.500-2z"/>"#
            }
            Icon::Archive => {
                r#"<rect x="1.900" y="2.600" width="12.200" height="3.400" rx="1"/><path d="M3 6v6.400c0 .6.400 1 1 1h8c.6 0 1-.4 1-1V6"/><path d="M6.300 8.700h3.400"/>"#
            }
            Icon::Code => {
                r#"<path d="M5.400 4.700 2.200 8l3.200 3.300M10.600 4.700 13.800 8l-3.200 3.300M9 3.400 7 12.600"/>"#
            }
            Icon::Text => {
                r#"<path d="M4.400 1.900h4.300l3.400 3.400v7.800c0 .6-.4 1-1 1H4.400c-.6 0-1-.4-1-1V2.900c0-.6.4-1 1-1z"/><path d="M5.700 8h4.600M5.700 10.600h4.600"/>"#
            }
            Icon::Check => {
                r#"<path stroke-width="1.8" d="M3.300 8.400 6.500 11.500 12.700 4.700"/>"#
            }
            Icon::Home => {
                r#"<path d="M2 7.600 8 2.300l6 5.300"/><path d="M3.700 6.500v6.800h8.600V6.500"/><path d="M6.700 13.300V9.700h2.600v3.600"/>"#
            }
            Icon::Desktop => {
                r#"<rect x="1.900" y="2.900" width="12.200" height="8.200" rx="1.300"/><path d="M5.800 13.600h4.400M8 11.100v2.500"/>"#
            }
            Icon::Documents => {
                r#"<path d="M4.4 1.9h4.3l3.400 3.400v7.800c0 .6-.4 1-1 1H4.400c-.6 0-1-.4-1-1V2.900c0-.6.4-1 1-1z"/><path d="M5.700 8h4.600M5.700 10.600h4.600"/>"#
            }
            Icon::Downloads => {
                r#"<path d="M8 2.400v7.700M4.700 7 8 10.300 11.300 7M3 13.400h10"/>"#
            }
            Icon::Music => {
                r#"<path d="M6 11.900V3.600l6.600-1.300v8.200"/><circle cx="4.400" cy="11.900" r="1.600"/><circle cx="11" cy="10.500" r="1.600"/>"#
            }
            Icon::Pictures => {
                r#"<rect x="1.900" y="2.900" width="12.200" height="10.200" rx="1.500"/><circle cx="5.600" cy="6.300" r="1"/><path d="M2.400 11.600 6.400 8.500l2.600 2.100 2-1.500 2.600 2.500"/>"#
            }
            Icon::Videos => {
                r#"<rect x="1.900" y="3.400" width="12.200" height="9.200" rx="1.500"/><path d="M6.700 6v4l3.500-2z"/>"#
            }
            Icon::Drive => {
                r#"<rect x="1.700" y="4.700" width="12.600" height="6.600" rx="1.600"/><path stroke-width="1.800" d="M11.300 8h.1"/>"#
            }
            Icon::Phone => {
                r#"<rect x="4.200" y="1.700" width="7.600" height="12.600" rx="1.600"/><path stroke-width="1.800" d="M8 11.700h.1"/>"#
            }
            Icon::Network => {
                r#"<circle cx="8" cy="8" r="6.200"/><path d="M1.800 8h12.400M8 1.800C5.800 4 5.800 12 8 14.200M8 1.800c2.200 2.200 2.200 10.200 0 12.400"/>"#
            }
            Icon::Trash => {
                r#"<path d="M2.700 4.300h10.600M6.200 4.300V2.700h3.600v1.600M4 4.300l.6 8.300c0 .6.500 1 1 1h4.800c.6 0 1-.4 1-1l.6-8.300"/><path d="M6.700 6.900v3.900M9.300 6.900v3.900"/>"#
            }
            Icon::Recent => {
                r#"<circle cx="8" cy="8" r="6.200"/><path d="M8 4.400V8l2.500 1.600"/>"#
            }
            Icon::Eject => {
                r#"<path d="M8 3.300 12.800 9.400H3.200z"/><path d="M3.300 12.600h9.400"/>"#
            }
            Icon::Back => r#"<path d="M9.800 3.400 5.200 8l4.600 4.600"/>"#,
            Icon::Forward => r#"<path d="M6.200 3.400 10.800 8l-4.600 4.600"/>"#,
            Icon::Up => r#"<path d="M3.400 9.800 8 5.200l4.600 4.600"/>"#,
            Icon::Minimize => r#"<path d="M3.700 8h8.600"/>"#,
            Icon::Maximize => {
                r#"<rect x="3.700" y="3.700" width="8.600" height="8.600" rx="1.200"/>"#
            }
            Icon::Close => r#"<path d="M4.200 4.200l7.600 7.600M11.800 4.200l-7.600 7.600"/>"#,
        }
    }

    fn source(self) -> String {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.300" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
            self.drawing()
        )
    }

    /// The drawing, made once: reusing the handle lets the renderer keep
    /// what it has already drawn.
    pub fn handle(self) -> svg::Handle {
        static HANDLES: OnceLock<Vec<(Icon, svg::Handle)>> = OnceLock::new();
        let handles = HANDLES.get_or_init(|| {
            let folder = OVERRIDES.get().cloned().flatten();
            ALL.iter()
                .map(|icon| {
                    let bytes = folder
                        .as_deref()
                        .and_then(|folder| replacement(folder, *icon))
                        .unwrap_or_else(|| icon.source().into_bytes());
                    (*icon, svg::Handle::from_memory(bytes))
                })
                .collect()
        });
        handles
            .iter()
            .find(|(icon, _)| *icon == self)
            .map(|(_, handle)| handle.clone())
            .expect("every icon is listed")
    }

    /// The icon for one of the sidebar's places, by its name.
    pub fn for_place(name: &str) -> Icon {
        match name.to_lowercase().as_str() {
            "home" => Icon::Home,
            "desktop" => Icon::Desktop,
            "documents" => Icon::Documents,
            "downloads" => Icon::Downloads,
            "music" => Icon::Music,
            "pictures" => Icon::Pictures,
            "videos" => Icon::Videos,
            "root" => Icon::Drive,
            "trash" => Icon::Trash,
            "recent" => Icon::Recent,
            _ => Icon::Folder,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_a_drawing() {
        for icon in ALL {
            let source = icon.source();
            assert!(source.starts_with("<svg ") && source.ends_with("</svg>"));
            assert!(
                source.contains("<path") || source.contains("<rect"),
                "{icon:?}"
            );
            // Handles are shared, not made anew.
            assert_eq!(icon.handle().id(), icon.handle().id());
        }
        assert_eq!(Icon::for_place("Downloads"), Icon::Downloads);
        assert_eq!(Icon::for_place("Projects"), Icon::Folder);
        // Names are what replacement files go by, so no two may share one.
        let mut names: Vec<&str> = ALL.iter().map(|icon| icon.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ALL.len());
    }

    #[test]
    fn files_get_an_icon_by_their_ending() {
        for (name, icon) in [
            ("Holiday.JPG", Icon::Image),
            ("song.flac", Icon::Audio),
            ("clip.mkv", Icon::Video),
            ("backup.tar.gz", Icon::Archive),
            ("main.rs", Icon::Code),
            ("app.ts", Icon::Code),
            ("Makefile", Icon::Code),
            ("notes.md", Icon::Text),
            ("README", Icon::Text),
            ("mystery", Icon::File),
            (".bashrc", Icon::File),
            ("data.bin", Icon::File),
        ] {
            assert_eq!(Icon::for_file(name), icon, "{name}");
        }
    }

    #[test]
    fn an_icon_can_be_replaced_by_a_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(replacement(dir.path(), Icon::Folder), None);
        let own = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\"/>";
        std::fs::write(dir.path().join("folder.svg"), own).unwrap();
        std::fs::write(dir.path().join("file.svg"), "not a drawing").unwrap();
        assert_eq!(replacement(dir.path(), Icon::Folder), Some(own.into()));
        assert_eq!(replacement(dir.path(), Icon::File), None);
    }
}
