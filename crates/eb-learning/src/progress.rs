//! The per-language progress report and assistance recommendations.
//!
//! Recommendations are only suggestions, one step at a time: the user always
//! chooses their assistance level (LEARNING_ENGINE §4).

use eb_domain::{
    AssistanceLevel, Cefr, ConceptStats, Confidence, LanguageProgress, LanguageTag, LanguageTotals,
    SkillEstimate, Timestamp,
};

use crate::estimate::{
    ALPHA, LOW_CONFIDENCE_WORDS, MEDIUM_CONFIDENCE_WORDS, SKILL_CATEGORIES, confidence_for,
    estimate, overall_rate, round1, smoothed, total_errors,
};
use crate::schedule::{is_due, is_style_like};

/// How many concepts the report lists.
pub const TOP_CONCEPTS: usize = 5;

/// Overall errors per 100 words below which less assistance may be suggested.
pub const LOW_RATE: f64 = 2.0;
/// Overall errors per 100 words above which more assistance is suggested.
pub const HIGH_RATE: f64 = 6.0;
/// Relative change between checkpoint and recent writing treated as a real
/// trend rather than noise.
pub const TREND_BAND: f64 = 0.10;

/// Builds the progress report for one language.
///
/// Concepts of other languages in `concepts` are ignored. Top concepts are
/// ordered by count, then most recently seen; style-like concepts (see
/// [`is_style_like`]) are left out when there are any others. A level is
/// estimated only with at least medium confidence.
pub fn progress(
    language: &LanguageTag,
    totals: &LanguageTotals,
    concepts: &[ConceptStats],
    current: AssistanceLevel,
    now: Timestamp,
) -> LanguageProgress {
    let own: Vec<&ConceptStats> = concepts
        .iter()
        .filter(|c| c.language == *language)
        .collect();
    let has_errors = own.iter().any(|c| !is_style_like(c));
    let mut top: Vec<ConceptStats> = own
        .iter()
        .filter(|c| !has_errors || !is_style_like(c))
        .map(|c| (*c).clone())
        .collect();
    top.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then(b.last_seen.cmp(&a.last_seen))
            .then_with(|| a.concept.cmp(&b.concept))
    });
    top.truncate(TOP_CONCEPTS);
    let due_reviews =
        u32::try_from(own.iter().filter(|c| is_due(c, now)).count()).unwrap_or(u32::MAX);

    let skills = estimate(totals);
    let estimated_level = (confidence_for(totals.words) >= Confidence::Medium)
        .then(|| level_for_rate(overall_rate(totals)));
    let note = match estimated_level {
        Some(_) => format!(
            "Rough estimate from {} words of your writing, based only on how often mistakes \
             appear; it is not a CEFR assessment.",
            thousands(totals.words)
        ),
        None => format!(
            "Not enough writing yet to estimate ({} of {} words).",
            thousands(totals.words),
            thousands(MEDIUM_CONFIDENCE_WORDS)
        ),
    };
    let recommendation = recommend(current, totals, &skills);

    LanguageProgress {
        language: language.clone(),
        words_observed: totals.words,
        prompts_observed: totals.prompts,
        skills,
        top_concepts: top,
        due_reviews,
        recommended_assistance: recommendation.as_ref().map(|(l, _)| *l),
        recommendation_reason: recommendation.map(|(_, r)| r),
        estimated_level,
        note,
    }
}

/// Maps an overall error rate to a CEFR-like band.
///
/// This is a rough heuristic chosen by judgement, NOT a CEFR assessment: CEFR
/// levels describe what someone can do with a language, while this only looks
/// at how often a model flags mistakes in their prompts. It never returns
/// `Native`.
///
/// | errors per 100 words | band |
/// |---|---|
/// | ≥ 12 | A1 |
/// | 8 – 12 | A2 |
/// | 5 – 8 | B1 |
/// | 3 – 5 | B2 |
/// | 1.5 – 3 | C1 |
/// | < 1.5 | C2 |
pub fn level_for_rate(rate: f64) -> Cefr {
    if rate >= 12.0 {
        Cefr::A1
    } else if rate >= 8.0 {
        Cefr::A2
    } else if rate >= 5.0 {
        Cefr::B1
    } else if rate >= 3.0 {
        Cefr::B2
    } else if rate >= 1.5 {
        Cefr::C1
    } else {
        Cefr::C2
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Trend {
    /// No checkpoint, or too few words before or since it.
    Unknown,
    Improving {
        recent: f64,
        before: f64,
    },
    Steady,
    Worsening {
        recent: f64,
        before: f64,
    },
}

/// Compares the rate in writing since the checkpoint (`totals.previous`) with
/// the rate up to it. Both sides need at least 300 words.
fn trend(totals: &LanguageTotals) -> Trend {
    let Some(prev) = totals.previous.as_deref() else {
        return Trend::Unknown;
    };
    let window_words = totals.words.saturating_sub(prev.words);
    if window_words < LOW_CONFIDENCE_WORDS || prev.words < LOW_CONFIDENCE_WORDS {
        return Trend::Unknown;
    }
    let window_errors = total_errors(totals).saturating_sub(total_errors(prev));
    let recent = smoothed(
        window_errors,
        window_words,
        ALPHA * SKILL_CATEGORIES.len() as f64,
    );
    let before = overall_rate(prev);
    if recent < before * (1.0 - TREND_BAND) {
        Trend::Improving { recent, before }
    } else if recent > before * (1.0 + TREND_BAND) {
        Trend::Worsening { recent, before }
    } else {
        Trend::Steady
    }
}

fn less_assistance(level: AssistanceLevel) -> Option<AssistanceLevel> {
    match level {
        AssistanceLevel::Full => Some(AssistanceLevel::Guided),
        AssistanceLevel::Guided => Some(AssistanceLevel::Independent),
        AssistanceLevel::Independent => Some(AssistanceLevel::Challenge),
        AssistanceLevel::Challenge => None,
    }
}

fn more_assistance(level: AssistanceLevel) -> Option<AssistanceLevel> {
    match level {
        AssistanceLevel::Full => None,
        AssistanceLevel::Guided => Some(AssistanceLevel::Full),
        AssistanceLevel::Independent => Some(AssistanceLevel::Guided),
        AssistanceLevel::Challenge => Some(AssistanceLevel::Independent),
    }
}

fn level_name(level: AssistanceLevel) -> &'static str {
    match level {
        AssistanceLevel::Full => "Full",
        AssistanceLevel::Guided => "Guided",
        AssistanceLevel::Independent => "Independent",
        AssistanceLevel::Challenge => "Challenge",
    }
}

/// Suggests moving one assistance level up or down, with a plain-English
/// reason (the core localises it). Never forces anything; `None` means keep
/// the current level.
///
/// - Less assistance: overall rate below [`LOW_RATE`], improving since the
///   checkpoint, with at least medium confidence.
/// - More assistance: overall rate above [`HIGH_RATE`], or worsening since the
///   checkpoint, with at least low confidence (300 words).
pub fn recommend(
    current: AssistanceLevel,
    totals: &LanguageTotals,
    skills: &[SkillEstimate],
) -> Option<(AssistanceLevel, String)> {
    let confidence = skills
        .iter()
        .map(|s| s.confidence)
        .max()
        .unwrap_or_else(|| confidence_for(totals.words));
    if confidence == Confidence::Insufficient {
        return None;
    }
    let rate = overall_rate(totals);
    let trend = trend(totals);

    if let Trend::Improving { recent, before } = trend
        && rate < LOW_RATE
        && confidence >= Confidence::Medium
    {
        let next = less_assistance(current)?;
        return Some((
            next,
            format!(
                "Your writing has few mistakes ({:.1} per 100 words), down from {:.1} recently. \
                 You could try {} assistance; it is your choice.",
                round1(recent),
                round1(before),
                level_name(next)
            ),
        ));
    }

    let worst = skills
        .iter()
        .filter_map(|s| s.errors_per_100_words.map(|r| (s.category, r)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(c, _)| c.as_str());
    if rate > HIGH_RATE {
        let next = more_assistance(current)?;
        let mostly = worst.map(|w| format!(", mostly {w}")).unwrap_or_default();
        return Some((
            next,
            format!(
                "Mistakes are frequent ({:.1} per 100 words{mostly}). {} assistance may help \
                 for now; it is your choice.",
                round1(rate),
                level_name(next)
            ),
        ));
    }
    if let Trend::Worsening { recent, before } = trend {
        let next = more_assistance(current)?;
        return Some((
            next,
            format!(
                "Mistakes have become more frequent recently ({:.1} per 100 words, up from \
                 {:.1}). {} assistance may help for now; it is your choice.",
                round1(recent),
                round1(before),
                level_name(next)
            ),
        ));
    }
    None
}

/// Formats a count with comma thousands separators (`1500` → `1,500`).
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::estimate::{add_observation, checkpoint};
    use crate::schedule::{DAY, observe, tests::finding};
    use eb_domain::{FindingCategory, Severity, tag};

    fn totals(words: u64, errors: u64) -> LanguageTotals {
        LanguageTotals {
            words,
            prompts: words / 50,
            errors: vec![(FindingCategory::Grammar, errors)],
            previous: None,
        }
    }

    fn with_previous(now: LanguageTotals, before: LanguageTotals) -> LanguageTotals {
        LanguageTotals {
            previous: Some(Box::new(before)),
            ..now
        }
    }

    #[test]
    fn little_writing_gives_no_level_and_says_why() {
        // g i v e n
        let t = totals(420, 3);
        // w h e n
        let p = progress(&tag("en-GB"), &t, &[], AssistanceLevel::Full, 0);
        // t h e n
        assert_eq!(p.estimated_level, None);
        assert_eq!(
            p.note,
            "Not enough writing yet to estimate (420 of 1,500 words)."
        );
    }

    #[test]
    fn enough_writing_gives_a_rough_level() {
        // g i v e n
        let t = totals(2_400, 59);
        // w h e n
        let p = progress(&tag("en-GB"), &t, &[], AssistanceLevel::Full, 0);
        // t h e n
        assert_eq!(p.estimated_level, Some(Cefr::C1));
        assert!(p.note.contains("not a CEFR assessment"), "{}", p.note);
        assert_eq!(p.words_observed, 2_400);
    }

    #[test]
    fn top_concepts_order_and_style_exclusion() {
        // g i v e n
        let lang = tag("en-GB");
        let mut concepts = Vec::new();
        for (i, name) in ["a", "b", "c", "d", "e", "f"].iter().enumerate() {
            let f = finding(name, FindingCategory::Grammar, Severity::Error);
            let mut s = observe(None, &lang, &f, i as i64 * DAY);
            s.count = if *name == "f" { 1 } else { 3 };
            concepts.push(s);
        }
        let style = finding("too-casual", FindingCategory::Register, Severity::Style);
        let mut s = observe(None, &lang, &style, 0);
        s.count = 99;
        concepts.push(s);
        concepts.push(observe(
            None,
            &tag("ja-JP"),
            &finding("particle", FindingCategory::Grammar, Severity::Error),
            0,
        ));
        // w h e n
        let p = progress(
            &lang,
            &LanguageTotals::default(),
            &concepts,
            AssistanceLevel::Full,
            2 * DAY,
        );
        // t h e n
        let names: Vec<&str> = p.top_concepts.iter().map(|c| c.concept.as_str()).collect();
        assert_eq!(names, ["e", "d", "c", "b", "a"]);
        // due: a (due 1 day), b (due 2 days) and the style concept (due 1 day).
        assert_eq!(p.due_reviews, 3);
    }

    #[test]
    fn style_concepts_shown_when_nothing_else() {
        // g i v e n
        let lang = tag("en-GB");
        let style = finding("too-casual", FindingCategory::Register, Severity::Style);
        let concepts = [observe(None, &lang, &style, 0)];
        // w h e n
        let p = progress(
            &lang,
            &LanguageTotals::default(),
            &concepts,
            AssistanceLevel::Full,
            0,
        );
        // t h e n
        assert_eq!(p.top_concepts.len(), 1);
    }

    #[test]
    fn recommends_less_when_low_and_improving() {
        // g i v e n
        let before = totals(1_000, 30);
        let t = with_previous(totals(2_000, 31), before);
        let skills = estimate(&t);
        // w h e n
        let r = recommend(AssistanceLevel::Full, &t, &skills);
        let at_top = recommend(AssistanceLevel::Challenge, &t, &skills);
        // t h e n
        let (level, reason) = r.unwrap();
        assert_eq!(level, AssistanceLevel::Guided);
        assert!(reason.contains("your choice"), "{reason}");
        assert_eq!(at_top, None);
    }

    #[test]
    fn no_less_without_medium_confidence_or_improvement() {
        // g i v e n
        let low_confidence = with_previous(totals(1_200, 2), totals(400, 2));
        let steady = with_previous(totals(3_000, 30), totals(1_500, 15));
        // w h e n
        let a = recommend(
            AssistanceLevel::Full,
            &low_confidence,
            &estimate(&low_confidence),
        );
        let b = recommend(AssistanceLevel::Full, &steady, &estimate(&steady));
        // t h e n
        assert_eq!(a, None);
        assert_eq!(b, None);
    }

    #[test]
    fn recommends_more_when_high_or_worsening() {
        // g i v e n
        let high = totals(600, 60);
        let worse = with_previous(totals(2_000, 60), totals(1_000, 10));
        // w h e n
        let a = recommend(AssistanceLevel::Challenge, &high, &estimate(&high));
        let b = recommend(AssistanceLevel::Independent, &worse, &estimate(&worse));
        let c = recommend(AssistanceLevel::Full, &high, &estimate(&high));
        // t h e n
        let (la, ra) = a.unwrap();
        assert_eq!(la, AssistanceLevel::Independent);
        assert!(ra.contains("mostly grammar"), "{ra}");
        assert_eq!(b.unwrap().0, AssistanceLevel::Guided);
        assert_eq!(c, None);
    }

    #[test]
    fn nothing_recommended_on_too_little_writing() {
        // g i v e n
        let t = totals(100, 50);
        // w h e n
        let r = recommend(AssistanceLevel::Guided, &t, &estimate(&t));
        // t h e n
        assert_eq!(r, None);
    }

    #[test]
    fn languages_stay_isolated() {
        // g i v e n
        let en = tag("en-GB");
        let ja = tag("ja-JP");
        let f = finding("particle", FindingCategory::Grammar, Severity::Error);
        let ja_concept = observe(None, &ja, &f, 0);
        let ja_totals = checkpoint(&add_observation(
            &LanguageTotals::default(),
            120,
            std::slice::from_ref(&f),
        ));
        let ja_before = (ja_concept.clone(), ja_totals.clone());
        // w h e n
        let en_concept = observe(Some(ja_concept.clone()), &en, &f, DAY);
        let en_totals = add_observation(&LanguageTotals::default(), 80, &[f.clone(), f.clone()]);
        let all = [ja_concept.clone(), en_concept.clone()];
        let ja_progress = progress(&ja, &ja_totals, &all, AssistanceLevel::Full, 0);
        let en_progress = progress(&en, &en_totals, &all, AssistanceLevel::Full, 0);
        // t h e n
        assert_eq!((ja_concept, ja_totals), ja_before);
        assert_eq!(en_concept.count, 1);
        assert_eq!(ja_progress.top_concepts.len(), 1);
        assert_eq!(ja_progress.top_concepts[0].language, ja);
        assert_eq!(ja_progress.words_observed, 120);
        assert_eq!(en_progress.top_concepts[0].language, en);
        assert_eq!(en_progress.words_observed, 80);
    }

    #[test]
    fn thousands_separator() {
        // g i v e n
        let ns = [0, 999, 1_000, 1_500, 1_234_567];
        // w h e n
        let s: Vec<String> = ns.iter().map(|n| thousands(*n)).collect();
        // t h e n
        assert_eq!(s, ["0", "999", "1,000", "1,500", "1,234,567"]);
    }
}
