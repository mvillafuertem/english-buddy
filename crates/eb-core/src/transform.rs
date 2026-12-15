//! Prompt transformation (FR transform; AT-001…005, AT-012, AT-029–031).
//!
//! Two phases so a host can run the model call with its own client
//! (ADR-0001): `prepare` decides whether a call is needed and builds it;
//! `finish` validates the reply and decides what is submitted (ADR-0002).
//! `run` chains both with a provider the core runs itself.

use serde::{Deserialize, Serialize};

use eb_domain::{
    AssistanceLevel, Decision, Detection, Finding, FindingCategory, LanguageTag, ModeLayers,
    ModeSource, ProviderInfo, Timestamp, TransformMode, TransformOutcome,
};
use eb_providers::ModelRequest;
use eb_providers::{TransformTask, parse_transform_reply, transform_request};
use eb_text::protect::{ProtectedSpan, prose_words, protect, restore};

use crate::engine::{CoreError, CoreResult, Engine};

/// What the host passes back to `finish` unchanged. It holds the masked text
/// and spans, so it is as sensitive as the prompt itself: it lives only in the
/// adapter's memory for the duration of one submission.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pending {
    pub original: String,
    pub spans: Vec<ProtectedSpan>,
    pub detection: Detection,
    pub target: LanguageTag,
    /// The learning language the writing counts towards, if any.
    pub learning: Option<LanguageTag>,
    pub words: u64,
    pub mode: TransformMode,
    pub local_findings: Vec<Finding>,
    pub provider: ProviderInfo,
    pub glossary: Vec<String>,
}

/// The host's model call, as `{ok: true, text}` or `{ok: false, reason}` on
/// the wire (serde cannot tag on a JSON boolean; see `from_json`).
#[derive(Debug, Clone, PartialEq)]
pub enum Completion {
    Answered { text: String },
    Failed { reason: String },
}

impl Completion {
    pub fn from_json(value: &serde_json::Value) -> CoreResult<Completion> {
        let ok = value
            .get("ok")
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(|| CoreError::Invalid("completion.ok must be a boolean".into()))?;
        let field = |name: &str| {
            value
                .get(name)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| CoreError::Invalid(format!("completion.{name} must be a string")))
        };
        Ok(if ok {
            Completion::Answered {
                text: field("text")?,
            }
        } else {
            Completion::Failed {
                reason: field("reason")?,
            }
        })
    }
}

/// Who wrote the prompt, as far as the host can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Typed by a person.
    User,
    /// Sent by a script or SDK host (`claude -p`).
    Scripted,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Prepared {
    Skip(Box<TransformOutcome>),
    Complete {
        request: ModelRequest,
        pending: Box<Pending>,
    },
}

/// Same-language rewrites outside this length ratio are treated as suspect.
const SAME_LANGUAGE_RATIO: (f64, f64) = (0.5, 2.0);

impl Engine {
    pub fn transform_prepare(&self, text: &str, now: Timestamp) -> CoreResult<Prepared> {
        self.transform_prepare_from(text, Origin::User, &ModeLayers::default(), now)
    }

    /// `layers` are the mode levels the host knows (ADR-0003); the mode in
    /// force is `Profile::effective_mode`.
    pub fn transform_prepare_from(
        &self,
        text: &str,
        origin: Origin,
        layers: &ModeLayers,
        now: Timestamp,
    ) -> CoreResult<Prepared> {
        let _ = now;
        let profile = self.profile();
        let target = profile.languages.writing_target.clone();
        let skip = |reason: &str, detection: Detection| {
            Ok(Prepared::Skip(Box::new(skipped(
                text,
                reason,
                detection,
                target.clone(),
            ))))
        };
        let (mode, source) = profile.effective_mode(layers);
        if mode == TransformMode::Off {
            return skip(off_reason(source), empty_detection());
        }
        if origin == Origin::Scripted && !profile.scripted_prompts {
            return skip(
                "scripted prompt (enable with: ebuddy set scripted_prompts on)",
                empty_detection(),
            );
        }
        if text.trim().is_empty() {
            return skip("empty prompt", empty_detection());
        }
        if text.len() > MAX_PROMPT_BYTES {
            return skip("prompt too long to transform safely", empty_detection());
        }
        let context = profile.active_context();
        let glossary = context.map(|c| c.glossary.clone()).unwrap_or_default();
        let protected = protect(text, &glossary);
        let words = prose_words(&protected.masked) as u64;
        if words == 0 {
            return skip("only code or structured content", empty_detection());
        }
        let detection = match &profile.languages.input {
            eb_domain::InputLanguage::Fixed(tag) => Detection {
                confirmed_by_model: false,
                language: Some(tag.base()),
                confidence: 1.0,
                uncertain: false,
                mixed: false,
                candidates: vec![],
            },
            eb_domain::InputLanguage::Auto => eb_text::detect::detect(&protected.masked),
        };
        // Learning counts only when the language is known with confidence and
        // is one the user is learning (MULTILINGUAL_ARCHITECTURE: uncertain
        // detection never feeds the learning model).
        let learning = match (&detection.language, detection.uncertain || detection.mixed) {
            (Some(lang), false) => profile
                .learning_for(lang)
                .filter(|l| !l.paused)
                .map(|l| l.tag.clone()),
            _ => None,
        };
        let assistance = learning
            .as_ref()
            .and_then(|tag| profile.learning_for(tag))
            .map_or(AssistanceLevel::Full, |l| l.assistance);
        let local_findings = match &detection.language {
            Some(lang) if lang.same_language(&target) => eb_text::variants::variant_findings(
                &protected.masked,
                &target,
                &profile.languages.explanation,
            ),
            _ => vec![],
        };
        let tokens: Vec<String> = protected.spans.iter().map(|s| s.token.clone()).collect();
        let task = TransformTask {
            masked_text: &protected.masked,
            tokens: &tokens,
            detected: &detection,
            target: &target,
            explanation: &profile.languages.explanation,
            // Corrections are asked for when the text counts for learning, and
            // when its language is uncertain: the reply's `language` may place
            // it, and the corrections are worth showing either way.
            findings: learning.is_some() || (detection.uncertain && !detection.mixed),
            assistance,
            context,
        };
        let request = transform_request(&task, &profile.provider);
        let pending = Pending {
            original: text.to_owned(),
            spans: protected.spans,
            detection,
            target,
            learning,
            words,
            mode,
            local_findings,
            provider: self.provider_info(),
            glossary: glossary.iter().map(|g| g.term.clone()).collect(),
        };
        Ok(Prepared::Complete {
            request,
            pending: Box::new(pending),
        })
    }

    pub fn transform_finish(
        &mut self,
        mut pending: Pending,
        completion: Completion,
        now: Timestamp,
    ) -> CoreResult<TransformOutcome> {
        let outcome = decide(&pending, completion, self.profile().provider.min_confidence);
        // A language the model confirmed counts for learning like a certain
        // local detection would have (see `with_model_language`).
        if outcome.detection.confirmed_by_model && pending.learning.is_none() {
            pending.learning = outcome.detection.language.as_ref().and_then(|lang| {
                self.profile()
                    .learning_for(lang)
                    .filter(|l| !l.paused)
                    .map(|l| l.tag.clone())
            });
        }
        self.record(&pending, outcome, now)
    }

    /// Single phase, with a provider the core runs itself.
    pub fn transform_run(&mut self, text: &str, now: Timestamp) -> CoreResult<TransformOutcome> {
        self.transform_run_from(text, Origin::User, &ModeLayers::default(), now)
    }

    pub fn transform_run_from(
        &mut self,
        text: &str,
        origin: Origin,
        layers: &ModeLayers,
        now: Timestamp,
    ) -> CoreResult<TransformOutcome> {
        match self.transform_prepare_from(text, origin, layers, now)? {
            Prepared::Skip(outcome) => Ok(*outcome),
            Prepared::Complete { request, pending } => {
                let provider = self.provider()?;
                let completion = match provider.complete(&request) {
                    Ok(text) => Completion::Answered { text },
                    Err(e) => Completion::Failed {
                        reason: e.to_string(),
                    },
                };
                self.transform_finish(*pending, completion, now)
            }
        }
    }

    fn record(
        &mut self,
        pending: &Pending,
        mut outcome: TransformOutcome,
        now: Timestamp,
    ) -> CoreResult<TransformOutcome> {
        let store_text = self.profile().privacy.store_text;
        // One IMMEDIATE transaction per record: the totals are read, changed
        // and written back, so two sessions recording at once must not
        // interleave (lost updates), and one lock and one sync are cheaper
        // than one per statement under concurrent writers.
        let id = self
            .store()
            .in_write_transaction(|store| -> CoreResult<i64> {
                if let Some(lang) = &pending.learning {
                    let counted: Vec<Finding> = outcome
                        .findings
                        .iter()
                        .filter(|f| f.category != FindingCategory::Translation)
                        .cloned()
                        .collect();
                    let mut totals = store.totals(lang)?;
                    // Snapshot every 25 prompts so recommendations can see a trend.
                    if totals.prompts > 0 && totals.prompts % 25 == 0 {
                        totals = eb_learning::checkpoint(&totals);
                    }
                    let totals = eb_learning::add_observation(&totals, pending.words, &counted);
                    store.save_totals(lang, &totals)?;
                    let existing = store.concepts(lang)?;
                    for finding in &counted {
                        let prev = existing
                            .iter()
                            .find(|c| c.concept == finding.concept)
                            .cloned();
                        let mut stats = eb_learning::observe(prev, lang, finding, now);
                        if !store_text {
                            // Examples quote the user's writing; keep only the concept.
                            stats.last_original.clear();
                            stats.last_corrected.clear();
                        }
                        store.upsert_concept(&stats)?;
                    }
                    // Concepts that did not recur in this writing may slowly graduate.
                    for stats in existing {
                        if !counted.iter().any(|f| f.concept == stats.concept) {
                            let next = eb_learning::decay_unseen(stats.clone(), pending.words, now);
                            if next != stats {
                                store.upsert_concept(&next)?;
                            }
                        }
                    }
                }
                Ok(store.record_transform(&outcome, now, store_text)?)
            })?;
        outcome.record_id = Some(id);
        // Retention is housekeeping: the next record retries it, and a failure
        // here must not report a transformation that was stored as failed.
        let _ = self.purge_expired(now);
        Ok(outcome)
    }
}

pub const MAX_PROMPT_BYTES: usize = 200_000;

/// The pure decision (ADR-0002): what is submitted, and why.
pub fn decide(pending: &Pending, completion: Completion, min_confidence: f32) -> TransformOutcome {
    let kept =
        |detection: Detection, reason: String, proposed: Option<String>, findings: Vec<Finding>| {
            let diff = proposed
                .as_deref()
                .map(|p| eb_text::diff::word_diff(&pending.original, p))
                .unwrap_or_default();
            TransformOutcome {
                decision: Decision::OriginalKept { reason },
                original: pending.original.clone(),
                submit: pending.original.clone(),
                proposed,
                detection,
                target: pending.target.clone(),
                findings,
                diff,
                provider: Some(pending.provider.clone()),
                record_id: None,
            }
        };
    let raw = match completion {
        Completion::Answered { text } => text,
        Completion::Failed { reason } => {
            return kept(
                pending.detection.clone(),
                format!(
                    "the language model did not answer ({})",
                    truncate(&reason, 120)
                ),
                None,
                pending.local_findings.clone(),
            );
        }
    };
    let reply = match parse_transform_reply(&raw) {
        Ok(r) => r,
        Err(_) => {
            return kept(
                pending.detection.clone(),
                "the language model's reply could not be read".into(),
                None,
                pending.local_findings.clone(),
            );
        }
    };
    let detection = with_model_language(&pending.detection, reply.language.as_ref());
    let restored = match restore(&reply.text, &pending.spans) {
        Ok(t) => t,
        Err(_) => {
            return kept(
                detection,
                "the rewrite lost or altered protected code, links or terms".into(),
                None,
                pending.local_findings.clone(),
            );
        }
    };
    let findings = merge_findings(
        clean_findings(reply.findings, &pending.spans, &pending.glossary),
        &pending.local_findings,
    );
    let same_language = detection
        .language
        .as_ref()
        .is_some_and(|l| l.same_language(&pending.target));
    if same_language && !within_ratio(&pending.original, &restored) {
        return kept(
            detection,
            "the rewrite changed the length too much to be a correction".into(),
            Some(restored),
            findings,
        );
    }
    if !reply.intent_preserved || reply.confidence < min_confidence {
        let why = reply
            .notes
            .as_deref()
            .map(|n| format!(": {}", truncate(n, 160)))
            .unwrap_or_default();
        return kept(
            detection,
            format!("the rewrite might change your meaning{why}"),
            Some(restored),
            findings,
        );
    }
    let diff = eb_text::diff::word_diff(&pending.original, &restored);
    let unchanged = restored == pending.original;
    let (decision, submit, proposed) = if unchanged {
        (Decision::Unchanged, pending.original.clone(), None)
    } else if pending.mode == TransformMode::Review {
        (
            Decision::OriginalKept {
                reason: "review mode, corrections in /buddy diff".into(),
            },
            pending.original.clone(),
            Some(restored),
        )
    } else {
        (Decision::Rewritten, restored, None)
    };
    TransformOutcome {
        decision,
        original: pending.original.clone(),
        submit,
        proposed,
        detection,
        target: pending.target.clone(),
        findings,
        diff,
        provider: Some(pending.provider.clone()),
        record_id: None,
    }
}

/// Local detection is a heuristic that fails on short texts (`hi mate how ar
/// yo` ties Catalan, English and Spanish). When it is uncertain (and not
/// mixed), the language the model names in its reply settles it: the outcome
/// is not shown as a translation from a language the user never wrote, and
/// the writing counts for learning (FR-054). With no language from the model
/// the detection stays uncertain and nothing is recorded (AT-030).
fn with_model_language(local: &Detection, model: Option<&LanguageTag>) -> Detection {
    match model {
        Some(lang) if local.uncertain && !local.mixed => Detection {
            language: Some(lang.clone()),
            uncertain: false,
            confirmed_by_model: true,
            ..local.clone()
        },
        _ => local.clone(),
    }
}

/// Drops findings about protected content or glossary terms (AT-012, AT-031)
/// and replaces any tokens in the remaining ones with what they stand for.
fn clean_findings(
    findings: Vec<Finding>,
    spans: &[ProtectedSpan],
    glossary: &[String],
) -> Vec<Finding> {
    let unmask = |s: &str| {
        let mut out = s.to_owned();
        for span in spans {
            out = out.replace(&span.token, &span.original);
        }
        out
    };
    findings
        .into_iter()
        .filter(|f| {
            let original = unmask(&f.original);
            let about_protected = spans
                .iter()
                .any(|s| s.original.trim() == original.trim() || f.original.contains(&s.token));
            let about_glossary = glossary
                .iter()
                .any(|g| g.eq_ignore_ascii_case(original.trim()));
            !about_protected && !about_glossary && !original.trim().is_empty()
        })
        .map(|f| Finding {
            original: unmask(&f.original),
            corrected: unmask(&f.corrected),
            example: f.example.as_deref().map(unmask),
            ..f
        })
        .collect()
}

fn merge_findings(mut provider: Vec<Finding>, local: &[Finding]) -> Vec<Finding> {
    for l in local {
        let dup = provider.iter().any(|p| {
            p.original.eq_ignore_ascii_case(&l.original)
                && p.corrected.eq_ignore_ascii_case(&l.corrected)
        });
        if !dup {
            provider.push(l.clone());
        }
    }
    provider
}

fn within_ratio(original: &str, rewrite: &str) -> bool {
    let a = original.chars().count().max(1) as f64;
    let b = rewrite.chars().count() as f64;
    // Very short prompts may legitimately double; allow 20 characters slack.
    let ratio = b / a;
    (ratio >= SAME_LANGUAGE_RATIO.0 && ratio <= SAME_LANGUAGE_RATIO.1) || (b - a).abs() <= 20.0
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        let mut t: String = s.chars().take(max).collect();
        t.push('…');
        t
    }
}

/// Why nothing was processed, naming the level that turned it off and how
/// to undo it there.
fn off_reason(source: ModeSource) -> &'static str {
    match source {
        ModeSource::Session => "off for this session (/buddy mode default to undo)",
        ModeSource::Project => "off for this project (/buddy mode default --project to undo)",
        ModeSource::User => "off in your user settings (/config → English Buddy → Mode)",
        ModeSource::Profile => "automatic transformation is off (/buddy set mode auto to resume)",
    }
}

fn empty_detection() -> Detection {
    Detection {
        confirmed_by_model: false,
        language: None,
        confidence: 0.0,
        uncertain: true,
        mixed: false,
        candidates: vec![],
    }
}

fn skipped(
    text: &str,
    reason: &str,
    detection: Detection,
    target: LanguageTag,
) -> TransformOutcome {
    TransformOutcome {
        decision: Decision::Skipped {
            reason: reason.to_owned(),
        },
        original: text.to_owned(),
        submit: text.to_owned(),
        proposed: None,
        detection,
        target,
        findings: vec![],
        diff: vec![],
        provider: None,
        record_id: None,
    }
}
