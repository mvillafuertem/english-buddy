# UX requirements (Claude Code mod)

The interface is English-only for now: `languages.ui` is stored, and localising product text into it is Planned (NFR-071). Explanations are in the explanation language. Mockups use en-GB. Status of each item: `docs/TRACEABILITY.md`.

## 1. Surfaces

| Surface | API | Used for | Status |
|---|---|---|---|
| Band above the prompt | `ui.render` site `AbovePrompt` | Result of the last submission: change count, reason, destination; a Hide button | Implemented, untested (interactive) |
| Typeahead rows | `prompt.autocomplete` | Personal-dictionary corrections for the word being typed | Implemented, untested (interactive) |
| Ghost text | `turn.complete` + `$.prompt.suggest` | `/buddy challenge` when reviews are due (shown by Claude Code only on an empty box) | Implemented, tested with stubs (not tried interactively; not shown in VS Code) |
| Toast | `$.ui.toast` | Original kept, with the reason (other fail-open reasons go to the debug log) | Implemented, untested |
| Slash command | `$.command.register('buddy')` | All explicit actions (§4) | Verified (mod tests; e2e `/buddy status`) |

The mod never opens dialogs on the submit path, never steals focus, never changes the draft while the user types, and binds no keys.

## 2. Band

| ID | Requirement |
|---|---|
| UX-01 | After each processed submission, the band shows one line (two at most at widths ≥ 100 columns), replacing the previous band. |
| UX-02 | `rewritten`: `✎ 3 changes · es→en-GB · grammar 2, vocabulary 1 · /buddy diff`. When the provider is remote, the destination follows: `· via Claude Code (haiku)`. |
| UX-03 | `original_kept`: `↺ Sent your original: <reason>`, e.g. "meaning might have changed", "language not recognised with confidence", "a code span was altered". |
| UX-04 | `skipped`: shown only for reasons the user may not expect (too long, provider unavailable); not for slash commands or empty text. |
| UX-05 | `unchanged`: `✓ No changes` for 1 prompt, then hidden. |
| UX-06 | Review mode: `◎ Review: 3 suggestions · /buddy diff` once the background analysis completes; the band never delays the submission. |
| UX-07 | Insertions and deletions in the inline diff summary use `[-old-]{+new+}` markers as well as colour (NFR-070). The band is truncated with `…`, never wraps beyond two lines. |
| UX-08 | When the band is not visible (headless, `-p`), nothing is printed instead; the outcome is still recorded. |

Implemented today (`adapters/claude-code/hooks/format.ts`), one plain line per decision with a Hide button:
- `Buddy: es → en-GB, 3 changes · via Claude Code · /buddy diff`;
- `Buddy kept your original: <reason>`;
- `Buddy skipped this prompt: <reason>`;
- `Buddy: no changes needed (en-GB)`.

The destination is named briefly so the line fits 80 columns: `via Claude Code` for the host provider, `sent to <host>` for a remote API, `<host>, nothing left this device` for a local one. `/buddy diff` and `ebuddy status` give the full text. In review mode the original is sent at once, and the band updates when the background analysis finishes (`review mode, corrections in /buddy diff`). Verified in an interactive session. Glyphs, finding categories, the dedicated review-mode line, inline diff markers and hiding `unchanged` after one prompt (UX-02–UX-07) are Planned; UX-08 holds.

## 3. Live assistance

| ID | Requirement |
|---|---|
| UX-10 | Typeahead rows appear beneath the engine's own rows, for the token at the cursor, only when the token's letters match a dictionary `from` entry (case-insensitive, whole word; prefix matching is Planned). Row label = the correction in the token's case; description = `English Buddy: <note>`. |
| UX-11 | Accepting a row writes the correction over the token; ignoring it changes nothing. No row is shown for tokens inside backticks or that look like code (heuristic in the mod: contains `/`, `_`, `.`, `::` or digits); this heuristic is Planned. |
| UX-12 | Ghost text `/buddy challenge` is offered once per session, after a turn the model answered, when any learning language has due reviews (any assistance level: it points to practice, not to writing help). Claude Code shows it only on an empty box outside a turn; Tab accepts. It is not offered in mode `off` (mod test). It is not offered again after later turns in the same session, which is a deliberate limit on interruptions. |
| UX-13 | Live assistance is off for learning languages at `independent` or `challenge` level (the core returns an empty dictionary) and in mode `off`: the mod keeps the mode in force (from session start, every prompt and `/buddy mode`/`/buddy set`) and offers no typeahead while it is `off` (mod test). |

## 4. `/buddy` commands

`/buddy` with no argument behaves as `/buddy status`. Output is printed as command output; none of these subcommands starts a model turn in the conversation except where marked "model" (which uses `$.model.complete` outside the conversation, so the transcript is unaffected).

| Command | Effect |
|---|---|
| `/buddy status` | Mode and the level it comes from, languages (target, explanations, interface, input, learning), active context, provider with model and destination, whether prompt text leaves the device, data dir, whether prompt text is stored and for how many days, telemetry: none. A cost note for `host` and the host version check are Planned |
| `/buddy diff` | The last outcome: original, submitted text, word diff, findings with explanations. If `store_text` is off: findings only. An `n`-th-last argument is Planned |
| `/buddy mode [auto\|review\|off\|default] [--project]` | Sets the mode for this session, or with `--project` for the session's project; `default` clears that level. With no value it shows the mode in force, its level and every level (FR-016, ADR-0003) |
| `/buddy set <key> <value>` | Changes one setting (`ebuddy set keys` lists them: target, explain, ui, input, learn, unlearn, pause, resume, assistance, mode, context, glossary, store_text, retention_days, scripted_prompts, model, min_confidence, …). `provider` and `base_url` are refused here (CLI only, SEC-13). A `/buddy lang …` family (`LANGUAGE_PROFILES.md` §4) is not implemented; `set` covers it |
| `/buddy context <id>\|none` | Switches professional context (contexts are added with `ebuddy context add <file>`) |
| `/buddy progress [<lang>]` | Per-language progress: words, confidence, rates, top concepts, due reviews, recommendation with reason, rough level. `--context` is Planned |
| `/buddy explain` | Recent findings, recurring concepts first, in the explanation language |
| `/buddy challenge [<kind>] [<topic>]` | Shows an exercise (offline or model) |
| `/buddy answer [#<id>] <text>` | Assesses the answer to the current exercise, or to exercise `<id>`; shows score, findings, concepts mastered |
| `/buddy capabilities [<lang>]` | Expected quality per language for the current provider, with reasons; per-platform rows are Planned |
| `/buddy export` | Writes the full export, 0600, to `<data dir>/export-<timestamp>.json` |
| `/buddy delete --confirm` | Deletes all local data (without `--confirm` it only explains) |
| `/buddy help` | Lists the subcommands |

Errors are one line with the cause, prefixed `English Buddy error:`.

## 5. Onboarding

| ID | Requirement |
|---|---|
| UX-20 | Planned. First run shows a band: "English Buddy is on: prompts are rewritten into British English (en-GB) before Claude reads them. `/buddy status` · `/buddy mode review` · `/buddy set`". Today `/buddy status` says when starter settings are in use and points to `ebuddy init` or `/buddy set`. |
| UX-21 | Planned. The first remote transformation each session repeats the destination and cost note once. (The band already names the destination after every transformation.) |
| UX-22 | Nothing is enabled silently beyond the defaults stated in UX-20. |

## 6. Accepting and rejecting rewrites

Auto mode replaces the prompt; the user cannot approve each rewrite before it is sent (that would add a modal step on every Enter). Control is through modes: `review` sends the original and shows suggestions; `off` disables processing. `/buddy diff` always recovers the original when `store_text` is on. A per-rewrite "accept before send" flow is deliberately not offered in 2.0.

## 7. Tone

Short, neutral, no praise, no emojis beyond the four status glyphs (✎ ↺ ✓ ◎, Planned; the band uses none today). Recommendations end with "it is your choice".
