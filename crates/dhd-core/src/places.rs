use std::path::PathBuf;

/// A named location shown in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    pub path: PathBuf,
}

/// Home, the XDG user directories that exist, and the filesystem root.
pub fn default_places() -> Vec<Place> {
    let candidates = [
        ("Home", dirs::home_dir()),
        ("Desktop", dirs::desktop_dir()),
        ("Documents", dirs::document_dir()),
        ("Downloads", dirs::download_dir()),
        ("Music", dirs::audio_dir()),
        ("Pictures", dirs::picture_dir()),
        ("Videos", dirs::video_dir()),
        ("Root", Some(PathBuf::from("/"))),
    ];

    let mut places: Vec<Place> = Vec::new();
    for (name, path) in candidates {
        let Some(path) = path else { continue };
        if path.is_dir() && !places.iter().any(|p| p.path == path) {
            places.push(Place {
                name: name.to_string(),
                path,
            });
        }
    }
    places
}
