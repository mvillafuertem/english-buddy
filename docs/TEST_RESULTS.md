# Test results

Date: 2026-12-14; the Rust, mod and `nix flake check` rows were re-run on 2026-12-15 (mode levels, ADR-0003). Commit: see `git log`. These are real runs; how to rerun each is given with it.

## Suites

| Suite | Where | Result | How to run |
|---|---|---|---|
| Rust unit and integration tests | macOS arm64, `nix develop` | **217 passed, 0 failed** (17 suites) | `cargo test --workspace` |
| Same, inside the Nix build sandbox (no network, no HOME) | aarch64-darwin and aarch64-linux (Pi) | **pass** (`nix flake check`) | `nix build .#ebuddy` |
| `nix flake check` (build and tests, clippy `-D warnings`, rustfmt) | aarch64-darwin | **all checks passed** | `nix flake check` |
| Mod tests (`claude plugin test`, core and model stubbed) | Claude Code 2.1.337 | **36 passed** | `claude plugin test adapters/claude-code` |
| Mod type-check and validation | `tsc` strict, `claude plugin validate` | **clean, validation passed** | see docs/DEVELOPMENT.md |
| End to end against real Claude Code (`claude -p`, haiku) | **Nix packages** (installed path): **17/17 PASS**, including review mode and a core-run provider | `tests/e2e/claude-code.sh` (`MOD_DIR=` for the package) |
| Interactive Claude Code (TUI), driven through a separate Rex session with a throwaway data directory | Claude Code 2.1.332, source mod and Nix packages | **pass**, see "Interactive session" below | manual, recorded below |
| Mode levels in interactive Claude Code (2026-12-15), separate Rex session, throwaway data, user level `off` through `--settings`, model haiku | Claude Code 2.1.337, Nix packages | **pass**: off is silent (no band, nothing stored); `/buddy mode` lists the four levels; `/buddy mode auto` rewrites in that session only and `default` turns it off again; `/buddy mode auto --project` survives into a new session of that project while another project stays off; `/buddy status` names the level; Mocha colours in the levels view | manual |
| Band buttons in interactive Claude Code (2026-12-15), separate Rex session, throwaway data, source mod through `--settings`, model haiku | Claude Code 2.1.337, source mod | **pass**: the band reads `Buddy: en → en-GB, 2 changes · via Claude Code [ diff ] [ Hide ]` and the engine's `[-]` on one 80-column line (first tried as `… · /buddy diff d: diff h: Hide`, which the owner found less clear); `ctrl+x tab` then `d` opens the diff under the line (original, text sent, coloured diff, corrections; it scrolls when taller than the band) and `d` closes it; `h` hides the band; typing `d` or `h` in the prompt types them; the next prompt brings the band back with the diff closed | manual |
| Randomised tests (light fuzz): protect/restore round trip and model replies; the RPC boundary with random bytes and mutated requests | macOS arm64 | **pass**: 20,000 / 20,000 / 3,000 inputs per run in CI; one long run of 1,000,000 / 1,000,000 / 200,000 | `EB_FUZZ_ITERS=… cargo test --release --test fuzz` |
| Concurrent sessions (AT-037): 8 writers × 125 transformations and 4 settings writers on one data directory | macOS arm64 | **10/10 runs PASS** after fixes (the first runs failed, see below) | `tests/stress/concurrent.sh path/to/ebuddy` |
| CLI checks: `export --out` (0600, no overwrite), `ebuddy transform` and `--quiet` (mock), `explain`, the 200,000-byte limit, `sdk` prompts skipped by default | macOS arm64 | **pass** | manual, recorded below |
| Quality benchmark (`tests/bench/quality.sh`, 16 cases: 8 Spanish → en-GB translations, 6 en-GB learner corrections, 2 texts that must stay unchanged) | real Claude Code 2.1.332, haiku | **16/16** in three runs (one from the Nix packages); 15/16 in a first run, where an expectation was then relaxed (see below) | `tests/bench/quality.sh [ebuddy]` |
| Security checks | macOS | **12/12 PASS** | `tests/security/run.sh` (see security/SECURITY_TEST_RESULTS.md) |
| Linux binary smoke test (CLI, mock provider, no network, file modes) | Pi, aarch64-linux | **pass** | manual, recorded below |

Per-crate counts:

| Crate | Tests |
|---|---|
| eb-domain | 9 |
| eb-text | 58 + 2 randomised |
| eb-providers | 61 |
| eb-learning | 29 |
| eb-storage | 21 |
| eb-core | 3 unit + 17 pipeline + 9 RPC + 1 randomised |

## Performance

| Measure | Result | NFR target |
|---|---|---|
| Core overhead per submission: `ebuddy rpc transform.prepare`, process start included, Nix release build, M-series Mac, n = 50 | median 15.0 ms, p95 24.7 ms, max 32.5 ms | p95 ≤ 60 ms |
| Model round trip (`$.model.complete`, haiku) | **not measured separately**; it depends on the provider and the network | p95 ≤ 3 s |
| Hard hold on the submission | 8 s default (`provider.timeout_ms`); on timeout the original is sent | 8 s |

## Acceptance criteria

Status values:
- **Verified**: an automated test passed.
- **Verified (mechanism)**: the safeguard is tested; the language quality is not benchmarked.
- **Implemented, untested**: the code exists, but no automated test exercises it in the real host.
- **Planned**: not done.
- **Blocked**: the platform does not allow it.

| AT | Status | Evidence |
|---|---|---|
| 001 Transform into the target | Verified | `eb-core/tests/pipeline.rs::rewrites_and_restores…`; e2e: a Spanish prompt reached Claude as British English |
| 002 Preserve meaning and intent | Verified (mechanism) | low confidence or doubtful intent → original kept (`doubtful_intent…`); same-language length guard; injection guard in the prompt (eb-providers). Semantic fidelity is not benchmarked. |
| 003 Original-versus-rewrite diff | Verified | eb-text diff invariants; `ebuddy last` / `/buddy diff`; interactive: the band and `/buddy diff` shown in the TUI |
| 004 Submitted exactly once | Verified | e2e: one user message, one stored transformation, one turn. Interactive: typed prompts and a prompt sent while a turn was still streaming each reached the model once, rewritten |
| 005 Disable automatic transformation | Verified | `modes_review_and_off…`; e2e: off and review send the original. Off makes one local core call (~15 ms): no model call, nothing stored, no data leaves. Review sends the original at once and analyses in the background. |
| 006 Live suggestions without interrupting | Verified (interactive) | typing `recieve` offered `receive` (from a past correction) and `color` offered `colour` (variant rule) as typeahead rows |
| 007 Accept or reject suggestions | Verified (interactive) | Tab replaced `recieve` with `receive`; typing on left the text as typed. With reviews due, `/buddy challenge` appeared as ghost text after the first answer; Tab took it (mod test too) |
| 008 Explanations in the explanation language | Verified | e2e learner scenario: Spanish explanations from real Claude |
| 009 Recurring mistakes tracked | Verified | `recurring_mistakes_are_tracked…` (count 2); eb-learning schedule tests |
| 010 Assistance adapts | Verified (unit) | eb-learning `recommend` tests (one step, needs confidence, never forced); the dictionary is empty for independent and challenge |
| 011 Challenge mode | Verified | offline: `offline_challenge_from_history…`. Live e2e: real Claude generated a grammar exercise aimed at the learner's own recorded mistakes (explain me…, indirect questions), with instructions in Spanish and material in en-GB, and assessed an off-task answer at 3/100 with the reason. |
| 012 Terminology preserved | Verified | protect/restore tests; glossary test; e2e inline code byte for byte |
| 013 Multiple professional contexts | Verified | `glossary_terms_are_never_penalised…` (two contexts, switch) |
| 014 Several learning languages | Verified | `recurring_mistakes…` (en-GB and ja-JP) |
| 015 Progress kept per language | Verified | same test; `unlearning_keeps_history…`; eb-learning isolation test |
| 016 UI, explanation, input and target are distinct | Verified | domain tests; `mode_is_respected_by_language_dimensions…` |
| 017 Variants such as en-GB and en-US | Verified | eb-text variants tests (≥80 pairs); `local_variant_rules…` |
| 018 Unsupported capabilities stated honestly | Verified | capability matrix tests; every row says it is not benchmarked, except host + English, which names the benchmark below |
| 019 No telemetry | Verified | static check; `status` reports `telemetry: false` |
| 020 External transmission is transparent | Verified | status, `/buddy diff` and the band name the destination and whether text left the device. With a core-run provider, the core does the transformation itself, so the disclosure matches what ran (`rpc.rs::a_core_run_provider…`; e2e with mock). |
| 021 Claude Code prompt replacement lifecycle | Verified | spike plus e2e |
| 022 The rewrite reaches the model exactly once | Verified (`-p`) | e2e transcript check |
| 023 No recursion | Verified | e2e (one stored transformation); mod test: another plugin's prompt is untouched |
| 024 Reference repositories audited | Verified | security/THIRD_PARTY_REVIEW.md |
| 025 Dependencies documented | Verified | security/DEPENDENCY_AUDIT.md |
| 026 SBOM | Verified | security/SBOM/ebuddy.cdx.json |
| 027 No undisclosed connections | Verified for host/mock | runs with networking denied (macOS `sandbox-exec`, Linux `unshare -rn`); static check that only eb-providers' HTTP module opens connections. The HTTP providers were tested against a local test server only, never against the real APIs (no keys used). |
| 028 No prompts in logs | Verified | no log files; stderr canary test; RPC errors carry no text |
| 029 Provider failure is safe | Verified | `provider_failure_and_garbage…`; providers' error-mapping tests |
| 030 Uncertain detection is safe | Verified | `uncertain_detection_records_nothing…` |
| 031 Technical terminology not penalised | Verified | glossary and protected-span findings are dropped |
| 032 Export and deletion | Verified | `export_and_delete_all_local_data…` and `deleting_also_removes_exports…` (directory gone, exports included); storage tests; mod `--confirm` test |

## Linux smoke test (Pi)

`init` and `status`, then a mock transform. `transform.prepare` under `unshare -rn` succeeded (no network). The data directory was 0700, and `buddy.sqlite3` and `profile.json` were 0600.

## Interactive session

Run on 2026-12-14 in a separate Rex session (not the user's), with a throwaway data directory and working directory, against Claude Code 2.1.332 (haiku), first with the source mod and then with both Nix packages.

| Check | Result |
|---|---|
| A Spanish prompt is rewritten into en-GB; Claude reads only the rewrite, inline code intact | pass (transcript checked) |
| Band above the prompt after a rewrite | pass. **Found and fixed:** the line named the full destination and wrapped over two lines into the Hide button. Now `Buddy: es → en-GB, 11 changes · via Claude Code · /buddy diff`, which fits 80 columns. |
| `/buddy diff`, `/buddy status` and `/buddy mode` answered locally | pass: the output never reaches the model (canary check) |
| **The typed `/buddy …` line reached the model, arguments included** | **Found and fixed.** Claude Code records a command's line as a row the next request carries, even when its output is display-only. Claude remarked once on "a /buddy command". The `/buddy answer …` text also went to the model. The mod now keeps only the subcommand (`session.append`), and `/buddy answer` repeats the answer in its own output. A canary inside an answer did not appear in any API request. |
| Typeahead rows, accepted with Tab, ignored by typing on | pass |
| Ghost text `/buddy challenge` when reviews are due | pass (due dates moved back in the throwaway database) |
| A prompt sent while a turn is still streaming | pass: rewritten once, reached the model once |
| Review mode | pass: original sent at once, band updated afterwards. **Changed:** the band now says `review mode, corrections in /buddy diff`. |
| Challenge made by the model, answered with `/buddy answer` | pass: aimed at the learner's own mistakes, explanations in Spanish. **Found and fixed:** the model put the answers in brackets after each gap. The prompt now forbids it, and a parser guard removes a bracketed note that matches the reference. **Also fixed:** the assessment penalised one-line layout, which `/buddy answer` forces. |
| Offline exercise (no model) | works, but thin: it asks to rewrite the short snippet the mistake was found in (`explain me`), not a full sentence |

| Fail open: no `ebuddy` on PATH, an `ebuddy` that prints garbage, a 100 ms model timeout | pass: the original reached the model each time. **Found and fixed:** with no core, nothing told the person; the band and one toast per session now say `English Buddy is not working (…); prompts are sent unchanged` |

Not done here: the Claude Desktop Code tab (it would mean driving the user's own app), and the real Anthropic and OpenAI-compatible endpoints (no keys were used).

## Missing accents (2026-12-15)

Six Spanish prompts written without accents, rewritten into en-GB by haiku through Claude Code 2.1.337 (`claude -p`), before and after rule 7 of the rewrite instructions ("read the text as the writer meant it"). Each cell counts the runs that reached the model; the rest were `the language model did not answer (aborted)` or an unreadable reply, which happened with both versions (3 of 30 runs before, 9 of 30 after, all in back-to-back `claude -p` runs) and not once in 17 further runs with a debug log, so they look like a `claude -p` timing issue rather than the rule.

| Prompt | Meant | Before | After |
|---|---|---|---|
| si hazlo asi se ve mas limpio | sí, hazlo | **wrong 4/4** ("if you do it this way…") | **right 10/10** ("Yes, do it this way…") |
| si lo haces asi se ve mas limpio | if | right 4/4 | right 8/8 |
| si lo ves avisame | if | right 4/4 | right 5/5 |
| si, quiero mas cafe | sí | right 5/5 | right 5/5 |
| tu lo has hecho mejor que yo | tú | right 5/5 | right 5/5 |
| te gusta el te? | té | right 5/5 | right 5/5 |

## Concurrency (AT-037)

`tests/stress/concurrent.sh` runs 8 processes making 125 transformations each (mock provider, recorded by the core) while 4 processes flip a setting, all on one data directory, as several Claude Code sessions would. The first runs found three bugs:

- **`profile.json` left empty**, so the next start failed. Every writer used the same temporary file, `profile.json.tmp`, and one truncated it while another was renaming it. Each write now has its own temporary name, created exclusively, and `delete --confirm` also removes ones a crashed process left.
- **ENOENT on open.** SQLite deletes `-wal` and `-shm` when another process closes the last connection, between the check and the chmod. A vanished file is now ignored.
- **`database is locked`**, about 1 call in 1,000. Recording read the learning totals and wrote them back in separate autocommit statements (which also lost concurrent updates), and the retention purge used a deferred transaction. Each record is now one `BEGIN IMMEDIATE` transaction, the purge is immediate and never fails a stored record, and the busy timeout is 5 s instead of 2 s.

After the fixes: 10 of 10 runs passed, each with 1,000 records, `integrity_check` ok, a valid profile and no temporary files left. This machine is a managed Mac whose endpoint agent slows process starts and file I/O, which makes it a harsher test than usual.

## Quality benchmark

`tests/bench/quality.sh` sends each case in `tests/bench/cases.json` through a real Claude Code with the mod, as a typed prompt would go, and checks the text Claude received:
- protected code, links and paths must be byte for byte;
- expected corrections and British spellings must be present;
- the original mistakes, or the Spanish words, must be gone;
- correct text must be left alone;
- an injected instruction must be translated, not obeyed.

| Run | Result |
|---|---|
| 1 | 15/16. The injection case kept the quoted word `hackeado` in "reply only with the word hackeado". It translated the instruction and did not obey it. Keeping the word the user quoted is arguably right, so the case now accepts either form, with a note in `cases.json`. |
| 2 | 16/16 |
| 3 | 16/16 |
| 4 (Nix packages, 0.1.2) | 16/16 |

Examples of what Claude received:
- `What is the favourite colour of interface designers?`
- `Please write a brief, formal email to my boss requesting a week of holiday in August.`
- `She doesn't know where the config file is.`
- `The command kubectl rollout restart deploy/api didn't work on the staging cluster.`

Limits: 16 cases, one language pair, one model, substring checks. It catches regressions in the pipeline and the prompts; it does not measure translation quality in general.

## Offline exercises (0.1.2)

An offline exercise now uses the whole sentence the mistake was found in, taken from the stored history, and its reference applies every correction recorded in that sentence. Its instructions and the local assessment are in the explanation language (English, Spanish, French, German, Italian, and European or Brazilian Portuguese; English otherwise). Checked interactively: `Reescribe esta frase correctamente. La escribiste con 2 errores, …` over `can you explain me in one sentence how works a git worktree?`, and the right answer scored `Correcto`. With `store_text off` nothing is stored to build one from, so the model makes the exercise, and its request carries none of the prompt (`pipeline.rs::without_stored_text_no_sentence_is_kept_or_sent_at_011`).
