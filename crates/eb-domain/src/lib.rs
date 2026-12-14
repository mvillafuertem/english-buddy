//! Domain model shared by every English Buddy crate.
//!
//! Nothing here performs I/O. Types are serialisable because they also form
//! the RPC contract (`shared/contracts/RPC.md`).

pub mod feedback;
pub mod language;
pub mod learning;
pub mod profile;

pub use feedback::*;
pub use language::{LanguageTag, LanguageTagError, tag};
pub use learning::*;
pub use profile::*;
