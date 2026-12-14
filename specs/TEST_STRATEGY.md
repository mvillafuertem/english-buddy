# Test strategy

Every test marks its steps with `// g i v e n`, `// w h e n`, `// t h e n` (the same three comments in TypeScript). Crate tests script provider replies or use the `mock` provider; HTTP providers are tested against an in-process local server. No test needs network access except the e2e suite. Real results are in `docs/TEST_RESULTS.md`; requirement-to-test mapping is in `docs/TRACEABILITY.md`.

## 1. Levels

| Code | Level | Location | Runner | Where it runs | Gate |
|---|---|---|---|---|---|
| **C** | Crate unit and integration tests | `crates/<crate>/src/*.rs` (`#[cfg(test)]`); `crates/eb-core/tests/pipeline.rs` (decision table) and `crates/eb-core/tests/rpc.rs` (RPC contract, in-process) | `cargo test --workspace` | dev shell; Nix build sandbox (`nix build .#ebuddy`, `nix flake check`) | every change (CI) |
| **I** | CLI integration tests (binary as a black box) | Planned: `apps/ebuddy/tests/` does not exist. Some black-box checks run in `tests/security/run.sh` | — | — | — |
| **M** | Mod tests, core and model stubbed beneath the plugin | `adapters/claude-code/tests/english-buddy.test.tsx` (removed from the Nix package) | `claude plugin test adapters/claude-code` (plus `tsc` strict and `claude plugin validate`) | developer Mac with Claude Code | every adapter change |
| **E** | End to end with real Claude Code | `tests/e2e/claude-code.sh [path/to/ebuddy]`; `MOD_DIR=` selects the mod folder (e.g. the Nix package) | `claude -p --plugin-dir <mod> --model haiku …` | developer Mac only; costs tokens | before release; after a Claude Code upgrade |
| **S** | Security and supply-chain checks | `tests/security/run.sh` (inside `nix develop`); `nix flake check` | cargo-audit, cargo-deny, osv-scanner, gitleaks, cargo-cyclonedx, sandboxed no-network runs, static source checks | dev shell / CI | every change |
| **R** | Document review | `security/`, `docs/` | checklist in PR | human | per change to reused code or deps |

## 2. Crate tests (C)

| Crate | Focus |
|---|---|
| `eb-domain` | Tag parsing and canonicalisation, profile validation, serde round trips, unknown-field rejection |
| `eb-text` | Masking/restoring over a fixed set of tricky inputs (a seeded property test is Planned), glossary matching, detection thresholds (uncertain, mixed), word diff reconstructs both texts, variant tables |
| `eb-providers` | Request shape per provider against an in-process local HTTP server (`testutil`), status mapping (401/429/5xx/timeout/malformed), URL policy, credential resolution order, redaction, prompt building and reply parsing, capability data |
| `eb-learning` | Leitner transitions, confidence thresholds, smoothing, recommendation table, offline exercises and scoring |
| `eb-storage` | Schema version, modes 0700/0600, retention purge, export completeness, deletion of DB + WAL + SHM, language isolation |
| `eb-core` | Decision table end to end with scripted replies: rewritten, original_kept (doubtful intent, lost span, provider failure, garbage), skipped (empty, code only, mode off); learning gating; uncertain-detection policy; RPC envelope errors; core-run providers over RPC; deletion of export files |

Fixed clocks: callers pass timestamps; no test reads the wall clock.

Not yet covered at this level (Planned): the `unchanged` decision, the length skip rule, `explain.recent` ordering, the `settings.set` refusal of `provider`/`base_url`, the file mode of `ebuddy export --out`, and concurrency (several processes on one data dir).

## 3. CLI integration tests (I), Planned

- Spawn the built `ebuddy` with `EB_DATA_DIR` set to a fresh temp dir and `EB_MOCK_REPLIES` pointing at a fixture.
- Cover every RPC method of `shared/contracts/RPC.md`, exit status rules (0 whenever JSON was written), stdout purity, and size limits.
- Concurrency: N parallel processes on one data dir.
- Performance (`#[ignore]`, release build): `transform.prepare`+`finish` round trips, p50/p95 (NFR-002). Until then NFR-002 is measured by hand (`docs/TEST_RESULTS.md`).

Already done elsewhere: no-network runs (macOS `sandbox-exec`, Linux `unshare -rn`) and the stderr canary check in `tests/security/run.sh`.

## 4. Mod tests (M)

Today (`adapters/claude-code/tests/english-buddy.test.tsx`, 7 tests): the core is stubbed with `on('process.run')` and the model with `on('model.complete')` inside the test, so no fake binary is needed. They cover `/buddy status`, argument validation for `/buddy mode`, `/buddy delete --confirm`, error reporting, a prompt from another plugin passing untouched (AT-023), `/buddy challenge` / `/buddy answer` running the model through the session (AT-011), and a due review offered once as ghost text after an answered turn (FR-022).

Planned:
- Submit-path fault injection: error response, non-zero exit, garbage stdout, timeout, `$.model.complete` failures; assert exactly one `next` call with the original (AT-033).
- Review-mode ordering as a mod test (it is covered end to end), autocomplete rows and latency.
- Contract tests against the version-matched type declarations of the pinned Claude Code version.

## 5. End-to-end tests (E)

`tests/e2e/claude-code.sh` uses a throwaway `EB_DATA_DIR` and working directory, runs `ebuddy init … --provider host` and `ebuddy set scripted_prompts on` (prompts from `claude -p` have origin `sdk`), then `claude -p --model haiku --plugin-dir <mod> --output-format json --max-turns 1 "<prompt>"`. It checks 17 things, printing PASS/FAIL per check:

- a Spanish prompt with inline code is rewritten into British English, the code survives byte for byte, exactly one user message reaches the model, one transformation is stored (no recursion) and the run takes one turn;
- a learner's English is corrected, explanations are in Spanish, and progress counts for en-GB;
- `/buddy challenge grammar …` gets an exercise from the real model, and `/buddy answer #<id> …` is assessed with a score;
- with mode off, the original reaches the model unchanged;
- with mode review, the original reaches the model unchanged and the proposal is recorded for `/buddy diff`;
- with a provider the core runs itself (`mock`), the outcome names that provider and nothing left the device;
- a slash command (`/buddy status`) is answered locally.

The user's transcripts are read only. Each scenario runs once per invocation; repeated runs (n = 5), canary counting in the API request blob and a settings hook counter are Planned. e2e is never run in CI or the Nix sandbox (it needs Claude Code and spends tokens). Interactive behaviour (band, typeahead, ghost text) is checked by the owner by hand, not by an automated GUI driver.

## 6. Security checks (S)

| Check | Tool | Fails on | Status |
|---|---|---|---|
| Format, lints | `nix flake check` (fmt, clippy `-D warnings`) | any finding | in place |
| Licences, advisories, bans, sources | `cargo deny check` (`deny.toml`) | any error | in place (`tests/security/run.sh`) |
| Advisories | `cargo audit`, `osv-scanner scan --lockfile Cargo.lock` | any unignored advisory | in place |
| Secrets | `gitleaks dir .` | any finding | in place |
| SBOM | `cargo cyclonedx` → `security/SBOM/ebuddy.cdx.json` | generation error | in place (no count comparison with `Cargo.lock`) |
| No network | full round trip, status, progress and export with networking denied | any failure | in place |
| No prompt text in logs | stderr canary, no log files in the data dir | any occurrence | in place |
| File modes | data dir 0700, files not group/world readable | any violation | in place |
| Network inventory | static grep: network crates only in `eb-providers` | any other file | in place |
| Telemetry | static grep for telemetry/analytics names | any match | in place |
| Dependency doc regeneration | — | diff not empty | Planned (`security/DEPENDENCY_AUDIT.md` is maintained by hand) |
| Forbidden code | — | `Claude Code-credentials`; `$.prompt.submit` or `$.http` in the mod; `std::process::Command` outside `eb-providers::provider` (Keychain) | Planned |
| Mod package | — | `node_modules` present, `@EBUDDY_BIN@` left, non-absolute binary path | Planned (`--replace-fail` already fails the build if the placeholder is missing) |

## 7. Test data

- Fixed inputs live in each test file. A shared multilingual corpus (`tests/fixtures/corpus/`) is Planned.
- No real user prompts in fixtures. No secrets; fake keys are clearly fake.

## 8. What is not tested automatically

- Interactive rendering in the terminal, Desktop Code tab and VS Code: owner checklist.
- Quality of real model rewrites beyond the automatic invariants (protected spans, language of explanations): sampled manual review before release. `tests/bench/quality.sh` is a small deterministic regression set (es → en-GB, en-GB corrections); beyond it, language quality is not benchmarked.
