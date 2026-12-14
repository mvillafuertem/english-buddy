//! Challenge mode (AT-011): exercises per learning language, built offline
//! from the user's own mistakes when possible, otherwise by the provider;
//! answers assessed locally or by the provider, feeding the review schedule.

use serde::{Deserialize, Serialize};

use eb_domain::{Assessment, Exercise, ExerciseKind, FindingCategory, LanguageTag, Timestamp};
use eb_providers::ModelRequest;
use eb_providers::{
    assessment_request, exercise_request, parse_assessment_reply_for, parse_exercise_reply,
};

use crate::engine::{CoreError, CoreResult, Engine};
use crate::transform::Completion;

/// How many recent transformations are searched for a mistake's sentence.
const RECENT_FOR_SENTENCES: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExercisePending {
    pub language: LanguageTag,
    pub kind: ExerciseKind,
    pub generated_by: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssessmentPending {
    pub exercise_id: i64,
    pub answer: String,
}

const CHALLENGE_TIMEOUT_MS: u64 = 45_000;

pub enum Step<P, T> {
    Ready(T),
    Complete { request: ModelRequest, pending: P },
}

impl Engine {
    /// The learning language to use: the one asked for, else the first that
    /// is not paused.
    pub fn pick_learning_language(&self, asked: Option<&LanguageTag>) -> CoreResult<LanguageTag> {
        let langs = &self.profile().languages.learning;
        match asked {
            Some(tag) => langs
                .iter()
                .find(|l| l.tag == *tag)
                .or_else(|| langs.iter().find(|l| l.tag.same_language(tag)))
                .map(|l| l.tag.clone())
                .ok_or_else(|| {
                    CoreError::NotFound(format!("{tag} is not one of your learning languages"))
                }),
            None => langs
                .iter()
                .find(|l| !l.paused)
                .map(|l| l.tag.clone())
                .ok_or_else(|| {
                    CoreError::NotFound(
                        "no learning language configured (/buddy set learn <tag>)".into(),
                    )
                }),
        }
    }

    /// An offline exercise first holds only the fragment a finding recorded
    /// (`explain me`). When the prompt it came from is still in the history,
    /// the exercise becomes the whole sentence, and the reference applies
    /// every correction recorded in that sentence. Without stored text
    /// (`store_text off`, or purged by retention) the fragment stays.
    /// Returns how many recorded mistakes the material holds.
    fn widen_to_sentence(
        &self,
        exercise: &mut Exercise,
        language: &LanguageTag,
    ) -> CoreResult<usize> {
        let (Some(concept), Some(fragment)) = (exercise.targets.first(), exercise.material.clone())
        else {
            return Ok(1);
        };
        for outcome in self.store().recent_transforms(RECENT_FOR_SENTENCES)? {
            let same_language = outcome
                .detection
                .language
                .as_ref()
                .is_some_and(|l| l.same_language(language));
            let Some(hit) = outcome
                .findings
                .iter()
                .find(|f| f.concept == *concept && f.original.trim() == fragment.trim())
            else {
                continue;
            };
            if !same_language {
                continue;
            }
            let Some(sentence) = eb_text::sentence::sentence_with(&outcome.original, &hit.original)
            else {
                continue;
            };
            let fixes: Vec<(&str, &str)> = outcome
                .findings
                .iter()
                .filter(|f| f.category != FindingCategory::Translation)
                .filter(|f| !f.original.trim().is_empty() && sentence.contains(f.original.as_str()))
                .map(|f| (f.original.as_str(), f.corrected.as_str()))
                .collect();
            let corrected = eb_text::sentence::apply_fixes(sentence, &fixes);
            if corrected == sentence {
                continue;
            }
            exercise.material = Some(sentence.to_owned());
            exercise.reference = Some(corrected);
            return Ok(fixes.len());
        }
        Ok(1)
    }

    pub fn challenge_prepare(
        &self,
        language: Option<&LanguageTag>,
        kind: Option<ExerciseKind>,
        topic: Option<&str>,
        now: Timestamp,
    ) -> CoreResult<Step<ExercisePending, Exercise>> {
        let language = self.pick_learning_language(language)?;
        let concepts = self.store().concepts(&language)?;
        let wants_rewrite = matches!(kind, None | Some(ExerciseKind::Rewriting));
        if wants_rewrite && topic.is_none() {
            let due: Vec<_> = concepts
                .iter()
                .filter(|c| eb_learning::is_due(c, now))
                .cloned()
                .collect();
            let pool = if due.is_empty() && kind.is_some() {
                &concepts
            } else {
                &due
            };
            if let Some(mut exercise) = eb_learning::offline_exercise(&language, pool, now) {
                let mistakes = self.widen_to_sentence(&mut exercise, &language)?;
                if let Some(picked) = pool
                    .iter()
                    .find(|c| exercise.targets.first() == Some(&c.concept))
                {
                    exercise.instructions = crate::localise::offline_instructions(
                        &self.profile().languages.explanation,
                        picked.category,
                        mistakes,
                    );
                }
                exercise.id = self.store().save_exercise(&exercise)?;
                return Ok(Step::Ready(exercise));
            }
        }
        let kind = kind.unwrap_or(ExerciseKind::FreeWriting);
        let mut weaknesses = concepts;
        weaknesses.sort_by(|a, b| b.count.cmp(&a.count).then(b.last_seen.cmp(&a.last_seen)));
        weaknesses.truncate(5);
        let level = self
            .profile()
            .learning_for(&language)
            .and_then(|l| l.declared_level);
        let mut request = exercise_request(
            &language,
            &self.profile().languages.explanation,
            kind,
            topic,
            &weaknesses,
            self.profile().active_context(),
            level,
            &self.profile().provider,
        );
        // Generating an exercise is not on the submit path: allow longer.
        request.timeout_ms = request.timeout_ms.max(CHALLENGE_TIMEOUT_MS);
        let pending = ExercisePending {
            language,
            kind,
            generated_by: format!("{:?}", self.profile().provider.kind).to_lowercase(),
        };
        Ok(Step::Complete { request, pending })
    }

    pub fn challenge_finish(
        &self,
        pending: ExercisePending,
        completion: Completion,
        now: Timestamp,
    ) -> CoreResult<Exercise> {
        let raw = match completion {
            Completion::Answered { text } => text,
            Completion::Failed { reason } => {
                return Err(CoreError::Invalid(format!(
                    "the language model did not answer ({reason})"
                )));
            }
        };
        let mut exercise = parse_exercise_reply(
            &raw,
            &pending.language,
            pending.kind,
            now,
            &pending.generated_by,
        )
        .map_err(|e| CoreError::Invalid(format!("could not read the generated exercise: {e}")))?;
        exercise.id = self.store().save_exercise(&exercise)?;
        Ok(exercise)
    }

    pub fn assess_prepare(
        &self,
        exercise_id: i64,
        answer: &str,
        now: Timestamp,
    ) -> CoreResult<Step<AssessmentPending, Assessment>> {
        if answer.trim().is_empty() {
            return Err(CoreError::Invalid("the answer is empty".into()));
        }
        let exercise = self
            .store()
            .exercise(exercise_id)?
            .ok_or_else(|| CoreError::NotFound(format!("exercise {exercise_id}")))?;
        if exercise.generated_by == "local" && exercise.reference.is_some() {
            let mut assessment = eb_learning::check_offline_answer(&exercise, answer, now);
            if let Some(reference) = &exercise.reference {
                assessment.summary = crate::localise::offline_summary(
                    &self.profile().languages.explanation,
                    assessment.score,
                    reference,
                );
            }
            self.apply_assessment(&exercise, answer, &assessment, now)?;
            return Ok(Step::Ready(assessment));
        }
        let mut request = assessment_request(
            &exercise,
            answer,
            &self.profile().languages.explanation,
            &self.profile().provider,
        );
        request.timeout_ms = request.timeout_ms.max(CHALLENGE_TIMEOUT_MS);
        Ok(Step::Complete {
            request,
            pending: AssessmentPending {
                exercise_id,
                answer: answer.to_owned(),
            },
        })
    }

    pub fn assess_finish(
        &self,
        pending: AssessmentPending,
        completion: Completion,
        now: Timestamp,
    ) -> CoreResult<Assessment> {
        let exercise = self
            .store()
            .exercise(pending.exercise_id)?
            .ok_or_else(|| CoreError::NotFound(format!("exercise {}", pending.exercise_id)))?;
        let raw = match completion {
            Completion::Answered { text } => text,
            Completion::Failed { reason } => {
                return Err(CoreError::Invalid(format!(
                    "the language model did not answer ({reason})"
                )));
            }
        };
        let assessment = parse_assessment_reply_for(&raw, &exercise, now)
            .map_err(|e| CoreError::Invalid(format!("could not read the assessment: {e}")))?;
        self.apply_assessment(&exercise, &pending.answer, &assessment, now)?;
        Ok(assessment)
    }

    /// Stores the attempt and moves targeted concepts through the review
    /// boxes: mastered ones up, the rest back to box 1.
    fn apply_assessment(
        &self,
        exercise: &Exercise,
        answer: &str,
        assessment: &Assessment,
        now: Timestamp,
    ) -> CoreResult<()> {
        let store_text = self.profile().privacy.store_text;
        store_answer(
            self,
            exercise.id,
            store_text.then_some(answer),
            assessment,
            now,
        )?;
        let concepts = self.store().concepts(&exercise.language)?;
        for target in &exercise.targets {
            if let Some(stats) = concepts.iter().find(|c| &c.concept == target) {
                let correct = assessment.mastered.contains(target);
                self.store()
                    .upsert_concept(&eb_learning::review(stats.clone(), correct, now))?;
            }
        }
        for finding in &assessment.findings {
            let prev = concepts
                .iter()
                .find(|c| c.concept == finding.concept)
                .cloned();
            if prev.is_some() || !exercise.targets.contains(&finding.concept) {
                self.store().upsert_concept(&eb_learning::observe(
                    prev,
                    &exercise.language,
                    finding,
                    now,
                ))?;
            }
        }
        Ok(())
    }
}

fn store_answer(
    engine: &Engine,
    exercise_id: i64,
    answer: Option<&str>,
    assessment: &Assessment,
    now: Timestamp,
) -> CoreResult<()> {
    engine
        .store()
        .save_attempt(exercise_id, answer, assessment, now)?;
    Ok(())
}

pub fn parse_kind(s: &str) -> CoreResult<ExerciseKind> {
    serde_json::from_value(serde_json::Value::String(s.replace('-', "_")))
        .map_err(|_| CoreError::Invalid(format!(
            "unknown exercise kind `{s}` (free_writing, translation, rewriting, grammar, vocabulary, professional, conversation, reading)"
        )))
}
