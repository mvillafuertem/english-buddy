//! Offline exercises built from the user's own history, and their checking.
//!
//! No model is involved: an exercise asks the user to rewrite a fragment they
//! once wrote, and the answer is compared with the correction they were given.

use std::collections::HashMap;

use eb_domain::{Assessment, ConceptStats, Exercise, ExerciseKind, LanguageTag, Timestamp};

/// Score at or above which the targeted concepts count as mastered.
pub const MASTERY_SCORE: u8 = 90;

/// Builds a rewriting exercise for the most due concept of `language`.
///
/// "Most due" is the earliest `due_at` (the most overdue one when several are
/// due), then the lower box, then the higher count. Concepts without both an
/// example and its correction (for instance after a purge) are skipped.
/// Instructions are in English; the core may localise them.
pub fn offline_exercise(
    language: &LanguageTag,
    concepts: &[ConceptStats],
    now: Timestamp,
) -> Option<Exercise> {
    let pick = concepts
        .iter()
        .filter(|c| c.language == *language)
        .filter(|c| !c.last_original.trim().is_empty() && !c.last_corrected.trim().is_empty())
        .filter(|c| normalise(&c.last_original) != normalise(&c.last_corrected))
        .min_by(|a, b| {
            a.due_at
                .cmp(&b.due_at)
                .then(a.box_level.cmp(&b.box_level))
                .then(b.count.cmp(&a.count))
                .then_with(|| a.concept.cmp(&b.concept))
        })?;
    Some(Exercise {
        id: 0,
        language: language.clone(),
        kind: ExerciseKind::Rewriting,
        instructions: format!(
            "Rewrite this sentence correctly. It contains a {} mistake you have made before.",
            pick.category.as_str()
        ),
        material: Some(pick.last_original.clone()),
        topic: None,
        targets: vec![pick.concept.clone()],
        reference: Some(pick.last_corrected.clone()),
        created_at: now,
        generated_by: "local".to_owned(),
    })
}

/// Checks an answer to an offline exercise against its reference.
///
/// The comparison ignores case, runs of whitespace and trailing punctuation.
/// An exact match scores 100; otherwise the score is the token overlap (Dice
/// coefficient over word tokens, or over characters for scripts written
/// without spaces such as Japanese and Chinese), capped at 99. Targets count
/// as mastered at 90 or more.
///
/// `at` is when the answer was assessed; this crate never reads the clock.
pub fn check_offline_answer(exercise: &Exercise, answer: &str, at: Timestamp) -> Assessment {
    let Some(reference) = exercise.reference.as_deref() else {
        return Assessment {
            exercise_id: exercise.id,
            score: 0,
            summary: "This exercise has no reference answer, so it cannot be checked offline."
                .to_owned(),
            findings: vec![],
            mastered: vec![],
            assessed_at: at,
        };
    };
    let expected = normalise(reference);
    let given = normalise(answer);
    let score = if given == expected {
        100
    } else {
        overlap_score(&tokens(&given), &tokens(&expected))
    };
    let summary = if score == 100 {
        "Correct: your answer matches the expected sentence.".to_owned()
    } else if score >= MASTERY_SCORE {
        format!("Nearly there ({score}/100). Compare with the expected sentence: \"{reference}\".")
    } else if given.is_empty() {
        format!("No answer given. The expected sentence was: \"{reference}\".")
    } else {
        format!("Not quite ({score}/100). Compare with the expected sentence: \"{reference}\".")
    };
    Assessment {
        exercise_id: exercise.id,
        score,
        summary,
        findings: vec![],
        mastered: if score >= MASTERY_SCORE {
            exercise.targets.clone()
        } else {
            vec![]
        },
        assessed_at: at,
    }
}

/// Lowercase, single spaces, no surrounding whitespace or trailing punctuation.
fn normalise(text: &str) -> String {
    let collapsed = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    collapsed
        .trim_end_matches(|c: char| c.is_whitespace() || is_punctuation(c))
        .to_owned()
}

fn is_punctuation(c: char) -> bool {
    c.is_ascii_punctuation() || matches!(c, '。' | '、' | '！' | '？' | '…' | '．' | '，')
}

/// Characters of scripts written without spaces between words.
fn is_unspaced_script(c: char) -> bool {
    matches!(c,
        '\u{3040}'..='\u{30FF}'   // Hiragana, Katakana
        | '\u{3400}'..='\u{4DBF}' // CJK Extension A
        | '\u{4E00}'..='\u{9FFF}' // CJK Unified Ideographs
        | '\u{F900}'..='\u{FAFF}' // CJK Compatibility Ideographs
        | '\u{0E00}'..='\u{0E7F}' // Thai
    )
}

/// Word tokens with surrounding punctuation removed; runs of unspaced-script
/// characters are split into single characters.
fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in text.split_whitespace() {
        let word = word.trim_matches(is_punctuation);
        let mut run = String::new();
        for c in word.chars() {
            if is_unspaced_script(c) {
                if !run.is_empty() {
                    out.push(std::mem::take(&mut run));
                }
                out.push(c.to_string());
            } else {
                run.push(c);
            }
        }
        if !run.is_empty() {
            out.push(run);
        }
    }
    out
}

/// Dice coefficient over token multisets, 0–99.
fn overlap_score(a: &[String], b: &[String]) -> u8 {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for t in b {
        *counts.entry(t.as_str()).or_insert(0) += 1;
    }
    let mut common = 0usize;
    for t in a {
        if let Some(n) = counts.get_mut(t.as_str())
            && *n > 0
        {
            *n -= 1;
            common += 1;
        }
    }
    let dice = 2.0 * common as f64 / (a.len() + b.len()) as f64;
    ((dice * 100.0).round() as u8).min(99)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::{DAY, observe, review, tests::finding};
    use eb_domain::{FindingCategory, Severity, tag};

    fn concept(
        lang: &str,
        name: &str,
        original: &str,
        corrected: &str,
        at: Timestamp,
    ) -> ConceptStats {
        let mut f = finding(name, FindingCategory::Grammar, Severity::Error);
        f.original = original.into();
        f.corrected = corrected.into();
        observe(None, &tag(lang), &f, at)
    }

    #[test]
    fn exercise_uses_most_due_concept() {
        // g i v e n
        let lang = tag("en-GB");
        let later = review(
            concept("en-GB", "tense", "I go yesterday", "I went yesterday", 0),
            true,
            0,
        );
        let sooner = concept("en-GB", "article", "I have car", "I have a car", 0);
        let other = concept("ja-JP", "particle", "私が学生", "私は学生", 0);
        // w h e n
        let ex = offline_exercise(&lang, &[later, sooner, other], DAY).unwrap();
        // t h e n
        assert_eq!(ex.kind, ExerciseKind::Rewriting);
        assert_eq!(ex.material.as_deref(), Some("I have car"));
        assert_eq!(ex.reference.as_deref(), Some("I have a car"));
        assert_eq!(ex.targets, ["article"]);
        assert_eq!(ex.generated_by, "local");
        assert_eq!((ex.id, ex.created_at), (0, DAY));
        assert!(
            ex.instructions
                .starts_with("Rewrite this sentence correctly")
        );
    }

    #[test]
    fn no_exercise_without_usable_examples() {
        // g i v e n
        let purged = concept("en-GB", "article", "", "", 0);
        // w h e n
        let none = offline_exercise(&tag("en-GB"), &[purged], DAY);
        let empty = offline_exercise(&tag("en-GB"), &[], DAY);
        // t h e n
        assert_eq!(none, None);
        assert_eq!(empty, None);
    }

    #[test]
    fn exact_answer_ignoring_case_space_and_final_punctuation() {
        // g i v e n
        let lang = tag("en-GB");
        let ex = offline_exercise(
            &lang,
            &[concept("en-GB", "article", "I have car", "I have a car", 0)],
            0,
        )
        .unwrap();
        // w h e n
        let a = check_offline_answer(&ex, "  i HAVE   a car.  ", 5);
        // t h e n
        assert_eq!(a.score, 100);
        assert_eq!(a.mastered, ["article"]);
        assert_eq!(a.assessed_at, 5);
        assert!(a.summary.starts_with("Correct"));
    }

    #[test]
    fn partial_answer_scores_overlap() {
        // g i v e n
        let lang = tag("en-GB");
        let ex = offline_exercise(
            &lang,
            &[concept("en-GB", "article", "I have car", "I have a car", 0)],
            0,
        )
        .unwrap();
        // w h e n
        let a = check_offline_answer(&ex, "I have car", 0);
        let blank = check_offline_answer(&ex, "   ", 0);
        // t h e n
        // 3 common tokens of 3 + 4: 2 × 3 / 7 = 0.857 → 86.
        assert_eq!(a.score, 86);
        assert!(a.mastered.is_empty());
        assert!(a.summary.contains("I have a car"));
        assert_eq!(blank.score, 0);
        assert!(blank.summary.starts_with("No answer"));
    }

    #[test]
    fn unspaced_scripts_compare_by_character() {
        // g i v e n
        let lang = tag("ja-JP");
        let ex = offline_exercise(
            &lang,
            &[concept(
                "ja-JP",
                "particle",
                "私が学生です",
                "私は学生です",
                0,
            )],
            0,
        )
        .unwrap();
        // w h e n
        let exact = check_offline_answer(&ex, "私は学生です。", 0);
        let wrong = check_offline_answer(&ex, "私が学生です", 0);
        // t h e n
        assert_eq!(exact.score, 100);
        // 5 of 6 characters shared: 2 × 5 / 12 = 0.833 → 83.
        assert_eq!(wrong.score, 83);
    }

    #[test]
    fn missing_reference_cannot_be_checked() {
        // g i v e n
        let mut ex = offline_exercise(
            &tag("en-GB"),
            &[concept("en-GB", "article", "I have car", "I have a car", 0)],
            0,
        )
        .unwrap();
        ex.reference = None;
        // w h e n
        let a = check_offline_answer(&ex, "anything", 0);
        // t h e n
        assert_eq!(a.score, 0);
        assert!(a.mastered.is_empty());
    }
}
