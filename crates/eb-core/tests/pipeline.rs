//! End-to-end tests of the core pipeline, offline. The model's reply is
//! written by hand from what `transform.prepare` produced, exactly as a host
//! adapter would receive it. Each test names the acceptance criterion it covers.

use eb_core::{Completion, Engine, Origin, Prepared};
use eb_domain::{
    Decision, GlossaryEntry, LearningLanguage, ModeLayers, ProfessionalContext, TransformMode, tag,
};
use serde_json::json;

const NOW: i64 = 1_800_000_000;

fn engine() -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::open(dir.path()).unwrap();
    let mut p = e.profile().clone();
    p.languages.explanation = tag("es-ES");
    p.languages.ui = tag("es-ES");
    p.languages.writing_target = tag("en-GB");
    p.languages.learning.push(LearningLanguage {
        tag: tag("ja-JP"),
        assistance: eb_domain::AssistanceLevel::Guided,
        goals: vec![],
        declared_level: None,
        paused: false,
    });
    e.set_profile(p).unwrap();
    (dir, e)
}

/// Prepares `text`, then answers as the model would: `rewrite` may use the
/// placeholders `{0}`, `{1}`… for the protected spans' tokens.
fn round_trip(
    e: &mut Engine,
    text: &str,
    reply: impl Fn(&[String]) -> String,
) -> eb_domain::TransformOutcome {
    match e.transform_prepare(text, NOW).unwrap() {
        Prepared::Skip(o) => *o,
        Prepared::Complete { pending, .. } => {
            let tokens: Vec<String> = pending.spans.iter().map(|s| s.token.clone()).collect();
            let raw = reply(&tokens);
            e.transform_finish(*pending, Completion::Answered { text: raw }, NOW)
                .unwrap()
        }
    }
}

fn model_reply(text: &str, findings: serde_json::Value) -> String {
    json!({ "text": text, "intent_preserved": true, "confidence": 0.95, "findings": findings })
        .to_string()
}

fn finding(original: &str, corrected: &str, concept: &str) -> serde_json::Value {
    json!({
        "category": "grammar", "severity": "error", "original": original, "corrected": corrected,
        "explanation": "En inglés no se usa «that» + sujeto tras «want».", "concept": concept
    })
}

#[test]
fn rewrites_and_restores_protected_spans_at_001_002_012() {
    // g i v e n
    let (_d, mut e) = engine();
    let text = "I want that you check why `saveUser()` fails in src/db/user.rs, see https://example.com/issue?id=7";
    // w h e n
    let out = round_trip(&mut e, text, |t| {
        model_reply(
            &format!(
                "I want you to check why {} fails in {}, see {}",
                t[0], t[1], t[2]
            ),
            json!([finding(
                "I want that you check",
                "I want you to check",
                "want-object-infinitive"
            )]),
        )
    });
    // t h e n
    assert_eq!(out.decision, Decision::Rewritten);
    assert_eq!(
        out.submit,
        "I want you to check why `saveUser()` fails in src/db/user.rs, see https://example.com/issue?id=7"
    );
    assert!(!out.diff.is_empty());
    assert_eq!(out.findings.len(), 1);
}

#[test]
fn lost_protected_span_keeps_the_original_at_012() {
    // g i v e n
    let (_d, mut e) = engine();
    let text = "Please fix the bug in `parse_config` quickly";
    // w h e n
    let out = round_trip(&mut e, text, |_| {
        model_reply("Please fix the bug in parse config quickly", json!([]))
    });
    // t h e n
    assert!(
        matches!(out.decision, Decision::OriginalKept { .. }),
        "{:?}",
        out.decision
    );
    assert_eq!(out.submit, text);
}

#[test]
fn doubtful_intent_is_not_submitted_at_002() {
    // g i v e n
    let (_d, mut e) = engine();
    let text = "Delete only the old logs, not the new ones";
    // w h e n
    let out = round_trip(&mut e, text, |_| {
        json!({ "text": "Delete the logs", "intent_preserved": false, "confidence": 0.4, "findings": [] }).to_string()
    });
    // t h e n
    assert!(matches!(out.decision, Decision::OriginalKept { .. }));
    assert_eq!(out.submit, text);
    assert_eq!(out.proposed.as_deref(), Some("Delete the logs"));
}

#[test]
fn provider_failure_and_garbage_fail_safe_at_029() {
    // g i v e n
    let (_d, mut e) = engine();
    let text = "Can you explain me how works this function?";
    // w h e n
    let failed = match e.transform_prepare(text, NOW).unwrap() {
        Prepared::Complete { pending, .. } => e
            .transform_finish(
                *pending,
                Completion::Failed {
                    reason: "api-error 529".into(),
                },
                NOW,
            )
            .unwrap(),
        Prepared::Skip(_) => panic!("expected a model call"),
    };
    let garbage = round_trip(&mut e, text, |_| "Sure! Here is your answer.".into());
    // t h e n
    for out in [failed, garbage] {
        assert!(matches!(out.decision, Decision::OriginalKept { .. }));
        assert_eq!(out.submit, text);
    }
}

#[test]
fn modes_review_and_off_at_005() {
    // g i v e n
    let (_d, mut e) = engine();
    let text = "Can you explain me how works this function?";
    // w h e n
    e.set("mode", "review").unwrap();
    let review = round_trip(&mut e, text, |_| {
        model_reply("Can you explain how this function works?", json!([]))
    });
    e.set("mode", "off").unwrap();
    let off = e.transform_prepare(text, NOW).unwrap();
    // t h e n
    assert!(matches!(review.decision, Decision::OriginalKept { .. }));
    assert_eq!(review.submit, text);
    assert_eq!(
        review.proposed.as_deref(),
        Some("Can you explain how this function works?")
    );
    assert!(matches!(off, Prepared::Skip(o) if matches!(o.decision, Decision::Skipped { .. })));
}

#[test]
fn a_project_mode_applies_only_inside_its_project_at_051() {
    // g i v e n
    let (_d, mut e) = engine();
    let text = "Can you explain me how works this function?";
    e.set_project_mode("/work/api", Some(TransformMode::Off))
        .unwrap();
    let api = ModeLayers {
        project: Some("/work/api".into()),
        ..ModeLayers::default()
    };
    let notes = ModeLayers {
        project: Some("/home/me/notes".into()),
        ..ModeLayers::default()
    };
    let session_on = ModeLayers {
        session: Some(TransformMode::Auto),
        ..api.clone()
    };
    // w h e n
    let in_api = e
        .transform_prepare_from(text, Origin::User, &api, NOW)
        .unwrap();
    let elsewhere = e
        .transform_prepare_from(text, Origin::User, &notes, NOW)
        .unwrap();
    let overridden = e
        .transform_prepare_from(text, Origin::User, &session_on, NOW)
        .unwrap();
    e.set_project_mode("/work/api", None).unwrap();
    let cleared = e
        .transform_prepare_from(text, Origin::User, &api, NOW)
        .unwrap();
    // t h e n
    assert!(matches!(&in_api, Prepared::Skip(o)
        if matches!(&o.decision, Decision::Skipped { reason } if reason.contains("this project"))));
    assert!(matches!(elsewhere, Prepared::Complete { .. }));
    assert!(matches!(overridden, Prepared::Complete { .. }));
    assert!(matches!(cleared, Prepared::Complete { .. }));
    assert!(
        e.set_project_mode("relative/dir", Some(TransformMode::Off))
            .is_err()
    );
}

#[test]
fn code_only_and_empty_prompts_are_skipped() {
    // g i v e n
    let (_d, e) = engine();
    // w h e n
    let code = e
        .transform_prepare("```rust\nfn main() {}\n```", NOW)
        .unwrap();
    let empty = e.transform_prepare("   ", NOW).unwrap();
    // t h e n
    assert!(matches!(code, Prepared::Skip(_)));
    assert!(matches!(empty, Prepared::Skip(_)));
}

#[test]
fn recurring_mistakes_are_tracked_per_language_at_009_014_015() {
    // g i v e n
    let (_d, mut e) = engine();
    let en = "I want that you review this pull request before the meeting tomorrow";
    let ja = "明日の会議の前にこのプルリクエストをレビューしてほしいです";
    // w h e n
    for _ in 0..2 {
        round_trip(&mut e, en, |_| {
            model_reply(
                "I want you to review this pull request before the meeting tomorrow",
                json!([finding(
                    "I want that you review",
                    "I want you to review",
                    "want-object-infinitive"
                )]),
            )
        });
    }
    round_trip(&mut e, ja, |_| {
        model_reply(
            "I would like you to review this pull request before tomorrow's meeting",
            json!([{ "category": "translation", "severity": "style", "original": "レビューしてほしい",
                     "corrected": "I would like you to review", "explanation": "Traducción.", "concept": "translation" }]),
        )
    });
    // t h e n
    let en_concepts = e.store().concepts(&tag("en-GB")).unwrap();
    let ja_concepts = e.store().concepts(&tag("ja-JP")).unwrap();
    assert_eq!(en_concepts.len(), 1);
    assert_eq!(en_concepts[0].count, 2);
    assert!(
        ja_concepts.is_empty(),
        "translation is not a mistake: {ja_concepts:?}"
    );
    assert!(e.store().totals(&tag("ja-JP")).unwrap().words > 0);
    assert_eq!(e.progress(None, NOW).unwrap().len(), 2);
}

#[test]
fn uncertain_detection_records_nothing_for_learning_at_030() {
    // g i v e n
    let (_d, mut e) = engine();
    // w h e n
    let out = round_trip(&mut e, "ok thx", |_| {
        model_reply(
            "OK, thanks",
            json!([finding("thx", "thanks", "informal-abbreviation")]),
        )
    });
    // t h e n
    assert!(out.detection.uncertain);
    assert!(e.store().concepts(&tag("en-GB")).unwrap().is_empty());
}

#[test]
fn a_language_the_model_confirms_counts_for_learning_at_030() {
    // g i v e n
    let (_d, mut e) = engine();
    let text = "hi mate how ar yo";
    let Prepared::Complete { request, .. } = e.transform_prepare(text, NOW).unwrap() else {
        panic!("expected a model step");
    };
    // w h e n
    let out = round_trip(&mut e, text, |_| {
        json!({
            "text": "Hi mate, how are you?", "language": "en", "intent_preserved": true,
            "confidence": 0.95, "findings": [finding("how ar yo", "how are you", "spelling-typo")]
        })
        .to_string()
    });
    // t h e n
    assert!(request.system.contains("Findings: list each correction"));
    assert_eq!(out.detection.language, Some(tag("en")));
    assert!(!out.detection.uncertain);
    assert!(out.detection.confirmed_by_model);
    assert!(eb_core::render::outcome(Some(&out)).contains("Diff ("));
    let concepts = e.store().concepts(&tag("en-GB")).unwrap();
    assert_eq!(concepts.len(), 1);
    assert_eq!(concepts[0].concept, "spelling-typo");
}

#[test]
fn glossary_terms_are_never_penalised_at_031_013() {
    // g i v e n
    let (_d, mut e) = engine();
    let mut p = e.profile().clone();
    for (id, term) in [("medicine", "tachyarrhythmia"), ("law", "estoppel")] {
        p.contexts.push(ProfessionalContext {
            id: id.into(),
            name: id.into(),
            industry: None,
            profession: None,
            role: None,
            domain: None,
            formality: eb_domain::Formality::Formal,
            glossary: vec![GlossaryEntry {
                term: term.into(),
                note: None,
                case_sensitive: false,
            }],
            style_notes: vec![],
            objectives: vec![],
            examples: vec![],
        });
    }
    p.active_context = Some("medicine".into());
    e.set_profile(p).unwrap();
    let text = "The patient presented a tachyarrhythmia that we must to monitor closely every hour";
    // w h e n
    let out = round_trip(&mut e, text, |t| {
        model_reply(
            &format!(
                "The patient presented with a {} that we must monitor closely every hour",
                t[0]
            ),
            json!([
                { "category": "spelling", "severity": "error", "original": "tachyarrhythmia",
                  "corrected": "tachycardia", "explanation": "x", "concept": "medical-term" },
                finding("must to monitor", "must monitor", "modal-bare-infinitive")
            ]),
        )
    });
    e.set("context", "law").unwrap();
    // t h e n
    assert_eq!(out.decision, Decision::Rewritten);
    assert!(out.submit.contains("tachyarrhythmia"));
    assert_eq!(out.findings.len(), 1);
    assert_eq!(out.findings[0].concept, "modal-bare-infinitive");
    assert_eq!(e.profile().active_context.as_deref(), Some("law"));
}

#[test]
fn local_variant_rules_flag_american_spelling_for_en_gb_at_017() {
    // g i v e n
    let (_d, mut e) = engine();
    let text = "Please change the color of the header and organize the menu items";
    // w h e n
    let out = round_trip(&mut e, text, |_| {
        model_reply(
            "Please change the colour of the header and organise the menu items",
            json!([]),
        )
    });
    // t h e n
    assert_eq!(out.decision, Decision::Rewritten);
    assert!(
        out.findings
            .iter()
            .any(|f| f.original.eq_ignore_ascii_case("color"))
    );
}

#[test]
fn store_text_off_keeps_no_prompt_text_at_039_028() {
    // g i v e n
    let (_d, mut e) = engine();
    e.set("store_text", "off").unwrap();
    let text = "CANARY-7731 I want that you check the deployment";
    // w h e n
    round_trip(&mut e, text, |_| {
        model_reply(
            "CANARY-7731 I want you to check the deployment",
            json!([finding(
                "I want that you check",
                "I want you to check",
                "want-object-infinitive"
            )]),
        )
    });
    // t h e n
    let last = e.store().last_transform().unwrap().unwrap();
    assert!(last.original.is_empty());
    let export = e.export().unwrap().to_string();
    assert!(!export.contains("CANARY-7731"), "export leaked prompt text");
    let concepts = e.store().concepts(&tag("en-GB")).unwrap();
    assert!(concepts.iter().all(|c| c.last_original.is_empty()));
}

#[test]
fn export_and_delete_all_local_data_at_032() {
    // g i v e n
    let (dir, mut e) = engine();
    round_trip(
        &mut e,
        "I want that you check the deployment logs for errors",
        |_| {
            model_reply(
                "I want you to check the deployment logs for errors",
                json!([]),
            )
        },
    );
    // w h e n
    let export = e.export().unwrap();
    e.delete_all_data().unwrap();
    // t h e n
    assert!(export.get("profile").is_some());
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .map(|r| r.filter_map(Result::ok).map(|f| f.file_name()).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "files left behind: {left:?}");
}

#[test]
fn unlearning_keeps_history_at_015() {
    // g i v e n
    let (_d, mut e) = engine();
    round_trip(
        &mut e,
        "I want that you review this pull request before the meeting",
        |_| {
            model_reply(
                "I want you to review this pull request before the meeting",
                json!([finding(
                    "I want that you review",
                    "I want you to review",
                    "want-object-infinitive"
                )]),
            )
        },
    );
    // w h e n
    e.set("unlearn", "en-GB").unwrap();
    e.set("learn", "en-GB").unwrap();
    // t h e n
    assert_eq!(e.store().concepts(&tag("en-GB")).unwrap().len(), 1);
}

#[test]
fn offline_challenge_from_history_at_011() {
    // g i v e n
    let (_d, mut e) = engine();
    round_trip(
        &mut e,
        "I want that you review this pull request before the meeting",
        |_| {
            model_reply(
                "I want you to review this pull request before the meeting",
                json!([finding(
                    "I want that you review",
                    "I want you to review",
                    "want-object-infinitive"
                )]),
            )
        },
    );
    // w h e n
    let later = NOW + 2 * 86_400;
    let exercise = match e
        .challenge_prepare(Some(&tag("en-GB")), None, None, later)
        .unwrap()
    {
        eb_core::challenge::Step::Ready(x) => x,
        eb_core::challenge::Step::Complete { .. } => panic!("expected an offline exercise"),
    };
    let assessment = match e
        .assess_prepare(
            exercise.id,
            "I want you to review this pull request before the meeting",
            later,
        )
        .unwrap()
    {
        eb_core::challenge::Step::Ready(a) => a,
        eb_core::challenge::Step::Complete { .. } => panic!("expected local assessment"),
    };
    // t h e n
    assert_eq!(exercise.generated_by, "local");
    // The whole sentence, not just the recorded fragment.
    assert_eq!(
        exercise.material.as_deref(),
        Some("I want that you review this pull request before the meeting")
    );
    assert!(assessment.score >= 90, "{assessment:?}");
    assert!(e.store().concepts(&tag("en-GB")).unwrap()[0].box_level >= 2);
}

#[test]
fn offline_exercise_uses_the_sentence_and_every_fix_in_it_at_011() {
    // g i v e n
    let (_d, mut e) = engine();
    round_trip(
        &mut e,
        "Hello team. Can you explain me how works the deploy? Thanks.",
        |_| {
            model_reply(
                "Hello team. Can you explain to me how the deploy works? Thanks.",
                json!([
                    finding("explain me", "explain to me", "explain-requires-to"),
                    finding(
                        "how works the deploy",
                        "how the deploy works",
                        "indirect-question-word-order"
                    ),
                ]),
            )
        },
    );
    // w h e n
    let later = NOW + 2 * 86_400;
    let exercise = match e
        .challenge_prepare(Some(&tag("en-GB")), None, None, later)
        .unwrap()
    {
        eb_core::challenge::Step::Ready(x) => x,
        eb_core::challenge::Step::Complete { .. } => panic!("expected an offline exercise"),
    };
    // t h e n
    assert_eq!(
        exercise.material.as_deref(),
        Some("Can you explain me how works the deploy?")
    );
    assert_eq!(
        exercise.reference.as_deref(),
        Some("Can you explain to me how the deploy works?")
    );
    // Instructions follow the explanation language (es-ES in these tests).
    assert!(
        exercise.instructions.contains("con 2 errores"),
        "{}",
        exercise.instructions
    );
}

#[test]
fn without_stored_text_no_sentence_is_kept_or_sent_at_011() {
    // g i v e n
    let (_d, mut e) = engine();
    e.set("store_text", "off").unwrap();
    round_trip(&mut e, "Can you explain me the plan?", |_| {
        model_reply(
            "Can you explain to me the plan?",
            json!([finding(
                "explain me",
                "explain to me",
                "explain-requires-to"
            )]),
        )
    });
    // w h e n
    let later = NOW + 2 * 86_400;
    let step = e
        .challenge_prepare(Some(&tag("en-GB")), None, None, later)
        .unwrap();
    // t h e n
    // No text was stored, so there is nothing to build an offline exercise
    // from: the model makes one, and its request carries none of the prompt.
    match step {
        eb_core::challenge::Step::Complete { request, .. } => {
            assert!(!request.prompt.contains("explain me the plan"));
            assert!(!request.prompt.contains("explain me"));
        }
        eb_core::challenge::Step::Ready(x) => panic!("unexpected offline exercise {x:?}"),
    }
}

#[test]
fn mode_is_respected_by_language_dimensions_at_016() {
    // g i v e n
    let (_d, mut e) = engine();
    // w h e n
    e.set("target", "fr-FR").unwrap();
    // t h e n
    let l = &e.profile().languages;
    assert_eq!(l.writing_target, tag("fr-FR"));
    assert_eq!(l.explanation, tag("es-ES"));
    assert_eq!(l.ui, tag("es-ES"));
    assert_eq!(e.profile().mode, TransformMode::Auto);
}
