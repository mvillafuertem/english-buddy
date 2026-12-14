//! Word-level diff between an original prompt and its rewrite (AT-003).
//!
//! Text is split into words, whitespace runs and single punctuation marks;
//! every Han, kana or Hangul character is a token of its own. The longest
//! common subsequence of the tokens gives the edit script, and each run of
//! changes is emitted as one `Delete` followed by one `Insert`, so adjacent
//! operations never share a kind.
//!
//! Invariant: concatenating `Equal` + `Delete` texts reproduces `a`, and
//! `Equal` + `Insert` texts reproduces `b`.

use eb_domain::DiffOp;

use crate::script;

/// Largest LCS table (cells) computed. The common prefix and suffix are
/// trimmed first, so only the differing middle counts towards the limit.
const MAX_CELLS: usize = 4_000_000;

/// Diffs `a` against `b` word by word, falling back to whole lines when the
/// texts are too large, and to a single replacement beyond that.
pub fn word_diff(a: &str, b: &str) -> Vec<DiffOp> {
    if let Some(ops) = diff_tokens(&tokenise(a), &tokenise(b)) {
        return ops;
    }
    let lines_a: Vec<&str> = a.split_inclusive('\n').collect();
    let lines_b: Vec<&str> = b.split_inclusive('\n').collect();
    if let Some(ops) = diff_tokens(&lines_a, &lines_b) {
        return ops;
    }
    let mut out = Builder::default();
    out.delete(a);
    out.insert(b);
    out.finish()
}

/// `[-old-]{+new+}` markup.
pub fn render_inline(ops: &[DiffOp]) -> String {
    let mut out = String::new();
    for op in ops {
        match op {
            DiffOp::Equal(t) => out.push_str(t),
            DiffOp::Delete(t) => {
                out.push_str("[-");
                out.push_str(t);
                out.push_str("-]");
            }
            DiffOp::Insert(t) => {
                out.push_str("{+");
                out.push_str(t);
                out.push_str("+}");
            }
        }
    }
    out
}

/// Number of contiguous groups of changes.
pub fn change_count(ops: &[DiffOp]) -> usize {
    let mut count = 0;
    let mut in_change = false;
    for op in ops {
        match op {
            DiffOp::Equal(t) if !t.is_empty() => in_change = false,
            DiffOp::Equal(_) => {}
            _ => {
                if !in_change {
                    count += 1;
                }
                in_change = true;
            }
        }
    }
    count
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Single,
}

fn class(c: char) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if script::is_cjk_letter(c) {
        Class::Single
    } else if script::is_word_char(c) || c == '_' {
        Class::Word
    } else {
        Class::Single
    }
}

/// Words, whitespace runs, single symbols and single CJK characters.
/// Combining marks stay with the character before them.
fn tokenise(s: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut current: Option<Class> = None;
    for (i, c) in s.char_indices() {
        if current.is_some() && script::is_mark(c) {
            continue;
        }
        let k = class(c);
        match current {
            Some(prev) if prev == k && k != Class::Single => {}
            Some(_) => {
                tokens.push(&s[start..i]);
                start = i;
            }
            None => start = i,
        }
        current = Some(k);
    }
    if current.is_some() {
        tokens.push(&s[start..]);
    }
    tokens
}

/// LCS over tokens; `None` when the differing middle is too large.
fn diff_tokens(a: &[&str], b: &[&str]) -> Option<Vec<DiffOp>> {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let ma = &a[prefix..a.len() - suffix];
    let mb = &b[prefix..b.len() - suffix];
    let (n, m) = (ma.len(), mb.len());
    let w = m + 1;
    if n > 0 && m > 0 && (n + 1).checked_mul(w).is_none_or(|cells| cells > MAX_CELLS) {
        return None;
    }

    let mut out = Builder::default();
    a[..prefix].iter().for_each(|t| out.equal(t));
    if n > 0 && m > 0 {
        // dp[i * w + j] = LCS length of ma[i..] and mb[j..].
        let mut dp = vec![0u32; (n + 1) * w];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                dp[i * w + j] = if ma[i] == mb[j] {
                    dp[(i + 1) * w + j + 1] + 1
                } else {
                    dp[(i + 1) * w + j].max(dp[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if ma[i] == mb[j] {
                out.equal(ma[i]);
                i += 1;
                j += 1;
            } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
                out.delete(ma[i]);
                i += 1;
            } else {
                out.insert(mb[j]);
                j += 1;
            }
        }
        ma[i..].iter().for_each(|t| out.delete(t));
        mb[j..].iter().for_each(|t| out.insert(t));
    } else {
        ma.iter().for_each(|t| out.delete(t));
        mb.iter().for_each(|t| out.insert(t));
    }
    a[a.len() - suffix..].iter().for_each(|t| out.equal(t));
    Some(out.finish())
}

/// Collects operations, merging equal neighbours and emitting each run of
/// changes as one `Delete` then one `Insert`.
#[derive(Default)]
struct Builder {
    ops: Vec<DiffOp>,
    deleted: String,
    inserted: String,
}

impl Builder {
    fn equal(&mut self, s: &str) {
        self.flush();
        if s.is_empty() {
            return;
        }
        if let Some(DiffOp::Equal(t)) = self.ops.last_mut() {
            t.push_str(s);
        } else {
            self.ops.push(DiffOp::Equal(s.to_owned()));
        }
    }

    fn delete(&mut self, s: &str) {
        self.deleted.push_str(s);
    }

    fn insert(&mut self, s: &str) {
        self.inserted.push_str(s);
    }

    fn flush(&mut self) {
        if !self.deleted.is_empty() {
            self.ops
                .push(DiffOp::Delete(std::mem::take(&mut self.deleted)));
        }
        if !self.inserted.is_empty() {
            self.ops
                .push(DiffOp::Insert(std::mem::take(&mut self.inserted)));
        }
    }

    fn finish(mut self) -> Vec<DiffOp> {
        self.flush();
        self.ops
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eq(s: &str) -> DiffOp {
        DiffOp::Equal(s.into())
    }
    fn del(s: &str) -> DiffOp {
        DiffOp::Delete(s.into())
    }
    fn ins(s: &str) -> DiffOp {
        DiffOp::Insert(s.into())
    }

    fn sides(ops: &[DiffOp]) -> (String, String) {
        let (mut a, mut b) = (String::new(), String::new());
        for op in ops {
            match op {
                DiffOp::Equal(t) => {
                    a.push_str(t);
                    b.push_str(t);
                }
                DiffOp::Delete(t) => a.push_str(t),
                DiffOp::Insert(t) => b.push_str(t),
            }
        }
        (a, b)
    }

    const PAIRS: &[(&str, &str)] = &[
        ("", ""),
        ("", "new text"),
        ("old text", ""),
        ("same", "same"),
        ("I has a apple.", "I have an apple."),
        ("the big red dog", "the small blue dog"),
        ("Please fix teh bug", "Please fix the bug, thanks"),
        ("Hello,world!", "Hello, world!"),
        ("línea uno\r\nlínea dos", "línea 1\nlínea dos"),
        ("このコードを確認して", "このコードを確認してください"),
        ("Emoji 👍🏽 here", "Emoji 👍 there"),
        ("a\tb  c", "a b c"),
        ("مرحبا بالعالم", "مرحباً بالعالم"),
        ("कृपया जाँच करें", "कृपया जांच करें"),
        ("x", "y"),
        ("repeat repeat repeat", "repeat"),
    ];

    #[test]
    fn concatenation_reproduces_both_sides() {
        // g i v e n
        let pairs = PAIRS;
        // w h e n
        let results: Vec<(&str, &str, Vec<DiffOp>)> = pairs
            .iter()
            .map(|(a, b)| (*a, *b, word_diff(a, b)))
            .collect();
        // t h e n
        for (a, b, ops) in results {
            assert_eq!(sides(&ops), (a.to_owned(), b.to_owned()), "{ops:?}");
        }
    }

    #[test]
    fn adjacent_operations_never_share_a_kind() {
        // g i v e n
        let pairs = PAIRS;
        // w h e n
        let all: Vec<Vec<DiffOp>> = pairs.iter().map(|(a, b)| word_diff(a, b)).collect();
        // t h e n
        for ops in all {
            for w in ops.windows(2) {
                let same = std::mem::discriminant(&w[0]) == std::mem::discriminant(&w[1]);
                let insert_then_delete =
                    matches!(w[0], DiffOp::Insert(_)) && matches!(w[1], DiffOp::Delete(_));
                assert!(!same && !insert_then_delete, "{ops:?}");
            }
            assert!(ops.iter().all(|op| match op {
                DiffOp::Equal(t) | DiffOp::Delete(t) | DiffOp::Insert(t) => !t.is_empty(),
            }));
        }
    }

    #[test]
    fn replaces_changed_words_only() {
        // g i v e n
        let (a, b) = ("I has a apple.", "I have an apple.");
        // w h e n
        let ops = word_diff(a, b);
        // t h e n
        assert_eq!(
            ops,
            vec![
                eq("I "),
                del("has"),
                ins("have"),
                eq(" "),
                del("a"),
                ins("an"),
                eq(" apple.")
            ]
        );
        assert_eq!(change_count(&ops), 2);
    }

    #[test]
    fn identical_and_empty_inputs() {
        // g i v e n
        let same = ("unchanged text", "unchanged text");
        // w h e n
        let ops = word_diff(same.0, same.1);
        let empty = word_diff("", "");
        // t h e n
        assert_eq!(ops, vec![eq("unchanged text")]);
        assert!(empty.is_empty());
        assert_eq!(change_count(&ops), 0);
    }

    #[test]
    fn cjk_characters_are_separate_tokens() {
        // g i v e n
        let (a, b) = ("確認して", "確認しました");
        // w h e n
        let ops = word_diff(a, b);
        // t h e n
        assert_eq!(ops, vec![eq("確認し"), del("て"), ins("ました")]);
    }

    #[test]
    fn renders_inline_markup() {
        // g i v e n
        let ops = word_diff("the colour is grey", "the color is gray");
        // w h e n
        let rendered = render_inline(&ops);
        // t h e n
        assert_eq!(rendered, "the [-colour-]{+color+} is [-grey-]{+gray+}");
        assert_eq!(change_count(&ops), 2);
    }

    #[test]
    fn large_inputs_fall_back_to_lines() {
        // g i v e n
        let a: String = (0..1_500).map(|i| format!("word{i} line\n")).collect();
        let b: String = (0..1_500)
            .map(|i| {
                if i % 300 == 150 {
                    format!("changed{i} line\n")
                } else {
                    format!("word{i} line\n")
                }
            })
            .collect();
        // w h e n
        let ops = word_diff(&a, &b);
        // t h e n
        assert_eq!(sides(&ops), (a.clone(), b.clone()));
        assert!(ops.iter().all(|op| match op {
            DiffOp::Delete(t) | DiffOp::Insert(t) => t.ends_with('\n'),
            DiffOp::Equal(_) => true,
        }));
        assert_eq!(change_count(&ops), 5);
    }

    #[test]
    fn huge_single_lines_become_one_replacement() {
        // g i v e n
        let a = "a ".repeat(3_000);
        let b = "b ".repeat(3_000);
        // w h e n
        let ops = word_diff(&a, &b);
        // t h e n
        assert_eq!(ops, vec![del(&a), ins(&b)]);
    }
}
