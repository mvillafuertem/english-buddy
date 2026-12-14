# Architecture

A Rust core with one-shot RPC, and thin host adapters. The first adapter is a Claude Code mod (ADR-0001).

## 1. Components

```
adapters/claude-code  (TypeScript mod, runs inside Claude Code; no npm deps)
        │  $.process.run([<store path>/bin/ebuddy, "rpc"], { stdin })   one process per request
        ▼
apps/ebuddy           (binary: CLI subcommands + `rpc`)
        │
crates/eb-core        orchestration: decision table, RPC dispatch, settings, rendering, gating of learning
   ├── eb-text        protect (mask/restore), detect (language), diff (word level), variants (local rules)
   ├── eb-providers   host (delegated) | anthropic | openai_compatible | mock; prompts and reply parsing;
   │                  URL policy; credentials; capability data
   ├── eb-learning    concepts, Leitner, estimates, recommendations, offline exercises (pure)
   └── eb-storage     SQLite + profile.json in the data dir; migrations; retention; export/delete
crates/eb-domain      shared types (no I/O); also the RPC schema
```

| Crate | Owns | Must not |
|---|---|---|
| `eb-domain` | `Profile`, `LanguageTag`, `Finding`, `Detection`, `TransformOutcome`, learning types | perform I/O |
| `eb-text` | masking, detection, diffing, variant tables | call providers or storage |
| `eb-providers` | the `Provider` trait, HTTP clients, `info_for`, credential lookup, provider prompts and strict reply parsing, capability data | decide outcomes |
| `eb-learning` | scheduling and estimates | read the clock or storage |
| `eb-storage` | persistence, file modes, purge | interpret findings |
| `eb-core` | the transformation pipeline and RPC methods | talk to the network directly |
| `apps/ebuddy` | argv parsing, stdin/stdout, exit codes | contain domain logic |
| `adapters/claude-code` | host events, UI, `$.model.complete` for `host` | contain domain logic or persist prompt text itself |

Dependency rule: arrows point down only; `eb-domain` depends on nothing internal. Only `eb-providers` links a network client (`ureq` with rustls).

## 2. Transformation pipeline (`eb-core`)

```
text ─► skip rules ─► mask (eb-text) ─► detect ─► build ModelRequest ─► [provider] ─► parse reply
                                                                                         │
     ◄── TransformOutcome ◄── record (eb-storage) ◄── learn (eb-learning) ◄── diff ◄── checks + restore
```

Checks (FR-004, FR-005): the reply parses (an answer instead of a rewrite does not), `intent_preserved` is true, confidence ≥ `min_confidence`, every placeholder is restored exactly once, and a same-language rewrite stays within the length ratio. Any failure → `original_kept`. Uncertain or mixed detection (FR-054) only stops learning from being recorded.

## 3. `prompt.submit` with the `host` provider (two phases)

```
 User presses Enter
        │
        ▼
┌───────────────────────── Claude Code process ──────────────────────────┐
│  mod: on('prompt.submit', ($, e, next) => …)                            │
│   1. skip? (e.command, isMeta, origin, empty) ── yes ──► next(e)        │
│   2. $.process.run([EBUDDY,"rpc"], stdin=transform.prepare{text,origin})│
└──────────────┬──────────────────────────────────────────────────────────┘
               │ stdin JSON                     ▲ stdout JSON
               ▼                                │
        ┌─────────────── ebuddy rpc (process #1) ──────────────┐
        │ load profile · skip rules (mode off, sdk, …) · mask · │
        │ detect · build                                        │
        │ ModelRequest · return {action:"complete", request,    │
        │ pending}  or  {action:"skip", outcome}                │
        └───────────────────────────────────────────────────────┘
               │
┌──────────────▼──────────────────────────────────────────────────────────┐
│  mod 3. r = await $.model.complete(request)  (timeoutMs from request)    │
│         (session's own API client → Claude Code's model endpoint)        │
│  mod 4. $.process.run([EBUDDY,"rpc"], transform.finish{pending, r})      │
└──────────────┬──────────────────────────────────────────────────────────┘
               ▼                                ▲
        ┌─────────────── ebuddy rpc (process #2) ──────────────┐
        │ parse · checks · restore spans · diff · learn ·       │
        │ store (0600) · return TransformOutcome                │
        └───────────────────────────────────────────────────────┘
               │
┌──────────────▼──────────────────────────────────────────────────────────┐
│  mod 5. update band; next({ ...e, text: outcome.submit }) if rewritten   │
│      → settings UserPromptSubmit hooks (see rewritten text) → model     │
│  any error/timeout at 2–4  ──►  next(e) with the original (debug log)    │
└─────────────────────────────────────────────────────────────────────────┘
```

With `anthropic`, `openai_compatible` or `mock`, step 2 does the whole transformation: `transform.prepare` runs the provider inside `ebuddy` and returns `{action:"done", outcome}`, so steps 3–4 do not happen and the outcome names the provider that really ran. The CLI (`ebuddy transform`) and `transform.run` use the same single-phase path.

Review mode: after step 2 the mod calls `next(e)` at once with the original, then runs steps 3–4 in the background; the core returns `original_kept` (reason "review mode") with the rewrite stored as `proposed`, and the band updates.

Off mode: the mod runs only step 2, a local call of about 15 ms; `transform.prepare` returns `skip`, no model is called and nothing is stored.

## 4. Trust boundaries

```
 ┌──────────── TB1: user's machine, user's UID ─────────────────────────────────────┐
 │                                                                                   │
 │  ┌─ TB2: Claude Code process ─┐  stdin/stdout  ┌─ TB3: ebuddy process ─┐         │
 │  │  mod (JS, $ API only)      │◄──────────────►│  core                  │         │
 │  └──────────┬─────────────────┘   (argv fixed) └──────┬─────────┬───────┘         │
 │             │                                         │         │                 │
 │             │                              ┌──────────▼───┐  ┌──▼──────────────┐  │
 │             │                              │ data dir     │  │ Keychain item   │  │
 │             │                              │ 0700/0600    │  │ english-buddy   │  │
 │             │                              └──────────────┘  └─────────────────┘  │
 │             │                                         │ loopback (Ollama)         │
 └─────────────┼─────────────────────────────────────────┼───────────────────────────┘
               │ TB4: network                            │ TB4: network
               ▼                                         ▼
   Claude Code's model endpoint                 api.anthropic.com / configured
   (host provider)                              openai_compatible base_url
```

| Boundary | What crosses | Controls |
|---|---|---|
| TB2 ↔ TB3 | prompt text, outcome, `pending` | absolute store path, argv without shell, 1 MiB cap, strict JSON, `pending` re-validated, fail open |
| TB3 → data dir | outcomes, learning state, profile | 0700/0600, retention, `store_text`, export/delete |
| TB3 → Keychain | key read (only for `anthropic`/`openai_compatible`) | own item only; never logged |
| TB2/TB3 → TB4 | masked prompt text, instructions | disclosed destination; HTTPS or loopback only; no telemetry |
| Provider reply → TB3 | untrusted model output | strict parse, safety checks, spans restored locally, never executed |

Details: `security/THREAT_MODEL.md`, `security/DATA_FLOW.md`, `security/NETWORK_ALLOWLIST.md`.

## 5. Why one process per request

`$.process.run` is one-shot, and prompt rates are human rates. A daemon would add a socket, a lifecycle and an attack surface. The cost is spawn latency (NFR-002), measured, not assumed; SQLite opens are cheap at this scale.

## 6. Storage layout

`<data dir>/profile.json`, `<data dir>/buddy.sqlite3` (WAL, `secure_delete` on), and `export-<timestamp>.json` files written by `/buddy export`. Tables (owned by `eb-storage`): `transforms` (each outcome as JSON, text stripped when `store_text` is off), `concepts`, `totals`, `exercises`, `attempts`. The schema version is `PRAGMA user_version` (1).

## 7. Build and packaging

`nix build .#ebuddy` builds the binary and runs the Rust tests in the build sandbox. It links the system aws-lc 5.14.0 (for rustls) and SQLite 3.54.0 from nixpkgs, pinned by `flake.lock`; plain cargo builds bundle SQLite 3.55.0 instead. `nix build .#claude-code-mod` copies `adapters/claude-code`, drops `node_modules` and `tests`, and substitutes the `ebuddy` store path into `hooks/binary.ts` (the build fails if the placeholder is missing). The mod is then loaded with `claude --plugin-dir <result>` or `CLAUDE_CODE_PLUGIN_DIRS`. Store paths are per system, so the mod must be built on the machine (or system) that runs Claude Code.
