//! Model providers for English Buddy: the provider abstraction, prompt
//! construction and reply parsing, and the capability matrix
//! (PROVIDER_ABSTRACTION; AT-018, AT-020, AT-029).
//!
//! The `host` provider is never run here: the adapter runs the
//! [`ModelRequest`] itself and hands the raw reply back to the parsers.

mod anthropic;
mod capabilities;
mod http;
mod mock;
mod openai;
mod prompts;
mod provider;
mod request;
#[cfg(test)]
mod testutil;

pub use anthropic::{ANTHROPIC_VERSION, AnthropicProvider};
pub use capabilities::{CapabilityRow, Quality, lookup, lookup_for, matrix, matrix_for};
pub use mock::{MOCK_REPLIES_VAR, MockProvider};
pub use openai::OpenAiCompatibleProvider;
pub use prompts::{
    ANSWER_CLOSE, ANSWER_OPEN, MAX_FINDINGS, MAX_REPLY_BYTES, ParseError, TEXT_CLOSE, TEXT_OPEN,
    TransformReply, TransformTask, assessment_request, exercise_request, parse_assessment_reply,
    parse_assessment_reply_for, parse_exercise_reply, parse_transform_reply, transform_request,
};
pub use provider::{
    CredentialSource, DEFAULT_ANTHROPIC_BASE, DEFAULT_OPENAI_BASE, KEYCHAIN_SERVICE, Provider,
    ProviderError, SystemCredentials, build, info_for,
};
pub use request::ModelRequest;
