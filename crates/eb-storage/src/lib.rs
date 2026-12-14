//! Local-first persistence for English Buddy (AT-028, AT-032).
//!
//! - [`paths`]: where data lives, and private (0700/0600) directories and files.
//! - [`profile`]: the profile file, written atomically.
//! - [`store`]: the SQLite history and learning store.
//!
//! Nothing in this crate logs, and errors never carry prompt text.

pub mod error;
pub mod paths;
pub mod profile;
pub mod store;

pub use error::StorageError;
pub use paths::{data_dir, ensure_private_dir, resolve_data_dir};
pub use profile::{PROFILE_FILE, load_profile, save_profile};
pub use store::{DB_FILE, SCHEMA_VERSION, Store, delete_all};
