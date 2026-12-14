# Platform integrations

The core (`ebuddy`) is host-agnostic; each host gets a thin adapter that calls `ebuddy rpc` (`shared/contracts/RPC.md`). A host is supported only when its adapter can **replace** the prompt before the model reads it, exactly once, with no recursion (AT-021–AT-023). Appending context beside the original does not count: the model still reads the original.

## 1. Summary

| Platform | Status | Mechanism | Evidence / what is missing |
|---|---|---|---|
| Claude Code CLI (terminal) | **Verified (`-p`)** | Mod `prompt.submit` → `next({ ...e, text })` | Spike run 4 (`specs/CLAUDE_CODE_INTEGRATION.md`, ADR-0001); product e2e `tests/e2e/claude-code.sh` 12/12 on the source build and the Nix packages, Claude Code 2.1.332 |
| Claude Code CLI, interactive typing | Implemented, untested | same | Docs say the on-screen message, transcript and history follow the rewrite; band and typeahead not tested interactively |
| Claude Code tab in Claude Desktop | Planned (mods documented to run there; AT-046) | same | `$.process` is documented "CLI only"; whether the Code tab counts must be tested before claiming support. If it does not, the adapter fails open there |
| Claude Code in VS Code | Planned, degraded | same | Mods run; ghost text (`prompt.suggest`) is not shown in VS Code; UI partial; `$.process` availability unverified |
| Claude Code via WSL or SSH Desktop sessions | Unsupported | — | Mods do not run there (docs) |
| Claude Code under managed policy | Blocked when `allowManagedModsOnly`, `disableAllHooks` or (for `--plugin-dir`) `disableSideloadFlags` is set | — | Prompts are then sent unchanged. Detection by `ebuddy doctor` (FR-092) is Planned |
| Claude Code settings hook only (`UserPromptSubmit`) | Rejected as adapter | can only append `additionalContext` or block | Spike runs 1–3 |
| **Claude Desktop, normal chat** | **Blocked by platform** | none documented | No submit-time interception exists; local MCP and Desktop Extensions expose model-called tools and user-picked prompts only |
| OpenCode | Planned, unverified | to be found | See §4 |
| ChatGPT (desktop/web) | Planned, unverified | to be found | See §4 |
| Browser extension (any web chat) | Planned, unverified | to be found | See §4 |
| Any host, manual | Implemented, untested | `ebuddy transform` (clipboard workflow) with a provider other than `host` | Not automatic: the user pastes, runs, pastes back |

## 2. Claude Code mod (first integration)

Package: `nix build .#claude-code-mod` produces `adapters/claude-code` without `node_modules` and `tests`, with the `ebuddy` store path substituted into `hooks/binary.ts` (`@EBUDDY_BIN@`; the build fails if the placeholder is missing). The packaged mod never resolves `ebuddy` from `$PATH`; loaded straight from a source checkout, it looks `ebuddy` up on `PATH` (development only).

Surface used, and what we know about each:

| API | Use | Status |
|---|---|---|
| `on('prompt.submit')` + `next({ ...e, text })` | Replace the prompt; in review mode `next(e)` at once with the analysis in the background | Verified (`-p`: spike and product e2e) |
| `e.command`, `e.isMeta`, `e.origin.kind` | Skip slash commands, meta prompts, non-person origins (FR-001) | Verified for slash commands (e2e) and plugin origin (mod test); origin `sdk` seen in spike and e2e |
| `$.process.run(argv, { stdin, timeoutMs })` | Call `ebuddy rpc` | Verified in the CLI (`-p` e2e) |
| `$.model.complete({ model, system, prompt, maxTokens, timeoutMs })` | `host` provider; counts in `/cost` as `plugin_model_complete` | Verified (`-p` e2e with `haiku`) |
| `on('prompt.autocomplete')` | Typeahead from the personal dictionary | Implemented, untested (interactive only) |
| `on('turn.complete')` + `$.prompt.suggest` | Ghost text `/buddy challenge` once per session after an answered turn, when reviews are due | Implemented, tested with stubs; not tried interactively; not shown in VS Code |
| `ui.render` site `AbovePrompt` | Band with the last outcome | Implemented, untested (interactive only) |
| `$.command.register` | `/buddy` | Verified (mod tests; e2e `/buddy status`) |
| `$.ui.toast` | Original-kept notices | Implemented, untested |
| Atoms (`atom`, `read`, `update` from `claude-code`) | Last outcome for the band, its hidden flag, current exercise id | Verified for the exercise id (mod test); others Implemented, untested. The dictionary and the once-per-session ghost-text flag are held in module memory |

Rules the adapter must keep:
- Never call `$.prompt.submit` from `prompt.submit` (refused by the host, spike run 5), and never at all.
- Register a `.catch` so an error after a partial run still reaches `next(e)` exactly once.
- The mod is outermost relative to settings hooks: settings `UserPromptSubmit` hooks see the rewritten text (spike run 4). Document this to users who run their own hooks.
- Pin the tested Claude Code version in `adapters/claude-code` and report a different version as "untested host version" (NFR-015, Planned; tested so far with 2.1.332).

## 3. Claude Desktop normal chat (Blocked)

There is no documented hook that runs on message submission in the chat tab. Building on an undocumented mechanism would be fragile and would fail AT-018 (honesty). What we offer instead:
1. Use the **Claude Code tab** in Desktop, where mods run (subject to the `$.process` question above).
2. Use the **clipboard workflow**: `pbpaste | ebuddy transform --quiet | pbcopy` (macOS), then paste into the chat. Without `--quiet`, `ebuddy transform` prints the outcome with the diff instead. It needs a provider other than `host`. Not automatic, and stated as such.

Planned: `/buddy capabilities` and `ebuddy capabilities` should report "Claude Desktop chat: not supported by the platform; use the Code tab or `ebuddy transform`". Today they report languages and providers only (FR-093).

## 4. Future hosts: what must be verified first

Each future adapter needs a spike like `spikes/claude-code-prompt-rewrite/` with canaries proving, before any product work:

| # | Question | Pass criterion |
|---|---|---|
| V1 | Is there a supported pre-submit hook that can replace text? | Documented API, not DOM scraping or private IPC |
| V2 | Does the model receive only the replacement? | Original canary absent from the request/transcript; transformed canary present |
| V3 | Exactly once, no recursion? | One hook run, one turn, across n ≥ 5 runs |
| V4 | Failure mode? | Host fails open (original sent) or the adapter can guarantee it |
| V5 | Can the adapter reach a local binary or a loopback endpoint? | Documented process or native-messaging channel |
| V6 | Which model can the adapter use without holding credentials? | Host model API, or user-configured provider |
| V7 | Policy and terms | The host's terms allow modifying user input; enterprise policy controls known |

Notes per candidate (unverified, to be checked against current docs):
- **OpenCode**: has a plugin system with event hooks; whether a hook can rewrite the outgoing user message (V1/V2) is unknown.
- **ChatGPT desktop/web**: no known public pre-submit API; a browser extension would rely on DOM manipulation of a third-party page (fragile; likely fails V1). Treated as unlikely.
- **Browser extension**: native messaging to `ebuddy` would satisfy V5; V1 depends on each site; per-site maintenance cost is high.

## 5. Capability reporting

`capabilities` (RPC) returns `{ provider, rows }`, one row per language for the current provider: `{ language, provider, translation, correction, explanation, local_variant_rules, offline, notes }`, with qualities `high`, `medium`, `low`, `experimental` or `unsupported`. The rows are static data (`crates/eb-providers/data/capabilities.json`), unbenchmarked expectations, and every row says so. Per-platform rows from this document, provider reachability and managed-policy flags (`ebuddy doctor`), and the running Claude Code version are Planned.
