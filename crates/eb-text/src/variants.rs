//! Deterministic, offline regional-variant spelling checks (AT-017).
//!
//! Scope: English only, British (`en-GB`) against American (`en-US`). Any
//! other target, including `en` without a region and other English regions,
//! yields no findings; other languages are not covered yet.
//!
//! Pairs where the "other" spelling is also correct in the target variant
//! with a different meaning (`program` for software in en-GB, `licence`
//! noun vs `license` verb, `check`/`cheque`, `tire`/`tyre`) are marked
//! ambiguous and never flagged or suggested.
//!
//! Explanations are localised for en, es, fr, de, pt, it and ja; any other
//! explanation language falls back to English.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use eb_domain::{Finding, FindingCategory, FindingSource, LanguageTag, Severity};

use crate::protect::{TOKEN_CLOSE, TOKEN_OPEN};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    Our,
    Ise,
    Yse,
    Re,
    Ence,
    DoubleL,
    SingleL,
    Ogue,
    Ae,
    Other,
}

impl Rule {
    fn note(self) -> &'static str {
        match self {
            Rule::Our => "British -our, American -or",
            Rule::Ise => {
                "British usually -ise, American -ize (-ize is also accepted in Oxford British spelling)"
            }
            Rule::Yse => "British -yse, American -yze",
            Rule::Re => "British -re, American -er",
            Rule::Ence => "British -ence, American -ense",
            Rule::DoubleL => "British doubles a final l before a suffix, American does not",
            Rule::SingleL => "British single l, American double l",
            Rule::Ogue => "British -ogue, American -og",
            Rule::Ae => "British ae/oe, American e",
            Rule::Other => "British and American spellings differ",
        }
    }
}

/// A British/American stem pair with the suffixes both forms take.
struct Stem {
    gb: &'static str,
    us: &'static str,
    suffixes: &'static [&'static str],
    rule: Rule,
    ambiguous: bool,
}

const fn stem(
    gb: &'static str,
    us: &'static str,
    suffixes: &'static [&'static str],
    rule: Rule,
) -> Stem {
    Stem {
        gb,
        us,
        suffixes,
        rule,
        ambiguous: false,
    }
}

const fn pair(gb: &'static str, us: &'static str, rule: Rule) -> Stem {
    stem(gb, us, &[""], rule)
}

const fn ambiguous(gb: &'static str, us: &'static str, rule: Rule) -> Stem {
    Stem {
        gb,
        us,
        suffixes: &[""],
        rule,
        ambiguous: true,
    }
}

const VERB_ISE: &[&str] = &["e", "ed", "es", "ing"];
const VERB_ISE_ATION: &[&str] = &["e", "ed", "es", "ing", "ation", "ations"];
const DOUBLE_L: &[&str] = &["ed", "ing"];

const STEMS: &[Stem] = &[
    // -our / -or
    stem("colour", "color", &["", "s", "ed", "ing", "ful"], Rule::Our),
    stem("behaviour", "behavior", &["", "s", "al"], Rule::Our),
    stem(
        "favour",
        "favor",
        &["", "s", "ed", "ing", "able", "ite", "ites"],
        Rule::Our,
    ),
    stem("honour", "honor", &["", "s", "ed", "able"], Rule::Our),
    pair("humour", "humor", Rule::Our),
    stem("labour", "labor", &["", "s", "ed"], Rule::Our),
    stem(
        "neighbour",
        "neighbor",
        &["", "s", "hood", "hoods", "ing"],
        Rule::Our,
    ),
    stem("flavour", "flavor", &["", "s", "ed"], Rule::Our),
    stem("rumour", "rumor", &["", "s"], Rule::Our),
    stem("harbour", "harbor", &["", "s"], Rule::Our),
    pair("vapour", "vapor", Rule::Our),
    stem("endeavour", "endeavor", &["", "s", "ed"], Rule::Our),
    pair("armour", "armor", Rule::Our),
    pair("odour", "odor", Rule::Our),
    pair("savoury", "savory", Rule::Our),
    // -ise / -ize
    stem(
        "organis",
        "organiz",
        &[
            "e", "ed", "es", "ing", "ation", "ations", "ational", "er", "ers",
        ],
        Rule::Ise,
    ),
    stem("realis", "realiz", VERB_ISE_ATION, Rule::Ise),
    stem(
        "recognis",
        "recogniz",
        &["e", "ed", "es", "ing", "able"],
        Rule::Ise,
    ),
    stem("apologis", "apologiz", VERB_ISE, Rule::Ise),
    stem("prioritis", "prioritiz", VERB_ISE_ATION, Rule::Ise),
    stem("summaris", "summariz", VERB_ISE, Rule::Ise),
    stem(
        "customis",
        "customiz",
        &["e", "ed", "es", "ing", "ation", "able"],
        Rule::Ise,
    ),
    stem(
        "optimis",
        "optimiz",
        &["e", "ed", "es", "ing", "ation", "ations", "er"],
        Rule::Ise,
    ),
    stem(
        "initialis",
        "initializ",
        &["e", "ed", "es", "ing", "ation", "er"],
        Rule::Ise,
    ),
    stem(
        "serialis",
        "serializ",
        &["e", "ed", "es", "ing", "ation", "er"],
        Rule::Ise,
    ),
    stem(
        "deserialis",
        "deserializ",
        &["e", "ed", "es", "ing", "ation", "er"],
        Rule::Ise,
    ),
    stem("normalis", "normaliz", VERB_ISE_ATION, Rule::Ise),
    stem("minimis", "minimiz", VERB_ISE, Rule::Ise),
    stem("maximis", "maximiz", VERB_ISE, Rule::Ise),
    stem("authoris", "authoriz", VERB_ISE_ATION, Rule::Ise),
    stem("synchronis", "synchroniz", VERB_ISE_ATION, Rule::Ise),
    stem("utilis", "utiliz", VERB_ISE_ATION, Rule::Ise),
    stem("visualis", "visualiz", VERB_ISE_ATION, Rule::Ise),
    stem("categoris", "categoriz", VERB_ISE, Rule::Ise),
    stem("emphasis", "emphasiz", VERB_ISE, Rule::Ise),
    stem("specialis", "specializ", VERB_ISE_ATION, Rule::Ise),
    stem("standardis", "standardiz", VERB_ISE_ATION, Rule::Ise),
    stem("finalis", "finaliz", VERB_ISE, Rule::Ise),
    stem("criticis", "criticiz", VERB_ISE, Rule::Ise),
    stem("memoris", "memoriz", VERB_ISE, Rule::Ise),
    stem(
        "tokenis",
        "tokeniz",
        &["e", "ed", "es", "ing", "ation", "er", "ers"],
        Rule::Ise,
    ),
    stem("parallelis", "paralleliz", VERB_ISE_ATION, Rule::Ise),
    stem("containeris", "containeriz", VERB_ISE_ATION, Rule::Ise),
    stem("modernis", "moderniz", VERB_ISE_ATION, Rule::Ise),
    stem("localis", "localiz", VERB_ISE_ATION, Rule::Ise),
    // -yse / -yze ("analyses" is also the plural of "analysis": left out)
    stem(
        "analys",
        "analyz",
        &["e", "ed", "ing", "er", "ers"],
        Rule::Yse,
    ),
    stem("paralys", "paralyz", &["e", "ed", "ing"], Rule::Yse),
    stem("catalys", "catalyz", &["e", "ed", "ing"], Rule::Yse),
    // -re / -er
    pair("centre", "center", Rule::Re),
    pair("centres", "centers", Rule::Re),
    pair("centred", "centered", Rule::Re),
    pair("theatre", "theater", Rule::Re),
    pair("theatres", "theaters", Rule::Re),
    pair("fibre", "fiber", Rule::Re),
    pair("fibres", "fibers", Rule::Re),
    pair("litre", "liter", Rule::Re),
    pair("litres", "liters", Rule::Re),
    pair("calibre", "caliber", Rule::Re),
    pair("kilometre", "kilometer", Rule::Re),
    pair("kilometres", "kilometers", Rule::Re),
    pair("centimetre", "centimeter", Rule::Re),
    pair("millimetre", "millimeter", Rule::Re),
    pair("sombre", "somber", Rule::Re),
    pair("lustre", "luster", Rule::Re),
    pair("meagre", "meager", Rule::Re),
    // A "meter" measures things in en-GB too.
    ambiguous("metre", "meter", Rule::Re),
    ambiguous("metres", "meters", Rule::Re),
    // -ence / -ense
    pair("defence", "defense", Rule::Ence),
    pair("defences", "defenses", Rule::Ence),
    pair("offence", "offense", Rule::Ence),
    pair("offences", "offenses", Rule::Ence),
    pair("pretence", "pretense", Rule::Ence),
    // en-GB: "licence" noun, "license" verb.
    ambiguous("licence", "license", Rule::Ence),
    ambiguous("licences", "licenses", Rule::Ence),
    // -ll- / -l-
    stem(
        "travell",
        "travel",
        &["ed", "ing", "er", "ers"],
        Rule::DoubleL,
    ),
    stem("cancell", "cancel", DOUBLE_L, Rule::DoubleL),
    stem("labell", "label", DOUBLE_L, Rule::DoubleL),
    stem(
        "modell",
        "model",
        &["ed", "ing", "er", "ers"],
        Rule::DoubleL,
    ),
    stem("signall", "signal", DOUBLE_L, Rule::DoubleL),
    stem("fuell", "fuel", DOUBLE_L, Rule::DoubleL),
    stem("levell", "level", DOUBLE_L, Rule::DoubleL),
    stem("tunnell", "tunnel", DOUBLE_L, Rule::DoubleL),
    stem("totall", "total", DOUBLE_L, Rule::DoubleL),
    stem(
        "counsell",
        "counsel",
        &["ed", "ing", "or", "ors"],
        Rule::DoubleL,
    ),
    stem("marvell", "marvel", &["ous"], Rule::DoubleL),
    stem("jewell", "jewel", &["er", "ers", "ery"], Rule::DoubleL),
    // Single l in British English.
    stem("fulfil", "fulfill", &["", "s", "ment"], Rule::SingleL),
    stem("enrol", "enroll", &["", "s", "ment"], Rule::SingleL),
    stem("instal", "install", &["ment", "ments"], Rule::SingleL),
    stem("distil", "distill", &["", "s"], Rule::SingleL),
    pair("skilful", "skillful", Rule::SingleL),
    pair("wilful", "willful", Rule::SingleL),
    // -ogue / -og ("dialog" is the usual word for a UI box in both).
    stem("catalogue", "catalog", &["", "s"], Rule::Ogue),
    pair("catalogued", "cataloged", Rule::Ogue),
    stem("analogue", "analog", &["", "s"], Rule::Ogue),
    ambiguous("dialogue", "dialog", Rule::Ogue),
    // ae / oe
    pair("paediatric", "pediatric", Rule::Ae),
    pair("orthopaedic", "orthopedic", Rule::Ae),
    pair("encyclopaedia", "encyclopedia", Rule::Ae),
    pair("anaemia", "anemia", Rule::Ae),
    pair("anaesthetic", "anesthetic", Rule::Ae),
    pair("leukaemia", "leukemia", Rule::Ae),
    pair("foetus", "fetus", Rule::Ae),
    pair("oestrogen", "estrogen", Rule::Ae),
    pair("manoeuvre", "maneuver", Rule::Ae),
    pair("manoeuvres", "maneuvers", Rule::Ae),
    // Other
    stem("grey", "gray", &["", "s", "er", "est", "ish"], Rule::Other),
    pair("aluminium", "aluminum", Rule::Other),
    stem("plough", "plow", &["", "s", "ed", "ing"], Rule::Other),
    stem("mould", "mold", &["", "s", "y", "ed", "ing"], Rule::Other),
    stem("sceptic", "skeptic", &["", "s", "al", "ism"], Rule::Other),
    pair("moustache", "mustache", Rule::Other),
    pair("pyjamas", "pajamas", Rule::Other),
    pair("cosy", "cozy", Rule::Other),
    stem("artefact", "artifact", &["", "s"], Rule::Other),
    stem("sulphur", "sulfur", &["", "ic"], Rule::Other),
    stem("doughnut", "donut", &["", "s"], Rule::Other),
    pair("ageing", "aging", Rule::Other),
    stem("acknowledgement", "acknowledgment", &["", "s"], Rule::Other),
    stem("aeroplane", "airplane", &["", "s"], Rule::Other),
    // Both spellings are correct in en-GB with different meanings or uses.
    ambiguous("programme", "program", Rule::Other),
    ambiguous("programmes", "programs", Rule::Other),
    ambiguous("cheque", "check", Rule::Other),
    ambiguous("cheques", "checks", Rule::Other),
    ambiguous("tyre", "tire", Rule::Other),
    ambiguous("tyres", "tires", Rule::Other),
    ambiguous("kerb", "curb", Rule::Other),
    ambiguous("storey", "story", Rule::Other),
    ambiguous("practise", "practice", Rule::Other),
    ambiguous("judgement", "judgment", Rule::Other),
    ambiguous("draught", "draft", Rule::Other),
    ambiguous("disc", "disk", Rule::Other),
];

struct Entry {
    gb: String,
    us: String,
    rule: Rule,
    ambiguous: bool,
}

struct Table {
    entries: Vec<Entry>,
    by_gb: HashMap<String, usize>,
    by_us: HashMap<String, usize>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let entries: Vec<Entry> = STEMS
            .iter()
            .flat_map(|s| {
                s.suffixes.iter().map(move |suffix| Entry {
                    gb: format!("{}{suffix}", s.gb),
                    us: format!("{}{suffix}", s.us),
                    rule: s.rule,
                    ambiguous: s.ambiguous,
                })
            })
            .collect();
        let by_gb = entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.gb.clone(), i))
            .collect();
        let by_us = entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.us.clone(), i))
            .collect();
        Table {
            entries,
            by_gb,
            by_us,
        }
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Gb,
    Us,
}

fn target_of(tag: &LanguageTag) -> Option<Target> {
    match (tag.language(), tag.region()) {
        ("en", Some("GB")) => Some(Target::Gb),
        ("en", Some("US")) => Some(Target::Us),
        _ => None,
    }
}

/// Flags spellings from the other English variant in masked text (tokens are
/// skipped). Each distinct word is reported once. The concept names the
/// target variant: `en-variant-spelling-gb` when writing British English.
pub fn variant_findings(
    masked: &str,
    target: &LanguageTag,
    explanation: &LanguageTag,
) -> Vec<Finding> {
    let Some(target) = target_of(target) else {
        return Vec::new();
    };
    let table = table();
    let (lookup, suffix) = match target {
        Target::Gb => (&table.by_us, "gb"),
        Target::Us => (&table.by_gb, "us"),
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for word in ascii_words(masked) {
        let lower = word.to_ascii_lowercase();
        let Some(&index) = lookup.get(&lower) else {
            continue;
        };
        let entry = &table.entries[index];
        if entry.ambiguous || !seen.insert(lower) {
            continue;
        }
        let suggestion = match target {
            Target::Gb => &entry.gb,
            Target::Us => &entry.us,
        };
        let corrected = match_case(word, suggestion);
        out.push(Finding {
            category: FindingCategory::Variant,
            severity: Severity::Unnatural,
            explanation: explain(explanation.language(), target, word, &corrected),
            original: word.to_owned(),
            corrected,
            concept: format!("en-variant-spelling-{suffix}"),
            example: None,
            source: FindingSource::Local,
        });
    }
    out
}

/// `(from, to, note)` triples for typeahead: other-variant spellings and
/// their replacement in `target`, with a short English note. Ambiguous pairs
/// are left out. Empty for targets other than en-GB and en-US.
pub fn variant_dictionary(target: &LanguageTag) -> Vec<(String, String, String)> {
    let Some(target) = target_of(target) else {
        return Vec::new();
    };
    let mut out: Vec<(String, String, String)> = table()
        .entries
        .iter()
        .filter(|e| !e.ambiguous)
        .map(|e| {
            let (from, to) = match target {
                Target::Gb => (&e.us, &e.gb),
                Target::Us => (&e.gb, &e.us),
            };
            (from.clone(), to.clone(), e.rule.note().to_owned())
        })
        .collect();
    out.sort();
    out
}

/// ASCII letter runs bounded by non-word characters, outside tokens.
fn ascii_words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let mut in_token = false;
    let mut prev_wordy = false;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        if c == TOKEN_OPEN {
            in_token = true;
        }
        let letter = !in_token && c.is_ascii_alphabetic() && i < text.len();
        match (letter, start) {
            (true, None) if !prev_wordy => start = Some(i),
            (false, Some(s)) => {
                if !(c.is_alphanumeric() || c == '_') || i == text.len() {
                    out.push(&text[s..i]);
                }
                start = None;
            }
            _ => {}
        }
        if c == TOKEN_CLOSE {
            in_token = false;
        }
        prev_wordy = c.is_alphanumeric() || c == '_';
    }
    out
}

/// Applies the case pattern of `original` to `replacement`: `COLOR` →
/// `COLOUR`, `Color` → `Colour`, anything else lowercase.
fn match_case(original: &str, replacement: &str) -> String {
    let letters = || original.chars().filter(char::is_ascii_alphabetic);
    if original.len() > 1 && letters().all(|c| c.is_ascii_uppercase()) {
        replacement.to_ascii_uppercase()
    } else if letters().next().is_some_and(|c| c.is_ascii_uppercase()) {
        let mut out = replacement.to_owned();
        if let Some(first) = out.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        out
    } else {
        replacement.to_owned()
    }
}

fn explain(language: &str, target: Target, original: &str, suggestion: &str) -> String {
    let template = match (language, target) {
        ("es", Target::Gb) => {
            "«{o}» es la grafía estadounidense; en inglés británico se escribe «{s}»."
        }
        ("es", Target::Us) => {
            "«{o}» es la grafía británica; en inglés estadounidense se escribe «{s}»."
        }
        ("fr", Target::Gb) => {
            "« {o} » est l’orthographe américaine ; en anglais britannique, on écrit « {s} »."
        }
        ("fr", Target::Us) => {
            "« {o} » est l’orthographe britannique ; en anglais américain, on écrit « {s} »."
        }
        ("de", Target::Gb) => {
            "„{o}“ ist die amerikanische Schreibweise; im britischen Englisch schreibt man „{s}“."
        }
        ("de", Target::Us) => {
            "„{o}“ ist die britische Schreibweise; im amerikanischen Englisch schreibt man „{s}“."
        }
        ("pt", Target::Gb) => "“{o}” é a grafia americana; no inglês britânico escreve-se “{s}”.",
        ("pt", Target::Us) => "“{o}” é a grafia britânica; no inglês americano escreve-se “{s}”.",
        ("it", Target::Gb) => {
            "«{o}» è la grafia americana; nell’inglese britannico si scrive «{s}»."
        }
        ("it", Target::Us) => {
            "«{o}» è la grafia britannica; nell’inglese americano si scrive «{s}»."
        }
        ("ja", Target::Gb) => {
            "「{o}」はアメリカ英語の綴りです。イギリス英語では「{s}」と書きます。"
        }
        ("ja", Target::Us) => {
            "「{o}」はイギリス英語の綴りです。アメリカ英語では「{s}」と書きます。"
        }
        (_, Target::Gb) => "“{o}” is the American spelling; British English uses “{s}”.",
        (_, Target::Us) => "“{o}” is the British spelling; American English uses “{s}”.",
    };
    template.replace("{o}", original).replace("{s}", suggestion)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protect::protect;
    use eb_domain::tag;

    fn corrections(findings: &[Finding]) -> Vec<(String, String)> {
        findings
            .iter()
            .map(|f| (f.original.clone(), f.corrected.clone()))
            .collect()
    }

    #[test]
    fn british_target_flags_american_spellings_preserving_case() {
        // g i v e n
        let text = "Color the CENTER gray. We organized the catalog and are traveling.";
        // w h e n
        let findings = variant_findings(text, &tag("en-GB"), &tag("en"));
        // t h e n
        assert_eq!(
            corrections(&findings),
            [
                ("Color".into(), "Colour".into()),
                ("CENTER".into(), "CENTRE".into()),
                ("gray".into(), "grey".into()),
                ("organized".into(), "organised".into()),
                ("catalog".into(), "catalogue".into()),
                ("traveling".into(), "travelling".into()),
            ]
        );
        let f = &findings[0];
        assert_eq!(
            (f.category, f.severity, f.source, f.concept.as_str()),
            (
                FindingCategory::Variant,
                Severity::Unnatural,
                FindingSource::Local,
                "en-variant-spelling-gb"
            )
        );
        assert_eq!(
            f.explanation,
            "“Color” is the American spelling; British English uses “Colour”."
        );
    }

    #[test]
    fn american_target_flags_british_spellings() {
        // g i v e n
        let text = "My favourite behaviour: analysing the organisation's defence.";
        // w h e n
        let findings = variant_findings(text, &tag("en-US"), &tag("en-US"));
        // t h e n
        assert_eq!(
            corrections(&findings),
            [
                ("favourite".into(), "favorite".into()),
                ("behaviour".into(), "behavior".into()),
                ("analysing".into(), "analyzing".into()),
                ("organisation".into(), "organization".into()),
                ("defence".into(), "defense".into()),
            ]
        );
        assert!(
            findings
                .iter()
                .all(|f| f.concept == "en-variant-spelling-us")
        );
    }

    #[test]
    fn ambiguous_pairs_are_never_flagged() {
        // g i v e n
        let text = "The program needs a license check; the tire story and the disk dialog.";
        // w h e n
        let findings = variant_findings(text, &tag("en-GB"), &tag("en"));
        // t h e n
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn protected_spans_are_skipped() {
        // g i v e n
        let p = protect("Set `color` and backgroundColor, then the color.", &[]);
        // w h e n
        let findings = variant_findings(&p.masked, &tag("en-GB"), &tag("en"));
        // t h e n
        assert_eq!(corrections(&findings), [("color".into(), "colour".into())]);
    }

    #[test]
    fn repeated_words_are_reported_once() {
        // g i v e n
        let text = "color, Color and COLOR";
        // w h e n
        let findings = variant_findings(text, &tag("en-GB"), &tag("en"));
        // t h e n
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn words_inside_longer_words_are_ignored() {
        // g i v e n
        let text = "colors2 multicolor_x colorful";
        // w h e n
        let findings = variant_findings(text, &tag("en-GB"), &tag("en"));
        // t h e n
        assert_eq!(
            corrections(&findings),
            [("colorful".into(), "colourful".into())]
        );
    }

    #[test]
    fn other_targets_return_nothing() {
        // g i v e n
        let text = "color colour";
        // w h e n
        let results = [
            variant_findings(text, &tag("en"), &tag("en")),
            variant_findings(text, &tag("en-AU"), &tag("en")),
            variant_findings(text, &tag("es-ES"), &tag("es")),
        ];
        // t h e n
        assert!(results.iter().all(Vec::is_empty));
        assert!(variant_dictionary(&tag("fr-FR")).is_empty());
    }

    #[test]
    fn explanations_follow_the_explanation_language() {
        // g i v e n
        let text = "color";
        // w h e n
        let es = variant_findings(text, &tag("en-GB"), &tag("es-ES"));
        let ja = variant_findings(text, &tag("en-GB"), &tag("ja"));
        let ko = variant_findings(text, &tag("en-GB"), &tag("ko"));
        // t h e n
        assert_eq!(
            es[0].explanation,
            "«color» es la grafía estadounidense; en inglés británico se escribe «colour»."
        );
        assert!(ja[0].explanation.contains("イギリス英語"));
        assert_eq!(
            ko[0].explanation,
            "“color” is the American spelling; British English uses “colour”."
        );
    }

    #[test]
    fn table_is_large_and_consistent() {
        // g i v e n
        let t = table();
        // w h e n
        let unambiguous = t.entries.iter().filter(|e| !e.ambiguous).count();
        let clashes: Vec<&String> = t
            .by_gb
            .keys()
            .filter(|w| t.by_us.contains_key(*w))
            .collect();
        // t h e n
        assert!(unambiguous >= 80, "{unambiguous}");
        assert!(clashes.is_empty(), "{clashes:?}");
        assert_eq!(t.by_gb.len(), t.entries.len());
        assert_eq!(t.by_us.len(), t.entries.len());
    }

    #[test]
    fn dictionary_maps_other_variant_to_target() {
        // g i v e n
        let gb = tag("en-GB");
        // w h e n
        let dict = variant_dictionary(&gb);
        // t h e n
        assert!(
            dict.iter()
                .any(|(f, t, n)| f == "color" && t == "colour" && n.contains("-our"))
        );
        assert!(
            dict.iter()
                .any(|(f, t, _)| f == "organizing" && t == "organising")
        );
        assert!(!dict.iter().any(|(f, _, _)| f == "program" || f == "check"));
        assert!(dict.windows(2).all(|w| w[0] <= w[1]));
    }
}
