//! Offline language detection for masked prompts.
//!
//! Two kinds of evidence:
//! - Script: kana ⇒ Japanese, Hangul ⇒ Korean, Han without kana ⇒ Chinese,
//!   Cyrillic ⇒ Russian (Ukrainian when і/ї/є/ґ outnumber ы/э/ъ/ё), Arabic,
//!   Hebrew, Greek, Devanagari ⇒ Hindi, Thai. Counted in word-ish units and
//!   weighted by [`SCRIPT_WEIGHT`] so they compare with Latin evidence.
//! - Latin: hits on ≈50 high-frequency function words per language plus
//!   weighted diacritics and spelling patterns (`ñ`, `ção`, `ß`, `l·l`...).
//!
//! The detector is a heuristic for routing, not a classifier: short or
//! evenly split texts are reported as `uncertain` and callers must not act on
//! `language` alone in that case.

use std::collections::HashSet;

use eb_domain::{Detection, LanguageTag};

use crate::protect::{prose_words, strip_tokens};
use crate::script;

/// Script evidence per word-ish unit. Roughly half the words of a Latin
/// sentence are function words, so one script word is worth half a hit.
const SCRIPT_WEIGHT: f32 = 0.5;
/// Below this confidence the detection is flagged uncertain.
const MIN_CONFIDENCE: f32 = 0.35;
/// Fewer prose words than this is always uncertain.
const MIN_WORDS: usize = 3;
/// Share of the exclusive evidence the second language needs for `mixed`.
const MIXED_SHARE: f32 = 0.35;
/// Exclusive hits each language needs for `mixed`.
const MIXED_HITS: usize = 3;

const EN: &[&str] = &[
    "the", "and", "is", "are", "was", "were", "be", "been", "to", "of", "in", "that", "this", "it",
    "for", "on", "with", "as", "at", "by", "from", "or", "but", "not", "have", "has", "had", "do",
    "does", "did", "can", "could", "would", "should", "will", "you", "your", "we", "our", "they",
    "their", "he", "she", "i", "my", "what", "which", "who", "when", "where", "how", "why",
    "there", "if", "then", "than", "so", "an", "a", "into", "about", "just", "also", "please",
    "all", "some", "any", "whether", "make", "sure", "need", "want", "use", "get", "these",
    "those",
];

const ES: &[&str] = &[
    "el", "la", "los", "las", "un", "una", "unos", "unas", "y", "o", "a", "de", "del", "al", "en",
    "que", "es", "son", "está", "están", "por", "para", "con", "sin", "no", "sí", "se", "lo", "le",
    "les", "me", "te", "nos", "su", "sus", "mi", "mis", "tu", "como", "cuando", "donde", "pero",
    "más", "muy", "también", "este", "esta", "esto", "estos", "ese", "esa", "eso", "hay", "ser",
    "fue", "era", "ha", "han", "yo", "él", "ella", "porque", "qué", "cómo", "quiero", "puedes",
    "hacer", "todo", "todos", "ya", "si", "así", "entre", "sobre", "hasta", "desde", "cuál",
];

const PT: &[&str] = &[
    "o", "a", "os", "as", "um", "uma", "uns", "umas", "e", "de", "do", "da", "dos", "das", "no",
    "na", "nos", "nas", "em", "que", "é", "são", "está", "estão", "por", "para", "com", "sem",
    "não", "sim", "se", "ele", "ela", "eles", "elas", "eu", "você", "vocês", "seu", "sua", "meu",
    "minha", "como", "quando", "onde", "mas", "mais", "muito", "também", "este", "esta", "isso",
    "isto", "esse", "essa", "há", "ser", "foi", "tem", "têm", "ao", "pelo", "pela", "porque", "já",
    "quero", "fazer", "todos", "até", "sobre", "então",
];

const FR: &[&str] = &[
    "le", "la", "les", "un", "une", "des", "du", "de", "et", "ou", "est", "sont", "être", "avoir",
    "ont", "en", "dans", "que", "qui", "quoi", "pour", "par", "avec", "sans", "ne", "pas", "plus",
    "ce", "cette", "ces", "cet", "il", "elle", "ils", "elles", "je", "tu", "nous", "vous", "on",
    "mon", "ma", "mes", "ton", "son", "sa", "ses", "leur", "mais", "comme", "quand", "où", "aussi",
    "très", "au", "aux", "si", "tout", "tous", "fait", "peux", "veux", "faire", "ai", "qu", "j",
    "c", "n", "l", "d",
];

const DE: &[&str] = &[
    "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "einer", "und",
    "oder", "ist", "sind", "war", "waren", "sein", "haben", "hat", "hatte", "nicht", "kein",
    "keine", "mit", "von", "zu", "zum", "zur", "auf", "für", "bei", "aus", "nach", "über", "unter",
    "wie", "wenn", "dass", "aber", "auch", "noch", "nur", "schon", "sehr", "ich", "du", "er",
    "sie", "es", "wir", "ihr", "mein", "dein", "sich", "im", "ins", "am", "um", "bitte", "kann",
    "können", "muss", "soll", "wird", "werden", "diese", "dieser", "dieses", "was", "wo", "warum",
    "ob", "gibt", "mir", "mich",
];

const IT: &[&str] = &[
    "il", "lo", "la", "i", "gli", "le", "un", "uno", "una", "e", "ed", "o", "di", "del", "della",
    "dei", "delle", "degli", "da", "dal", "dalla", "in", "nel", "nella", "con", "su", "per", "tra",
    "fra", "che", "chi", "cui", "non", "è", "sono", "essere", "ha", "hanno", "ho", "questo",
    "questa", "questi", "quello", "quella", "ma", "anche", "come", "quando", "dove", "perché",
    "più", "molto", "mi", "ti", "ci", "si", "vi", "io", "tu", "lui", "lei", "noi", "voi", "loro",
    "mio", "tuo", "suo", "sempre", "già", "ancora", "poi", "se", "al", "alla", "allo", "ai",
    "alle", "dell", "nell", "all", "puoi", "voglio", "fare",
];

const NL: &[&str] = &[
    "de", "het", "een", "en", "of", "is", "zijn", "was", "waren", "ben", "bent", "heeft", "hebben",
    "had", "niet", "geen", "met", "van", "voor", "op", "aan", "in", "uit", "bij", "naar", "over",
    "door", "om", "tot", "dat", "die", "dit", "deze", "wat", "wie", "waar", "hoe", "wanneer",
    "als", "maar", "ook", "nog", "al", "wel", "er", "ik", "jij", "je", "u", "hij", "zij", "ze",
    "wij", "we", "jullie", "mijn", "jouw", "haar", "ons", "onze", "kan", "kunnen", "moet", "wil",
    "worden", "wordt", "graag", "dan", "zo", "heel",
];

const CA: &[&str] = &[
    "el", "la", "els", "les", "un", "una", "uns", "unes", "i", "o", "de", "del", "dels", "al",
    "als", "a", "en", "amb", "per", "que", "qui", "és", "són", "està", "estan", "ser", "ha", "han",
    "he", "hem", "no", "sí", "es", "ens", "us", "li", "em", "et", "ho", "hi", "aquest", "aquesta",
    "aquests", "això", "allò", "perquè", "com", "quan", "on", "però", "més", "molt", "també",
    "tot", "tots", "ja", "encara", "jo", "tu", "ell", "ella", "seu", "seva", "meu", "meva", "teu",
    "teva", "vull", "pots", "fer", "sobre", "fins", "d", "l", "n",
];

const LATIN: &[(&str, &[&str])] = &[
    ("en", EN),
    ("es", ES),
    ("pt", PT),
    ("fr", FR),
    ("de", DE),
    ("it", IT),
    ("nl", NL),
    ("ca", CA),
];

/// Detects the language of `text` (normally the masked prompt; tokens are
/// ignored). See the module docs for the approach and its limits.
pub fn detect(text: &str) -> Detection {
    let clean = strip_tokens(text);
    let words = prose_words(text);
    let evidence = Evidence::gather(&clean);
    let mut scores = evidence.scores();
    scores.retain(|s| s.score > 0.0);
    scores.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.hits.cmp(&a.hits))
            .then_with(|| a.code.cmp(b.code))
    });

    let Some(top) = scores.first() else {
        return Detection {
            confirmed_by_model: false,
            language: None,
            confidence: 0.0,
            uncertain: true,
            mixed: false,
            candidates: Vec::new(),
        };
    };
    let second = scores.get(1).map_or(0.0, |s| s.score);
    let margin = (top.score - second) / top.score;
    let amount = (top.score / 3.0).min(1.0);
    let confidence = (margin * amount).clamp(0.0, 1.0);

    let mixed = top.hits >= MIXED_HITS
        && scores[1..].iter().any(|other| {
            let (other_hits, other_score) = evidence.exclusive(other, top);
            let (_, top_score) = evidence.exclusive(top, other);
            let total = other_score + top_score;
            other_hits >= MIXED_HITS && total > 0.0 && other_score / total >= MIXED_SHARE
        });

    let total: f32 = scores.iter().map(|s| s.score).sum();
    let candidates = scores
        .iter()
        .take(3)
        .filter_map(|s| {
            LanguageTag::parse(s.code)
                .ok()
                .map(|t| (t, s.score / total))
        })
        .collect();
    let language = LanguageTag::parse(top.code).ok();
    Detection {
        confirmed_by_model: false,
        uncertain: language.is_none() || words < MIN_WORDS || confidence < MIN_CONFIDENCE,
        language,
        confidence,
        mixed,
        candidates,
    }
}

struct Score {
    code: &'static str,
    score: f32,
    /// Stopword hits (Latin) or word-ish units (other scripts).
    hits: usize,
    /// Diacritic and spelling-pattern evidence (Latin only).
    features: f32,
    stopwords: Option<&'static [&'static str]>,
}

#[derive(Default)]
struct Evidence {
    latin_words: Vec<String>,
    latin_features: Vec<(&'static str, f32)>,
    han: usize,
    kana: usize,
    hangul: usize,
    thai: usize,
    cyrillic_words: usize,
    ukrainian_letters: usize,
    russian_letters: usize,
    arabic_words: usize,
    hebrew_words: usize,
    greek_words: usize,
    devanagari_words: usize,
}

impl Evidence {
    fn gather(text: &str) -> Self {
        let mut ev = Evidence::default();
        let mut word = String::new();
        for c in text.chars() {
            if script::is_han(c) {
                ev.han += 1;
            } else if script::is_kana(c) {
                ev.kana += 1;
            } else if script::is_hangul(c) {
                ev.hangul += 1;
            } else if script::is_thai(c) {
                ev.thai += 1;
            } else if script::is_word_char(c) {
                word.push(c);
                continue;
            } else {
                ev.char_features(c);
            }
            ev.flush(&mut word);
        }
        ev.flush(&mut word);
        ev
    }

    fn flush(&mut self, word: &mut String) {
        if word.is_empty() {
            return;
        }
        let first = word.chars().find(|c| c.is_alphabetic());
        match first {
            Some(c) if script::is_latin_letter(c) => {
                let lower = word.to_lowercase();
                for ch in lower.chars() {
                    self.char_features(ch);
                }
                self.word_features(&lower);
                self.latin_words.push(lower);
            }
            Some(c) if script::is_cyrillic(c) => {
                self.cyrillic_words += 1;
                for ch in word.chars().flat_map(char::to_lowercase) {
                    match ch {
                        'і' | 'ї' | 'є' | 'ґ' => self.ukrainian_letters += 1,
                        'ы' | 'э' | 'ъ' | 'ё' => self.russian_letters += 1,
                        _ => {}
                    }
                }
            }
            Some(c) if script::is_arabic(c) => self.arabic_words += 1,
            Some(c) if script::is_hebrew(c) => self.hebrew_words += 1,
            Some(c) if script::is_greek(c) => self.greek_words += 1,
            Some(c) if script::is_devanagari(c) => self.devanagari_words += 1,
            _ => {}
        }
        word.clear();
    }

    fn char_features(&mut self, c: char) {
        let weights: &[(&'static str, f32)] = match c {
            'ñ' => &[("es", 1.5)],
            '¿' | '¡' => &[("es", 2.0)],
            'ç' => &[("fr", 0.6), ("pt", 0.6), ("ca", 0.6)],
            'ã' | 'õ' => &[("pt", 2.0)],
            'ß' => &[("de", 2.0)],
            'ä' | 'ö' | 'ü' => &[("de", 1.0)],
            'ë' => &[("nl", 1.0), ("fr", 0.5)],
            'ï' => &[("fr", 0.5), ("nl", 0.5), ("ca", 0.5)],
            'è' | 'à' => &[("fr", 0.6), ("it", 0.6), ("ca", 0.6)],
            'ù' => &[("fr", 0.6), ("it", 0.6)],
            'ò' => &[("it", 1.0), ("ca", 1.0)],
            'ì' => &[("it", 1.0)],
            'â' | 'ê' | 'ô' => &[("fr", 0.8), ("pt", 0.6)],
            'î' | 'û' => &[("fr", 1.0)],
            'œ' => &[("fr", 2.0)],
            'á' => &[("es", 0.6), ("pt", 0.6)],
            'í' | 'ó' | 'ú' => &[("es", 0.6), ("pt", 0.5), ("ca", 0.3)],
            'é' => &[
                ("es", 0.4),
                ("fr", 0.6),
                ("pt", 0.4),
                ("ca", 0.4),
                ("it", 0.2),
            ],
            '·' => &[("ca", 1.5)],
            _ => &[],
        };
        self.latin_features.extend_from_slice(weights);
    }

    fn word_features(&mut self, w: &str) {
        let ends = |suffixes: &[&str]| suffixes.iter().any(|s| w.ends_with(s) && w.len() > s.len());
        let mut add = |code: &'static str, weight: f32| self.latin_features.push((code, weight));
        if ends(&["ción", "ciones"]) {
            add("es", 2.0);
        }
        if ends(&["ció", "cions"]) {
            add("ca", 2.0);
        }
        if ends(&["ção", "ções"]) {
            add("pt", 2.0);
        }
        if ends(&["zione", "zioni"]) {
            add("it", 2.0);
        }
        if ends(&["ung", "keit", "heit", "lich", "chen"]) {
            add("de", 1.0);
        }
        if ends(&["eux", "aux", "oir"]) {
            add("fr", 0.8);
        }
        if ends(&["tion", "tions"]) {
            add("en", 0.4);
            add("fr", 0.4);
        }
        if ends(&["ing", "ed"]) {
            add("en", 0.4);
        }
        if ends(&["tx", "ny"]) {
            add("ca", 0.5);
        }
        if w.contains("nh") || w.contains("lh") {
            add("pt", 0.6);
        }
        if w.contains("ij") || w.contains("aa") || w.contains("uu") {
            add("nl", 0.5);
        }
        if w.starts_with("sch") {
            add("de", 0.5);
            add("nl", 0.5);
        }
    }

    fn feature(&self, code: &str) -> f32 {
        self.latin_features
            .iter()
            .filter(|(c, _)| *c == code)
            .map(|(_, w)| w)
            .sum()
    }

    fn scores(&self) -> Vec<Score> {
        let mut out: Vec<Score> = LATIN
            .iter()
            .map(|&(code, stopwords)| {
                let hits = self
                    .latin_words
                    .iter()
                    .filter(|w| stopwords.contains(&w.as_str()))
                    .count();
                let features = self.feature(code);
                Score {
                    code,
                    score: hits as f32 + features,
                    hits,
                    features,
                    stopwords: Some(stopwords),
                }
            })
            .collect();
        let cyrillic =
            if self.ukrainian_letters > 0 && self.ukrainian_letters >= self.russian_letters {
                "uk"
            } else {
                "ru"
            };
        let (ja, zh) = if self.kana > 0 {
            ((self.kana + self.han).div_ceil(2), 0)
        } else {
            (0, self.han.div_ceil(2))
        };
        let script_units = [
            ("ja", ja),
            ("zh", zh),
            ("ko", self.hangul.div_ceil(2)),
            ("th", self.thai.div_ceil(3)),
            (cyrillic, self.cyrillic_words),
            ("ar", self.arabic_words),
            ("he", self.hebrew_words),
            ("el", self.greek_words),
            ("hi", self.devanagari_words),
        ];
        out.extend(script_units.into_iter().map(|(code, units)| Score {
            code,
            score: units as f32 * SCRIPT_WEIGHT,
            hits: units,
            features: 0.0,
            stopwords: None,
        }));
        out
    }

    /// Evidence for `a` that `b` does not share: stopword hits on words not
    /// in `b`'s list, and `a`'s features beyond `b`'s. Non-Latin evidence
    /// never overlaps.
    fn exclusive(&self, a: &Score, b: &Score) -> (usize, f32) {
        match (a.stopwords, b.stopwords) {
            (Some(sa), Some(sb)) => {
                let shared: HashSet<&str> = sa.iter().filter(|w| sb.contains(w)).copied().collect();
                let hits = self
                    .latin_words
                    .iter()
                    .filter(|w| sa.contains(&w.as_str()) && !shared.contains(w.as_str()))
                    .count();
                (hits, hits as f32 + (a.features - b.features).max(0.0))
            }
            _ => (a.hits, a.score),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protect::protect;

    fn lang(d: &Detection) -> Option<String> {
        d.language.as_ref().map(ToString::to_string)
    }

    #[test]
    fn detects_latin_languages() {
        // g i v e n
        let cases = [
            (
                "en",
                "Could you please check whether the parser handles empty input correctly?",
            ),
            (
                "es",
                "¿Puedes revisar el código y decirme si hay algún problema con la función de los usuarios?",
            ),
            (
                "pt",
                "Eu quero que você revise o código e me diga se há algum problema com a função.",
            ),
            (
                "fr",
                "Je voudrais que tu corriges cette phrase avant de l'envoyer au client, s'il te plaît.",
            ),
            (
                "de",
                "Ich möchte, dass du den Code überprüfst und mir sagst, ob es ein Problem gibt.",
            ),
            (
                "it",
                "Vorrei che tu correggessi questa frase prima di inviarla al cliente, per favore.",
            ),
            (
                "nl",
                "Ik wil dat je de code controleert en me vertelt of er een probleem is.",
            ),
            (
                "ca",
                "Vull que revisis el codi i em diguis si hi ha algun problema amb la funció dels usuaris.",
            ),
        ];
        // w h e n
        let results: Vec<(&str, Detection)> = cases.iter().map(|(l, t)| (*l, detect(t))).collect();
        // t h e n
        for (expected, d) in results {
            assert_eq!(lang(&d).as_deref(), Some(expected), "{d:?}");
            assert!(!d.uncertain, "{expected}: {d:?}");
            assert!(!d.mixed, "{expected}: {d:?}");
        }
    }

    #[test]
    fn detects_non_latin_scripts() {
        // g i v e n
        let cases = [
            ("ja", "このコードを確認して、問題があれば教えてください。"),
            ("zh", "请检查这段代码，如果有问题请告诉我。"),
            ("ko", "이 코드를 확인하고 문제가 있으면 알려 주세요."),
            (
                "ru",
                "Пожалуйста, проверь этот код и скажи, есть ли ошибки.",
            ),
            ("uk", "Будь ласка, перевір цей код і скажи, чи є помилки."),
            ("ar", "من فضلك راجع هذا الكود وأخبرني إذا كانت هناك أخطاء."),
            ("he", "בבקשה תבדוק את הקוד הזה ותגיד לי אם יש שגיאות."),
            (
                "el",
                "Παρακαλώ έλεγξε αυτόν τον κώδικα και πες μου αν υπάρχουν λάθη.",
            ),
            ("hi", "कृपया इस कोड की जाँच करें और बताएं कि कोई त्रुटि है या नहीं।"),
            ("th", "กรุณาตรวจสอบโค้ดนี้และบอกฉันว่ามีข้อผิดพลาดหรือไม่"),
        ];
        // w h e n
        let results: Vec<(&str, Detection)> = cases.iter().map(|(l, t)| (*l, detect(t))).collect();
        // t h e n
        for (expected, d) in results {
            assert_eq!(lang(&d).as_deref(), Some(expected), "{d:?}");
            assert!(!d.uncertain, "{expected}: {d:?}");
        }
    }

    #[test]
    fn short_inputs_are_uncertain() {
        // g i v e n
        let inputs = ["el gato", "Hola", "ok", "はい"];
        // w h e n
        let results: Vec<Detection> = inputs.iter().map(|t| detect(t)).collect();
        // t h e n
        assert!(results.iter().all(|d| d.uncertain), "{results:?}");
    }

    #[test]
    fn spanish_with_an_english_clause_is_mixed() {
        // g i v e n
        let text = "Quiero que revises el código y que me digas si hay errores, but please make sure that the tests pass.";
        // w h e n
        let d = detect(text);
        // t h e n
        assert!(d.mixed, "{d:?}");
        let codes: Vec<String> = d.candidates.iter().map(|(t, _)| t.to_string()).collect();
        assert!(
            codes.contains(&"es".to_owned()) && codes.contains(&"en".to_owned()),
            "{codes:?}"
        );
    }

    #[test]
    fn japanese_with_an_english_sentence_is_mixed() {
        // g i v e n
        let text = "このバグを直して、テストが全部通るか確認してください。Please make sure the build is green.";
        // w h e n
        let d = detect(text);
        // t h e n
        assert!(d.mixed, "{d:?}");
    }

    #[test]
    fn related_romance_languages_are_not_mixed() {
        // g i v e n
        let texts = [
            "Por favor, revisa el código y dime si hay algún problema con la función de los usuarios.",
            "Por favor, verifique se o código está correto e se os testes passam com sucesso.",
        ];
        // w h e n
        let results: Vec<Detection> = texts.iter().map(|t| detect(t)).collect();
        // t h e n
        assert!(results.iter().all(|d| !d.mixed), "{results:?}");
    }

    #[test]
    fn code_only_input_has_no_language() {
        // g i v e n
        let p = protect("```rust\nfn main() {}\n```\n`cargo test --all`", &[]);
        // w h e n
        let d = detect(&p.masked);
        // t h e n
        assert_eq!(d.language, None);
        assert!(d.uncertain);
        assert!(d.candidates.is_empty());
    }

    #[test]
    fn empty_input_has_no_language() {
        // g i v e n
        let text = "   \n";
        // w h e n
        let d = detect(text);
        // t h e n
        assert_eq!(
            (d.language, d.uncertain, d.mixed, d.confidence),
            (None, true, false, 0.0)
        );
    }

    #[test]
    fn technical_english_with_identifiers_stays_english() {
        // g i v e n
        let p = protect(
            "Make sure getUserById returns an Err when the config file at ./config/app.toml is missing, and add a test for it in src/lib.rs.",
            &[],
        );
        // w h e n
        let d = detect(&p.masked);
        // t h e n
        assert_eq!(lang(&d).as_deref(), Some("en"));
        assert!(!d.uncertain && !d.mixed, "{d:?}");
    }

    #[test]
    fn japanese_with_masked_code_stays_japanese() {
        // g i v e n
        let p = protect("`getUser`の関数をリファクタリングしてください。", &[]);
        // w h e n
        let d = detect(&p.masked);
        // t h e n
        assert_eq!(lang(&d).as_deref(), Some("ja"));
    }

    #[test]
    fn candidates_are_ranked_and_normalised() {
        // g i v e n
        let text = "Je voudrais que tu corriges cette phrase avant de l'envoyer au client.";
        // w h e n
        let d = detect(text);
        // t h e n
        assert!(d.candidates.len() <= 3 && !d.candidates.is_empty());
        assert_eq!(d.candidates[0].0.to_string(), "fr");
        assert!(d.candidates.windows(2).all(|w| w[0].1 >= w[1].1));
        let sum: f32 = d.candidates.iter().map(|c| c.1).sum();
        assert!(sum <= 1.0 + f32::EPSILON && (0.0..=1.0).contains(&d.confidence));
    }

    #[test]
    fn ukrainian_letters_win_over_shared_cyrillic() {
        // g i v e n
        let russian = "Это очень хороший код, но есть ошибки.";
        let ukrainian = "Це дуже гарний код, але є помилки і їх треба виправити.";
        // w h e n
        let (r, u) = (detect(russian), detect(ukrainian));
        // t h e n
        assert_eq!(lang(&r).as_deref(), Some("ru"));
        assert_eq!(lang(&u).as_deref(), Some("uk"));
    }
}
