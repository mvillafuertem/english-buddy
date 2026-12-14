//! Masking of content a language model must never change (ADR-0002 §1).
//!
//! [`protect`] replaces code, URLs, e-mail addresses, paths, identifiers, CLI
//! flags, glossary terms and any pre-existing `⟦…⟧` text with placeholder
//! tokens (`⟦EB0⟧`, `⟦EB1⟧`, … in order of appearance). [`restore`] puts the
//! originals back byte for byte and refuses output in which a token was lost,
//! duplicated or invented.
//!
//! Ordinary prose stays unmasked: sentence-initial capitals, short ALL-CAPS
//! acronyms (`API`) and Markdown structure (headings, list markers, tables)
//! are left for the model, whose prompt tells it to keep them.
//!
//! Detection is deliberately conservative where prose and code overlap:
//! `and/or`, `km/h` and `e.g.` stay prose, while `src/main.rs`, `getUser` and
//! `user_id` are masked. Paths containing spaces are not recognised.

use std::collections::HashMap;

use eb_domain::GlossaryEntry;
use serde::{Deserialize, Serialize};

use crate::script;

/// Opening bracket of every placeholder token.
pub const TOKEN_OPEN: char = '⟦';
/// Closing bracket of every placeholder token.
pub const TOKEN_CLOSE: char = '⟧';
const TOKEN_PREFIX: &str = "⟦EB";
/// Longest `⟦…⟧` run (in characters) treated as one pre-existing token.
const MAX_EXISTING_CHARS: usize = 64;

/// File extensions that make `name.ext` an identifier rather than prose.
const FILE_EXTS: &[&str] = &[
    "c", "cc", "cfg", "clj", "conf", "cpp", "cs", "css", "csv", "dart", "env", "erl", "ex", "exs",
    "gif", "go", "gradle", "graphql", "gz", "h", "hcl", "hpp", "hs", "html", "ini", "ipynb",
    "java", "jpg", "js", "json", "jsx", "kt", "kts", "lock", "log", "lua", "md", "mjs", "ml",
    "mod", "nix", "pdf", "php", "pl", "png", "proto", "py", "rb", "rs", "sbt", "scala", "scss",
    "sh", "sql", "sum", "svelte", "svg", "swift", "tar", "tf", "toml", "ts", "tsx", "txt", "vue",
    "xml", "yaml", "yml", "zig", "zip", "zsh",
];

/// Top-level domains that make a bare `host.tld` a URL. Kept short on
/// purpose: TLDs that clash with file extensions (`rs`, `md`, `sh`) are out.
const TLDS: &[&str] = &[
    "ai", "app", "co", "com", "de", "dev", "edu", "es", "eu", "fr", "gov", "info", "io", "net",
    "org", "uk",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpanKind {
    FencedCode,
    InlineCode,
    Url,
    Email,
    Path,
    Identifier,
    CliFlag,
    GlossaryTerm,
    /// `⟦…⟧` text the user wrote, masked so it can never pose as a token.
    Existing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtectedSpan {
    pub token: String,
    pub original: String,
    pub kind: SpanKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Protected {
    pub masked: String,
    pub spans: Vec<ProtectedSpan>,
}

/// Why a model's output cannot be restored. Carries token names only, never
/// the user's text, so it is safe to log.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RestoreError {
    #[error("protected spans missing from the output: {}", .0.join(", "))]
    Missing(Vec<String>),
    #[error("protected spans repeated in the output: {}", .0.join(", "))]
    Duplicated(Vec<String>),
    #[error("unknown placeholder tokens in the output: {}", .0.join(", "))]
    Unknown(Vec<String>),
}

/// Start byte, end byte (exclusive) and kind of one detected span.
type Found = (usize, usize, SpanKind);

/// Masks everything a model must not touch. See the module docs.
pub fn protect(text: &str, glossary: &[GlossaryEntry]) -> Protected {
    let mut set = SpanSet {
        found: fenced_blocks(text)
            .into_iter()
            .map(|(s, e)| (s, e, SpanKind::FencedCode))
            .collect(),
    };
    set.scan(text, inline_code);
    set.scan(text, existing_tokens);
    set.scan(text, urls);
    set.scan(text, emails);
    for entry in sorted_glossary(glossary) {
        set.scan(text, |t, s, e| glossary_matches(t, s, e, entry));
    }
    set.scan(text, words);
    build(text, set.found)
}

/// Replaces every token in `output` with its original text in one pass, so
/// restored text that itself looks like a token is never substituted again.
pub fn restore(output: &str, spans: &[ProtectedSpan]) -> Result<String, RestoreError> {
    let by_token: HashMap<&str, &str> = spans
        .iter()
        .map(|s| (s.token.as_str(), s.original.as_str()))
        .collect();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut unknown: Vec<String> = Vec::new();
    let mut out = String::with_capacity(output.len());
    let mut rest = output;
    while let Some(pos) = rest.find(TOKEN_PREFIX) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + TOKEN_PREFIX.len()..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && after[digits..].starts_with(TOKEN_CLOSE) {
            let len = TOKEN_PREFIX.len() + digits + TOKEN_CLOSE.len_utf8();
            let token = &rest[pos..pos + len];
            match by_token.get_key_value(token) {
                Some((key, original)) => {
                    out.push_str(original);
                    *counts.entry(key).or_default() += 1;
                }
                None => {
                    if !unknown.iter().any(|u| u == token) {
                        unknown.push(token.to_owned());
                    }
                    out.push_str(token);
                }
            }
            rest = &rest[pos + len..];
        } else {
            out.push_str(TOKEN_PREFIX);
            rest = after;
        }
    }
    out.push_str(rest);

    let count = |token: &str| counts.get(token).copied().unwrap_or(0);
    let missing: Vec<String> = spans
        .iter()
        .filter(|s| count(&s.token) == 0)
        .map(|s| s.token.clone())
        .collect();
    let duplicated: Vec<String> = spans
        .iter()
        .filter(|s| count(&s.token) > 1)
        .map(|s| s.token.clone())
        .collect();
    if !missing.is_empty() {
        Err(RestoreError::Missing(missing))
    } else if !duplicated.is_empty() {
        Err(RestoreError::Duplicated(duplicated))
    } else if !unknown.is_empty() {
        Err(RestoreError::Unknown(unknown))
    } else {
        Ok(out)
    }
}

/// Counts prose words outside tokens. Han, kana and Hangul characters count
/// as half a word each (rounded up) and Thai characters as a third, so
/// texts written without spaces are not treated as empty.
pub fn prose_words(masked: &str) -> usize {
    let text = strip_tokens(masked);
    let (mut words, mut cjk, mut thai) = (0usize, 0usize, 0usize);
    let mut in_word = false;
    for c in text.chars() {
        if script::is_cjk_letter(c) {
            cjk += 1;
            in_word = false;
        } else if script::is_thai(c) {
            thai += 1;
            in_word = false;
        } else if script::is_word_char(c) {
            if !in_word {
                words += 1;
                in_word = true;
            }
        } else if !(in_word && matches!(c, '\'' | '’')) {
            in_word = false;
        }
    }
    words + cjk.div_ceil(2) + thai.div_ceil(3)
}

/// The text with every `⟦…⟧` run replaced by a space.
pub(crate) fn strip_tokens(masked: &str) -> String {
    let mut out = String::with_capacity(masked.len());
    let mut inside = false;
    for c in masked.chars() {
        match c {
            TOKEN_OPEN => inside = true,
            TOKEN_CLOSE => {
                inside = false;
                out.push(' ');
            }
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

struct SpanSet {
    /// Sorted by start, never overlapping.
    found: Vec<Found>,
}

impl SpanSet {
    fn gaps(&self, len: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut pos = 0;
        for &(s, e, _) in &self.found {
            if s > pos {
                out.push((pos, s));
            }
            pos = e;
        }
        if pos < len {
            out.push((pos, len));
        }
        out
    }

    /// Runs `finder` over every unmasked gap; it must only return ranges
    /// inside the gap it was given.
    fn scan(&mut self, text: &str, finder: impl Fn(&str, usize, usize) -> Vec<Found>) {
        let mut new = Vec::new();
        for (s, e) in self.gaps(text.len()) {
            new.extend(finder(text, s, e).into_iter().filter(|f| f.0 < f.1));
        }
        self.found.extend(new);
        self.found.sort_by_key(|f| f.0);
    }
}

fn build(text: &str, found: Vec<Found>) -> Protected {
    let mut masked = String::with_capacity(text.len());
    let mut spans = Vec::with_capacity(found.len());
    let mut pos = 0;
    for (i, (s, e, kind)) in found.into_iter().enumerate() {
        masked.push_str(&text[pos..s]);
        let token = format!("{TOKEN_PREFIX}{i}{TOKEN_CLOSE}");
        masked.push_str(&token);
        spans.push(ProtectedSpan {
            token,
            original: text[s..e].to_owned(),
            kind,
        });
        pos = e;
    }
    masked.push_str(&text[pos..]);
    Protected { masked, spans }
}

/// Backtick and tilde fences (indented by at most three spaces) up to a closing
/// fence of the same character and at least the same length, or to the end.
fn fenced_blocks(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut open: Option<(usize, char, usize)> = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += line.len();
        let content = line.trim_end_matches(['\n', '\r']);
        let indent = content.len() - content.trim_start_matches(' ').len();
        if indent > 3 {
            continue;
        }
        let rest = &content[indent..];
        let run = |ch: char| rest.chars().take_while(|&x| x == ch).count();
        let first = rest.chars().next();
        match open {
            None => {
                if let Some(ch @ ('`' | '~')) = first {
                    let n = run(ch);
                    if n >= 3 && !(ch == '`' && rest[n..].contains('`')) {
                        open = Some((line_start, ch, n));
                    }
                }
            }
            Some((start, ch, n)) => {
                if first == Some(ch) {
                    let m = run(ch);
                    if m >= n && rest[m..].trim().is_empty() {
                        out.push((start, line_start + content.len()));
                        open = None;
                    }
                }
            }
        }
    }
    if let Some((start, ..)) = open {
        out.push((start, text.len()));
    }
    out
}

/// Backtick runs closed by a run of the same length (CommonMark), not
/// crossing a blank line. An unmatched run stays literal.
fn inline_code(text: &str, start: usize, end: usize) -> Vec<Found> {
    let seg = &text[start..end];
    let bytes = seg.as_bytes();
    let run_len = |at: usize| bytes[at..].iter().take_while(|&&b| b == b'`').count();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'`' {
            i += 1;
            continue;
        }
        let n = run_len(i);
        let mut j = i + n;
        let mut close = None;
        while j < bytes.len() {
            if bytes[j] == b'`' {
                let m = run_len(j);
                if m == n {
                    close = Some(j);
                    break;
                }
                j += m;
            } else {
                j += 1;
            }
        }
        match close {
            Some(c) if !has_blank_line(&seg[i + n..c]) => {
                out.push((start + i, start + c + n, SpanKind::InlineCode));
                i = c + n;
            }
            _ => i += n,
        }
    }
    out
}

fn has_blank_line(s: &str) -> bool {
    s.contains("\n\n") || s.contains("\n\r\n")
}

/// `⟦…⟧` runs on one line, and any stray bracket on its own.
fn existing_tokens(text: &str, start: usize, end: usize) -> Vec<Found> {
    let seg = &text[start..end];
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(rel) = seg[i..].find([TOKEN_OPEN, TOKEN_CLOSE]) {
        let pos = i + rel;
        let after = pos + TOKEN_OPEN.len_utf8();
        let mut stop = after;
        if seg[pos..].starts_with(TOKEN_OPEN)
            && let Some(close) = closing_bracket(&seg[after..])
        {
            stop = after + close + TOKEN_CLOSE.len_utf8();
        }
        out.push((start + pos, start + stop, SpanKind::Existing));
        i = stop;
    }
    out
}

fn closing_bracket(s: &str) -> Option<usize> {
    for (count, (idx, c)) in s.char_indices().enumerate() {
        if count > MAX_EXISTING_CHARS || c == '\n' || c == TOKEN_OPEN {
            return None;
        }
        if c == TOKEN_CLOSE {
            return Some(idx);
        }
    }
    None
}

/// `http(s)://`, `ftp://` and `www.` URLs, with trailing punctuation and
/// unbalanced closing brackets trimmed (`(see https://x.y/a_(b)).`).
fn urls(text: &str, start: usize, end: usize) -> Vec<Found> {
    let seg = &text[start..end];
    let lower = seg.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut p = 0;
    while let Some(c) = seg[p..].chars().next() {
        let prev_ok = text[..start + p]
            .chars()
            .next_back()
            .is_none_or(|b| !b.is_alphanumeric() && b != '.' && b != '/');
        let prefix = ["https://", "http://", "ftp://", "www."]
            .into_iter()
            .find(|pre| lower[p..].starts_with(pre));
        if let (true, Some(prefix)) = (prev_ok, prefix) {
            let raw_len: usize = seg[p..]
                .chars()
                .take_while(|&c| is_url_char(c))
                .map(char::len_utf8)
                .sum();
            let url = trim_url(&seg[p..p + raw_len]);
            if url.len() > prefix.len() && url[prefix.len()..].chars().any(char::is_alphanumeric) {
                out.push((start + p, start + p + url.len(), SpanKind::Url));
                p += url.len();
                continue;
            }
        }
        p += c.len_utf8();
    }
    out
}

fn is_url_char(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_graphic() && !matches!(c, '<' | '>' | '"' | '`' | '{' | '}' | '|' | '\\' | '^')
    } else {
        c.is_alphanumeric() && !script::is_cjk_letter(c) && !script::is_thai(c)
    }
}

fn trim_url(url: &str) -> &str {
    let mut u = url;
    while let Some(last) = u.chars().next_back() {
        let trim = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' => true,
            ')' => u.matches('(').count() < u.matches(')').count(),
            ']' => u.matches('[').count() < u.matches(']').count(),
            _ => false,
        };
        if !trim {
            break;
        }
        u = &u[..u.len() - last.len_utf8()];
    }
    u
}

/// `local@domain.tld` addresses (ASCII only).
fn emails(text: &str, start: usize, end: usize) -> Vec<Found> {
    let seg = &text[start..end];
    let bytes = seg.as_bytes();
    let is_local =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-');
    let is_domain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-');
    let mut out = Vec::new();
    let mut floor = 0;
    for at in seg.match_indices('@').map(|(i, _)| i) {
        if at < floor {
            continue;
        }
        let mut l = at;
        while l > floor && is_local(bytes[l - 1]) {
            l -= 1;
        }
        while l < at && bytes[l] == b'.' {
            l += 1;
        }
        if l == at {
            continue;
        }
        let mut r = at + 1;
        while r < bytes.len() && is_domain(bytes[r]) {
            r += 1;
        }
        while r > at + 1 && matches!(bytes[r - 1], b'.' | b'-') {
            r -= 1;
        }
        let domain = &seg[at + 1..r];
        let valid = domain.contains('.')
            && !domain.starts_with(['.', '-'])
            && !domain.contains("..")
            && domain
                .rsplit('.')
                .next()
                .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()));
        if valid {
            out.push((start + l, start + r, SpanKind::Email));
            floor = r;
        }
    }
    out
}

/// Non-empty glossary entries, longest first so `New York City` wins over
/// `New York`.
fn sorted_glossary(glossary: &[GlossaryEntry]) -> Vec<&GlossaryEntry> {
    let mut v: Vec<&GlossaryEntry> = glossary
        .iter()
        .filter(|e| !e.term.trim().is_empty())
        .collect();
    v.sort_by(|a, b| {
        let len = |e: &GlossaryEntry| e.term.trim().chars().count();
        len(b).cmp(&len(a)).then_with(|| a.term.cmp(&b.term))
    });
    v
}

fn glossary_matches(text: &str, start: usize, end: usize, entry: &GlossaryEntry) -> Vec<Found> {
    let term = entry.term.trim();
    let seg = &text[start..end];
    let mut out = Vec::new();
    let mut p = 0;
    while let Some(c) = seg[p..].chars().next() {
        if let Some(len) = match_at(&seg[p..], term, entry.case_sensitive) {
            let (s, e) = (start + p, start + p + len);
            if glossary_boundary(text, s, e, term) {
                out.push((s, e, SpanKind::GlossaryTerm));
                p += len;
                continue;
            }
        }
        p += c.len_utf8();
    }
    out
}

/// Byte length of `term` at the start of `hay`, if it matches there.
fn match_at(hay: &str, term: &str, case_sensitive: bool) -> Option<usize> {
    if case_sensitive {
        return hay.starts_with(term).then_some(term.len());
    }
    let mut chars = hay.char_indices();
    for tc in term.chars() {
        let (_, hc) = chars.next()?;
        if hc != tc && !hc.to_lowercase().eq(tc.to_lowercase()) {
            return None;
        }
    }
    Some(chars.next().map_or(hay.len(), |(i, _)| i))
}

/// Word boundaries on each side whose term edge is a word character, so
/// `Go` does not match inside `Google`. CJK edges need no boundary.
fn glossary_boundary(text: &str, s: usize, e: usize, term: &str) -> bool {
    let wordy = |c: char| {
        (c.is_alphanumeric() || c == '_' || script::is_mark(c)) && !script::is_cjk_letter(c)
    };
    let first = term.chars().next().is_some_and(wordy);
    let last = term.chars().next_back().is_some_and(wordy);
    let before = text[..s].chars().next_back().is_some_and(wordy);
    let after = text[e..].chars().next().is_some_and(wordy);
    !(first && before) && !(last && after)
}

/// Word-level pass: paths, identifiers, CLI flags and bare domains.
fn words(text: &str, start: usize, end: usize) -> Vec<Found> {
    let mut out = Vec::new();
    for (cs, ce) in chunks(text, start, end) {
        let (ts, te) = trim_chunk(text, cs, ce);
        if ts >= te {
            continue;
        }
        if let Some(kind) = classify(&text[ts..te]) {
            out.push((ts, te, kind));
            continue;
        }
        // No whole-chunk match: try the pieces between brackets, quotes and
        // `=` (`[text](./a/b.md)`, `RUST_LOG=debug`), then identifier runs.
        let mut ps = ts;
        for (i, c) in text[ts..te].char_indices().chain([(te - ts, ' ')]) {
            let at = ts + i;
            if at == te
                || matches!(
                    c,
                    '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"' | '\'' | ',' | ';' | '='
                )
            {
                let (s, e) = trim_chunk(text, ps, at);
                if s < e {
                    match classify(&text[s..e]) {
                        Some(kind) => out.push((s, e, kind)),
                        None => out.extend(identifier_runs(text, s, e)),
                    }
                }
                ps = at + c.len_utf8();
            }
        }
    }
    out
}

/// Splits a gap at whitespace and CJK characters, which never belong to
/// code (`src/main.rsを開いて` yields `src/main.rs`).
fn chunks(text: &str, start: usize, end: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut cur: Option<usize> = None;
    for (i, c) in text[start..end].char_indices() {
        let sep = c.is_whitespace() || script::is_cjk_letter(c) || script::is_cjk_punct(c);
        match (sep, cur) {
            (true, Some(s)) => {
                out.push((s, start + i));
                cur = None;
            }
            (false, None) => cur = Some(start + i),
            _ => {}
        }
    }
    if let Some(s) = cur {
        out.push((s, end));
    }
    out
}

/// Strips surrounding quotes, brackets, emphasis and sentence punctuation.
/// Closing brackets are kept when balanced (`foo()`).
fn trim_chunk(text: &str, mut s: usize, mut e: usize) -> (usize, usize) {
    while s < e {
        let w = &text[s..e];
        let Some(first) = w.chars().next() else { break };
        if matches!(
            first,
            '(' | '[' | '{' | '"' | '\'' | '“' | '‘' | '«' | '¿' | '¡' | '<' | '*'
        ) {
            s += first.len_utf8();
            continue;
        }
        let Some(last) = w.chars().next_back() else {
            break;
        };
        let trim = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'' | '”' | '’' | '»' | '>' | '*' | '…' => {
                true
            }
            ')' => w.matches('(').count() < w.matches(')').count(),
            ']' => w.matches('[').count() < w.matches(']').count(),
            '}' => w.matches('{').count() < w.matches('}').count(),
            _ => false,
        };
        if !trim {
            break;
        }
        e -= last.len_utf8();
    }
    (s, e)
}

fn classify(w: &str) -> Option<SpanKind> {
    if is_cli_flag(w) {
        Some(SpanKind::CliFlag)
    } else if is_issue_ref(w) || is_scoped_package(w) || is_env_var(w) {
        Some(SpanKind::Identifier)
    } else if is_bare_domain(w) {
        Some(SpanKind::Url)
    } else if is_path(w) {
        Some(SpanKind::Path)
    } else if is_code_identifier(w) {
        Some(SpanKind::Identifier)
    } else {
        None
    }
}

/// `--force`, `--dry-run`, `--level=3`, `-rf`, `-v`.
fn is_cli_flag(w: &str) -> bool {
    if let Some(rest) = w.strip_prefix("--") {
        let name = rest.split_once('=').map_or(rest, |(n, _)| n);
        return name.starts_with(|c: char| c.is_ascii_alphabetic())
            && !name.ends_with('-')
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    }
    if let Some(rest) = w.strip_prefix('-') {
        return (1..=12).contains(&rest.len())
            && rest.starts_with(|c: char| c.is_ascii_alphabetic())
            && rest.chars().all(|c| c.is_ascii_alphanumeric());
    }
    false
}

/// `#123`.
fn is_issue_ref(w: &str) -> bool {
    w.strip_prefix('#')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// `@scope/pkg`.
fn is_scoped_package(w: &str) -> bool {
    let part = |s: &str| {
        s.starts_with(|c: char| c.is_ascii_alphanumeric())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    w.strip_prefix('@')
        .and_then(|r| r.split_once('/'))
        .is_some_and(|(scope, pkg)| part(scope) && part(pkg))
}

/// `$HOME`, `${PATH}`.
fn is_env_var(w: &str) -> bool {
    let Some(rest) = w.strip_prefix('$') else {
        return false;
    };
    let name = match rest.strip_prefix('{') {
        Some(inner) => match inner.strip_suffix('}') {
            Some(n) => n,
            None => return false,
        },
        None => rest,
    };
    is_ident(name)
}

/// `example.com`, `docs.rs`-style hosts with a known TLD, optionally with a path.
fn is_bare_domain(w: &str) -> bool {
    let host_end = w.find(['/', ':', '?', '#']).unwrap_or(w.len());
    let labels: Vec<&str> = w[..host_end].split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        && labels.last().is_some_and(|t| TLDS.contains(t))
        && labels[0].chars().any(|c| c.is_ascii_alphabetic())
        && w[host_end..].chars().all(is_url_char)
}

fn is_path(w: &str) -> bool {
    let b = w.as_bytes();
    if b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/') {
        return true;
    }
    if let Some(rest) = w.strip_prefix("\\\\") {
        return rest.contains('\\');
    }
    for prefix in ["./", "../", "~/", "/"] {
        if let Some(rest) = w.strip_prefix(prefix) {
            return rest.chars().any(char::is_alphanumeric) && !rest.contains("//");
        }
    }
    let sep = |c: char| c == '/' || c == '\\';
    if w.contains("//")
        || !w.contains(sep)
        || !w.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '/' | '\\' | '.' | '_' | '-' | '@' | '+')
        })
    {
        return false;
    }
    let segments: Vec<&str> = w.split(sep).filter(|s| !s.is_empty()).collect();
    if w.ends_with(sep) {
        return segments
            .iter()
            .any(|s| s.chars().any(|c| c.is_ascii_alphabetic()));
    }
    let Some(last) = segments.last() else {
        return false;
    };
    segments.len() >= 2
        && (has_extension(last)
            || segments.len() >= 3
            || segments.iter().any(|s| s.contains(['_', '-', '.'])))
}

fn has_extension(segment: &str) -> bool {
    segment.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty()
            && (1..=8).contains(&ext.len())
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
            && ext.chars().any(|c| c.is_ascii_alphabetic())
    })
}

/// Calls (`run()`), `::` paths, dotted module paths, file names, dotfiles
/// and snake/camel/Pascal/SCREAMING case words.
fn is_code_identifier(w: &str) -> bool {
    if let Some(name) = w.strip_suffix("()") {
        return is_ident_chain(name);
    }
    if let Some(rest) = w.strip_prefix('.') {
        return rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            && rest.chars().any(|c| c.is_ascii_alphabetic())
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    }
    if w.contains("::") {
        return is_ident_chain(w);
    }
    if w.contains('.') {
        let segments: Vec<&str> = w.split('.').collect();
        return segments.iter().all(|s| is_ident(s))
            && (segments.len() >= 3
                || FILE_EXTS.contains(&segments[1])
                || segments.iter().any(|s| is_code_word(s)));
    }
    is_code_word(w)
}

/// `a.b`, `a::b`, `a::b.c` — every segment an identifier.
fn is_ident_chain(name: &str) -> bool {
    !name.is_empty() && name.split("::").flat_map(|s| s.split('.')).all(is_ident)
}

fn is_ident(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A single word that only code would contain: `user_id`, `MAX_RETRIES`,
/// `_private`, `__init__`, `getUser`, `HttpClient`, `IOError`. Markdown
/// emphasis (`_word_`) and acronyms (`API`, `APIs`) stay prose.
fn is_code_word(s: &str) -> bool {
    if s.is_empty()
        || !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        || !s.chars().any(|c| c.is_ascii_alphabetic())
    {
        return false;
    }
    let b = s.as_bytes();
    let internal_underscore = s.trim_matches('_').contains('_');
    let dunder = s.starts_with("__");
    let leading = s.starts_with('_') && !s.ends_with('_');
    let camel = b
        .windows(2)
        .any(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase());
    let acronym_prefix = b.windows(4).any(|w| {
        w[0].is_ascii_uppercase()
            && w[1].is_ascii_uppercase()
            && w[2].is_ascii_lowercase()
            && w[3].is_ascii_lowercase()
    });
    internal_underscore || dunder || leading || camel || acronym_prefix
}

/// Identifier-like ASCII runs inside a chunk that did not match as a whole
/// (`getUser's` yields `getUser`).
fn identifier_runs(text: &str, start: usize, end: usize) -> Vec<Found> {
    let seg = &text[start..end];
    let mut out = Vec::new();
    let mut run_start: Option<usize> = None;
    let is_run = |c: char| c.is_ascii_alphanumeric() || c == '_';
    for (i, c) in seg.char_indices().chain([(seg.len(), ' ')]) {
        match (is_run(c) && i < seg.len(), run_start) {
            (true, None) => run_start = Some(i),
            (false, Some(rs)) => {
                let before_ok = seg[..rs]
                    .chars()
                    .next_back()
                    .is_none_or(|b| !b.is_alphanumeric());
                let after_ok = !c.is_alphanumeric() || i == seg.len();
                if before_ok && after_ok && is_code_word(&seg[rs..i]) {
                    out.push((start + rs, start + i, SpanKind::Identifier));
                }
                run_start = None;
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(String, SpanKind)> {
        protect(text, &[])
            .spans
            .into_iter()
            .map(|s| (s.original, s.kind))
            .collect()
    }

    fn originals(text: &str) -> Vec<String> {
        kinds(text).into_iter().map(|(o, _)| o).collect()
    }

    fn entry(term: &str, case_sensitive: bool) -> GlossaryEntry {
        GlossaryEntry {
            term: term.into(),
            note: None,
            case_sensitive,
        }
    }

    const TRICKY: &[&str] = &[
        "",
        "plain prose with nothing to protect.",
        "Use ``a ` b`` and `c` here, then ``` inline triple ``` too.",
        "Unclosed ` backtick and ``` fence\nstill prose",
        "See https://en.wikipedia.org/wiki/Rust_(programming_language).",
        "(link: https://example.com/a?b=c&d=e#frag), www.example.org!",
        "[docs](https://docs.rs/serde) and [local](./docs/RPC.md)",
        "Paths: /usr/bin/env, ./x, ~/x, ../up/one, C:\\Users\\me\\file.txt, \\\\srv\\share\\x",
        "Mail me at jane.doe+tag@example.co.uk. Or @scope/pkg #123 $HOME ${PATH}",
        "Call foo() then obj.get_name() and Vec::new() in std::io::Result",
        "Flags --force --dry-run=true -rf -v but not - a list or -5",
        "Emoji 👍🏽 and 👨‍👩‍👧 with `code` and café ñandú",
        "Line one\r\n```rust\r\nfn main() {}\r\n```\r\nafter\r\n",
        "日本語の文章です。`src/main.rs`を開いて、getUserByIdを直してください。",
        "مرحبا بالعالم، راجع الملف src/lib.rs من فضلك",
        "Forged ⟦EB0⟧ and ⟦EB9⟧ and lone ⟦ or ⟧ brackets",
        "Nested ⟦⟦EB1⟧⟧ forged",
        "~~~\ncode with ``` inside\n~~~\n",
        "    ```\nindented four spaces is not a fence\n",
        "tabs\tand\u{a0}nbsp and zero\u{200b}width",
        "trailing backslash \\",
        "quotes “snake_case” and «camelCase» and 'SCREAMING_CASE'.",
        "a.b.c module and foo.rs file and .gitignore and e.g. and i.e. prose",
    ];

    #[test]
    fn round_trip_restores_every_tricky_input() {
        // g i v e n
        let glossary = [entry("Kubernetes", false), entry("café", false)];
        // w h e n
        let results: Vec<(String, Result<String, RestoreError>)> = TRICKY
            .iter()
            .map(|t| {
                let p = protect(t, &glossary);
                (t.to_string(), restore(&p.masked, &p.spans))
            })
            .collect();
        // t h e n
        for (input, restored) in results {
            assert_eq!(restored.as_deref(), Ok(input.as_str()));
        }
    }

    #[test]
    fn masked_text_only_contains_brackets_from_tokens() {
        // g i v e n
        let inputs = TRICKY;
        // w h e n
        let masked: Vec<String> = inputs.iter().map(|t| protect(t, &[]).masked).collect();
        // t h e n
        for m in masked {
            let stripped = strip_tokens(&m);
            assert!(!stripped.contains([TOKEN_OPEN, TOKEN_CLOSE]), "{m}");
        }
    }

    #[test]
    fn fenced_block_is_preserved_byte_for_byte() {
        // g i v e n
        let code = "```rust\r\nfn main() {\n\tlet s = \"`⟦EB0⟧`\"; // héllo\n}\n```";
        let text = format!("Please fix this:\n{code}\nThanks!");
        // w h e n
        let p = protect(&text, &[]);
        // t h e n
        assert_eq!(p.spans.len(), 1);
        assert_eq!(p.spans[0].kind, SpanKind::FencedCode);
        assert_eq!(p.spans[0].original, code);
        assert_eq!(p.masked, "Please fix this:\n⟦EB0⟧\nThanks!");
    }

    #[test]
    fn unclosed_fence_runs_to_the_end() {
        // g i v e n
        let text = "Look:\n~~~~\nlet x = 1;\n~~~\nstill code";
        // w h e n
        let p = protect(text, &[]);
        // t h e n
        assert_eq!(p.masked, "Look:\n⟦EB0⟧");
        assert_eq!(p.spans[0].original, "~~~~\nlet x = 1;\n~~~\nstill code");
    }

    #[test]
    fn inline_code_matches_runs_of_equal_length() {
        // g i v e n
        let text = "Use ``a ` b`` or `c`, not ` alone.";
        // w h e n
        let found = kinds(text);
        // t h e n
        assert_eq!(
            found,
            vec![
                ("``a ` b``".to_owned(), SpanKind::InlineCode),
                ("`c`".to_owned(), SpanKind::InlineCode)
            ]
        );
    }

    #[test]
    fn urls_keep_balanced_brackets_and_drop_trailing_punctuation() {
        // g i v e n
        let text = "See https://en.wikipedia.org/wiki/Rust_(language). Or (https://x.io/a), www.example.org! [d](https://docs.rs/serde)";
        // w h e n
        let found = originals(text);
        // t h e n
        assert_eq!(
            found,
            [
                "https://en.wikipedia.org/wiki/Rust_(language)",
                "https://x.io/a",
                "www.example.org",
                "https://docs.rs/serde"
            ]
        );
    }

    #[test]
    fn emails_and_bare_domains_are_masked() {
        // g i v e n
        let text = "Write to jane.doe+tag@example.co.uk, or check github.com/rust-lang today.";
        // w h e n
        let found = kinds(text);
        // t h e n
        assert_eq!(
            found,
            vec![
                ("jane.doe+tag@example.co.uk".to_owned(), SpanKind::Email),
                ("github.com/rust-lang".to_owned(), SpanKind::Url)
            ]
        );
    }

    #[test]
    fn unix_and_windows_paths_are_masked() {
        // g i v e n
        let text = "Edit /usr/bin/env, ./x, ~/notes, ../up, C:\\Users\\me\\a.txt, \\\\srv\\share and src/main.rs or crates/eb-text.";
        // w h e n
        let found = kinds(text);
        // t h e n
        let expected = [
            "/usr/bin/env",
            "./x",
            "~/notes",
            "../up",
            "C:\\Users\\me\\a.txt",
            "\\\\srv\\share",
            "src/main.rs",
            "crates/eb-text",
        ];
        assert_eq!(
            found.iter().map(|(o, _)| o.as_str()).collect::<Vec<_>>(),
            expected
        );
        assert!(found.iter().all(|(_, k)| *k == SpanKind::Path));
    }

    #[test]
    fn identifiers_are_masked() {
        // g i v e n
        let text = "Rename user_id, getUser, HttpClient, MAX_RETRIES, IOError, __init__, _private, \
                    serde_json.to_string, std::io::Result, Vec::new(), run(), os.path.join, \
                    main.rs, .gitignore, #123, @scope/pkg, $HOME and ${PATH}.";
        // w h e n
        let found = kinds(text);
        // t h e n
        let expected = [
            "user_id",
            "getUser",
            "HttpClient",
            "MAX_RETRIES",
            "IOError",
            "__init__",
            "_private",
            "serde_json.to_string",
            "std::io::Result",
            "Vec::new()",
            "run()",
            "os.path.join",
            "main.rs",
            ".gitignore",
            "#123",
            "@scope/pkg",
            "$HOME",
            "${PATH}",
        ];
        assert_eq!(
            found.iter().map(|(o, _)| o.as_str()).collect::<Vec<_>>(),
            expected
        );
        assert!(found.iter().all(|(_, k)| *k == SpanKind::Identifier));
    }

    #[test]
    fn cli_flags_are_masked_but_list_markers_and_numbers_are_not() {
        // g i v e n
        let text = "Run it with --force, --dry-run=true and -rf.\n- a list item\nIt costs -5 now -- really.";
        // w h e n
        let found = kinds(text);
        // t h e n
        assert_eq!(
            found,
            vec![
                ("--force".to_owned(), SpanKind::CliFlag),
                ("--dry-run=true".to_owned(), SpanKind::CliFlag),
                ("-rf".to_owned(), SpanKind::CliFlag)
            ]
        );
    }

    #[test]
    fn ordinary_prose_is_left_alone() {
        // g i v e n
        let text = "# Heading\n\nHello World. The API and the APIs are slow, NASA agrees and/or not, \
                    e.g. at 24/7 or 1/2 km/h. I'd _really_ like it.\n| a | b |\n|---|---|";
        // w h e n
        let p = protect(text, &[]);
        // t h e n
        assert!(p.spans.is_empty(), "{:?}", p.spans);
        assert_eq!(p.masked, text);
    }

    #[test]
    fn glossary_terms_respect_case_boundaries_and_length() {
        // g i v e n
        let glossary = [
            entry("Go", true),
            entry("New York", false),
            entry("New York City", false),
        ];
        let text = "Google uses Go, not go, in new york city and New York.";
        // w h e n
        let p = protect(text, &glossary);
        // t h e n
        let found: Vec<&str> = p.spans.iter().map(|s| s.original.as_str()).collect();
        assert_eq!(found, ["Go", "new york city", "New York"]);
        assert!(p.spans.iter().all(|s| s.kind == SpanKind::GlossaryTerm));
    }

    #[test]
    fn glossary_terms_match_inside_cjk_text() {
        // g i v e n
        let glossary = [entry("東京", true)];
        // w h e n
        let p = protect("私は東京に住んでいます", &glossary);
        // t h e n
        assert_eq!(p.masked, "私は⟦EB0⟧に住んでいます");
    }

    #[test]
    fn existing_brackets_cannot_forge_tokens() {
        // g i v e n
        let text = "Keep ⟦EB1⟧ literally and `x` too, plus a lone ⟧.";
        // w h e n
        let p = protect(text, &[]);
        let restored = restore(&p.masked, &p.spans);
        // t h e n
        assert_eq!(
            p.masked,
            "Keep ⟦EB0⟧ literally and ⟦EB1⟧ too, plus a lone ⟦EB2⟧."
        );
        assert_eq!(p.spans[0].kind, SpanKind::Existing);
        assert_eq!(p.spans[0].original, "⟦EB1⟧");
        assert_eq!(restored.as_deref(), Ok(text));
    }

    #[test]
    fn tokens_are_numbered_in_order_of_appearance() {
        // g i v e n
        let text = "```\nblock\n```\nthen `inline` then https://a.io then user_id";
        // w h e n
        let p = protect(text, &[]);
        // t h e n
        let tokens: Vec<&str> = p.spans.iter().map(|s| s.token.as_str()).collect();
        assert_eq!(tokens, ["⟦EB0⟧", "⟦EB1⟧", "⟦EB2⟧", "⟦EB3⟧"]);
        assert_eq!(p.masked, "⟦EB0⟧\nthen ⟦EB1⟧ then ⟦EB2⟧ then ⟦EB3⟧");
    }

    #[test]
    fn japanese_text_masks_adjacent_code() {
        // g i v e n
        let text = "src/main.rsを開いて、getUserByIdを直して。";
        // w h e n
        let p = protect(text, &[]);
        // t h e n
        assert_eq!(p.masked, "⟦EB0⟧を開いて、⟦EB1⟧を直して。");
    }

    #[test]
    fn restore_accepts_reordered_tokens() {
        // g i v e n
        let p = protect("Call `a()` before `b()`.", &[]);
        // w h e n
        let restored = restore("Before ⟦EB1⟧, call ⟦EB0⟧.", &p.spans);
        // t h e n
        assert_eq!(restored.as_deref(), Ok("Before `b()`, call `a()`."));
    }

    #[test]
    fn restore_reports_missing_tokens() {
        // g i v e n
        let p = protect("Call `a()` and `b()`.", &[]);
        // w h e n
        let err = restore("Call ⟦EB0⟧ and ⟦EB1 there.", &p.spans);
        // t h e n
        assert_eq!(err, Err(RestoreError::Missing(vec!["⟦EB1⟧".into()])));
    }

    #[test]
    fn restore_reports_duplicated_tokens() {
        // g i v e n
        let p = protect("Call `a()`.", &[]);
        // w h e n
        let err = restore("Call ⟦EB0⟧ and ⟦EB0⟧.", &p.spans);
        // t h e n
        assert_eq!(err, Err(RestoreError::Duplicated(vec!["⟦EB0⟧".into()])));
    }

    #[test]
    fn restore_reports_unknown_tokens_without_text() {
        // g i v e n
        let p = protect("Call `secret()`.", &[]);
        // w h e n
        let err = restore("Call ⟦EB0⟧ and ⟦EB7⟧.", &p.spans).unwrap_err();
        // t h e n
        assert_eq!(err, RestoreError::Unknown(vec!["⟦EB7⟧".into()]));
        assert!(!err.to_string().contains("secret"));
    }

    #[test]
    fn prose_words_skip_tokens_and_count_cjk() {
        // g i v e n
        let english = "Don't change ⟦EB0⟧, it's fine.";
        let japanese = "このコードを確認してください";
        let only_tokens = "⟦EB0⟧ ⟦EB1⟧";
        // w h e n
        let counts = (
            prose_words(english),
            prose_words(japanese),
            prose_words(only_tokens),
        );
        // t h e n
        assert_eq!(counts, (4, 7, 0));
    }

    #[test]
    fn span_kind_serialises_in_snake_case() {
        // g i v e n
        let p = protect("Use `x` and --force", &[]);
        // w h e n
        let json = serde_json::to_string(&p).unwrap();
        let back: Protected = serde_json::from_str(&json).unwrap();
        // t h e n
        assert!(
            json.contains("\"inline_code\"") && json.contains("\"cli_flag\""),
            "{json}"
        );
        assert_eq!(back, p);
    }
}
