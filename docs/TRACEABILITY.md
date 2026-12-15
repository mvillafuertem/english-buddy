# Traceability

Requirement → acceptance test → where the test lives → status. Status follows `docs/TEST_RESULTS.md` (real runs, authoritative); update both in the same change that makes a test pass.

Test locations (all paths from the repository root):
- **C** crate tests: unit tests in `crates/<crate>/src/*.rs` (`#[cfg(test)]`), and the core's integration tests `crates/eb-core/tests/pipeline.rs` (written below as `pipeline.rs::<fn>`) and `crates/eb-core/tests/rpc.rs` (`rpc.rs::<fn>`). There is no separate CLI integration suite (`apps/ebuddy/tests/` does not exist); the RPC contract is tested in-process through `eb_core::rpc::handle`.
- **M** mod tests: `adapters/claude-code/tests/english-buddy.test.tsx` (36 tests), run with `claude plugin test adapters/claude-code` (core and model stubbed). Tests are quoted by name.
- **E** end to end: `tests/e2e/claude-code.sh` (`claude -p --plugin-dir`, model `haiku`, `scripted_prompts on`), 17 checks.
- **S** security: `tests/security/run.sh` (inside `nix develop`), 12 checks; `nix flake check` (build, tests, clippy, fmt).
- **R** document review.

Status values (as in `docs/TEST_RESULTS.md`): **Verified** (an automated test passed), **Verified (mechanism)** (the safeguard is tested; language quality is not benchmarked), **Verified (`-p`)** (end to end in `claude -p` only; interactive not tested), **Implemented, tested with stubs** (a mod test with the core and model stubbed passed; not tried interactively), **Implemented, untested** (the code exists; no automated test exercises it), **Planned** (not done), **Blocked** (the platform does not allow it). A qualifier in brackets narrows what was verified.

## Functional requirements

| FR | Summary | AT | Test location | Status |
|---|---|---|---|---|
| FR-001 | Which prompts the mod handles | AT-035 | M `a prompt from another plugin is never rewritten (AT-023)`; E "slash commands pass through"; code `isEligible` in `adapters/claude-code/hooks/register.tsx` | Verified (plugin origin, slash commands); the `sdk` default-off path and the other origins: Implemented, untested |
| FR-002 | Auto rewrite into target via `next({...e,text})` | AT-001, AT-021 | `pipeline.rs::rewrites_and_restores_protected_spans_at_001_002_012`; `rpc.rs::two_phase_transform_over_rpc_at_001`; E scenario 1 | Verified (`-p`) |
| FR-003 | Two-phase host flow; core-run providers | AT-001, AT-004, AT-020 | `rpc.rs::two_phase_transform_over_rpc_at_001`, `a_core_run_provider_transforms_inside_the_core_at_020`; E scenario 1 and "core-run provider: the outcome names mock and nothing left the device" | Verified (`-p`) |
| FR-004 | Protected spans masked and restored | AT-034, AT-012, AT-031 | `crates/eb-text/src/protect.rs` unit tests; `pipeline.rs::lost_protected_span_keeps_the_original_at_012`; E "inline code untouched" | Verified |
| FR-005 | Intent safeguards → `original_kept` | AT-002, AT-041 | `pipeline.rs::doubtful_intent_is_not_submitted_at_002`, `provider_failure_and_garbage_fail_safe_at_029`; `crates/eb-providers/src/prompts.rs` unit tests | Verified (mechanism) |
| FR-006 | Skip rules | AT-048, AT-035 | `pipeline.rs::code_only_and_empty_prompts_are_skipped`, `modes_review_and_off_at_005` | Verified (empty, code only, mode off); length limit and `sdk` skip: Implemented, untested |
| FR-007 | `unchanged` decision | AT-048 | — (`decide` in `crates/eb-core/src/transform.rs`) | Implemented, untested |
| FR-008 | Local word diff | AT-003 | `crates/eb-text/src/diff.rs` unit tests | Verified |
| FR-009 | Local record, `last` | AT-003, AT-032, AT-039 | `crates/eb-storage/src/store.rs::transform_round_trip`; E (`ebuddy last` shows "Rewritten (es → en-GB)") | Verified |
| FR-010 | Review mode non-blocking | AT-005, AT-045 | `pipeline.rs::modes_review_and_off_at_005`; E "review mode: the original reaches the model unchanged", "review mode: the proposal is recorded for /buddy diff" | Verified (`-p`) |
| FR-011 | Off mode does nothing | AT-005 | `pipeline.rs::modes_review_and_off_at_005`; M `with the mode off English Buddy stays silent: no band, no typeahead (FR-011, UX-13)`; E "mode off: the original reaches the model unchanged" | Verified (no model call, nothing stored; one local `transform.prepare` call returns `skip`) |
| FR-012 | Exactly once, no re-entry | AT-004, AT-022, AT-023 | E "exactly one user message", "no recursion", "one turn"; M `a prompt from another plugin is never rewritten (AT-023)` | Verified (`-p`) |
| FR-013 | Fail open | AT-033, AT-029 | `pipeline.rs::provider_failure_and_garbage_fail_safe_at_029`; M `a core error is reported, not thrown` (commands only) | Verified (mod test and interactive fault injection) |
| FR-014 | Hard deadline on the hold | AT-033, AT-036 | Interactive (timeout 100 ms) | Verified (`provider.timeout_ms`, default 8,000 ms, on `$.model.complete`; 15 s per `$.process.run`) |
| FR-015 | Every decision visible | AT-020, AT-003 | `rpc.rs::status_reports_no_telemetry_and_destination_at_019_020`; E `ebuddy last` checks; band in `adapters/claude-code/hooks/format.ts`; M `the band's diff button shows the last diff under the line and closes it again`, `Hide hides the band and a new prompt brings it back with the diff closed` (terminal and desktop) | Verified for `status`, `/buddy diff` and the band's buttons; the band tried interactively (TEST_RESULTS.md) |
| FR-016 | Mode levels (session, project, user, English Buddy) | AT-051 | `profile.rs::the_most_specific_mode_level_wins_like_claude_code_settings`; `pipeline.rs::a_project_mode_applies_only_inside_its_project_at_051`; `rpc.rs::mode_levels_follow_claude_code_settings_at_051`; M `/buddy mode sets this session only …`, `/buddy mode --project …`, `the user level comes from /config …` | Verified (crate and mod tests; the `pluginConfigs` scopes checked with a probe mod, ADR-0003) |
| FR-020 | Personal dictionary | AT-007 | `crates/eb-text/src/variants.rs::dictionary_maps_other_variant_to_target` | Verified (variant rules; personal entries interactive) |
| FR-021 | Typeahead from memory | AT-006 | Interactive | Verified |
| FR-022 | Ghost text on empty box | AT-007 | M `a due review is offered once as ghost text after an answered turn (FR-022)` | Verified (mod test and interactive) |
| FR-023 | Accept / reject | AT-007 | Interactive | Verified |
| FR-030 | Explanations in explanation language | AT-008 | E scenario 1b "explanations are in Spanish"; `crates/eb-text/src/variants.rs::explanations_follow_the_explanation_language` | Verified |
| FR-031 | `explain.recent` ordering | AT-009 | — | Implemented, untested |
| FR-032 | Wrong-language explanation replaced | AT-008 | — | Planned (not implemented) |
| FR-040 | Learning gating | AT-014, AT-030 | `pipeline.rs::uncertain_detection_records_nothing_for_learning_at_030`, `recurring_mistakes_are_tracked_per_language_at_009_014_015` | Verified |
| FR-041 | Recurring concepts | AT-009 | `crates/eb-learning/src/schedule.rs` unit tests; `pipeline.rs::recurring_mistakes_are_tracked_per_language_at_009_014_015` | Verified |
| FR-042 | Leitner 1/2/4/8/16 | AT-009, AT-011 | `crates/eb-learning/src/schedule.rs::leitner_intervals_and_cap` | Verified |
| FR-043 | Smoothed estimates, tiers 300/1,500/5,000 | AT-010 | `crates/eb-learning/src/estimate.rs` unit tests | Verified (unit) |
| FR-044 | Recommendations only | AT-010 | `crates/eb-learning/src/progress.rs` unit tests | Verified (unit) |
| FR-045 | Challenge exercises incl. offline | AT-011 | `pipeline.rs::offline_challenge_from_history_at_011`; `crates/eb-learning/src/exercise.rs`; `crates/eb-providers/src/prompts.rs` exercise tests; M `/buddy challenge runs the model through the session…`; E "a grammar exercise was generated by the model" | Verified |
| FR-046 | Assessment | AT-011 | `crates/eb-learning/src/exercise.rs` scoring tests; `crates/eb-providers/src/prompts.rs` assessment tests; M `/buddy challenge …`; E "the answer was assessed with a score" | Verified |
| FR-047 | Progress per language | AT-015 | `crates/eb-learning/src/progress.rs::languages_stay_isolated`; `crates/eb-storage/src/store.rs::languages_are_isolated`; `pipeline.rs::unlearning_keeps_history_at_015` | Verified |
| FR-048 | Professional track feed | AT-013 | — | Planned (not implemented) |
| FR-050 | Independent language dimensions | AT-016 | `crates/eb-domain/src/profile.rs::language_dimensions_stay_independent`; `pipeline.rs::mode_is_respected_by_language_dimensions_at_016` | Verified (the `ui` setting is stored only; the interface is English-only) |
| FR-051 | BCP 47 subset | AT-017 | `crates/eb-domain/src/language.rs` unit tests | Verified |
| FR-052 | Variants | AT-017 | `crates/eb-text/src/variants.rs` unit tests; `pipeline.rs::local_variant_rules_flag_american_spelling_for_en_gb_at_017` | Verified |
| FR-053 | Several learning languages | AT-014 | `pipeline.rs::recurring_mistakes_are_tracked_per_language_at_009_014_015` | Verified |
| FR-054 | Uncertain-detection policy | AT-030 | `pipeline.rs::uncertain_detection_records_nothing_for_learning_at_030`, `a_language_the_model_confirms_counts_for_learning_at_030`; `crates/eb-providers/src/prompts.rs::uncertain_and_mixed_detections_are_described_honestly` | Verified (nothing recorded to learning); the "unplaced segment" rule is Planned |
| FR-060 | Multiple contexts, one active | AT-013 | `pipeline.rs::glossary_terms_are_never_penalised_at_031_013` (two contexts, switch) | Verified |
| FR-061 | Glossary protection | AT-012 | `crates/eb-text/src/protect.rs` glossary tests; `pipeline.rs::glossary_terms_are_never_penalised_at_031_013` | Verified |
| FR-062 | Terminology never penalised | AT-031 | `pipeline.rs::glossary_terms_are_never_penalised_at_031_013` | Verified |
| FR-063 | General vs professional proficiency | AT-013 | — | Planned (not implemented) |
| FR-064 | Context constraints sent to provider | AT-013 | `crates/eb-providers/src/prompts.rs::transform_request_includes_the_professional_context_and_glossary` | Verified (unit) |
| FR-070 | `host` default, no credential, no socket | AT-019, AT-027 | S "no network" checks; `crates/eb-providers/src/provider.rs::build_refuses_host_and_missing_anthropic_key` | Verified |
| FR-071 | Anthropic key sources | AT-042 | `crates/eb-providers/src/provider.rs::environment_wins_over_keychain_and_blank_values_fall_through` | Verified (unit) |
| FR-072 | OpenAI-compatible, loopback offline | AT-020, AT-027 | `crates/eb-providers/src/openai.rs` tests (local test server); `provider.rs::openai_compatible_is_local_only_on_loopback`; `http.rs` URL policy tests | Verified (local test server only; no real API) |
| FR-073 | Mock provider | AT-019 | `crates/eb-providers/src/mock.rs` unit tests | Verified |
| FR-074 | Provider failure → original | AT-029 | `pipeline.rs::provider_failure_and_garbage_fail_safe_at_029`; error-mapping tests in `anthropic.rs`, `openai.rs`, `http.rs` | Verified |
| FR-075 | Capabilities matrix | AT-018 | `crates/eb-providers/src/capabilities.rs` unit tests | Verified (per language and provider) |
| FR-076 | Destination disclosure | AT-020 | `crates/eb-providers/src/provider.rs` destination tests; `rpc.rs::status_reports_no_telemetry_and_destination_at_019_020`, `a_core_run_provider_transforms_inside_the_core_at_020`; E "core-run provider …" | Verified |
| FR-080 | Data dir and modes | AT-049 | `crates/eb-storage/src/paths.rs::private_dir_is_created_and_tightened`; `store.rs::files_are_private`; S "data directory is private" | Verified; refusing symlinks is Planned |
| FR-081 | Retention purge | AT-038 | `crates/eb-storage/src/store.rs::purge_applies_retention` | Verified (unit); the purge runs after each recorded transformation, not at every open |
| FR-082 | `store_text` toggle | AT-039 | `pipeline.rs::store_text_off_keeps_no_prompt_text_at_039_028`; `store.rs::without_store_text_no_text_reaches_the_file` | Verified |
| FR-083 | Export | AT-032 | `pipeline.rs::export_and_delete_all_local_data_at_032`; `store.rs::export_then_delete_everything` | Verified; the 0600 mode of `ebuddy export --out` files is Implemented, untested |
| FR-084 | Delete | AT-032 | `pipeline.rs::export_and_delete_all_local_data_at_032`; `rpc.rs::delete_requires_the_exact_confirmation`, `deleting_also_removes_exports_at_032`; M `/buddy delete needs --confirm (AT-032)` | Verified; clearing the mod's own state on delete is Planned |
| FR-085 | No telemetry | AT-019 | S "no telemetry or analytics code"; `rpc.rs::status_reports_no_telemetry_and_destination_at_019_020` | Verified |
| FR-086 | Content-free logs | AT-028 | S "no log files", "stderr never contains prompt text" | Verified |
| FR-090 | `ebuddy transform` clipboard workflow | AT-050, AT-018 | — | Implemented, untested |
| FR-091 | `ebuddy rpc` contract v1 | AT-040 | `crates/eb-core/tests/rpc.rs`; S; E | Verified |
| FR-092 | `ebuddy doctor` policy detection | AT-044 | — | Planned (no `doctor` command) |
| FR-093 | Honest platform capabilities | AT-018, AT-046 | — | Planned (`capabilities` reports languages and providers, not platforms) |
| FR-100 | `/buddy` command set | AT-005, AT-011, AT-018, AT-032 | M: `/buddy status …`, `/buddy mode validates …`, `/buddy delete needs --confirm`, `/buddy challenge …`, `a core error is reported, not thrown`; E `/buddy status`, `/buddy challenge`, `/buddy answer #<id>` | Verified for the tested subcommands; the others: Implemented, untested |

## Non-functional and security requirements

| Req | AT | Test location | Status |
|---|---|---|---|
| NFR-001–007 (latency) | AT-036 | manual measurement (`docs/TEST_RESULTS.md`, Performance) | NFR-002 measured by hand (p95 24.7 ms, n = 50); the rest Planned |
| NFR-010, NFR-011 (never lose a prompt, fail open) | AT-033, AT-029 | `pipeline.rs::provider_failure_and_garbage_fail_safe_at_029` | Verified |
| NFR-012 (concurrency) | AT-037 | `tests/stress/concurrent.sh` | Verified (WAL, 5 s busy timeout, one IMMEDIATE transaction per record, unique temporary profile files) |
| NFR-015 (pinned host version) | AT-021 | E ran on Claude Code 2.1.332 | Planned (no version check in the mod) |
| NFR-020–024 / SEC-01–04 (privacy, egress) | AT-019, AT-020, AT-027 | S (networking denied with `sandbox-exec` on macOS, `unshare -rn` on Linux; static network inventory) | Verified for `host`/`mock`; HTTP providers against a local test server only |
| SEC-05–09 (data at rest) | AT-049, AT-038, AT-039, AT-032 | `crates/eb-storage/src/{paths,profile,store}.rs` unit tests; `pipeline.rs::export_and_delete_all_local_data_at_032`, `store_text_off_keeps_no_prompt_text_at_039_028`; `rpc.rs::deleting_also_removes_exports_at_032`; S | Verified; refusing symlinks (SEC-05) is Planned; the 0600 mode of `ebuddy export --out` (SEC-09) is Implemented, untested |
| SEC-10–12 (credentials) | AT-042 | `crates/eb-providers/src/provider.rs::environment_wins_over_keychain_and_blank_values_fall_through`; `http.rs::secrets_are_redacted_in_debug_output`; `openai.rs::statuses_map_to_errors_without_leaking_secrets` | Verified (unit); the credential source scan is Planned |
| SEC-13 (provider changes CLI-only) | AT-047 | — (`settings.set` guard in `crates/eb-core/src/rpc.rs`) | Implemented, untested |
| SEC-20–24 (mod ↔ binary) | AT-043, AT-040 | `crates/eb-core/tests/rpc.rs`; E against the Nix package (`MOD_DIR=`) | Verified (RPC envelope); package check Implemented, untested |
| SEC-30–33 (model-facing) | AT-041, AT-034, AT-002 | `crates/eb-providers/src/prompts.rs::transform_request_guards_against_prompt_injection`; `crates/eb-text/src/protect.rs`; `pipeline.rs::doubtful_intent_is_not_submitted_at_002` | Verified (mechanism) |
| SEC-40–45 (supply chain) | AT-025, AT-026 | S (cargo audit, cargo deny, osv-scanner, gitleaks, SBOM); `security/DEPENDENCY_AUDIT.md` | Verified |
| SEC-46 (review before reuse) | AT-024 | R `security/THIRD_PARTY_REVIEW.md` | Verified for the audit (static); a provenance check on reused code is Planned |
| SEC-47 (`unsafe` forbidden) | — | `Cargo.toml` `[workspace.lints]` | Verified |
| NFR-030–034 | AT-043, AT-025 | S; `nix build .#claude-code-mod` | Verified (NFR-030–032); NFR-033, NFR-034 Implemented (E ran against the package), no package check |
| NFR-040–045 (portability) | — | `nix build .#ebuddy` and `nix flake check` | Verified on aarch64-darwin and aarch64-linux; x86_64 not reported |

## Acceptance tests with no FR of their own

| AT | Traces to |
|---|---|
| AT-021, AT-022, AT-023 | ADR-0001; FR-002, FR-012 |
| AT-024 | SEC-46, `security/THIRD_PARTY_REVIEW.md` |
| AT-025, AT-026 | SEC-42, SEC-43 |
| AT-046 | PLATFORM_INTEGRATIONS §1 (Desktop Code tab) |
| AT-047 | SEC-13 |

## Platform status

| Platform | Status | Evidence |
|---|---|---|
| Claude Code CLI, `claude -p` | Verified (`-p`) | E 17/17 (Claude Code 2.1.332) |
| Claude Code CLI, interactive | Implemented, untested | band, typeahead, ghost text and interactive submission not tried interactively (ghost text tested with stubs) |
| Claude Desktop Code tab | Planned | AT-046 |
| Claude Desktop chat | Blocked | no documented mechanism |
| OpenCode, ChatGPT, browser | Planned (verification first) | `PLATFORM_INTEGRATIONS.md` §4 |
