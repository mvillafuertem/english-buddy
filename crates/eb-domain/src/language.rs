//! BCP 47 language tags, restricted to the subset the product needs:
//! `language[-Script][-REGION]`, e.g. `en`, `en-GB`, `zh-Hans-CN`, `es-419`.
//!
//! Variants (`en-GB` vs `en-US`) are distinct values and never compared as
//! equal; use [`LanguageTag::same_language`] when only the language matters.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LanguageTag {
    language: String,
    script: Option<String>,
    region: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LanguageTagError {
    #[error("empty language tag")]
    Empty,
    #[error("invalid language subtag `{0}` (expected 2–3 letters)")]
    Language(String),
    #[error("invalid subtag `{0}` (expected a 4-letter script or a 2-letter/3-digit region)")]
    Subtag(String),
    #[error("too many subtags in `{0}` (supported: language[-Script][-REGION])")]
    TooLong(String),
}

impl LanguageTag {
    /// Parses and canonicalises casing: `EN-gb` becomes `en-GB`.
    pub fn parse(input: &str) -> Result<Self, LanguageTagError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(LanguageTagError::Empty);
        }
        let mut parts = trimmed.split(['-', '_']);
        let lang = parts.next().unwrap_or_default();
        if !(2..=3).contains(&lang.len()) || !lang.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(LanguageTagError::Language(lang.to_owned()));
        }
        let mut tag = LanguageTag {
            language: lang.to_ascii_lowercase(),
            script: None,
            region: None,
        };
        for part in parts {
            let is_script = part.len() == 4 && part.chars().all(|c| c.is_ascii_alphabetic());
            let is_region = (part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic()))
                || (part.len() == 3 && part.chars().all(|c| c.is_ascii_digit()));
            if is_script && tag.script.is_none() && tag.region.is_none() {
                let mut s = part.to_ascii_lowercase();
                s[..1].make_ascii_uppercase();
                tag.script = Some(s);
            } else if is_region && tag.region.is_none() {
                tag.region = Some(part.to_ascii_uppercase());
            } else if is_script || is_region {
                return Err(LanguageTagError::TooLong(trimmed.to_owned()));
            } else {
                return Err(LanguageTagError::Subtag(part.to_owned()));
            }
        }
        Ok(tag)
    }

    /// The primary language subtag, lowercase (`en`).
    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn script(&self) -> Option<&str> {
        self.script.as_deref()
    }

    pub fn region(&self) -> Option<&str> {
        self.region.as_deref()
    }

    /// The tag without script or region (`en-GB` → `en`).
    pub fn base(&self) -> LanguageTag {
        LanguageTag {
            language: self.language.clone(),
            script: None,
            region: None,
        }
    }

    /// True when both tags name the same language, whatever the variant.
    pub fn same_language(&self, other: &LanguageTag) -> bool {
        self.language == other.language
    }

    /// True when `self` is the same tag or a more general form of `other`
    /// (`en` covers `en-GB`; `en-GB` does not cover `en-US`).
    pub fn covers(&self, other: &LanguageTag) -> bool {
        self.language == other.language
            && self
                .script
                .as_ref()
                .is_none_or(|s| other.script.as_ref() == Some(s))
            && self
                .region
                .as_ref()
                .is_none_or(|r| other.region.as_ref() == Some(r))
    }

    /// English display name of the language, for prompts sent to models.
    /// Unknown languages fall back to the tag itself.
    pub fn english_name(&self) -> String {
        let lang = match self.language.as_str() {
            "en" => "English",
            "es" => "Spanish",
            "fr" => "French",
            "de" => "German",
            "pt" => "Portuguese",
            "it" => "Italian",
            "nl" => "Dutch",
            "ca" => "Catalan",
            "ja" => "Japanese",
            "zh" => "Chinese",
            "ko" => "Korean",
            "ru" => "Russian",
            "ar" => "Arabic",
            "hi" => "Hindi",
            "pl" => "Polish",
            "sv" => "Swedish",
            "tr" => "Turkish",
            "el" => "Greek",
            "he" => "Hebrew",
            "uk" => "Ukrainian",
            _ => return self.to_string(),
        };
        let region = match self.region.as_deref() {
            Some("GB") => Some("British"),
            Some("US") => Some("American"),
            Some("AU") => Some("Australian"),
            Some("CA") => Some("Canadian"),
            Some("ES") => Some("European"),
            Some("MX") => Some("Mexican"),
            Some("419") => Some("Latin American"),
            Some("BR") => Some("Brazilian"),
            Some("PT") => Some("European"),
            Some("FR") => Some("Metropolitan"),
            Some("CH") => Some("Swiss"),
            Some("AT") => Some("Austrian"),
            Some("CN") => Some("Mainland"),
            Some("TW") => Some("Taiwan"),
            _ => None,
        };
        let script = match self.script.as_deref() {
            Some("Hans") => Some("Simplified"),
            Some("Hant") => Some("Traditional"),
            _ => None,
        };
        let mut name = String::new();
        if let Some(r) = region {
            name.push_str(r);
            name.push(' ');
        }
        if let Some(s) = script {
            name.push_str(s);
            name.push(' ');
        }
        name.push_str(lang);
        format!("{name} ({self})")
    }
}

impl fmt::Display for LanguageTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.language)?;
        if let Some(s) = &self.script {
            write!(f, "-{s}")?;
        }
        if let Some(r) = &self.region {
            write!(f, "-{r}")?;
        }
        Ok(())
    }
}

impl FromStr for LanguageTag {
    type Err = LanguageTagError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        LanguageTag::parse(s)
    }
}

impl Serialize for LanguageTag {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for LanguageTag {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(d)?;
        LanguageTag::parse(&raw).map_err(serde::de::Error::custom)
    }
}

/// Convenience for tests and defaults. Panics on an invalid literal.
pub fn tag(s: &str) -> LanguageTag {
    LanguageTag::parse(s).unwrap_or_else(|e| panic!("invalid language tag literal {s:?}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_canonicalises() {
        // g i v e n
        let inputs = ["en-gb", "EN_GB", "zh-hans-cn", "es-419", "ja"];
        // w h e n
        let out: Vec<String> = inputs.iter().map(|i| tag(i).to_string()).collect();
        // t h e n
        assert_eq!(out, ["en-GB", "en-GB", "zh-Hans-CN", "es-419", "ja"]);
    }

    #[test]
    fn rejects_malformed_tags() {
        // g i v e n
        let bad = [
            "",
            "e",
            "english",
            "en-G",
            "en-GB-US",
            "en-Latn-Cyrl",
            "en-12",
        ];
        // w h e n
        let results: Vec<bool> = bad.iter().map(|b| LanguageTag::parse(b).is_err()).collect();
        // t h e n
        assert!(results.iter().all(|r| *r), "{results:?}");
    }

    #[test]
    fn variants_are_distinct_but_same_language() {
        // g i v e n
        let gb = tag("en-GB");
        let us = tag("en-US");
        // w h e n
        let equal = gb == us;
        let same = gb.same_language(&us);
        // t h e n
        assert!(!equal);
        assert!(same);
        assert!(tag("en").covers(&gb));
        assert!(!gb.covers(&us));
    }

    #[test]
    fn english_name_mentions_variant() {
        // g i v e n
        let gb = tag("en-GB");
        // w h e n
        let name = gb.english_name();
        // t h e n
        assert_eq!(name, "British English (en-GB)");
    }

    #[test]
    fn serde_round_trip_validates() {
        // g i v e n
        let json = "\"pt-br\"";
        // w h e n
        let parsed: LanguageTag = serde_json::from_str(json).unwrap();
        let invalid = serde_json::from_str::<LanguageTag>("\"x\"");
        // t h e n
        assert_eq!(serde_json::to_string(&parsed).unwrap(), "\"pt-BR\"");
        assert!(invalid.is_err());
    }
}
