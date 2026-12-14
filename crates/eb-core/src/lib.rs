//! English Buddy core: orchestration over the domain, text, provider,
//! learning and storage crates, plus the stdio RPC used by host adapters.

pub mod challenge;
pub mod engine;
mod localise;
pub mod queries;
pub mod render;
pub mod rpc;
pub mod settings;
pub mod transform;

pub use engine::{CoreError, CoreResult, Engine, now};
pub use transform::{Completion, Origin, Pending, Prepared};
