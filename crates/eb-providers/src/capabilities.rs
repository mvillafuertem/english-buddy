//! Per-provider, per-language capability matrix (AT-029).
//!
//! Rows are *unbenchmarked expectations* unless `benchmarks` in the data names
//! a measurement for that provider and language, and the notes say which. The data lives in
//! `data/capabilities.json` so it can be reviewed without reading code.

use std::sync::OnceLock;

use eb_domain::{LanguageTag, ProviderKind, ProviderSettings};
use serde::{Deserialize, Serialize};

use crate::provider::info_for;

const DATA: &str = include_str!("../data/capabilities.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    High,
    Medium,
    Low,
    Experimental,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CapabilityRow {
    /// Base language tag (`en`, not `en-GB`).
    pub language: LanguageTag,
    pub provider: ProviderKind,
    pub translation: Quality,
    pub correction: Quality,
    pub explanation: Quality,
    /// Deterministic local variant rules exist for this language.
    pub local_variant_rules: bool,
    /// No text leaves the device.
    pub offline: bool,
    pub notes: String,
}

#[derive(Deserialize)]
struct Data {
    local_variant_rules: Vec<LanguageTag>,
    unknown_language_note: String,
    providers: Vec<ProviderData>,
    #[serde(default)]
    benchmarks: Vec<Benchmark>,
}

/// What English Buddy has measured itself, for one provider and language.
#[derive(Deserialize)]
struct Benchmark {
    provider: ProviderKind,
    language: LanguageTag,
    note: String,
}

fn notes_for(d: &Data, provider: ProviderKind, notes: &str, lang: &LanguageTag) -> String {
    match d
        .benchmarks
        .iter()
        .find(|b| b.provider == provider && b.language.base() == lang.base())
    {
        Some(b) => format!("{notes}. Measured: {}", b.note),
        None => notes.to_owned(),
    }
}

#[derive(Deserialize)]
struct ProviderData {
    provider: ProviderKind,
    notes: String,
    tiers: Vec<Tier>,
}

#[derive(Deserialize)]
struct Tier {
    languages: Vec<LanguageTag>,
    translation: Quality,
    correction: Quality,
    explanation: Quality,
}

fn data() -> &'static Data {
    static DATA_CELL: OnceLock<Data> = OnceLock::new();
    DATA_CELL.get_or_init(|| {
        // Checked by the `bundled_data_is_valid_and_complete` test.
        serde_json::from_str(DATA).expect("data/capabilities.json is valid")
    })
}

fn default_settings(kind: ProviderKind) -> ProviderSettings {
    ProviderSettings {
        kind,
        ..ProviderSettings::default()
    }
}

/// The matrix for `kind` with its default endpoint (for `openai_compatible`
/// that is loopback Ollama, so `offline` is true). Use [`matrix_for`] to
/// reflect the configured endpoint.
pub fn matrix(kind: ProviderKind) -> Vec<CapabilityRow> {
    matrix_for(&default_settings(kind))
}

/// The matrix for the configured provider; `offline` follows the real
/// destination (true only for `mock` and loopback `openai_compatible`).
pub fn matrix_for(settings: &ProviderSettings) -> Vec<CapabilityRow> {
    let d = data();
    let offline = !info_for(settings).remote;
    d.providers
        .iter()
        .filter(|p| p.provider == settings.kind)
        .flat_map(|p| {
            p.tiers.iter().flat_map(move |t| {
                t.languages.iter().map(move |lang| CapabilityRow {
                    language: lang.base(),
                    provider: p.provider,
                    translation: t.translation,
                    correction: t.correction,
                    explanation: t.explanation,
                    local_variant_rules: has_variant_rules(d, lang),
                    offline,
                    notes: notes_for(d, p.provider, &p.notes, lang),
                })
            })
        })
        .collect()
}

/// The row for `lang` (matched on its base language) with the default
/// endpoint for `kind`.
pub fn lookup(kind: ProviderKind, lang: &LanguageTag) -> CapabilityRow {
    lookup_for(&default_settings(kind), lang)
}

/// The row for `lang` with the configured endpoint. Unassessed languages are
/// `Experimental` (the mock stays `Unsupported`: it has no real quality).
pub fn lookup_for(settings: &ProviderSettings, lang: &LanguageTag) -> CapabilityRow {
    let base = lang.base();
    if let Some(row) = matrix_for(settings)
        .into_iter()
        .find(|r| r.language == base)
    {
        return row;
    }
    let d = data();
    let quality = if settings.kind == ProviderKind::Mock {
        Quality::Unsupported
    } else {
        Quality::Experimental
    };
    CapabilityRow {
        language: base.clone(),
        provider: settings.kind,
        translation: quality,
        correction: quality,
        explanation: quality,
        local_variant_rules: has_variant_rules(d, &base),
        offline: !info_for(settings).remote,
        notes: d.unknown_language_note.clone(),
    }
}

fn has_variant_rules(d: &Data, lang: &LanguageTag) -> bool {
    d.local_variant_rules.iter().any(|l| l.same_language(lang))
}

#[cfg(test)]
mod tests {
    use eb_domain::tag;

    use super::*;

    const ALL_KINDS: [ProviderKind; 4] = [
        ProviderKind::Host,
        ProviderKind::Anthropic,
        ProviderKind::OpenaiCompatible,
        ProviderKind::Mock,
    ];

    #[test]
    fn bundled_data_is_valid_and_complete() {
        // g i v e n
        let expected = matrix(ProviderKind::Host).len();
        // w h e n
        let sizes: Vec<usize> = ALL_KINDS.iter().map(|k| matrix(*k).len()).collect();
        // t h e n
        assert_eq!(expected, 20);
        assert!(sizes.iter().all(|s| *s == expected), "{sizes:?}");
        for kind in ALL_KINDS {
            let mut langs: Vec<String> = matrix(kind)
                .iter()
                .map(|r| r.language.to_string())
                .collect();
            langs.sort();
            langs.dedup();
            assert_eq!(langs.len(), expected, "duplicate language for {kind:?}");
        }
    }

    #[test]
    fn claude_rows_are_honest_unbenchmarked_expectations() {
        // g i v e n
        let high_resource = ["en", "es", "fr", "de", "pt", "it", "ja", "zh", "ko"];
        // w h e n
        let rows: Vec<CapabilityRow> = [ProviderKind::Host, ProviderKind::Anthropic]
            .iter()
            .flat_map(|k| matrix(*k))
            .collect();
        // t h e n
        for r in &rows {
            assert!(
                r.notes
                    .contains("not benchmarked by English Buddy; based on general vendor guidance"),
                "{r:?}"
            );
            assert!(!r.offline);
            let allowed: &[Quality] = if high_resource.contains(&r.language.language()) {
                &[Quality::High, Quality::Medium]
            } else {
                &[Quality::Medium, Quality::Low]
            };
            for q in [r.translation, r.correction, r.explanation] {
                assert!(allowed.contains(&q), "{r:?}");
            }
        }
    }

    #[test]
    fn only_measured_rows_mention_a_benchmark() {
        // g i v e n
        let en = tag("en-GB");
        let fr = tag("fr-FR");
        // w h e n
        let host_en = lookup(ProviderKind::Host, &en);
        let host_fr = lookup(ProviderKind::Host, &fr);
        let api_en = lookup(ProviderKind::Anthropic, &en);
        // t h e n
        assert!(
            host_en
                .notes
                .contains("Measured: small regression benchmark")
        );
        assert!(
            host_en
                .notes
                .contains("not a measure of quality in general")
        );
        assert!(!host_fr.notes.contains("Measured"));
        assert!(!api_en.notes.contains("Measured"));
    }

    #[test]
    fn local_models_are_assumed_low_and_offline_only_on_loopback() {
        // g i v e n
        let remote = ProviderSettings {
            kind: ProviderKind::OpenaiCompatible,
            base_url: Some("https://llm.example.com/v1".into()),
            ..ProviderSettings::default()
        };
        // w h e n
        let default_rows = matrix(ProviderKind::OpenaiCompatible);
        let remote_rows = matrix_for(&remote);
        // t h e n
        assert!(default_rows.iter().all(|r| r.offline));
        assert!(remote_rows.iter().all(|r| !r.offline));
        for r in default_rows {
            assert_eq!(
                (r.translation, r.correction, r.explanation),
                (Quality::Low, Quality::Low, Quality::Low)
            );
            assert!(
                r.notes
                    .contains("depends entirely on the local model; assume Low until evaluated")
            );
            assert!(r.notes.contains("loopback"));
        }
    }

    #[test]
    fn mock_is_unsupported_and_offline() {
        // g i v e n
        let kind = ProviderKind::Mock;
        // w h e n
        let rows = matrix(kind);
        let unknown = lookup(kind, &tag("sw"));
        // t h e n
        assert!(
            rows.iter()
                .all(|r| r.offline && r.correction == Quality::Unsupported)
        );
        assert!(rows[0].notes.contains("testing only"));
        assert_eq!(unknown.translation, Quality::Unsupported);
        assert!(unknown.offline);
    }

    #[test]
    fn lookup_uses_the_base_language_and_variant_rules_only_for_english() {
        // g i v e n
        let gb = tag("en-GB");
        let br = tag("pt-BR");
        // w h e n
        let en = lookup(ProviderKind::Anthropic, &gb);
        let pt = lookup(ProviderKind::Anthropic, &br);
        // t h e n
        assert_eq!(en.language, tag("en"));
        assert!(en.local_variant_rules);
        assert_eq!(pt.language, tag("pt"));
        assert!(!pt.local_variant_rules);
        for kind in ALL_KINDS {
            assert_eq!(
                matrix(kind)
                    .iter()
                    .filter(|r| r.local_variant_rules)
                    .count(),
                1
            );
        }
    }

    #[test]
    fn unknown_languages_are_experimental() {
        // g i v e n
        let swahili = tag("sw-KE");
        // w h e n
        let row = lookup(ProviderKind::Host, &swahili);
        // t h e n
        assert_eq!(row.language, tag("sw"));
        assert_eq!(row.translation, Quality::Experimental);
        assert_eq!(row.correction, Quality::Experimental);
        assert_eq!(row.explanation, Quality::Experimental);
        assert_eq!(row.notes, "not assessed; quality unknown");
        assert!(!row.offline);
    }

    #[test]
    fn rows_serialise_with_snake_case_names() {
        // g i v e n
        let row = lookup(ProviderKind::OpenaiCompatible, &tag("ja"));
        // w h e n
        let json = serde_json::to_value(&row).unwrap();
        let back: CapabilityRow = serde_json::from_value(json.clone()).unwrap();
        // t h e n
        assert_eq!(json["provider"], "openai_compatible");
        assert_eq!(json["translation"], "low");
        assert_eq!(json["language"], "ja");
        assert_eq!(back, row);
    }
}
