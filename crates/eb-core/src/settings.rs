//! Small, validated profile edits for `/buddy set` and `ebuddy set`.
//! Removing a learning language never deletes its history (AT-015): the data
//! stays in the store and comes back if the language is added again.

use eb_domain::{
    AssistanceLevel, GlossaryEntry, InputLanguage, LanguageTag, LearningLanguage, ModeSource,
    ProviderKind, TransformMode, is_project_root,
};

use crate::engine::{CoreError, CoreResult, Engine};

pub const KEYS: &[(&str, &str)] = &[
    ("target", "language prompts are rewritten into, e.g. en-GB"),
    (
        "explain",
        "language explanations are written in, e.g. es-ES",
    ),
    (
        "ui",
        "interface language (stored; the interface is English-only for now)",
    ),
    ("input", "auto, or a fixed input language tag"),
    ("learn", "add a learning language, e.g. ja-JP"),
    ("unlearn", "stop learning a language (its history is kept)"),
    (
        "pause",
        "pause a learning language (kept, not offered in challenges)",
    ),
    ("resume", "resume a paused learning language"),
    ("assistance", "<lang> full|guided|independent|challenge"),
    ("mode", "auto|review|off"),
    ("context", "active professional context id, or none"),
    ("glossary", "add a protected term to the active context"),
    ("store_text", "on|off: keep prompt text in local history"),
    ("retention_days", "days of history to keep"),
    (
        "scripted_prompts",
        "on|off: also transform prompts from scripts (claude -p)",
    ),
    ("provider", "host|anthropic|openai_compatible|mock"),
    ("model", "model alias or id for the provider"),
    ("base_url", "base URL for HTTP providers, or none"),
    (
        "min_confidence",
        "0–1: below this the original prompt is kept",
    ),
];

impl Engine {
    /// Sets (`Some`) or clears (`None`) the mode of the project rooted at
    /// `root`. It is stored in the user's profile, never in the project
    /// (ADR-0003).
    pub fn set_project_mode(
        &mut self,
        root: &str,
        mode: Option<TransformMode>,
    ) -> CoreResult<String> {
        if !is_project_root(root) {
            return Err(CoreError::Invalid(
                "the project must be an absolute path".into(),
            ));
        }
        let mut p = self.profile().clone();
        let msg = match mode {
            Some(mode) => {
                p.project_modes.insert(root.to_owned(), mode);
                format!("Mode for this project: {}.", mode_name(mode))
            }
            None => {
                p.project_modes.remove(root);
                "This project no longer sets a mode.".to_owned()
            }
        };
        self.set_profile(p)?;
        Ok(msg)
    }

    pub fn set(&mut self, key: &str, value: &str) -> CoreResult<String> {
        let mut p = self.profile().clone();
        let value = value.trim();
        let msg = match key {
            "target" => {
                p.languages.writing_target = tag(value)?;
                format!(
                    "Prompts will be rewritten into {}.",
                    p.languages.writing_target.english_name()
                )
            }
            "explain" => {
                p.languages.explanation = tag(value)?;
                format!(
                    "Explanations will be written in {}.",
                    p.languages.explanation.english_name()
                )
            }
            "ui" => {
                p.languages.ui = tag(value)?;
                format!(
                    "Interface language set to {} (the interface itself is English-only for now).",
                    p.languages.ui
                )
            }
            "input" => {
                p.languages.input = if value == "auto" {
                    InputLanguage::Auto
                } else {
                    InputLanguage::Fixed(tag(value)?)
                };
                format!("Input language: {value}.")
            }
            "learn" => {
                let t = tag(value)?;
                if p.languages.learning.iter().any(|l| l.tag == t) {
                    return Ok(format!("You are already learning {t}."));
                }
                p.languages.learning.push(LearningLanguage {
                    tag: t.clone(),
                    assistance: AssistanceLevel::Full,
                    goals: vec![],
                    declared_level: None,
                    paused: false,
                });
                format!(
                    "Added {} as a learning language; its progress is tracked separately.",
                    t.english_name()
                )
            }
            "unlearn" => {
                let t = tag(value)?;
                let before = p.languages.learning.len();
                p.languages.learning.retain(|l| l.tag != t);
                if before == p.languages.learning.len() {
                    return Err(CoreError::NotFound(format!(
                        "{t} is not a learning language"
                    )));
                }
                format!("Stopped learning {t}. Its history is kept; add it again to continue.")
            }
            "pause" | "resume" => {
                let t = tag(value)?;
                let entry = p
                    .languages
                    .learning
                    .iter_mut()
                    .find(|l| l.tag == t)
                    .ok_or_else(|| {
                        CoreError::NotFound(format!("{t} is not a learning language"))
                    })?;
                entry.paused = key == "pause";
                format!("{t} {}.", if entry.paused { "paused" } else { "resumed" })
            }
            "assistance" => {
                let (lang, level) = value.split_once(char::is_whitespace).ok_or_else(|| {
                    CoreError::Invalid(
                        "usage: assistance <lang> full|guided|independent|challenge".into(),
                    )
                })?;
                let t = tag(lang)?;
                let level: AssistanceLevel = enum_value(level.trim())?;
                let entry = p
                    .languages
                    .learning
                    .iter_mut()
                    .find(|l| l.tag == t)
                    .ok_or_else(|| {
                        CoreError::NotFound(format!("{t} is not a learning language"))
                    })?;
                entry.assistance = level;
                format!("Assistance for {t}: {}.", level_name(level))
            }
            "mode" => {
                p.mode = enum_value::<TransformMode>(value)?;
                format!("Mode: {}.", mode_name(p.mode))
            }
            "context" => {
                if value == "none" {
                    p.active_context = None;
                    "No professional context: general writing.".to_owned()
                } else {
                    if !p.contexts.iter().any(|c| c.id == value) {
                        let known: Vec<&str> = p.contexts.iter().map(|c| c.id.as_str()).collect();
                        return Err(CoreError::NotFound(format!(
                            "context `{value}` (known: {})",
                            if known.is_empty() {
                                "none — add one with `ebuddy context add <file.json>`".to_owned()
                            } else {
                                known.join(", ")
                            }
                        )));
                    }
                    p.active_context = Some(value.to_owned());
                    format!("Active context: {value}.")
                }
            }
            "glossary" => {
                let id = p
                    .active_context
                    .clone()
                    .ok_or_else(|| CoreError::Invalid("no active context; set one first".into()))?;
                let ctx = p
                    .contexts
                    .iter_mut()
                    .find(|c| c.id == id)
                    .expect("validated active context");
                if value.is_empty() || value.len() > 120 {
                    return Err(CoreError::Invalid(
                        "glossary terms must be 1–120 characters".into(),
                    ));
                }
                if !ctx.glossary.iter().any(|g| g.term == value) {
                    ctx.glossary.push(GlossaryEntry {
                        term: value.to_owned(),
                        note: None,
                        case_sensitive: value.chars().any(|c| c.is_uppercase()),
                    });
                }
                format!("`{value}` is protected in context {id}.")
            }
            "store_text" => {
                p.privacy.store_text = on_off(value)?;
                if p.privacy.store_text {
                    "Prompt text will be kept in local history.".to_owned()
                } else {
                    "Prompt text will no longer be stored; only categories and counts are kept."
                        .to_owned()
                }
            }
            "scripted_prompts" => {
                p.scripted_prompts = on_off(value)?;
                format!(
                    "Scripted prompts are {}.",
                    if p.scripted_prompts {
                        "transformed too"
                    } else {
                        "left untouched"
                    }
                )
            }
            "retention_days" => {
                p.privacy.retention_days = value.parse().map_err(|_| {
                    CoreError::Invalid("retention_days must be a whole number".into())
                })?;
                format!("History is kept for {} days.", p.privacy.retention_days)
            }
            "provider" => {
                p.provider.kind = enum_value::<ProviderKind>(value)?;
                let info = eb_providers::info_for(&p.provider);
                format!(
                    "Provider: {value}. Text goes to {}{}.",
                    info.destination,
                    if info.remote {
                        " (leaves this device)"
                    } else {
                        " (stays on this device)"
                    }
                )
            }
            "model" => {
                if value.is_empty() || value.len() > 128 {
                    return Err(CoreError::Invalid("model must be 1–128 characters".into()));
                }
                p.provider.model = value.to_owned();
                format!("Model: {value}.")
            }
            "base_url" => {
                p.provider.base_url = (value != "none").then(|| value.to_owned());
                let info = eb_providers::info_for(&p.provider);
                format!("Base URL set; text goes to {}.", info.destination)
            }
            "min_confidence" => {
                p.provider.min_confidence = value.parse().map_err(|_| {
                    CoreError::Invalid("min_confidence must be a number between 0 and 1".into())
                })?;
                format!("Minimum confidence: {}.", p.provider.min_confidence)
            }
            other => {
                let keys: Vec<&str> = KEYS.iter().map(|(k, _)| *k).collect();
                return Err(CoreError::Invalid(format!(
                    "unknown setting `{other}` (one of: {})",
                    keys.join(", ")
                )));
            }
        };
        self.set_profile(p)?;
        Ok(msg)
    }
}

fn tag(s: &str) -> CoreResult<LanguageTag> {
    LanguageTag::parse(s).map_err(|e| CoreError::Invalid(e.to_string()))
}

fn on_off(s: &str) -> CoreResult<bool> {
    match s {
        "on" | "true" | "yes" => Ok(true),
        "off" | "false" | "no" => Ok(false),
        _ => Err(CoreError::Invalid("expected on or off".into())),
    }
}

fn enum_value<T: serde::de::DeserializeOwned>(s: &str) -> CoreResult<T> {
    serde_json::from_value(serde_json::Value::String(s.replace('-', "_")))
        .map_err(|_| CoreError::Invalid(format!("invalid value `{s}`")))
}

/// The level a mode comes from, as `/buddy mode` and `/buddy status` name it.
pub fn source_name(source: ModeSource) -> &'static str {
    match source {
        ModeSource::Session => "this session",
        ModeSource::Project => "this project",
        ModeSource::User => "your user settings",
        ModeSource::Profile => "English Buddy's setting",
    }
}

pub fn mode_name(m: TransformMode) -> &'static str {
    match m {
        TransformMode::Auto => "auto (rewrite and send)",
        TransformMode::Review => "review (send your original, show corrections)",
        TransformMode::Off => "off (nothing is processed)",
    }
}

pub fn level_name(l: AssistanceLevel) -> &'static str {
    match l {
        AssistanceLevel::Full => "full",
        AssistanceLevel::Guided => "guided",
        AssistanceLevel::Independent => "independent",
        AssistanceLevel::Challenge => "challenge",
    }
}
