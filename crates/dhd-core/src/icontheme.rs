//! Finding icons in the desktop's icon themes.
//!
//! Themes are folders laid out the freedesktop way: an `index.theme` that
//! names the theme's folders, their sizes and the themes it falls back on,
//! and in each folder one file an icon. Nothing is drawn here; an icon is
//! found as a path to an SVG or a PNG.

use std::fs;
use std::path::{Path, PathBuf};

/// Where icon themes, and the desktop's choice of one, are looked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sources {
    /// Folders that hold themes, the user's own first.
    pub icon_dirs: Vec<PathBuf>,
    /// Settings files that may name the theme, the one that wins first:
    /// KDE's `kdeglobals`, GTK's `settings.ini`.
    pub settings: Vec<PathBuf>,
}

impl Sources {
    /// This machine's, from the environment.
    pub fn system() -> Self {
        let mut icon_dirs: Vec<PathBuf> = Vec::new();
        icon_dirs.extend(dirs::data_dir().map(|dir| dir.join("icons")));
        icon_dirs.extend(dirs::home_dir().map(|dir| dir.join(".icons")));
        let shared = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|dirs| !dirs.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
        icon_dirs.extend(shared.split(':').map(|dir| Path::new(dir).join("icons")));

        let mut settings = Vec::new();
        if let Some(config) = dirs::config_dir() {
            let kde = config.join("kdeglobals");
            let gtk = [
                config.join("gtk-4.0/settings.ini"),
                config.join("gtk-3.0/settings.ini"),
            ];
            // Each desktop's own file is the one it keeps up to date.
            let on_kde = std::env::var("XDG_CURRENT_DESKTOP")
                .unwrap_or_default()
                .to_lowercase()
                .contains("kde");
            if on_kde {
                settings.push(kde);
                settings.extend(gtk);
            } else {
                settings.extend(gtk);
                settings.push(kde);
            }
        }
        Self {
            icon_dirs,
            settings,
        }
    }
}

/// The value of `key` under `[group]` in an ini-like file.
fn value<'a>(text: &'a str, group: &str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
                == Some(group);
        } else if inside
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return Some(value.trim());
        }
    }
    None
}

/// The icon theme the desktop is set to use, if any settings file says.
pub fn desktop_theme(sources: &Sources) -> Option<String> {
    sources.settings.iter().find_map(|file| {
        let text = fs::read_to_string(file).ok()?;
        let named = if file.file_name().is_some_and(|name| name == "kdeglobals") {
            value(&text, "Icons", "Theme")
        } else {
            value(&text, "Settings", "gtk-icon-theme-name")
        };
        named.filter(|name| !name.is_empty()).map(str::to_string)
    })
}

/// How a folder of icons takes to being shown at other sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Fixed,
    Scalable { min: u32, max: u32 },
    Threshold(u32),
}

/// One folder of icons in a theme.
#[derive(Debug, Clone)]
struct Folder {
    path: PathBuf,
    /// The size its icons are drawn for, in pixels on screen.
    size: u32,
    kind: Kind,
    /// What its icons are of, lower-cased: `places`, `mimetypes`.
    context: Option<String>,
}

impl Folder {
    /// How far its icons are from the size wanted; nothing when they suit.
    fn distance(&self, wanted: u32) -> u32 {
        match self.kind {
            Kind::Fixed => self.size.abs_diff(wanted),
            Kind::Scalable { min, max } => {
                if wanted < min {
                    min - wanted
                } else {
                    wanted.saturating_sub(max)
                }
            }
            Kind::Threshold(by) => {
                if wanted + by < self.size {
                    self.size - by - wanted
                } else {
                    wanted.saturating_sub(self.size + by)
                }
            }
        }
    }
}

/// An icon theme with the themes it falls back on.
#[derive(Debug, Clone, Default)]
pub struct IconTheme {
    /// The theme's folders, then each fallback's, in the order asked.
    themes: Vec<Vec<Folder>>,
}

impl IconTheme {
    /// Reads a theme by the name of its folder. Nothing when it is not
    /// installed. `hicolor`, which every theme falls back on, comes last.
    pub fn load(name: &str, sources: &Sources) -> Option<Self> {
        let mut theme = Self::default();
        let mut names = vec![name.to_string()];
        let mut next = 0;
        // A chain of fallbacks is followed as far as it goes, within reason.
        while next < names.len() && names.len() <= 16 {
            let (folders, parents) = read_theme(&names[next], sources);
            if next == 0 && folders.is_empty() {
                return None;
            }
            theme.themes.push(folders);
            for parent in parents {
                if !names.contains(&parent) && parent != "hicolor" {
                    names.push(parent);
                }
            }
            next += 1;
        }
        if name != "hicolor" {
            theme.themes.push(read_theme("hicolor", sources).0);
        }
        Some(theme)
    }

    /// The file for the first of `names` that any of the themes has, at the
    /// size nearest the one wanted. `context` narrows the search to folders
    /// of one sort (`places`, `mimetypes`, `devices`), which saves looking
    /// in the rest.
    pub fn find(&self, names: &[&str], size: u32, context: Option<&str>) -> Option<PathBuf> {
        for name in names {
            for folders in &self.themes {
                // (distance, not an SVG, the path)
                let mut best: Option<(u32, bool, PathBuf)> = None;
                for folder in folders {
                    if let (Some(wanted), Some(has)) = (context, &folder.context)
                        && wanted != has
                    {
                        continue;
                    }
                    for (ending, drawn) in [("svg", true), ("png", false)] {
                        // A drawing suits any screen; a picture needs twice
                        // the pixels to stay sharp on a dense one.
                        let wanted = if drawn { size } else { size * 2 };
                        let score = (folder.distance(wanted), !drawn);
                        if best
                            .as_ref()
                            .is_some_and(|(distance, picture, _)| (*distance, *picture) <= score)
                        {
                            continue;
                        }
                        let file = folder.path.join(format!("{name}.{ending}"));
                        if file.is_file() {
                            best = Some((score.0, score.1, file));
                        }
                    }
                }
                if let Some((_, _, file)) = best {
                    return Some(file);
                }
            }
        }
        None
    }
}

/// A theme's folders, from every place it is installed, and the names of
/// the themes it falls back on.
fn read_theme(name: &str, sources: &Sources) -> (Vec<Folder>, Vec<String>) {
    let mut folders = Vec::new();
    let mut parents: Vec<String> = Vec::new();
    let mut described = false;
    for base in &sources.icon_dirs {
        let root = base.join(name);
        // The first description found speaks for every copy of the theme.
        if described {
            continue;
        }
        let Ok(text) = fs::read_to_string(root.join("index.theme")) else {
            continue;
        };
        described = true;
        let list = |key: &str| -> Vec<String> {
            value(&text, "Icon Theme", key)
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect()
        };
        parents = list("Inherits");
        let mut listed = list("Directories");
        listed.extend(list("ScaledDirectories"));
        for sub in listed {
            let number = |key: &str| value(&text, &sub, key).and_then(|n| n.parse::<u32>().ok());
            let Some(nominal) = number("Size") else {
                continue;
            };
            let scale = number("Scale").unwrap_or(1).max(1);
            let kind = match value(&text, &sub, "Type").unwrap_or("Threshold") {
                "Fixed" => Kind::Fixed,
                "Scalable" => Kind::Scalable {
                    min: number("MinSize").unwrap_or(nominal),
                    max: number("MaxSize").unwrap_or(nominal),
                },
                _ => Kind::Threshold(number("Threshold").unwrap_or(2)),
            };
            // A folder for dense screens holds the same designs with more
            // pixels: it is told apart from the plain one by its scale.
            let context = value(&text, &sub, "Context").map(str::to_lowercase);
            for base in &sources.icon_dirs {
                let path = base.join(name).join(&sub);
                if scale == 1 && path.is_dir() {
                    folders.push(Folder {
                        path,
                        size: nominal,
                        kind,
                        context: context.clone(),
                    });
                }
            }
        }
    }
    (folders, parents)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two themes and hicolor in a folder of their own.
    fn themes() -> (tempfile::TempDir, Sources) {
        let dir = tempfile::tempdir().unwrap();
        let icons = dir.path().join("icons");
        let theme = |name: &str, index: &str, files: &[&str]| {
            let root = icons.join(name);
            fs::create_dir_all(&root).unwrap();
            fs::write(root.join("index.theme"), index).unwrap();
            for file in files {
                let path = root.join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, "").unwrap();
            }
        };
        theme(
            "Mine",
            "[Icon Theme]\nName=Mine\nInherits=Base,hicolor\n\
             Directories=places/16,places/32,places/scalable,mimetypes/22\n\
             ScaledDirectories=places/16@2x\n\n\
             [places/16]\nSize=16\nContext=Places\nType=Fixed\n\n\
             [places/16@2x]\nSize=16\nScale=2\nContext=Places\nType=Fixed\n\n\
             [places/32]\nSize=32\nContext=Places\nType=Fixed\n\n\
             [places/scalable]\nSize=64\nContext=Places\nType=Scalable\nMinSize=48\nMaxSize=256\n\n\
             [mimetypes/22]\nSize=22\nContext=MimeTypes\nType=Scalable\nMinSize=22\nMaxSize=24\n",
            &[
                "places/16/folder.svg",
                "places/16@2x/folder.svg",
                "places/32/folder.svg",
                "places/scalable/folder.svg",
                "places/32/user-home.png",
                "mimetypes/22/text-plain.svg",
            ],
        );
        theme(
            "Base",
            "[Icon Theme]\nInherits=Mine\nDirectories=mimetypes/16,places/16\n\n\
             [mimetypes/16]\nSize=16\nContext=MimeTypes\n\n[places/16]\nSize=16\nContext=Places\n",
            &[
                "mimetypes/16/text-plain.svg",
                "mimetypes/16/image-x-generic.png",
                "places/16/folder.svg",
            ],
        );
        theme(
            "hicolor",
            "[Icon Theme]\nDirectories=apps/48\n\n[apps/48]\nSize=48\n",
            &["apps/48/thing.png"],
        );
        fs::write(
            dir.path().join("kdeglobals"),
            "[General]\nTheme=wrong\n\n[Icons]\nTheme=Mine\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("settings.ini"),
            "[Settings]\ngtk-icon-theme-name=Base\n",
        )
        .unwrap();
        let sources = Sources {
            icon_dirs: vec![icons, dir.path().join("nowhere")],
            settings: vec![
                dir.path().join("missing.ini"),
                dir.path().join("kdeglobals"),
            ],
        };
        (dir, sources)
    }

    #[test]
    fn the_desktops_theme_is_read_from_its_settings() {
        let (dir, mut sources) = themes();
        assert_eq!(desktop_theme(&sources).as_deref(), Some("Mine"));
        sources.settings.insert(0, dir.path().join("settings.ini"));
        assert_eq!(desktop_theme(&sources).as_deref(), Some("Base"));
        sources.settings.clear();
        assert_eq!(desktop_theme(&sources), None);
    }

    #[test]
    fn icons_are_found_at_the_nearest_size_through_the_fallbacks() {
        let (dir, sources) = themes();
        let theme = IconTheme::load("Mine", &sources).unwrap();
        let found = |names: &[&str], size: u32, context: Option<&str>| {
            theme.find(names, size, context).map(|path| {
                path.strip_prefix(dir.path().join("icons"))
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
        };
        // The folder made for the size, or the nearest one.
        assert_eq!(
            found(&["folder"], 16, None).as_deref(),
            Some("Mine/places/16/folder.svg")
        );
        assert_eq!(
            found(&["folder"], 18, None).as_deref(),
            Some("Mine/places/16/folder.svg")
        );
        assert_eq!(
            found(&["folder"], 30, None).as_deref(),
            Some("Mine/places/32/folder.svg")
        );
        assert_eq!(
            found(&["folder"], 96, Some("places")).as_deref(),
            Some("Mine/places/scalable/folder.svg")
        );
        // A picture where there is no drawing.
        assert_eq!(
            found(&["user-home"], 16, None).as_deref(),
            Some("Mine/places/32/user-home.png")
        );
        // The theme's own before a fallback's, and a fallback's before a
        // second name.
        assert_eq!(
            found(&["text-plain"], 16, Some("mimetypes")).as_deref(),
            Some("Mine/mimetypes/22/text-plain.svg")
        );
        assert_eq!(
            found(&["image-png", "image-x-generic"], 16, Some("mimetypes")).as_deref(),
            Some("Base/mimetypes/16/image-x-generic.png")
        );
        assert_eq!(
            found(&["thing"], 16, None).as_deref(),
            Some("hicolor/apps/48/thing.png")
        );
        // Only folders of the sort asked for are looked in.
        assert_eq!(found(&["folder"], 16, Some("mimetypes")), None);
        assert_eq!(found(&["missing"], 16, None), None);

        // Themes that name each other do not go round for ever, and one
        // that is not installed is not a theme.
        assert!(IconTheme::load("Base", &sources).is_some());
        assert!(IconTheme::load("Absent", &sources).is_none());
    }
}
