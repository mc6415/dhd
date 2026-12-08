use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// One item in a directory listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    /// True for directories and for symlinks that point at a directory.
    pub is_dir: bool,
    pub is_symlink: bool,
    /// Where the symlink points, when `is_symlink` is set and it is readable.
    pub link_target: Option<PathBuf>,
    /// Size in bytes of the file itself (not of a directory's contents).
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// Unix permission bits (the low 12 bits of `st_mode`).
    pub mode: u32,
    pub hidden: bool,
}

impl Entry {
    /// Builds an entry from a path, following a symlink for size, kind and
    /// times, and falling back to the link itself when the target is missing.
    pub fn from_path(path: &Path) -> std::io::Result<Self> {
        let link_meta = fs::symlink_metadata(path)?;
        let is_symlink = link_meta.file_type().is_symlink();
        let meta = if is_symlink {
            fs::metadata(path).unwrap_or(link_meta)
        } else {
            link_meta
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());

        Ok(Self {
            hidden: name.starts_with('.'),
            name,
            is_dir: meta.is_dir(),
            is_symlink,
            link_target: is_symlink.then(|| fs::read_link(path).ok()).flatten(),
            size: meta.len(),
            modified: meta.modified().ok(),
            mode: meta.permissions().mode() & 0o7777,
            path: path.to_path_buf(),
        })
    }
}
