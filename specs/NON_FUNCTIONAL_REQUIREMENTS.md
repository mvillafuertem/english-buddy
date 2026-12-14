# Non-functional requirements

Reference machine for latency figures: Apple silicon Mac, Claude Code 2.1.332, warm file cache, `host` provider with model alias `haiku`, prompts of 10–1,000 characters. All figures are targets (Planned) until measured. So far only NFR-002 has been measured, by hand: median 15.0 ms, p95 24.7 ms, n = 50, Nix release build (`docs/TEST_RESULTS.md`). The status of every NFR is in `docs/TRACEABILITY.md`.

## 1. Latency

"Added latency" is the time between Enter and `next(...)` being called, minus the time the same prompt takes with the mod disabled.

| ID | Requirement | Target |
|---|---|---|
| NFR-001 | Added latency of `prompt.submit` in `auto` mode with `host`/`haiku`, prompts ≤ 1,000 characters | p50 ≤ 1.5 s, p95 ≤ 3.0 s |
| NFR-002 | Core overhead per submission: `transform.prepare` + `transform.finish`, process spawn included, model call excluded | p95 ≤ 60 ms warm; ≤ 250 ms on the first spawn of a new store path |
| NFR-003 | Hard ceiling on the hold (FR-014) | 8 s default; after it the original is submitted |
| NFR-004 | Added latency in `review` and `off` mode, and for skipped prompts that need no RPC | p95 ≤ 10 ms (no process spawn on the submit path in `off`; no model wait in `review`) |
| NFR-005 | Prompts the core skips without a provider call (code only, too long, already correct by local rules) | p95 ≤ 60 ms |
| NFR-006 | `prompt.autocomplete` answer time (in-memory lookup) | p95 ≤ 5 ms; never blocks typing |
| NFR-007 | Local `/buddy` subcommands (`status`, `diff`, `mode`, `set`, `context`, `progress`, `explain`, `export`, `delete`, `capabilities`) | p95 ≤ 300 ms |

Notes:
- On managed Macs, endpoint security software may delay the first exec of a binary from a new `/nix/store` path. NFR-002's cold figure must be measured on such a machine, not assumed.
- `provider.timeout_ms` defaults to 8,000 ms (`eb-domain`). The mod passes it to `$.model.complete` as `timeoutMs`, so it is the hold on the submit path (NFR-003); each `$.process.run` call has its own 15 s timeout. There is no separate `submit_deadline_ms`.
- The rewriting model's own time dominates NFR-001. If the 3 s p95 is missed with `haiku`, the remedy is a shorter prompt template or a smaller output cap, never removing the safety checks of FR-004/FR-005.

## 2. Reliability

| ID | Requirement | Target |
|---|---|---|
| NFR-010 | A prompt is never lost: every `prompt.submit` call ends in exactly one `next(...)` or, only on explicit user request, `{ drop }`. | 100 % in the fault-injection suite |
| NFR-011 | Fail open on: missing binary, non-zero exit, timeout, malformed JSON, `error` response, provider failure, storage failure. | 100 % of injected faults |
| NFR-012 | Concurrent sessions: several `ebuddy` processes may run at once. SQLite runs in WAL mode with a busy timeout of 5 s, and each record is one `BEGIN IMMEDIATE` transaction. `profile.json` is written to a unique temporary file, synced, then renamed. | No corruption across 1,000 concurrent calls: Verified (`tests/stress/concurrent.sh`, 10 runs) |
| NFR-013 | Schema migrations are forward-only, versioned, and run inside a transaction; a failed migration leaves the previous database intact. | Planned |
| NFR-014 | The RPC process exits within 1 s of writing its response and leaves no child processes. | Planned |
| NFR-015 | The adapter is tested against a pinned Claude Code version; any newer version is reported by `/buddy status` as "untested host version". | Planned (tested against 2.1.332; no version check in the mod) |

## 3. Privacy

| ID | Requirement |
|---|---|
| NFR-020 | No telemetry, analytics, crash reporting or update checks of any kind, in any build. |
| NFR-021 | With `host` or `mock`, the `ebuddy` binary opens no network socket at all (verified by sandboxed test, `NETWORK_ALLOWLIST.md`). |
| NFR-022 | Prompt text, findings text and credentials never appear in stdout (other than the RPC response), stderr, log files or crash output. |
| NFR-023 | Data directory 0700, files 0600; retention default 90 days; `store_text` toggle; full export and deletion. |
| NFR-024 | The only outbound destinations are those in `security/NETWORK_ALLOWLIST.md` for the configured provider. |

## 4. Security

| ID | Requirement |
|---|---|
| NFR-030 | `unsafe_code = "forbid"` across the workspace (set in `Cargo.toml`). |
| NFR-031 | `cargo deny check` (licences, advisories, bans, sources) and `cargo audit` pass in CI; `deny.toml` is the policy. |
| NFR-032 | A CycloneDX SBOM is produced for every release (`cargo cyclonedx`, via `tests/security/run.sh`), plus a Nix closure listing (Planned). |
| NFR-033 | The mod package contains no npm dependencies and no `node_modules`; it uses only the `$` API. |
| NFR-034 | The mod invokes `ebuddy` only by the absolute store path baked in at build time, never via `$PATH`. |

Full list in `SECURITY_REQUIREMENTS.md`.

## 5. Portability

| ID | Requirement |
|---|---|
| NFR-040 | The core builds and its tests pass on `aarch64-darwin`, `x86_64-darwin`, `aarch64-linux`, `x86_64-linux` (flake `systems`). |
| NFR-041 | Rust edition 2024, MSRV 1.89 (workspace `rust-version`). |
| NFR-042 | The binary has no runtime dependency outside its Nix closure. The Nix package links the system aws-lc 5.14.0 and SQLite 3.54.0 from nixpkgs (pinned by `flake.lock`); plain cargo builds bundle SQLite 3.55.0 (`rusqlite` `bundled`). |
| NFR-043 | The mod runs wherever Claude Code mods run and `$.process` is available. Windows, WSL and SSH Desktop sessions are unsupported. |
| NFR-044 | Nothing is installed globally on the host for build or development; everything comes from `nix develop`. |
| NFR-045 | Data directory resolution follows `RPC.md` on macOS and Linux; `EB_DATA_DIR` overrides it for tests. |

## 6. Maintainability and quality

| ID | Requirement |
|---|---|
| NFR-050 | `cargo fmt --check` and `cargo clippy -D warnings` pass (flake checks). |
| NFR-051 | Every test marks its steps `// g i v e n`, `// w h e n`, `// t h e n`. |
| NFR-052 | Domain types live in `eb-domain` only; no other crate redefines them. |
| NFR-053 | Docs are in UK English. |
| NFR-054 | Line coverage of `eb-text`, `eb-learning` and `eb-core` ≥ 80 % (measured, not gated, until the first release). |

## 7. Resource use

| ID | Requirement |
|---|---|
| NFR-060 | Peak RSS of one `ebuddy rpc` call ≤ 50 MB. |
| NFR-061 | Release binary ≤ 15 MB (stripped, thin LTO). |
| NFR-062 | Database growth ≤ 5 MB per 1,000 stored prompts with `store_text` true. |

## 8. Accessibility and localisation

| ID | Requirement |
|---|---|
| NFR-070 | The band never conveys information by colour alone: insertions and deletions are also marked with `+`/`−` or brackets. |
| NFR-071 | All product text is keyed for localisation in the UI language; missing strings fall back to en-GB. Planned: today the interface is English-only and the `ui` setting is only stored. |
