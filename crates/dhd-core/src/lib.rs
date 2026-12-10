//! UI-free core of DHD: the file model and file operations.
//!
//! Nothing in this crate depends on a UI toolkit, so the file manager window
//! and the later picker mode can share it.

pub mod apps;
pub mod archive;
pub mod bulk;
pub mod checksum;
pub mod compare;
pub mod devices;
pub mod elevated;
pub mod entry;
pub mod error;
pub mod fonts;
pub mod frecency;
pub mod fuzzy;
pub mod glob;
pub mod goto;
pub mod grep;
pub mod highlight;
pub mod icontheme;
pub mod inside;
pub mod listing;
pub mod ops;
pub mod places;
pub mod portable;
pub mod preview;
pub mod props;
pub mod remote;
pub mod run;
pub mod search;
pub mod sizes;
pub mod space;
pub mod thumbs;
pub mod undo;
pub mod walk;

pub use entry::Entry;
pub use error::{Error, Result};
pub use listing::{ListOptions, Name, SortKey, list_dir, list_names};
pub use ops::{Control, Report};
pub use places::{Place, default_places};
