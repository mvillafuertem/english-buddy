//! Findings (individual corrections), detection results, diffs and the
//! outcome of a transformation. Shared by every crate and by the RPC contract.

use serde::{Deserialize, Serialize};

use crate::language::LanguageTag;

/// What kind of issue a finding describes (LEARNING_ENGINE §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingCategory {
    Grammar,
    Spelling,
    Punctuation,
    Vocabulary,
    /// Grammatical but unnatural phrasing.
    Phrasing,
    /// Formality or register mismatch for the context.
    Register,
    /// Spelling or usage from another variant (`color` in en-GB).
    Variant,
    /// The text was translated, not corrected.
    Translation,
}

impl FindingCategory {
    pub const ALL: [FindingCategory; 8] = [
        Self::Grammar,
        Self::Spelling,
        Self::Punctuation,
        Self::Vocabulary,
        Self::Phrasing,
        Self::Register,
        Self::Variant,
        Self::Translation,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grammar => "grammar",
            Self::Spelling => "spelling",
            Self::Punctuation => "punctuation",
            Self::Vocabulary => "vocabulary",
            Self::Phrasing => "phrasing",
            Self::Register => "register",
            Self::Variant => "variant",
            Self::Translation => "translation",
        }
    }
}

/// An objective error versus a stylistic preference (LEARNING_ENGINE §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Objectively incorrect.
    Error,
    /// Correct but unnatural for a fluent writer.
    Unnatural,
    /// A matter of style or register.
    Style,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub category: FindingCategory,
    pub severity: Severity,
    /// The fragment as the user wrote it.
    pub original: String,
    /// The suggested replacement.
    pub corrected: String,
    /// Why, in the user's explanation language.
    pub explanation: String,
    /// Stable concept key used to spot recurrence, lowercase kebab-case
    /// (`article-before-countable-noun`). Language-agnostic where possible.
    pub concept: String,
    /// A short extra example in the language being written.
    #[serde(default)]
    pub example: Option<String>,
    /// Where the finding came from.
    #[serde(default)]
    pub source: FindingSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingSource {
    #[default]
    Provider,
    /// Deterministic local rules (variant tables, personal dictionary).
    Local,
}

/// Result of language detection. `language` is a base tag (`en`, `ja`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Detection {
    pub language: Option<LanguageTag>,
    /// 0–1; how much the best candidate beats the runner-up.
    pub confidence: f32,
    /// True when the caller must not act on `language` alone.
    pub uncertain: bool,
    /// True when two or more languages each hold a large share of the text.
    pub mixed: bool,
    /// Top candidates with scores, best first.
    #[serde(default)]
    pub candidates: Vec<(LanguageTag, f32)>,
    /// True when local detection was uncertain and `language` is the one the
    /// model named in its reply (then `uncertain` is false). `confidence` and
    /// `candidates` stay the local detector's.
    #[serde(default)]
    pub confirmed_by_model: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", content = "text", rename_all = "snake_case")]
pub enum DiffOp {
    Equal(String),
    Delete(String),
    Insert(String),
}

/// Who processed the text and whether it left the device (AT-020).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderInfo {
    pub kind: crate::profile::ProviderKind,
    pub model: String,
    /// Human-readable destination, e.g. `api.anthropic.com (via Claude Code)`.
    pub destination: String,
    /// True when prompt text is sent off this device.
    pub remote: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Decision {
    /// The rewrite replaces the prompt.
    Rewritten,
    /// Nothing needed changing.
    Unchanged,
    /// The original is submitted; `reason` says why (shown to the user).
    OriginalKept { reason: String },
    /// No processing at all (mode off, slash command, empty, code only...).
    Skipped { reason: String },
}

/// The full result of one transformation, as the adapter receives it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransformOutcome {
    pub decision: Decision,
    pub original: String,
    /// The text to submit: the rewrite when `Rewritten`, the original otherwise.
    pub submit: String,
    /// The provider's rewrite even when not submitted (Review mode, low confidence).
    #[serde(default)]
    pub proposed: Option<String>,
    pub detection: Detection,
    pub target: LanguageTag,
    #[serde(default)]
    pub findings: Vec<Finding>,
    #[serde(default)]
    pub diff: Vec<DiffOp>,
    #[serde(default)]
    pub provider: Option<ProviderInfo>,
    /// Local history id, when stored.
    #[serde(default)]
    pub record_id: Option<i64>,
}
