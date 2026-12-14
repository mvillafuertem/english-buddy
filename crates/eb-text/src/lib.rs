//! Local, deterministic text processing for English Buddy. No I/O, no
//! network: every function is pure.
//!
//! - [`protect`]: mask code, URLs, identifiers and glossary terms before a
//!   model sees the text, and restore them byte for byte (ADR-0002 §1).
//! - [`detect`]: offline language detection.
//! - [`diff`]: word-level diff between the original and the rewrite.
//! - [`variants`]: British/American English spelling checks.
//! - [`sentence`]: the sentence around a mistake, for offline exercises.

pub mod detect;
pub mod diff;
pub mod protect;
mod script;
pub mod sentence;
pub mod variants;

pub use detect::detect;
pub use diff::{change_count, render_inline, word_diff};
pub use protect::{
    Protected, ProtectedSpan, RestoreError, SpanKind, prose_words, protect, restore,
};
pub use variants::{variant_dictionary, variant_findings};
