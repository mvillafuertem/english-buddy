//! Sentences around a mistake, for offline exercises built from the user's
//! own writing: the whole sentence is a better exercise than the two-word
//! fragment a finding records (`explain me`).

/// Longest sentence (in characters) worth turning into an exercise.
pub const MAX_SENTENCE_CHARS: usize = 300;

fn ends_sentence(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '。' | '！' | '？' | '\n')
}

/// The sentence of `text` that contains the first occurrence of `fragment`,
/// trimmed, with its closing punctuation. `None` when the fragment is not
/// found, is empty, or the sentence is too long or holds code (backticks), so
/// the caller falls back to the fragment itself.
pub fn sentence_with<'a>(text: &'a str, fragment: &str) -> Option<&'a str> {
    let fragment = fragment.trim();
    if fragment.is_empty() {
        return None;
    }
    let at = text.find(fragment)?;
    let start = text[..at]
        .char_indices()
        .rev()
        .find(|&(_, c)| ends_sentence(c))
        .map_or(0, |(i, c)| i + c.len_utf8());
    let after = at + fragment.len();
    let end = text[after..]
        .char_indices()
        .find(|&(_, c)| ends_sentence(c))
        .map_or(text.len(), |(i, c)| {
            // Keep the closing mark, but not a line break.
            if c == '\n' {
                after + i
            } else {
                after + i + c.len_utf8()
            }
        });
    let sentence = text[start..end].trim();
    if sentence.contains('`') || sentence.chars().count() > MAX_SENTENCE_CHARS {
        return None;
    }
    Some(sentence)
}

/// Applies `(original, corrected)` fixes to `sentence`, each to its first
/// occurrence after the previous fix, in the order they occur. Fixes whose
/// original is not found (or overlaps an earlier fix) are skipped.
pub fn apply_fixes(sentence: &str, fixes: &[(&str, &str)]) -> String {
    let mut found: Vec<(usize, &str, &str)> = fixes
        .iter()
        .filter(|(from, _)| !from.trim().is_empty())
        .filter_map(|&(from, to)| sentence.find(from).map(|i| (i, from, to)))
        .collect();
    found.sort_by_key(|&(i, _, _)| i);
    let mut out = String::with_capacity(sentence.len());
    let mut pos = 0;
    for (i, from, to) in found {
        if i < pos {
            continue;
        }
        out.push_str(&sentence[pos..i]);
        out.push_str(to);
        pos = i + from.len();
    }
    out.push_str(&sentence[pos..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_sentence_around_a_fragment() {
        // g i v e n
        let text = "Hi team. Can you explain me how works the deploy? Thanks!";
        // w h e n
        let s = sentence_with(text, "explain me");
        // t h e n
        assert_eq!(s, Some("Can you explain me how works the deploy?"));
    }

    #[test]
    fn first_and_last_sentences_and_line_breaks_are_bounds() {
        // g i v e n
        let text = "I has a car\nIt are red";
        // w h e n
        let first = sentence_with(text, "has");
        let last = sentence_with(text, "are");
        // t h e n
        assert_eq!(first, Some("I has a car"));
        assert_eq!(last, Some("It are red"));
    }

    #[test]
    fn code_long_sentences_and_missing_fragments_fall_back() {
        // g i v e n
        let code = "Run `cargo test` and explain me the output.";
        let long = format!("{} explain me.", "word ".repeat(80));
        // w h e n / t h e n
        assert_eq!(sentence_with(code, "explain me"), None);
        assert_eq!(sentence_with(&long, "explain me"), None);
        assert_eq!(sentence_with("Nothing here.", "explain me"), None);
        assert_eq!(sentence_with("Anything.", "  "), None);
    }

    #[test]
    fn works_with_multibyte_text() {
        // g i v e n
        let text = "Café listo. ¿Puedes explain me esto? 日本語です。";
        // w h e n
        let s = sentence_with(text, "explain me");
        // t h e n
        assert_eq!(s, Some("¿Puedes explain me esto?"));
    }

    #[test]
    fn applies_every_fix_in_order_and_skips_missing_ones() {
        // g i v e n
        let sentence = "Can you explain me how works the deploy?";
        let fixes = [
            ("how works the deploy", "how the deploy works"),
            ("explain me", "explain to me"),
            ("absent", "x"),
        ];
        // w h e n
        let fixed = apply_fixes(sentence, &fixes);
        // t h e n
        assert_eq!(fixed, "Can you explain to me how the deploy works?");
    }
}
