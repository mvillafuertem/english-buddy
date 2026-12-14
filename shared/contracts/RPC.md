# English Buddy RPC contract, version 1

Host adapters such as the Claude Code mod call the Rust core through **one process per request**:

```
ebuddy rpc            # reads one JSON request on stdin, writes one JSON response on stdout
```

Why one shot and not a daemon:
- The Claude Code mod API runs host commands through `$.process.run(argv, { stdin })`, which is a one-shot call.
- A daemon would add a listening socket, a lifecycle and an attack surface, for no gain at prompt rates.

## Envelope

Request (at most 1 MiB; unknown fields are rejected):

```json
{ "v": 1, "id": "any string ≤ 64 chars", "method": "transform.prepare", "params": { } }
```

Success response:

```json
{ "v": 1, "id": "…", "result": { } }
```

Error response:

```json
{ "v": 1, "id": "…", "error": { "code": "invalid_params", "message": "…" } }
```

Error codes: `parse_error`, `invalid_request`, `unsupported_version`, `unknown_method`, `invalid_params`, `provider_error`, `storage_error`, `internal`.

The exit status is 0 whenever a JSON response was written, even an error response. A non-zero exit means the response is missing or corrupt, and the adapter must fail open: it submits the original prompt. Nothing is ever written to stdout except the response. Diagnostics go to stderr and never contain prompt text.

## Data location

The data directory is resolved in this order:
1. `EB_DATA_DIR`
2. `$XDG_DATA_HOME/english-buddy`
3. `~/Library/Application Support/english-buddy` on macOS
4. `~/.local/share/english-buddy`

Directories are created with mode 0700 and files with 0600. The directory holds `profile.json` and `buddy.sqlite3`.

## Methods

Display methods (`status`, `last`, `progress.get`, `explain.recent`, `capabilities`, `mode.set`, `challenge.*`) accept `"format": "text"`. With it they also return `{ "text": string }`, rendered by the core, so the CLI and every adapter show the same wording and the same disclosure of where text goes.

### Transformation (host-delegated provider: two phases)

Used when `profile.provider.kind = "host"`: the core never holds credentials, and the adapter runs the model call.

**`transform.prepare`**
- `params`: `{ "text": string, "origin": "user" | "sdk" }`. Prompts with origin `sdk` (`claude -p`, SDK hosts) are skipped unless `scripted_prompts` is on in the profile.
- `result`: one of
  - `{ "action": "skip", "outcome": TransformOutcome }`. The decision is `skipped`: no model call is made, and the adapter submits `outcome.submit`.
  - `{ "action": "complete", "request": ModelRequest, "pending": Pending }`. Only with the `host` provider: the adapter runs `request` and calls `transform.finish`.
  - `{ "action": "done", "outcome": TransformOutcome }`. With a provider the core runs itself (`anthropic`, `openai_compatible`, `mock`), the core has already done the whole transformation. The adapter submits `outcome.submit`, and the disclosure names the provider that really ran.
- `ModelRequest = { "system": string, "prompt": string, "max_tokens": u32, "model": string, "timeout_ms": u64 }`
- `Pending` is an opaque JSON object that the adapter passes back unchanged.

**`transform.finish`**
- `params`: `{ "pending": Pending, "completion": { "ok": true, "text": string } | { "ok": false, "reason": string } }`
- `result`: `TransformOutcome` (see `eb-domain`). The adapter submits `outcome.submit`. The decision is `original_kept` whenever the completion failed, the output was unparsable, a protected span was lost, or the model reported uncertainty.

**`transform.run`**
- `params`: `{ "text": string }`
- `result`: `TransformOutcome`.
- Single-phase transformation with a provider the core runs itself (`anthropic`, `openai_compatible`, `mock`). Returns `invalid_params` when the provider is `host`.

### Live assistance

**`suggest.dictionary`**
- `params`: `{}`
- `result`: `{ "language": tag, "entries": [{ "from": string, "to": string, "note": string }] }`
- The user's personal corrections plus local variant rules for the active writing target. The adapter keeps the result in memory and answers typeahead without spawning a process per key.

### Learning

**`progress.get`**
- `params`: `{ "language"?: tag }`
- `result`: `{ "languages": [LanguageProgress] }`. Each language is reported separately; none is merged.

**`explain.recent`**
- `params`: `{ "limit"?: u32 }`
- `result`: `{ "items": [Finding & { "count": u32, "language": tag }] }`. Recurring findings come first, and explanations are in the explanation language.

**`challenge.prepare`**
- `params`: `{ "language"?: tag, "kind"?: ExerciseKind, "topic"?: string }`
- `result`: `{ "action": "complete", "request": ModelRequest, "pending": Pending }`, or `{ "action": "ready", "exercise": Exercise }` (offline exercise built from the user's own history).

**`challenge.finish`**
- `params`: `{ "pending": Pending, "completion": … }`
- `result`: `{ "exercise": Exercise }`

**`challenge.assess.prepare`**
- `params`: `{ "exercise_id": i64, "answer": string }`
- `result`: as for `challenge.prepare`.

**`challenge.assess.finish`**
- `params`: `{ "pending": Pending, "completion": … }`
- `result`: `{ "assessment": Assessment }`

### Profile and data

**`status`**
- `result`: `{ "version": string, "mode": TransformMode, "provider": ProviderInfo, "languages": LanguageSettings, "active_context": string | null, "data_dir": string, "store_text": bool, "telemetry": false }`

**`profile.get`**
- `result`: `Profile`

**`settings.set`**
- `params`: `{ "key": string, "value": string }`
- `result`: `{ "text": string }`, a confirmation message.
- The keys are those of `ebuddy set` (`eb-core::settings::KEYS`). `provider` and `base_url` are refused over RPC: where text is sent can only be changed from the CLI, so an adapter can never redirect prompts or credentials (SEC-13).

**`mode.set`**
- `params`: `{ "mode": TransformMode }`
- `result`: `{ "mode": … }`

**`capabilities`**
- `params`: `{ "language"?: tag }`
- `result`: `{ "provider": ProviderInfo, "rows": [CapabilityRow] }`

**`data.export`**
- `params`: `{ "to_file"?: bool }`
- `result`: `{ "export": object }`. Everything stored, as JSON.
- With `to_file`, the core writes `<data dir>/export-<unix seconds>.json` (0600, never overwriting) and returns `{ "path", "text" }`. `data.delete` removes these files too.

**`data.delete`**
- `params`: `{ "confirm": "delete-all-local-data" }`
- `result`: `{ "deleted": true }`

**`last`**
- `params`: `{}`
- `result`: `{ "outcome": TransformOutcome | null }`. The most recent stored transformation, for `/buddy diff`.
