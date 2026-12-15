//! The user's profile: independent language dimensions, learning languages,
//! professional contexts, transformation mode, provider and privacy settings.
//!
//! Every language dimension is a separate field (MULTILINGUAL_ARCHITECTURE §1):
//! UI, explanations, input, writing target, learning languages and known
//! languages never share a value implicitly.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::language::{LanguageTag, tag};

pub const PROFILE_VERSION: u32 = 1;

/// Longest project root kept in `project_modes`, in bytes (PATH_MAX on Linux).
pub const MAX_PROJECT_PATH: usize = 4096;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    #[serde(default = "profile_version")]
    pub version: u32,
    pub languages: LanguageSettings,
    #[serde(default)]
    pub contexts: Vec<ProfessionalContext>,
    /// Id of the active context; `None` means general writing.
    #[serde(default)]
    pub active_context: Option<String>,
    /// English Buddy's own mode: the last level, under any the host passes
    /// (`ModeLayers`, ADR-0003).
    #[serde(default)]
    pub mode: TransformMode,
    /// The mode chosen for a project, keyed by its absolute root. It lives in
    /// the user's data, never in the project, as Claude Code keeps its own
    /// per-project state. Left out when empty, so older versions still read
    /// the profile.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_modes: BTreeMap<String, TransformMode>,
    #[serde(default)]
    pub provider: ProviderSettings,
    #[serde(default)]
    pub privacy: PrivacySettings,
    /// Also transform prompts from scripts (`claude -p`, SDK hosts). Off by
    /// default so automation keeps its exact wording.
    #[serde(default)]
    pub scripted_prompts: bool,
}

fn profile_version() -> u32 {
    PROFILE_VERSION
}

/// Whether `root` can key `project_modes`: absolute on this platform, at most
/// `MAX_PROJECT_PATH` bytes and free of control characters.
pub fn is_project_root(root: &str) -> bool {
    root.len() <= MAX_PROJECT_PATH
        && !root.chars().any(char::is_control)
        && std::path::Path::new(root).is_absolute()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageSettings {
    /// Language of the product's own interface text.
    pub ui: LanguageTag,
    /// Language explanations of mistakes are written in.
    pub explanation: LanguageTag,
    /// What the user types in: detected, or fixed.
    #[serde(default)]
    pub input: InputLanguage,
    /// Language prompts are rewritten into before they reach the AI assistant.
    pub writing_target: LanguageTag,
    /// Languages being learned, each with its own progress and preferences.
    #[serde(default)]
    pub learning: Vec<LearningLanguage>,
    /// Other languages the user knows, with a self-declared level.
    #[serde(default)]
    pub known: Vec<KnownLanguage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "tag")]
pub enum InputLanguage {
    #[default]
    Auto,
    Fixed(LanguageTag),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LearningLanguage {
    pub tag: LanguageTag,
    #[serde(default)]
    pub assistance: AssistanceLevel,
    #[serde(default)]
    pub goals: Vec<String>,
    /// Self-declared starting level; the learning engine keeps its own estimate.
    #[serde(default)]
    pub declared_level: Option<Cefr>,
    /// Whether this language is paused (kept, but not offered in Challenge).
    #[serde(default)]
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownLanguage {
    pub tag: LanguageTag,
    pub level: Cefr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Cefr {
    A1,
    A2,
    B1,
    B2,
    C1,
    C2,
    Native,
}

/// How much the assistant intervenes for a learning language (LEARNING_ENGINE §4).
/// The user always chooses; the engine only recommends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssistanceLevel {
    /// Suggestions, automatic correction, translation and explanations.
    #[default]
    Full,
    /// Suggestions and short hints; explanations only for recurring mistakes.
    Guided,
    /// No live suggestions; feedback after submission only.
    Independent,
    /// No assistance while writing; exercises and assessment in Challenge mode.
    Challenge,
}

/// What happens when a prompt is submitted (ADR-0002).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransformMode {
    /// Rewrite into the writing target and submit the rewrite.
    #[default]
    Auto,
    /// Submit the original unchanged; record and show corrections afterwards.
    Review,
    /// Do nothing at all: no provider call, nothing stored.
    Off,
}

/// The mode levels only the host knows, most specific first, as Claude Code
/// orders its settings (ADR-0003). The project level itself is stored in the
/// profile; the host names the project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModeLayers {
    /// Chosen for this session only (`/buddy mode <mode>`).
    #[serde(default)]
    pub session: Option<TransformMode>,
    /// The session's project root, looked up in `Profile::project_modes`.
    #[serde(default)]
    pub project: Option<String>,
    /// The host's user setting (Claude Code: `pluginConfigs`, `/config`).
    #[serde(default)]
    pub user: Option<TransformMode>,
}

/// The level the mode in force comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeSource {
    Session,
    Project,
    User,
    /// `Profile::mode`, English Buddy's own setting.
    Profile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Formality {
    Casual,
    #[default]
    Neutral,
    Formal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfessionalContext {
    /// Stable id, `[a-z0-9-]`, unique in the profile.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub industry: Option<String>,
    #[serde(default)]
    pub profession: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub formality: Formality,
    /// Terms that must never be changed or counted as mistakes.
    #[serde(default)]
    pub glossary: Vec<GlossaryEntry>,
    #[serde(default)]
    pub style_notes: Vec<String>,
    #[serde(default)]
    pub objectives: Vec<String>,
    #[serde(default)]
    pub examples: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlossaryEntry {
    pub term: String,
    #[serde(default)]
    pub note: Option<String>,
    /// Acronyms and product names are usually case-sensitive.
    #[serde(default)]
    pub case_sensitive: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderSettings {
    /// Which provider handles transformations; see PROVIDER_ABSTRACTION.
    #[serde(default)]
    pub kind: ProviderKind,
    /// Model alias or id passed to the provider (`haiku`, `llama3.1:8b`, ...).
    #[serde(default = "default_model")]
    pub model: String,
    /// Base URL for HTTP providers. Ignored by `host` and `mock`.
    #[serde(default)]
    pub base_url: Option<String>,
    /// Minimum self-reported confidence before a rewrite replaces the prompt.
    #[serde(default = "default_min_confidence")]
    pub min_confidence: f32,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

impl Default for ProviderSettings {
    fn default() -> Self {
        Self {
            kind: ProviderKind::default(),
            model: default_model(),
            base_url: None,
            min_confidence: default_min_confidence(),
            timeout_ms: default_timeout_ms(),
        }
    }
}

fn default_model() -> String {
    "haiku".to_owned()
}
fn default_min_confidence() -> f32 {
    0.6
}
/// How long a submission may wait for the model before the original is sent
/// (NFR latency budget: hard hold of 8 s).
fn default_timeout_ms() -> u64 {
    8_000
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    /// The host runs the model call with its own client (Claude Code mods:
    /// `$.model.complete`). English Buddy holds no credential.
    #[default]
    Host,
    /// Anthropic Messages API with the user's own key.
    Anthropic,
    /// Any OpenAI-compatible endpoint, including local servers such as Ollama.
    OpenaiCompatible,
    /// Deterministic offline provider for tests and demos. Never sends data.
    Mock,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrivacySettings {
    /// Keep original and rewritten prompt text in local history (ADR-0002 §3).
    /// When false only findings and counts are kept.
    #[serde(default = "yes")]
    pub store_text: bool,
    /// Days to keep history; 0 keeps nothing beyond the current session.
    #[serde(default = "default_retention")]
    pub retention_days: u32,
}

impl Default for PrivacySettings {
    fn default() -> Self {
        Self {
            store_text: true,
            retention_days: default_retention(),
        }
    }
}

fn yes() -> bool {
    true
}
fn default_retention() -> u32 {
    90
}

impl Profile {
    /// A first-run profile: British English everywhere. Callers replace these
    /// during onboarding (`ebuddy init`, `/buddy set`).
    pub fn starter() -> Self {
        Profile {
            version: PROFILE_VERSION,
            languages: LanguageSettings {
                ui: tag("en-GB"),
                explanation: tag("en-GB"),
                input: InputLanguage::Auto,
                writing_target: tag("en-GB"),
                learning: vec![LearningLanguage {
                    tag: tag("en-GB"),
                    assistance: AssistanceLevel::Full,
                    goals: vec![],
                    declared_level: None,
                    paused: false,
                }],
                known: vec![],
            },
            contexts: vec![],
            active_context: None,
            mode: TransformMode::Auto,
            project_modes: BTreeMap::new(),
            provider: ProviderSettings::default(),
            privacy: PrivacySettings::default(),
            scripted_prompts: false,
        }
    }

    /// The mode in force and its level: session, then project, then user,
    /// then English Buddy's own setting (ADR-0003).
    pub fn effective_mode(&self, layers: &ModeLayers) -> (TransformMode, ModeSource) {
        if let Some(mode) = layers.session {
            return (mode, ModeSource::Session);
        }
        if let Some(mode) = layers
            .project
            .as_ref()
            .and_then(|root| self.project_modes.get(root))
        {
            return (*mode, ModeSource::Project);
        }
        if let Some(mode) = layers.user {
            return (mode, ModeSource::User);
        }
        (self.mode, ModeSource::Profile)
    }

    pub fn active_context(&self) -> Option<&ProfessionalContext> {
        let id = self.active_context.as_deref()?;
        self.contexts.iter().find(|c| c.id == id)
    }

    /// The learning-language entry whose tag covers `lang`, if any:
    /// a prompt written in `en` counts towards learning `en-GB`.
    pub fn learning_for(&self, lang: &LanguageTag) -> Option<&LearningLanguage> {
        self.languages
            .learning
            .iter()
            .find(|l| l.tag == *lang)
            .or_else(|| {
                self.languages
                    .learning
                    .iter()
                    .find(|l| l.tag.same_language(lang))
            })
    }

    /// Checks invariants serde cannot express. Returns every problem found.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        if self.version != PROFILE_VERSION {
            errors.push(format!("unsupported profile version {}", self.version));
        }
        let mut ids = std::collections::HashSet::new();
        for c in &self.contexts {
            let valid = !c.id.is_empty()
                && c.id.len() <= 64
                && c.id
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-');
            if !valid {
                errors.push(format!(
                    "context id `{}` must be 1–64 chars of [a-z0-9-]",
                    c.id
                ));
            }
            if !ids.insert(c.id.as_str()) {
                errors.push(format!("duplicate context id `{}`", c.id));
            }
        }
        if let Some(active) = &self.active_context
            && !self.contexts.iter().any(|c| &c.id == active)
        {
            errors.push(format!("active context `{active}` does not exist"));
        }
        let mut learning = std::collections::HashSet::new();
        for l in &self.languages.learning {
            if !learning.insert(l.tag.clone()) {
                errors.push(format!("learning language `{}` listed twice", l.tag));
            }
        }
        for root in self.project_modes.keys() {
            if !is_project_root(root) {
                errors.push(format!(
                    "project `{}` must be an absolute path of at most {MAX_PROJECT_PATH} bytes",
                    root.chars().take(80).collect::<String>()
                ));
            }
        }
        if !(0.0..=1.0).contains(&self.provider.min_confidence) {
            errors.push("provider.min_confidence must be between 0 and 1".to_owned());
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn multilingual() -> Profile {
        let mut p = Profile::starter();
        p.languages.ui = tag("es-ES");
        p.languages.explanation = tag("es-ES");
        p.languages.writing_target = tag("fr-FR");
        p.languages.learning.push(LearningLanguage {
            tag: tag("ja-JP"),
            assistance: AssistanceLevel::Challenge,
            goals: vec!["JLPT N4".into()],
            declared_level: Some(Cefr::A2),
            paused: false,
        });
        p
    }

    #[test]
    fn language_dimensions_stay_independent() {
        // g i v e n
        let p = multilingual();
        // w h e n
        let json = serde_json::to_string(&p).unwrap();
        let back: Profile = serde_json::from_str(&json).unwrap();
        // t h e n
        assert_eq!(back.languages.ui, tag("es-ES"));
        assert_eq!(back.languages.writing_target, tag("fr-FR"));
        assert_eq!(back.languages.learning.len(), 2);
        assert_eq!(back, p);
    }

    #[test]
    fn learning_lookup_prefers_exact_variant() {
        // g i v e n
        let mut p = multilingual();
        p.languages.learning.push(LearningLanguage {
            tag: tag("en-US"),
            assistance: AssistanceLevel::Guided,
            goals: vec![],
            declared_level: None,
            paused: false,
        });
        // w h e n
        let us = p.learning_for(&tag("en-US")).unwrap();
        let generic = p.learning_for(&tag("en")).unwrap();
        // t h e n
        assert_eq!(us.tag, tag("en-US"));
        assert_eq!(generic.tag, tag("en-GB"));
    }

    #[test]
    fn validate_reports_every_problem() {
        // g i v e n
        let mut p = Profile::starter();
        p.contexts = vec![
            ProfessionalContext {
                id: "Bad Id".into(),
                ..ctx("x")
            },
            ctx("dup"),
            ctx("dup"),
        ];
        p.active_context = Some("missing".into());
        // w h e n
        let errors = p.validate().unwrap_err();
        // t h e n
        assert_eq!(errors.len(), 3, "{errors:?}");
    }

    #[test]
    fn the_most_specific_mode_level_wins_like_claude_code_settings() {
        // g i v e n
        let mut p = Profile::starter();
        p.mode = TransformMode::Review;
        p.project_modes
            .insert("/work/api".into(), TransformMode::Off);
        let all = ModeLayers {
            session: Some(TransformMode::Auto),
            project: Some("/work/api".into()),
            user: Some(TransformMode::Review),
        };
        // w h e n
        let session = p.effective_mode(&all);
        let project = p.effective_mode(&ModeLayers {
            session: None,
            ..all.clone()
        });
        let user = p.effective_mode(&ModeLayers {
            session: None,
            project: Some("/elsewhere".into()),
            ..all.clone()
        });
        let fallback = p.effective_mode(&ModeLayers::default());
        // t h e n
        assert_eq!(session, (TransformMode::Auto, ModeSource::Session));
        assert_eq!(project, (TransformMode::Off, ModeSource::Project));
        assert_eq!(user, (TransformMode::Review, ModeSource::User));
        assert_eq!(fallback, (TransformMode::Review, ModeSource::Profile));
    }

    #[test]
    fn project_modes_need_absolute_paths_and_stay_out_of_older_profiles() {
        // g i v e n
        let mut p = Profile::starter();
        let plain = serde_json::to_string(&p).unwrap();
        p.project_modes
            .insert("relative/dir".into(), TransformMode::Off);
        p.project_modes
            .insert(format!("/{}", "a".repeat(4096)), TransformMode::Off);
        // w h e n
        let errors = p.validate().unwrap_err();
        // t h e n
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(!plain.contains("project_modes"));
    }

    #[test]
    fn unknown_fields_are_rejected() {
        // g i v e n
        let json = r#"{"languages":{"ui":"en","explanation":"en","writing_target":"en"},"telemetry":true}"#;
        // w h e n
        let parsed = serde_json::from_str::<Profile>(json);
        // t h e n
        assert!(parsed.is_err());
    }

    fn ctx(id: &str) -> ProfessionalContext {
        ProfessionalContext {
            id: id.into(),
            name: id.into(),
            industry: None,
            profession: None,
            role: None,
            domain: None,
            formality: Formality::Neutral,
            glossary: vec![],
            style_notes: vec![],
            objectives: vec![],
            examples: vec![],
        }
    }
}
