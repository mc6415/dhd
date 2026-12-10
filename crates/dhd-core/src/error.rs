use std::io;
use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid name {0:?}")]
    InvalidName(String),
    #[error("{} already exists", .0.display())]
    AlreadyExists(PathBuf),
    #[error("cannot put {} inside itself", .0.display())]
    IntoItself(PathBuf),
    #[error("trash: {0}")]
    Trash(String),
    /// A device: there is nothing in it to copy, and only root may make
    /// another.
    #[error("{}: a device cannot be copied", .0.display())]
    Device(PathBuf),
    /// Where it was going cannot hold such a thing, whoever asks and
    /// however often: a link or a pipe on a drive in FAT, a name with a
    /// `?` in it there. `what` says which, as in "a link".
    #[error("{}: {what} cannot be kept there", path.display())]
    Unkept { path: PathBuf, what: &'static str },
    #[error("cancelled")]
    Cancelled,
    /// An outside program failed or is missing; the text says which and why.
    #[error("{0}")]
    Tool(String),
}

impl Error {
    /// Whether this is one thing that cannot be copied or cannot be kept
    /// where it was going, by what it is: trying again, or as someone
    /// else, changes nothing, and it says nothing about what is beside it.
    pub fn is_for_good(&self) -> bool {
        matches!(self, Self::Unkept { .. } | Self::Device(_))
    }

    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
