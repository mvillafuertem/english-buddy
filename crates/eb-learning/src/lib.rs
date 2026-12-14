//! Learning engine: pure logic over the learning types in `eb-domain`.
//!
//! Nothing here performs I/O or reads the clock: time is always passed in as a
//! [`Timestamp`](eb_domain::Timestamp) (unix seconds). Every function takes and
//! returns values for exactly one language, so progress in one learning
//! language can never leak into another (AT-014, AT-015).
//!
//! - [`schedule`]: recurring-mistake concepts and Leitner review (AT-009).
//! - [`estimate`]: running totals and smoothed error-rate estimates (AT-010).
//! - [`progress`]: the per-language progress report and assistance
//!   recommendations (the user always decides).
//! - [`exercise`]: offline exercises built from the user's own history.

pub mod estimate;
pub mod exercise;
pub mod progress;
pub mod schedule;

pub use estimate::{
    ALPHA, BETA, MEDIUM_CONFIDENCE_WORDS, add_observation, checkpoint, confidence_for, estimate,
    overall_rate,
};
pub use exercise::{MASTERY_SCORE, check_offline_answer, offline_exercise};
pub use progress::{HIGH_RATE, LOW_RATE, level_for_rate, progress, recommend};
pub use schedule::{
    DAY, MAX_BOX, WORDS_PER_PROMOTION, decay_unseen, interval_days, is_due, is_style_like, observe,
    review,
};
