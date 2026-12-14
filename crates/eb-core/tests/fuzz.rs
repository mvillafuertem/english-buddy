//! Randomised checks of the RPC boundary (a light fuzz, no extra dependencies).
//!
//! Whatever arrives on stdin, `rpc::handle` answers one JSON object and never
//! panics. Inputs are random bytes and mutations of valid requests, so both
//! the parser and the method dispatch behind it are reached.

use eb_core::{Engine, rpc};
use serde_json::Value;

const NOW: i64 = 1_800_000_000;

const VALID: &[&str] = &[
    r#"{"v":1,"method":"status","params":{"format":"text"}}"#,
    r#"{"v":1,"method":"progress.get","params":{}}"#,
    r#"{"v":1,"method":"suggest.dictionary","params":{}}"#,
    r#"{"v":1,"method":"settings.set","params":{"key":"mode","value":"review"}}"#,
    r#"{"v":1,"method":"transform.prepare","params":{"text":"Hola, `x` mundo","origin":"user"}}"#,
    r#"{"v":1,"method":"transform.finish","params":{"pending":{},"completion":{"ok":true,"text":"{}"}}}"#,
    r#"{"v":1,"method":"challenge.prepare","params":{"kind":"grammar"}}"#,
    r#"{"v":1,"method":"capabilities","params":{"language":"en-GB"}}"#,
];

const NOISE: &[&str] = &[
    "{",
    "}",
    "[",
    "]",
    "\"",
    ":",
    ",",
    "null",
    "true",
    "-1",
    "1e999",
    "0",
    "\\u0000",
    "\\ud800",
    "⟦EB1⟧",
    "é",
    "\n",
    "v",
    "method",
    "params",
    "text",
    "\"v\":2",
    "9999999999999999999",
];

/// Iterations per test: `EB_FUZZ_ITERS` for a long run, else `default`.
fn iterations(default: usize) -> usize {
    std::env::var("EB_FUZZ_ITERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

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

/// A valid request with a few spans replaced by noise, cut at a char boundary.
fn mutate(rng: &mut Rng) -> Vec<u8> {
    let mut s = VALID[rng.below(VALID.len())].to_owned();
    for _ in 0..1 + rng.below(3) {
        let bounds: Vec<usize> = s.char_indices().map(|(i, _)| i).chain([s.len()]).collect();
        let a = bounds[rng.below(bounds.len())];
        let b = bounds[rng.below(bounds.len())];
        let (a, b) = (a.min(b), a.max(b).min(a + 6));
        let b = bounds.iter().copied().find(|&x| x >= b).unwrap_or(s.len());
        s.replace_range(a..b, NOISE[rng.below(NOISE.len())]);
    }
    s.into_bytes()
}

fn random_bytes(rng: &mut Rng) -> Vec<u8> {
    (0..rng.below(64)).map(|_| rng.next() as u8).collect()
}

#[test]
fn any_input_gets_one_json_answer_and_never_a_panic() {
    // g i v e n
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let mut rng = Rng(0x5EED_0003);
    for i in 0..iterations(3_000) {
        let input = if i % 3 == 0 {
            random_bytes(&mut rng)
        } else {
            mutate(&mut rng)
        };
        // w h e n
        let out = rpc::handle(&input, || Engine::open(&data), NOW);
        // t h e n
        let v: Value = serde_json::from_str(&out)
            .unwrap_or_else(|e| panic!("iteration {i}: not JSON ({e}): {out}"));
        assert!(
            v.get("result").is_some() || v.get("error").is_some(),
            "iteration {i}: {out}"
        );
    }
}
