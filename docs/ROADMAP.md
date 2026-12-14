# Roadmap

Phases are gated: a phase ends when its acceptance tests pass, not on a date. Status as of 2026-12-14, from `docs/TEST_RESULTS.md` and `docs/TRACEABILITY.md`.

## Done

| Phase | Goal | Evidence |
|---|---|---|
| 0 | Environment discovery | `docs/ENVIRONMENT.md` |
| 1 | Third-party audit | `security/THIRD_PARTY_REVIEW.md` (static) |
| 2 | Prove prompt replacement in Claude Code | Spike runs 1–5; ADR-0001, ADR-0002 (`-p`, n = 1) |
| 3 | Specifications | `specs/`, `docs/ARCHITECTURE.md`, `security/`, `docs/TRACEABILITY.md`, aligned with the code on 2026-12-14 |
| 4 | Core MVP | `eb-domain`, `eb-text`, `eb-providers` (`host` two-phase, `anthropic`, `openai_compatible`, `mock`), `eb-storage`, `eb-core`, `ebuddy rpc` and `ebuddy transform`. 197 Rust tests pass (`cargo test --workspace`, Nix sandbox on aarch64-darwin and aarch64-linux, `nix flake check`) |
| 5 | Claude Code mod MVP | Submit path with fail open, band, `/buddy` commands, review mode that never holds the prompt, core-run providers (`{action:"done"}`). e2e 17/17 against Claude Code 2.1.332; 8 mod tests |
| 6 | Learning | Concepts, Leitner, estimates, recommendations, `/buddy progress` and `explain`; per-language isolation (AT-009, 010, 014, 015) |
| 7 | Live assistance | Personal dictionary, typeahead rows from memory, ghost text `/buddy challenge` after an answered turn when reviews are due (tested with stubs; interactive testing still open) |
| 8 | Challenge | `/buddy challenge` and `answer [#id]`; offline exercises verified, a live exercise and assessment verified in e2e (AT-011) |
| 9 (part) | Professional contexts | Glossaries, `/buddy context`, terminology never penalised (AT-012, 013, 031) |
| 10 (part) | Privacy and supply chain | Export (0600, never overwriting) and delete (export files included), retention, `store_text`, no-network runs, no telemetry, content-free logs, SBOM, dependency audit, cargo audit/deny, osv-scanner, gitleaks in CI (AT-019, 020, 024–029, 032, 038, 039) |
| — | Settled decisions | `provider.timeout_ms` defaults to 8,000 ms and is the hold on the submit path; `sdk` prompts are skipped unless `scripted_prompts` is on; provider and `base_url` change only from the CLI (`settings.set` refuses them; there is no `profile.set`); off mode keeps one local `transform.prepare` call (no model call, nothing stored); the `anthropic` provider maps `haiku`/`sonnet`/`opus` to API model ids |

## Open

| Item | Notes |
|---|---|
| UI localisation (NFR-071) | The interface is English-only; the `ui` setting is only stored |
| Interactive tests of the band, typeahead and ghost text (AT-006, AT-007, FR-015, FR-022) | Owner's checklist in a dedicated session; also interactive and mid-turn submission (AT-004) |
| Mod fault-injection tests on the submit path (AT-033) | Fail open is implemented, untested |
| Tests for implemented but untested items | `unchanged` and the length skip (AT-048), `settings.set` refusal (AT-047), `ebuddy transform` (AT-050), concurrency (AT-037), package check (AT-043) |
| `ebuddy doctor` (FR-092, AT-044) | Managed-policy detection; settings path to verify |
| Professional proficiency track (FR-048, FR-063) | Findings are not yet split by context |
| Explanation-language check (FR-032), unplaced-segment rule (FR-054) | Not implemented |
| Refuse symlinked data dir or database (SEC-05, AT-049) | Not implemented |
| Test the 0600 mode of `ebuddy export --out` (SEC-09) | Implemented, untested |
| Forbidden-code scan, dependency-doc regeneration, provenance check | Planned checks (`specs/TEST_STRATEGY.md` §6) |
| Language-quality benchmarks | A first regression set exists (`tests/bench/`, es → en-GB and en-GB corrections, 16 cases). Planned: more languages, more cases per category, and the other providers |
| Latency AT-036 | NFR-002 measured by hand (p95 24.7 ms); NFR-001 and NFR-004 not measured, including on a managed Mac |
| Claude Desktop Code tab check (AT-046) | Is `$.process` available there? |
| Pin CI action SHAs | `.github/workflows/ci.yml` TODO, once a remote exists |
| Remote hosting | Public on GitHub (`mvillafuertem/english-buddy`) |
| Release 2.0 | All ATs green; owner's interactive checklist passed; release notes list known limits |

## After 2.0 (each gated on a verification spike, `specs/PLATFORM_INTEGRATIONS.md` §4)

| Item | First step |
|---|---|
| VS Code panel | Verify `$.process` and the band; ghost text is not available there |
| OpenCode adapter | Spike V1–V7 |
| Browser extension | Spike V1–V7 on one site; assess per-site maintenance |
| ChatGPT | Only if a supported pre-submit API exists |
| Oxford spelling option for en-GB | Variant table flag |
| Glossary patterns (inflections, regex) | Threat review first (`security/THREAT_MODEL.md` §5) |

## Explicit non-goals

Cloud sync, accounts, a hosted service, telemetry of any kind, gamification, and any mechanism that circumvents host policy (managed settings, platform limits).

## Open questions for the owner

1. With `store_text = false`, keep the last outcome in mod memory so `/buddy diff` still works within the session?
2. `retention_days = 0`: delete each history record at the end of its own call, as specified, or keep it for the Claude Code session (the one-shot binary cannot know the session)?
