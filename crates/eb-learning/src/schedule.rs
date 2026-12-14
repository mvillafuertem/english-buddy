//! Recurring-mistake concepts, scheduled for review with Leitner boxes.
//!
//! Box 1 means "review soon", box 5 "well learnt". The review interval doubles
//! with each box: 1, 2, 4, 8 and 16 days.

use eb_domain::{ConceptStats, Finding, FindingCategory, LanguageTag, Timestamp};

/// Seconds in a day.
pub const DAY: Timestamp = 86_400;

/// The highest Leitner box.
pub const MAX_BOX: u8 = 5;

/// Prose words written without the mistake recurring that earn one box of
/// promotion in [`decay_unseen`].
pub const WORDS_PER_PROMOTION: u64 = 2_000;

/// Review interval for a box, in days: 1, 2, 4, 8, 16. Out-of-range boxes are
/// clamped to 1..=5.
pub fn interval_days(box_level: u8) -> i64 {
    let b = box_level.clamp(1, MAX_BOX);
    1_i64 << (b - 1)
}

fn due_after(at: Timestamp, box_level: u8) -> Timestamp {
    at.saturating_add(interval_days(box_level).saturating_mul(DAY))
}

/// Whether a concept is treated as a matter of style rather than an error.
///
/// `ConceptStats` does not record the severity of the findings behind it, so
/// this is an approximation by category: register (formality) mismatches are
/// the stylistic category. Such concepts are still tracked and reviewed, but
/// rank below objective errors in progress reports.
pub fn is_style_like(stats: &ConceptStats) -> bool {
    stats.category == FindingCategory::Register
}

/// Records one occurrence of `finding` in `language`.
///
/// A new concept starts in box 1, due a day later. A recurring concept has its
/// count increased and goes back to box 1 (the mistake came back), due a day
/// later, with the latest example and explanation.
///
/// `existing` is ignored unless it belongs to the same language and concept:
/// statistics from another language are never merged into this one.
///
/// Findings of `Style` severity are tracked like any other; they are a lower
/// priority only when progress is reported (see [`is_style_like`]).
pub fn observe(
    existing: Option<ConceptStats>,
    language: &LanguageTag,
    finding: &Finding,
    at: Timestamp,
) -> ConceptStats {
    let matching = existing.filter(|s| s.language == *language && s.concept == finding.concept);
    match matching {
        Some(prev) => ConceptStats {
            category: finding.category,
            count: prev.count.saturating_add(1),
            first_seen: prev.first_seen.min(at),
            last_seen: prev.last_seen.max(at),
            box_level: 1,
            due_at: due_after(at, 1),
            last_original: finding.original.clone(),
            last_corrected: finding.corrected.clone(),
            explanation: finding.explanation.clone(),
            ..prev
        },
        None => ConceptStats {
            language: language.clone(),
            concept: finding.concept.clone(),
            category: finding.category,
            count: 1,
            first_seen: at,
            last_seen: at,
            box_level: 1,
            due_at: due_after(at, 1),
            last_original: finding.original.clone(),
            last_corrected: finding.corrected.clone(),
            explanation: finding.explanation.clone(),
        },
    }
}

/// Applies the result of a review: a correct answer moves the concept up one
/// box (at most 5), a wrong one sends it back to box 1. The next review is due
/// after the new box's interval. `last_seen` is unchanged: it records when the
/// mistake was last made in real writing, not when it was reviewed.
pub fn review(stats: ConceptStats, correct: bool, at: Timestamp) -> ConceptStats {
    let box_level = if correct {
        stats
            .box_level
            .clamp(1, MAX_BOX)
            .saturating_add(1)
            .min(MAX_BOX)
    } else {
        1
    };
    ConceptStats {
        box_level,
        due_at: due_after(at, box_level),
        ..stats
    }
}

/// True when the concept's review is due at `now`.
pub fn is_due(stats: &ConceptStats, now: Timestamp) -> bool {
    stats.due_at <= now
}

/// Infers mastery from writing: promotes a concept that has not recurred.
///
/// `words_since` is the number of prose words written in this language since
/// the concept was last seen. Because [`observe`] always resets a concept to
/// box 1 when it is seen, the box it has earned from writing alone is
/// `1 + words_since / 2,000`, capped at 5. The concept is raised to that box
/// if it is not already higher, so calling this repeatedly with a growing
/// count never promotes twice for the same words. When promoted, the next
/// review moves out to the new box's interval (never earlier than it was).
///
/// Limits of the heuristic, stated honestly:
/// - Absence is weak evidence. The user may simply not have needed the
///   construction, or may have avoided it, in those 2,000 words.
/// - The threshold is a round number chosen by judgement, not calibrated.
/// - It never demotes; only a recurrence ([`observe`]) or a wrong review does.
/// - It knows nothing about how often the construction occurs naturally, so
///   rare constructions are promoted as fast as common ones.
pub fn decay_unseen(stats: ConceptStats, words_since: u64, at: Timestamp) -> ConceptStats {
    let earned = 1 + (words_since / WORDS_PER_PROMOTION).min(u64::from(MAX_BOX - 1));
    let earned = u8::try_from(earned).unwrap_or(MAX_BOX).min(MAX_BOX);
    if earned <= stats.box_level {
        return stats;
    }
    ConceptStats {
        box_level: earned,
        due_at: stats.due_at.max(due_after(at, earned)),
        ..stats
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use eb_domain::{FindingSource, Severity, tag};

    pub(crate) fn finding(concept: &str, category: FindingCategory, severity: Severity) -> Finding {
        Finding {
            category,
            severity,
            original: format!("{concept} wrong"),
            corrected: format!("{concept} right"),
            explanation: format!("{concept} explained"),
            concept: concept.to_owned(),
            example: None,
            source: FindingSource::Provider,
        }
    }

    #[test]
    fn new_concept_starts_in_box_one_due_tomorrow() {
        // g i v e n
        let f = finding("article", FindingCategory::Grammar, Severity::Error);
        // w h e n
        let s = observe(None, &tag("en-GB"), &f, 1_000);
        // t h e n
        assert_eq!(s.count, 1);
        assert_eq!(s.box_level, 1);
        assert_eq!(s.due_at, 1_000 + DAY);
        assert_eq!((s.first_seen, s.last_seen), (1_000, 1_000));
        assert_eq!(s.last_original, "article wrong");
    }

    #[test]
    fn recurrence_counts_and_resets_box() {
        // g i v e n
        let lang = tag("en-GB");
        let f = finding("article", FindingCategory::Grammar, Severity::Error);
        let s = observe(None, &lang, &f, 0);
        let learnt = review(review(review(s, true, DAY), true, 3 * DAY), true, 7 * DAY);
        let mut again = f.clone();
        again.original = "newer wrong".into();
        // w h e n
        let s = observe(Some(learnt.clone()), &lang, &again, 20 * DAY);
        // t h e n
        assert_eq!(learnt.box_level, 4);
        assert_eq!(s.count, 2);
        assert_eq!(s.box_level, 1);
        assert_eq!(s.due_at, 21 * DAY);
        assert_eq!(s.first_seen, 0);
        assert_eq!(s.last_seen, 20 * DAY);
        assert_eq!(s.last_original, "newer wrong");
    }

    #[test]
    fn style_findings_are_tracked() {
        // g i v e n
        let f = finding("too-casual", FindingCategory::Register, Severity::Style);
        // w h e n
        let s = observe(None, &tag("en-GB"), &f, 0);
        // t h e n
        assert_eq!(s.count, 1);
        assert!(is_style_like(&s));
    }

    #[test]
    fn leitner_intervals_and_cap() {
        // g i v e n
        let f = finding("article", FindingCategory::Grammar, Severity::Error);
        let mut s = observe(None, &tag("en-GB"), &f, 0);
        let mut boxes = Vec::new();
        let mut gaps = Vec::new();
        // w h e n
        for _ in 0..6 {
            s = review(s, true, 0);
            boxes.push(s.box_level);
            gaps.push(s.due_at / DAY);
        }
        let failed = review(s, false, 100);
        // t h e n
        assert_eq!(boxes, [2, 3, 4, 5, 5, 5]);
        assert_eq!(gaps, [2, 4, 8, 16, 16, 16]);
        assert_eq!(failed.box_level, 1);
        assert_eq!(failed.due_at, 100 + DAY);
        assert_eq!(
            (1..=5).map(interval_days).collect::<Vec<_>>(),
            [1, 2, 4, 8, 16]
        );
    }

    #[test]
    fn due_when_time_reached() {
        // g i v e n
        let f = finding("article", FindingCategory::Grammar, Severity::Error);
        let s = observe(None, &tag("en-GB"), &f, 0);
        // w h e n
        let before = is_due(&s, DAY - 1);
        let at = is_due(&s, DAY);
        // t h e n
        assert!(!before);
        assert!(at);
    }

    #[test]
    fn decay_promotes_gently_and_idempotently() {
        // g i v e n
        let f = finding("article", FindingCategory::Grammar, Severity::Error);
        let s = observe(None, &tag("en-GB"), &f, 0);
        // w h e n
        let little = decay_unseen(s.clone(), 1_999, DAY);
        let once = decay_unseen(s.clone(), 2_000, DAY);
        let twice = decay_unseen(once.clone(), 2_000, 2 * DAY);
        let lots = decay_unseen(s, 1_000_000, DAY);
        // t h e n
        assert_eq!(little.box_level, 1);
        assert_eq!(once.box_level, 2);
        assert_eq!(once.due_at, 3 * DAY);
        assert_eq!(twice, once);
        assert_eq!(lots.box_level, MAX_BOX);
    }

    #[test]
    fn decay_never_demotes() {
        // g i v e n
        let f = finding("article", FindingCategory::Grammar, Severity::Error);
        let s = review(
            review(observe(None, &tag("en-GB"), &f, 0), true, 0),
            true,
            0,
        );
        // w h e n
        let after = decay_unseen(s.clone(), 2_000, DAY);
        // t h e n
        assert_eq!(after, s);
    }

    #[test]
    fn existing_stats_from_another_language_are_not_merged() {
        // g i v e n
        let f = finding("particle", FindingCategory::Grammar, Severity::Error);
        let ja = observe(None, &tag("ja-JP"), &f, 0);
        // w h e n
        let en = observe(Some(ja.clone()), &tag("en-GB"), &f, DAY);
        // t h e n
        assert_eq!(en.language, tag("en-GB"));
        assert_eq!(en.count, 1);
        assert_eq!(en.first_seen, DAY);
        assert_eq!(ja.count, 1);
    }
}
