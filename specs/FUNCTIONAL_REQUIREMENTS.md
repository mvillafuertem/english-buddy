# Functional requirements

IDs are stable; do not renumber. Status values follow `docs/TEST_RESULTS.md` (Verified, Verified (mechanism), Verified (`-p`), Implemented, tested with stubs, Implemented, untested, Planned, Blocked). Acceptance tests and test locations are mapped in `docs/TRACEABILITY.md`. Where the code differs from the original wording, the requirement text below describes the code and says what is still planned.

## 1. Prompt transformation (Claude Code mod + core)

| ID | Requirement | Status |
|---|---|---|
| FR-001 | The mod handles `prompt.submit` only for plain-text prompts: `e.command` unset, `e.isMeta` false and non-empty text. Origins `composer`, `bridge` and `sdk` are passed to the core; the core skips `sdk` prompts (`claude -p`, Agent SDK; sent as origin `sdk` in `transform.prepare`) unless the profile flag `scripted_prompts` is on (default off; `ebuddy set scripted_prompts on`; the e2e suite turns it on). Every other origin (`task-notification`, `scheduled-trigger`, `peer`, `channel`, other plugins, …) passes through with `next(e)`. | Verified (plugin origin, slash commands); other origins Implemented, untested |
| FR-002 | In `auto` mode the prompt is corrected and, where it is not in the writing target, translated into it; the mod submits `outcome.submit` with `next({ ...e, text })`. | Verified (`-p`) |
| FR-003 | With provider `host` the flow has two phases: `transform.prepare` → `$.model.complete(request)` → `transform.finish` (`shared/contracts/RPC.md`). With any other provider, `transform.prepare` runs the whole transformation in the core and returns `{ action: "done", outcome }`; the mod submits `outcome.submit`, and the outcome names the provider that really ran. `transform.run` remains for single-phase callers. | Verified (`-p`) |
| FR-004 | Before any provider call, `eb-text` masks protected spans (fenced and inline code, URLs, e-mail addresses and bare domains, Unix and Windows paths, identifiers in `snake_case`/`camelCase`/`kebab-case`, CLI flags, active-context glossary terms, and existing `⟦…⟧` text) as numbered placeholders, and restores them byte-for-byte afterwards. A placeholder missing, duplicated or unknown in the reply makes the decision `original_kept`. Unfenced JSON/YAML/XML blocks and numbers with units are not masked yet (Planned). | Verified |
| FR-005 | The provider returns structured output: rewritten `text`, `intent_preserved`, `confidence` 0–1 and `findings`. The decision is `original_kept` when the reply cannot be parsed (including an answer instead of a rewrite), when `intent_preserved` is false or confidence < `provider.min_confidence` (default 0.6), when a placeholder is lost, or when a same-language rewrite is outside 0.5–2× the original length and differs by more than 20 words. Per-segment languages and a list of doubts are Planned. | Verified (mechanism) |
| FR-006 | The decision is `skipped` with no provider call when: mode is `off`; the prompt has origin `sdk` and `scripted_prompts` is off; the text is empty or whitespace; nothing remains after masking (code only); or the text exceeds 200,000 bytes. A local fast path for already-correct text is not implemented (optional). | Verified (empty, code only, mode off; length and `sdk` rules over RPC) |
| FR-007 | When the provider finds nothing to change the decision is `unchanged` and the original is submitted. | Verified (interactive: band `Buddy: no changes needed`) |
| FR-008 | The diff (`DiffOp` list) is computed locally by `eb-text` from `original` and `submit`, at word granularity, never taken from the model. | Verified |
| FR-009 | Every processed prompt produces a local record (`record_id`). With `privacy.store_text` true the record holds original, proposed, submitted text and diff; otherwise only findings, counts and decision. `last` returns the latest outcome for `/buddy diff`. | Verified |
| FR-010 | In `review` mode the original is submitted immediately (`next(e)` before any provider call); analysis then runs in the background and its findings and proposal are shown in the band. Review mode never holds the prompt. | Verified (`-p`) |
| FR-011 | In `off` mode no model is called and nothing is stored; the text is submitted byte-identical. The mod makes at most one local core call (`transform.prepare`, about 15 ms, returning `skip`, which names the mode in force); no data leaves the device. Off is silent: the band is cleared and typeahead offers nothing, so a mod loaded everywhere with `off` as the default shows nothing until a level turns it on (FR-016). | Verified |
| FR-012 | Each submission is transformed at most once: one `prepare`/`finish` (or one `run`) per `prompt.submit` call; the mod never calls `$.prompt.submit`, and never rewrites prompts from other plugins. | Verified (`-p`) |
| FR-013 | Fail open: any thrown error, timeout, non-zero exit, missing binary or unparsable response submits the original with `next(e)`; the reason goes to the Claude Code debug log. The mod registers a `.catch` that calls `next(e)`. A toast is shown when the core keeps the original (`original_kept`) with its reason. When the core cannot be used (missing binary, crash, unreadable reply) the band says so on each prompt and a toast says so once per session, so the person never assumes prompts are being checked. | Verified: mod test with an unreadable core; interactive with a missing binary, a binary printing garbage and a 100 ms model timeout, the original reached the model each time |
| FR-014 | The hold on a submission is bounded: `$.model.complete` gets `timeoutMs` = `provider.timeout_ms` (default 8,000 ms, clamped to 100 ms–600 s for HTTP providers), and each `$.process.run` call has a 15 s timeout; on expiry FR-013 applies. A separate `submit_deadline_ms` does not exist. | Verified (interactive, `timeout_ms` 100: original sent, band `the language model did not answer (aborted)`) |
| FR-015 | Every decision is visible: the band (`AbovePrompt`) shows `rewritten` with the change count, route and destination; `original_kept` and `skipped` with their reason, except a skip because the mode is `off`, which is silent (FR-011); `unchanged` as "needed no changes". The band stays until hidden or replaced. | Verified (interactive) |
| FR-016 | The mode in force is the most specific level that sets one, as Claude Code layers its settings (ADR-0003): session (`/buddy mode <mode>`), project (`/buddy mode <mode> --project`, stored in the user's `profile.json` under the session's project root, never in the repository), user (`/config` → English Buddy → Mode, `pluginConfigs`), then English Buddy's own `mode`. `default` clears a level. The adapter sends the levels as `layers`; the core resolves them. `/buddy mode` with no value shows every level; `/buddy status` names the level in force. | Verified (crate and mod tests) |

## 2. Live assistance

| ID | Requirement | Status |
|---|---|---|
| FR-020 | `suggest.dictionary` returns the personal dictionary for the writing target: single-word spelling, variant and vocabulary corrections from the user's own concept history, plus local variant rules (e.g. `color`→`colour` for en-GB). It is empty for `independent` and `challenge` assistance. | Verified (variant rules; personal entries interactive) |
| FR-021 | The mod answers `prompt.autocomplete` from the dictionary held in memory; it never spawns a process per keystroke. It loads the dictionary at session start and after `/buddy set`. | Verified (interactive) |
| FR-022 | Once per session, after a turn the model answered (`turn.complete`), if any learning language has due reviews, the mod calls `$.prompt.suggest` with `/buddy challenge` as ghost text. Claude Code shows it only on an empty box outside a turn, and not in VS Code (host behaviour). | Implemented, tested with stubs |
| FR-023 | Accepting a typeahead row (Tab) writes its `text` over the token; ignoring it leaves the draft byte-identical. Nothing is recorded per keystroke. Ghost text is accepted with Tab and otherwise ignored (host behaviour). | Verified (interactive) |

## 3. Explanations

| ID | Requirement | Status |
|---|---|---|
| FR-030 | Every finding carries an explanation in `languages.explanation`. Provider requests state that language explicitly; local variant findings use built-in explanations per explanation language. | Verified |
| FR-031 | `explain.recent` lists findings with recurring concepts first, each with count and language. | Verified (CLI `ebuddy explain`) |
| FR-032 | If an explanation is detected (with certainty) in a language other than the explanation language, it is replaced by "explanation unavailable in <language>" and the corrected fragment is still shown. | Planned (not implemented) |

## 4. Learning (details in `LEARNING_ENGINE.md`)

| ID | Requirement | Status |
|---|---|---|
| FR-040 | Findings count towards a learning language only when detection is certain and `Profile::learning_for(detected)` returns an entry. Otherwise nothing is recorded to learning (the history record may still exist). | Verified |
| FR-041 | Recurring mistakes are tracked per (language, concept) in `ConceptStats`. | Verified |
| FR-042 | Review scheduling uses Leitner boxes 1–5 with intervals 1/2/4/8/16 days. | Verified |
| FR-043 | Skill estimates are smoothed error rates per 100 words with confidence tiers at 300/1,500/5,000 words. | Verified (unit) |
| FR-044 | The engine recommends an assistance level with a reason; it never changes the profile itself. | Verified (unit) |
| FR-045 | Challenge mode offers exercises of every `ExerciseKind`; with no provider reachable it builds rewriting exercises offline from history. | Verified |
| FR-046 | An assessment scores 0–100, lists findings and mastered concepts, and moves Leitner boxes. | Verified |
| FR-047 | Progress is reported per language and never merged across languages or variants. | Verified |
| FR-048 | Professional-context findings feed a separate professional proficiency track (FR-063). | Planned (not implemented) |

## 5. Languages (details in `MULTILINGUAL_ARCHITECTURE.md`)

| ID | Requirement | Status |
|---|---|---|
| FR-050 | UI, explanation, input, writing target, learning and known languages are independent settings. The `ui` setting is stored, but the interface is English-only for now. | Verified |
| FR-051 | Language settings accept BCP 47 `language[-Script][-REGION]` and reject anything else with a specific error. | Verified |
| FR-052 | Regional variants are distinct targets (en-GB ≠ en-US); variant spellings are findings of category `variant`. | Verified |
| FR-053 | Several learning languages may be active; each has its own assistance level, goals and pause flag. | Verified |
| FR-054 | On uncertain detection the core still asks the provider, but in correct-only policy: content whose language cannot be placed is never translated (a translation finding on an unplaced segment forces `original_kept`), and nothing is recorded to learning unless the model names the text's language in its reply, which then settles the detection (`confirmed_by_model`). | Verified (nothing recorded to learning); the unplaced-segment rule Planned |

## 6. Professional contexts (details in `PROFESSIONAL_CONTEXTS.md`)

| ID | Requirement | Status |
|---|---|---|
| FR-060 | The profile holds any number of contexts; at most one is active; `/buddy context <id>|none` (or `ebuddy set context`) switches. | Verified |
| FR-061 | Glossary terms of the active context are protected spans (FR-004), honouring `case_sensitive`. | Verified |
| FR-062 | A finding whose `original` overlaps a glossary term is discarded before storage; glossary terms never count as mistakes. | Verified |
| FR-063 | General and professional proficiency are estimated separately. | Planned (not implemented) |
| FR-064 | Formality, style notes and examples of the active context are passed to the provider as constraints. | Verified (unit) |

## 7. Providers (details in `PROVIDER_ABSTRACTION.md`)

| ID | Requirement | Status |
|---|---|---|
| FR-070 | `host` is the default provider; the core holds no credential and makes no connection. | Verified |
| FR-071 | `anthropic` reads the key from `ANTHROPIC_API_KEY`, else the macOS Keychain generic password with service `english-buddy`, account `anthropic`. Never from the profile or a project file. The aliases `haiku`, `sonnet` and `opus` are mapped to `claude-haiku-5-5`, `claude-sonnet-5-5` and `claude-opus-5-5`; other model ids are sent as written. | Verified (unit) |
| FR-072 | `openai_compatible` calls a configured HTTPS base URL, or plain HTTP only on loopback (e.g. Ollama). Loopback counts as offline. | Verified (local test server only) |
| FR-073 | `mock` is deterministic and offline: it echoes the text block, or replays scripted replies. Core tests script replies directly. | Verified |
| FR-074 | A provider failure yields `original_kept` (or `provider_error` for non-submit methods), never a partial rewrite. | Verified |
| FR-075 | `capabilities` returns, per language and provider, the expected translation, correction and explanation quality (high, medium, low, experimental, unsupported), whether local variant rules exist, whether it works offline, and a note saying whether the row is benchmarked (only host + English is, by `tests/bench/`). | Verified |
| FR-076 | Every outcome carries `ProviderInfo` (kind, model, destination, remote) and the band shows the destination when `remote` is true. | Verified |

## 8. Data and privacy

| ID | Requirement | Status |
|---|---|---|
| FR-080 | Data lives in the resolved data directory (`RPC.md`), directory 0700, files 0600, enforced when storage is opened; looser modes are tightened. Refusing a symlinked data directory or database is Planned. | Verified |
| FR-081 | Records older than `privacy.retention_days` (default 90) are purged after each recorded transformation. | Verified (unit) |
| FR-082 | `store_text` false stops storing prompt text: stored outcomes keep no original, submitted or proposed text, diff or finding fragments, and concepts keep no examples; only decisions, categories, concepts, explanations and counts remain. | Verified |
| FR-083 | `data.export` returns everything stored as one JSON document (or, with `to_file`, writes it 0600 to `<data dir>/export-<timestamp>.json`); `ebuddy export` prints it, or writes it to `--out <path>` with mode 0600, never overwriting an existing file. | Verified (`--out` 0600, a second export to the same path refused) |
| FR-084 | `data.delete` with the confirmation string `delete-all-local-data` removes the database (with WAL, SHM and journal files), the profile and `export-<digits>.json` files, then the data directory, which ends empty unless it holds files English Buddy did not create. Clearing the mod's own state (`$.state`/`$.store`) is Planned. | Verified |
| FR-085 | There is no telemetry, analytics, crash upload or update check, and no setting to enable one. | Verified |
| FR-086 | Logs and stderr never contain prompt text, findings text or credentials; they contain event class, decision kind, timings and error codes only. | Verified |

## 9. Platform and CLI

| ID | Requirement | Status |
|---|---|---|
| FR-090 | `ebuddy transform` reads text from its argument or stdin and prints the rendered outcome with the diff, or only the submit text with `--quiet`, for a clipboard workflow on hosts without interception. It needs a provider other than `host`. | Verified (mock: rendered outcome and `--quiet`) |
| FR-091 | `ebuddy rpc` implements `shared/contracts/RPC.md` v1. | Verified |
| FR-092 | `ebuddy doctor` reports the data directory, permissions, provider reachability (only for the configured provider), and whether Claude Code managed settings disable mods (`allowManagedModsOnly`, `disableAllHooks`, `disableSideloadFlags`). | Planned (no `doctor` command) |
| FR-093 | `/buddy capabilities` and `ebuddy capabilities` report platform limits from `PLATFORM_INTEGRATIONS.md` honestly. | Planned (`capabilities` has no platform rows yet) |

## 10. Commands

| ID | Requirement | Status |
|---|---|---|
| FR-100 | The mod registers `/buddy` with subcommands `status`, `diff`, `mode [auto|review|off|default] [--project]`, `progress`, `explain`, `challenge`, `answer [#id] <text>`, `set <key> <value>`, `context <id>|none`, `capabilities`, `export`, `delete --confirm` and `help` (`UX_REQUIREMENTS.md`). `/buddy` commands are never transformed, and the model reads only `/buddy <subcommand>`, never the text after it (`session.append`). | Verified for `status`, `diff`, `mode`, `delete`, `challenge`, `answer`, `capabilities` (interactive or mod tests); the rest through their CLI equivalents |
