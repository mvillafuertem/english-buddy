//! Running totals per language and smoothed error-rate estimates (AT-010).
//!
//! The estimates are deliberately coarse: rates are rounded to one decimal and
//! withheld entirely until enough writing has been seen.

use std::collections::BTreeMap;

use eb_domain::{Confidence, Finding, FindingCategory, LanguageTotals, Severity, SkillEstimate};

/// Prior pseudo-errors per category in the smoothed rate.
///
/// Together with [`BETA`] this is a weak prior of 0.5 errors per 100 words,
/// worth 100 words of evidence. It keeps a handful of words from producing an
/// extreme rate (0 or 50 per 100 words) and is outweighed after a few hundred
/// words, which is also when estimates start being shown.
pub const ALPHA: f64 = 0.5;

/// Prior pseudo-words in the smoothed rate; see [`ALPHA`].
pub const BETA: f64 = 100.0;

/// Words needed before an estimate is shown at all (confidence `Low`).
pub const LOW_CONFIDENCE_WORDS: u64 = 300;
/// Words needed for `Medium` confidence; also the threshold for an estimated
/// level and for suggesting less assistance.
pub const MEDIUM_CONFIDENCE_WORDS: u64 = 1_500;
/// Words needed for `High` confidence.
pub const HIGH_CONFIDENCE_WORDS: u64 = 5_000;

/// The categories reported as skills. Translation is not a skill: a translated
/// prompt is not a mistake.
pub const SKILL_CATEGORIES: [FindingCategory; 7] = [
    FindingCategory::Grammar,
    FindingCategory::Spelling,
    FindingCategory::Punctuation,
    FindingCategory::Vocabulary,
    FindingCategory::Phrasing,
    FindingCategory::Register,
    FindingCategory::Variant,
];

/// Whether a finding counts as an error in the totals: `Error` or `Unnatural`
/// severity, and not a translation.
pub fn counts_as_error(finding: &Finding) -> bool {
    finding.category != FindingCategory::Translation
        && matches!(finding.severity, Severity::Error | Severity::Unnatural)
}

/// Adds one prompt of `words` words and its findings to the totals.
///
/// Only `Error` and `Unnatural` findings are counted; `Style` findings are not.
/// Variant findings are counted under their own category. Translation findings
/// are never counted. `previous` is left as it was (see [`checkpoint`]).
pub fn add_observation(
    totals: &LanguageTotals,
    words: u64,
    findings: &[Finding],
) -> LanguageTotals {
    let mut errors: BTreeMap<FindingCategory, u64> = totals.errors.iter().copied().collect();
    for f in findings.iter().filter(|f| counts_as_error(f)) {
        let n = errors.entry(f.category).or_insert(0);
        *n = n.saturating_add(1);
    }
    LanguageTotals {
        words: totals.words.saturating_add(words),
        prompts: totals.prompts.saturating_add(1),
        errors: errors.into_iter().collect(),
        previous: totals.previous.clone(),
    }
}

/// Records the current totals as the checkpoint later trends are measured
/// against. Only one level of history is kept.
pub fn checkpoint(totals: &LanguageTotals) -> LanguageTotals {
    let snapshot = LanguageTotals {
        previous: None,
        ..totals.clone()
    };
    LanguageTotals {
        previous: Some(Box::new(snapshot.clone())),
        ..snapshot
    }
}

/// How much to trust an estimate made from `words` words.
pub fn confidence_for(words: u64) -> Confidence {
    if words < LOW_CONFIDENCE_WORDS {
        Confidence::Insufficient
    } else if words < MEDIUM_CONFIDENCE_WORDS {
        Confidence::Low
    } else if words < HIGH_CONFIDENCE_WORDS {
        Confidence::Medium
    } else {
        Confidence::High
    }
}

/// Smoothed errors per 100 words: `(errors + α) / (words + β) × 100`.
pub(crate) fn smoothed(errors: u64, words: u64, alpha: f64) -> f64 {
    (errors as f64 + alpha) / (words as f64 + BETA) * 100.0
}

pub(crate) fn round1(x: f64) -> f32 {
    ((x * 10.0).round() / 10.0) as f32
}

/// Total counted errors across the skill categories.
pub(crate) fn total_errors(totals: &LanguageTotals) -> u64 {
    SKILL_CATEGORIES
        .iter()
        .map(|c| totals.errors_in(*c))
        .fold(0, u64::saturating_add)
}

/// Smoothed overall errors per 100 words, all skill categories together. The
/// prior is the per-category prior times the number of categories.
pub fn overall_rate(totals: &LanguageTotals) -> f64 {
    smoothed(
        total_errors(totals),
        totals.words,
        ALPHA * SKILL_CATEGORIES.len() as f64,
    )
}

/// One estimate per skill category: grammar, spelling, punctuation,
/// vocabulary, phrasing, register and variant.
///
/// Rates are smoothed with a weak prior ([`ALPHA`], [`BETA`]) and rounded to
/// one decimal; below 300 words no rate is given at all.
pub fn estimate(totals: &LanguageTotals) -> Vec<SkillEstimate> {
    let confidence = confidence_for(totals.words);
    SKILL_CATEGORIES
        .iter()
        .map(|&category| SkillEstimate {
            category,
            errors_per_100_words: (confidence != Confidence::Insufficient)
                .then(|| round1(smoothed(totals.errors_in(category), totals.words, ALPHA))),
            words_observed: totals.words,
            confidence,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::tests::finding;

    #[test]
    fn counts_only_errors_and_unnatural_and_never_translation() {
        // g i v e n
        let findings = [
            finding("a", FindingCategory::Grammar, Severity::Error),
            finding("b", FindingCategory::Grammar, Severity::Unnatural),
            finding("c", FindingCategory::Grammar, Severity::Style),
            finding("d", FindingCategory::Variant, Severity::Error),
            finding("e", FindingCategory::Translation, Severity::Error),
        ];
        // w h e n
        let t = add_observation(&LanguageTotals::default(), 40, &findings);
        let t = add_observation(&t, 10, &findings[..1]);
        // t h e n
        assert_eq!((t.words, t.prompts), (50, 2));
        assert_eq!(t.errors_in(FindingCategory::Grammar), 3);
        assert_eq!(t.errors_in(FindingCategory::Variant), 1);
        assert_eq!(t.errors_in(FindingCategory::Translation), 0);
        assert!(
            t.errors
                .iter()
                .all(|(c, _)| *c != FindingCategory::Translation)
        );
    }

    #[test]
    fn checkpoint_keeps_one_level() {
        // g i v e n
        let t = add_observation(&LanguageTotals::default(), 100, &[]);
        // w h e n
        let c = checkpoint(&checkpoint(&t));
        // t h e n
        let prev = c.previous.as_deref().unwrap();
        assert_eq!(prev.words, 100);
        assert!(prev.previous.is_none());
    }

    #[test]
    fn confidence_thresholds() {
        // g i v e n
        let words = [0, 299, 300, 1_499, 1_500, 4_999, 5_000];
        // w h e n
        let c: Vec<Confidence> = words.iter().map(|w| confidence_for(*w)).collect();
        // t h e n
        use Confidence::*;
        assert_eq!(
            c,
            [Insufficient, Insufficient, Low, Low, Medium, Medium, High]
        );
    }

    #[test]
    fn estimates_are_withheld_until_enough_words() {
        // g i v e n
        let mut t = LanguageTotals {
            words: 299,
            ..Default::default()
        };
        t.errors = vec![(FindingCategory::Grammar, 50)];
        // w h e n
        let e = estimate(&t);
        // t h e n
        assert_eq!(e.len(), 7);
        assert!(e.iter().all(|s| s.errors_per_100_words.is_none()));
        assert!(e.iter().all(|s| s.category != FindingCategory::Translation));
    }

    #[test]
    fn estimates_are_smoothed_and_rounded() {
        // g i v e n
        let t = LanguageTotals {
            words: 2_400,
            prompts: 30,
            errors: vec![
                (FindingCategory::Grammar, 59),
                (FindingCategory::Spelling, 0),
            ],
            previous: None,
        };
        // w h e n
        let e = estimate(&t);
        // t h e n
        let grammar = e
            .iter()
            .find(|s| s.category == FindingCategory::Grammar)
            .unwrap();
        let spelling = e
            .iter()
            .find(|s| s.category == FindingCategory::Spelling)
            .unwrap();
        // (59 + 0.5) / (2400 + 100) × 100 = 2.38 → 2.4
        assert_eq!(grammar.errors_per_100_words, Some(2.4));
        // (0 + 0.5) / 2500 × 100 = 0.02 → 0.0
        assert_eq!(spelling.errors_per_100_words, Some(0.0));
        assert_eq!(grammar.confidence, Confidence::Medium);
        assert_eq!(grammar.words_observed, 2_400);
    }
}
