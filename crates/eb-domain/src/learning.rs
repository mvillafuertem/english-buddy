//! Learning state shared by `eb-learning` (logic), `eb-storage` (persistence)
//! and `eb-providers` (exercise generation and assessment).
//!
//! Every record carries its language: progress for one learning language never
//! touches another's (AT-014, AT-015).

use serde::{Deserialize, Serialize};

use crate::feedback::{Finding, FindingCategory};
use crate::language::LanguageTag;
use crate::profile::{AssistanceLevel, Cefr};

/// Unix seconds.
pub type Timestamp = i64;

/// A recurring mistake concept for one language, scheduled for review with
/// Leitner boxes (1 = review soon, 5 = well learnt).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConceptStats {
    pub language: LanguageTag,
    pub concept: String,
    pub category: FindingCategory,
    pub count: u32,
    pub first_seen: Timestamp,
    pub last_seen: Timestamp,
    pub box_level: u8,
    pub due_at: Timestamp,
    /// Most recent example: what was written and what was suggested.
    pub last_original: String,
    pub last_corrected: String,
    /// Latest explanation, in the explanation language at the time.
    pub explanation: String,
}

/// Running totals for one language, the input to proficiency estimates.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LanguageTotals {
    pub words: u64,
    pub prompts: u64,
    /// Findings per category, counting only `Error` and `Unnatural` severity.
    pub errors: Vec<(FindingCategory, u64)>,
    /// Totals as they stood at the previous checkpoint, for trend detection.
    #[serde(default)]
    pub previous: Option<Box<LanguageTotals>>,
}

impl LanguageTotals {
    pub fn errors_in(&self, category: FindingCategory) -> u64 {
        self.errors
            .iter()
            .find(|(c, _)| *c == category)
            .map_or(0, |(_, n)| *n)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Too little evidence to say anything.
    Insufficient,
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillEstimate {
    pub category: FindingCategory,
    /// Smoothed estimate; `None` when confidence is insufficient.
    pub errors_per_100_words: Option<f32>,
    pub words_observed: u64,
    pub confidence: Confidence,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LanguageProgress {
    pub language: LanguageTag,
    pub words_observed: u64,
    pub prompts_observed: u64,
    pub skills: Vec<SkillEstimate>,
    pub top_concepts: Vec<ConceptStats>,
    pub due_reviews: u32,
    /// Only a recommendation: the user decides (LEARNING_ENGINE §4).
    pub recommended_assistance: Option<AssistanceLevel>,
    pub recommendation_reason: Option<String>,
    /// Present only with at least medium confidence; otherwise see `note`.
    pub estimated_level: Option<Cefr>,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExerciseKind {
    FreeWriting,
    Translation,
    Rewriting,
    Grammar,
    Vocabulary,
    Professional,
    Conversation,
    Reading,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Exercise {
    /// Assigned by storage; 0 before it is saved.
    pub id: i64,
    pub language: LanguageTag,
    pub kind: ExerciseKind,
    /// The task, in the explanation language.
    pub instructions: String,
    /// Material in the learning language (text to rewrite, passage to read...).
    #[serde(default)]
    pub material: Option<String>,
    #[serde(default)]
    pub topic: Option<String>,
    /// Concepts from the user's history this exercise targets.
    #[serde(default)]
    pub targets: Vec<String>,
    /// A reference answer when one exists (rewriting, translation).
    #[serde(default)]
    pub reference: Option<String>,
    pub created_at: Timestamp,
    /// `local` when built offline from history, else the provider kind.
    pub generated_by: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assessment {
    pub exercise_id: i64,
    /// 0–100.
    pub score: u8,
    pub summary: String,
    #[serde(default)]
    pub findings: Vec<Finding>,
    /// Concepts from `Exercise::targets` the answer used correctly.
    #[serde(default)]
    pub mastered: Vec<String>,
    pub assessed_at: Timestamp,
}
