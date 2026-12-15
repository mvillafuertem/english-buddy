# Data flow

What data exists, where it goes, where it rests, and for how long. Every flow here must also appear in `NETWORK_ALLOWLIST.md` if it crosses the network.

## 1. Data inventory

| ID | Data | Created by | Stored where | Retention | Contains user text? |
|---|---|---|---|---|---|
| D1 | Original prompt | User | `transforms` table (outcome JSON) if `store_text`; otherwise nowhere after the call | `retention_days` (90) | yes |
| D2 | Rewritten / proposed prompt | Provider + core | `transforms` if `store_text`; Claude Code transcript (submitted text only, owned by Claude Code) | 90 days here; Claude Code's own retention there | yes |
| D3 | Diff | `eb-text` | `transforms` if `store_text` | 90 days | yes |
| D4 | Findings | Provider / local rules | inside the outcome in `transforms` (fragments only if `store_text`; ≤ 500 characters each) | 90 days | fragments, if `store_text` |
| D5 | Concept stats, totals | `eb-learning` | `concepts`, `totals` | until deletion (aggregates) | last example and correction, if `store_text` |
| D6 | Exercises, attempts | Provider / offline | `exercises`, `attempts` | 90 days (attempts) | answers |
| D7 | Profile | User | `profile.json` | until deletion | glossary, notes, root paths of projects given a mode (`project_modes`) |
| D8 | Provider key | User | env var or Keychain item `english-buddy` (never written by us) | user-managed | no |
| D9 | Mod state | Mod | atoms for the band summary, its hidden flag and the current exercise id; the dictionary and the ghost-text flag in module memory | session | dictionary entries |
| D10 | Diagnostics | Binary, mod | stderr, Claude Code debug log | Claude Code's | **no** (classes, codes only) |
| D11 | Export | User request | `/buddy export`: `<data dir>/export-<timestamp>.json`, 0600; `ebuddy export`: stdout, or `--out <path>`, 0600, never overwriting an existing file | user-managed | yes |

## 2. Flow: submission in `auto` mode, provider `host`

```
User ─(D1)─► Claude Code ─► mod ─(D1, stdin)─► ebuddy #1 ─(masked D1 + instructions)─► mod
mod ─(masked D1 + instructions)─► $.model.complete ─► Claude Code's model endpoint (remote)
model reply ─► mod ─(reply, stdin)─► ebuddy #2 ─► data dir (D1–D5 per settings)
ebuddy #2 ─(outcome incl. D2, D3)─► mod ─(D2)─► Claude Code ─► main model turn (remote)
```

Off-device: the masked original plus instructions go to the session's model provider **twice** in effect: once for the rewrite, then the rewrite itself as the user's turn. Both go to the same provider and account Claude Code already uses.

## 3. Flow variants

| Variant | Difference from §2 |
|---|---|
| `review` mode | The original goes to the main turn at once; the rewrite request runs in the background; D2 is stored as `proposed`, never submitted |
| `off` mode | One local `transform.prepare` call returns `skip`; no provider call, nothing stored; D1 goes to Claude Code only |
| `anthropic` | `ebuddy` sends the request itself to the Anthropic API with the user's key (D8), inside `transform.prepare` (mod) or `transform.run` (CLI) |
| `openai_compatible` on loopback | The request stays on the device (e.g. Ollama); only the main Claude turn leaves |
| `openai_compatible` remote | The request goes to the configured host |
| `mock` | No provider traffic at all |
| Skipped prompts (empty, code only, too long, mode off, `sdk` origin with `scripted_prompts` off) | No provider call and nothing stored |
| Uncertain or mixed detection | Provider called; nothing recorded to learning (D5 untouched) |
| `ebuddy transform` (clipboard) | stdin → provider → stdout; same storage rules; never `host` |

## 4. Flow: live assistance

`suggest.dictionary` reads D5 locally (single-word corrections) plus built-in variant rules and returns entries to the mod, which keeps them in memory (D9) from session start and after `/buddy set`. Typeahead uses only that cache: no process, no network per keystroke.

## 5. Flow: Challenge

`challenge.prepare` → exercise built offline from D5, or a provider request (in the mod, through `$.model.complete`). The user's answer goes to the provider for assessment unless the exercise is offline. Nothing enters the Claude Code conversation.

## 6. Flow: export and deletion

- `data.export` reads D1–D7 and returns one JSON document; with `to_file` (used by `/buddy export`) the core writes it 0600 into the data directory (D11). Keys (D8) are never exported.
- `data.delete` removes `buddy.sqlite3` (+ `-wal`, `-shm`, `-journal`), `profile.json` and `export-<digits>.json` files, then the data directory, which ends empty unless it holds files English Buddy did not create. Exports written elsewhere with `--out` are the user's. Clearing D9 is Planned (it ends with the session anyway). D2 already in Claude Code transcripts is outside English Buddy's control.

## 7. What never flows

- Nothing to any English Buddy server (none exists).
- No telemetry, analytics, crash reports or update checks.
- No prompt text in logs (D10).
- No credentials outside the auth header of the configured provider.
- No data from one learning language into another's statistics.
