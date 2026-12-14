//! Read-side operations: progress, explanations, capabilities, the typeahead
//! dictionary, and data export.

use std::io::Write as _;
use std::path::PathBuf;

use serde::Serialize;

use eb_domain::{
    AssistanceLevel, ConceptStats, FindingCategory, LanguageProgress, LanguageTag, Timestamp,
};
use eb_providers::{CapabilityRow, lookup_for};

use crate::engine::{CoreError, CoreResult, Engine};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DictionaryEntry {
    pub from: String,
    pub to: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dictionary {
    pub language: LanguageTag,
    pub entries: Vec<DictionaryEntry>,
}

impl Engine {
    /// Progress for each learning language, never merged (AT-015).
    pub fn progress(
        &self,
        only: Option<&LanguageTag>,
        now: Timestamp,
    ) -> CoreResult<Vec<LanguageProgress>> {
        let mut out = Vec::new();
        for lang in &self.profile().languages.learning {
            if only.is_some_and(|o| !o.covers(&lang.tag) && *o != lang.tag) {
                continue;
            }
            let totals = self.store().totals(&lang.tag)?;
            let concepts = self.store().concepts(&lang.tag)?;
            out.push(eb_learning::progress(
                &lang.tag,
                &totals,
                &concepts,
                lang.assistance,
                now,
            ));
        }
        if let Some(o) = only
            && out.is_empty()
        {
            return Err(CoreError::NotFound(format!(
                "{o} is not one of your learning languages"
            )));
        }
        Ok(out)
    }

    /// Most frequent recurring mistakes across learning languages.
    pub fn recent_concepts(&self, limit: usize) -> CoreResult<Vec<ConceptStats>> {
        let mut all = Vec::new();
        for lang in &self.profile().languages.learning {
            all.extend(self.store().concepts(&lang.tag)?);
        }
        all.sort_by(|a, b| b.count.cmp(&a.count).then(b.last_seen.cmp(&a.last_seen)));
        all.truncate(limit);
        Ok(all)
    }

    /// Capability rows for the languages in the profile (or one language),
    /// for the configured provider (AT-018).
    pub fn capabilities(&self, only: Option<&LanguageTag>) -> Vec<CapabilityRow> {
        let mut langs: Vec<LanguageTag> = match only {
            Some(l) => vec![l.base()],
            None => {
                let l = &self.profile().languages;
                let mut v = vec![l.writing_target.base(), l.explanation.base()];
                v.extend(l.learning.iter().map(|x| x.tag.base()));
                v.extend(l.known.iter().map(|x| x.tag.base()));
                v
            }
        };
        langs.sort();
        langs.dedup();
        langs
            .iter()
            .map(|l| lookup_for(&self.profile().provider, l))
            .collect()
    }

    /// Entries for live typeahead in the writing target: the user's own past
    /// single-word corrections plus local variant rules. Empty when the user
    /// chose independent or challenge assistance for that language (AT-010).
    pub fn dictionary(&self) -> CoreResult<Dictionary> {
        let target = self.profile().languages.writing_target.clone();
        let assistance = self
            .profile()
            .learning_for(&target)
            .map_or(AssistanceLevel::Full, |l| l.assistance);
        let mut entries = Vec::new();
        if matches!(assistance, AssistanceLevel::Full | AssistanceLevel::Guided) {
            if let Some(learning) = self.profile().learning_for(&target) {
                for c in self.store().concepts(&learning.tag)? {
                    let single = |s: &str| {
                        !s.is_empty() && !s.contains(char::is_whitespace) && s.len() <= 40
                    };
                    let useful = matches!(
                        c.category,
                        FindingCategory::Spelling
                            | FindingCategory::Variant
                            | FindingCategory::Vocabulary
                    );
                    if useful
                        && single(&c.last_original)
                        && single(&c.last_corrected)
                        && !c.last_original.eq_ignore_ascii_case(&c.last_corrected)
                    {
                        entries.push(DictionaryEntry {
                            from: c.last_original.clone(),
                            to: c.last_corrected.clone(),
                            note: format!(
                                "you wrote this {} time{} before",
                                c.count,
                                if c.count == 1 { "" } else { "s" }
                            ),
                        });
                    }
                }
            }
            for (from, to, note) in eb_text::variants::variant_dictionary(&target) {
                if !entries.iter().any(|e| e.from.eq_ignore_ascii_case(&from)) {
                    entries.push(DictionaryEntry { from, to, note });
                }
            }
        }
        Ok(Dictionary {
            language: target,
            entries,
        })
    }

    pub fn export(&self) -> CoreResult<serde_json::Value> {
        let mut data = self.store().export_all()?;
        if let Some(obj) = data.as_object_mut() {
            obj.insert(
                "profile".into(),
                serde_json::to_value(self.profile()).unwrap_or_default(),
            );
            obj.insert(
                "exported_by".into(),
                format!("english-buddy {}", env!("CARGO_PKG_VERSION")).into(),
            );
        }
        Ok(data)
    }

    /// Writes the export next to the data, 0600, and returns its path.
    pub fn export_to_file(
        &self,
        export: &serde_json::Value,
        now: Timestamp,
    ) -> CoreResult<PathBuf> {
        let path = self.dir().join(format!("export-{now}.json"));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options
            .open(&path)
            .map_err(|e| CoreError::Invalid(format!("cannot write {}: {e}", path.display())))?;
        let body = serde_json::to_vec_pretty(export).unwrap_or_default();
        file.write_all(&body)
            .map_err(|e| CoreError::Invalid(format!("cannot write {}: {e}", path.display())))?;
        Ok(path)
    }
}
