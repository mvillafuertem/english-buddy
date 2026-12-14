//! Randomised checks of protect/restore (a light fuzz, no extra dependencies).
//!
//! The inputs are built from fragments that stress the span scanners: fences,
//! backticks, token look-alikes, URLs, emails, combining marks, CJK and CRLF.
//! The generator is seeded, so a failure is reproducible from its iteration.

use eb_domain::profile::GlossaryEntry;
use eb_text::protect::{protect, restore};

const FRAGMENTS: &[&str] = &[
    "`",
    "```",
    "~~~",
    "\n",
    "\r\n",
    " ",
    "  ",
    "⟦",
    "⟧",
    "⟦EB",
    "⟦EB1⟧",
    "⟦EB99⟧",
    "EB",
    "1",
    "42",
    "http://",
    "https://example.com/a?b=c#d",
    "www.x.org",
    "a@b.co",
    "@",
    ".",
    ",",
    "(",
    ")",
    "[",
    "]",
    "_",
    "*",
    "#",
    "é",
    "e\u{301}",
    "ñ",
    "日本語",
    "한국어",
    "ไทย",
    "🙂",
    "\t",
    "Kubernetes",
    "kubernetes",
    "NSTEMI",
    "word",
    "palabra",
    "fn main() {}",
    "$HOME",
    "/usr/bin",
    "C:\\x",
    "\\",
    "\"",
    "'",
];

/// Iterations per test: `EB_FUZZ_ITERS` for a long run, else `default`.
fn iterations(default: usize) -> usize {
    std::env::var("EB_FUZZ_ITERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// xorshift64*: small, deterministic, good enough to pick fragments.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn random_text(rng: &mut Rng) -> String {
    let len = rng.below(40);
    (0..len)
        .map(|_| FRAGMENTS[rng.below(FRAGMENTS.len())])
        .collect()
}

fn glossary() -> Vec<GlossaryEntry> {
    vec![
        GlossaryEntry {
            term: "Kubernetes".into(),
            note: None,
            case_sensitive: false,
        },
        GlossaryEntry {
            term: "NSTEMI".into(),
            note: None,
            case_sensitive: true,
        },
    ]
}

#[test]
fn protect_then_restore_gives_back_the_input_byte_for_byte() {
    // g i v e n
    let mut rng = Rng(0x5EED_0001);
    let glossary = glossary();
    for i in 0..iterations(20_000) {
        let text = random_text(&mut rng);
        // w h e n
        let p = protect(&text, &glossary);
        let back = restore(&p.masked, &p.spans);
        // t h e n
        assert_eq!(
            back.as_deref(),
            Ok(text.as_str()),
            "iteration {i}: {text:?}"
        );
    }
}

#[test]
fn restore_never_panics_on_whatever_a_model_returns() {
    // g i v e n
    let mut rng = Rng(0x5EED_0002);
    let glossary = glossary();
    for _ in 0..iterations(20_000) {
        let p = protect(&random_text(&mut rng), &glossary);
        // A model reply: the masked text cut, repeated or mixed with noise.
        let cut = p
            .masked
            .char_indices()
            .map(|(i, _)| i)
            .nth(rng.below(8))
            .unwrap_or(0);
        let reply = format!(
            "{}{}{}",
            &p.masked[cut..],
            random_text(&mut rng),
            &p.masked[..cut]
        );
        // w h e n
        let result = restore(&reply, &p.spans);
        // t h e n
        if let Ok(out) = result {
            // Every protected span is present exactly as written.
            for span in &p.spans {
                assert!(out.contains(&span.original));
            }
        }
    }
}
