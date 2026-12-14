# Provider abstraction (`eb-providers`)

A provider turns a `ModelRequest` (system text, prompt, token cap, model, timeout) into the model's raw reply text. Everything else (masking, prompt building, parsing, safety checks, diffing) is in `eb-text` and `eb-core`, so every provider gets the same safeguards.

## 1. Kinds

| Kind | Who calls the model | Credential held by English Buddy | Network from `ebuddy` | Remote | Default model |
|---|---|---|---|---|---|
| `host` (default) | The host adapter (`$.model.complete` in Claude Code) | **none** | **none** | yes: the Claude Code session's model endpoint | `haiku` |
| `anthropic` | `ebuddy` (Messages API, `anthropic-version: 2023-06-01`) | user's key | `https://api.anthropic.com` or the configured HTTPS `base_url` | yes | `haiku` (mapped, see note) |
| `openai_compatible` | `ebuddy` (chat completions) | optional key | configured `base_url`; default `http://127.0.0.1:11434/v1` (Ollama) | no when the host is loopback; yes otherwise | user's choice |
| `mock` | `ebuddy`, in-process | none | none | no | `mock` |

Note: the domain default `provider.model = "haiku"` is a Claude Code alias. `$.model.complete` resolves it itself. For `anthropic`, `eb-providers` maps the aliases `haiku`, `sonnet` and `opus` to `claude-haiku-5-5`, `claude-sonnet-5-5` and `claude-opus-5-5` (`anthropic.rs::claude_code_aliases_map_to_api_ids`); any other model id is sent as written.

## 2. Interface

```rust
pub trait Provider: Send + Sync {
    fn info(&self) -> ProviderInfo;                                   // kind, model, destination, remote
    fn complete(&self, req: &ModelRequest) -> Result<String, ProviderError>;
}
```

- `build(settings, creds)` returns `Err(HostDelegated)` for `host`: the core then uses the two-phase RPC (`transform.prepare` / `transform.finish`). For any other kind, `transform.prepare` runs the provider inside the core and returns `{ action: "done", outcome }`.
- `info_for(settings)` is used for disclosure even when no call is made (AT-020).
- `ProviderError`: `HostDelegated`, `MissingCredential`, `Unavailable`, `Auth`, `RateLimited`, `Timeout`, `Http{status, excerpt}`, `InvalidResponse`. Messages never contain prompt text, headers or credentials; HTTP excerpts are at most 200 characters of the provider's own error body.

## 3. Requirements

| ID | Requirement | Status |
|---|---|---|
| PA-01 | `host` is the default and makes `ebuddy` network-free (NFR-021). | Verified (`tests/security/run.sh`, networking denied) |
| PA-02 | Base URLs: `https` anywhere, `http` only for loopback (`127.0.0.0/8`, `::1`, `localhost`); user info, query and fragment refused; errors never echo the URL. | Verified (`http.rs` URL policy tests) |
| PA-03 | Credentials: `anthropic` reads `ANTHROPIC_API_KEY`, else the macOS Keychain generic password with service `english-buddy`, account `anthropic`. `openai_compatible` reads `EB_OPENAI_API_KEY`, else service `english-buddy`, account `openai`. Never another application's credential (in particular not Claude Code's). Never from the profile. | Verified (unit: resolution order); source scan Planned |
| PA-04 | Keys are held in a `Secret` wrapper whose `Debug`/`Display` redact; they are never logged, exported or included in errors. | Verified (unit) |
| PA-05 | Timeouts: `provider.timeout_ms` (default 8,000 ms) is clamped to 100 ms–600 s by the HTTP providers; with `host` the mod passes it to `$.model.complete` as `timeoutMs`. There is no separate submit deadline. | Verified for HTTP providers (`slow_server_maps_to_timeout`); `host` Implemented, untested |
| PA-06 | Responses are capped at 4 MiB and parsed strictly; anything unparsable is `InvalidResponse` → `original_kept`. | Verified (`malformed_body_maps_to_invalid_response`, `provider_failure_and_garbage_fail_safe_at_029`) |
| PA-07 | No retries on the submit path (latency budget); one retry with jitter for Challenge generation on `RateLimited`/`Unavailable`. | No retries anywhere today; the Challenge retry is Planned |
| PA-08 | `mock` is deterministic: `echo` returns the delimited text unchanged with confidence 0.99; `scripted` replays canned replies from the JSON file named by `EB_MOCK_REPLIES`, then fails `Unavailable`. It never opens a socket. | Verified (`mock.rs` tests) |
| PA-09 | Every outcome carries `ProviderInfo`; the band shows the destination (AT-020). | Verified for the outcome and `status`; band Implemented, untested |
| PA-10 | The provider for an outcome is decided once per call from the profile; no fallback to another provider on failure (a silent fallback would change the destination without consent). Failure means `original_kept`. | Verified for prompt transformation (`rpc.rs::a_core_run_provider_transforms_inside_the_core_at_020`; e2e with `mock`): with a non-`host` provider `transform.prepare` runs the provider in the core and returns `{ action: "done", outcome }`. Challenge generation and assessment do the same (`rpc.rs::a_core_run_provider_also_runs_challenges_in_the_core`) |

## 4. The `host` provider in detail

```
ebuddy rpc transform.prepare  →  { action: "complete", request, pending }
mod: $.model.complete({ model, system, prompt, maxTokens, timeoutMs })
ebuddy rpc transform.finish   ←  { pending, completion: { ok, text } | { ok: false, reason } }
```

- The request is built entirely by the core; the mod passes it through unchanged and never edits `system` or `prompt`.
- `pending` is opaque to the mod. It contains the masked spans and detection; it is **not** signed in v1. A tampered `pending` can only affect this one outcome, which the mod itself submits, so integrity protection adds nothing against a local attacker who already controls the mod. Revisit if `pending` ever crosses a process or trust boundary other than mod ↔ binary.
- `$.model.complete` prepends Claude Code's own identity to the system prompt; the rewriting prompt works despite it (`tests/e2e/claude-code.sh`, `haiku`).
- Cost lands on the user's Claude Code account and is visible in `/cost`. The user guide says so; a cost note in `/buddy status` is Planned.
- Destination: whatever endpoint the Claude Code session uses. That is `api.anthropic.com` for a default setup, but Bedrock, Vertex or a corporate gateway when Claude Code is configured that way. `info_for` reports it as "the model endpoint of your Claude Code session (Anthropic API, or Bedrock, Vertex or a gateway if Claude Code is configured for one)" (`provider.rs::host_destination_is_the_claude_code_session`).

## 5. Capabilities by provider

| Capability | host | anthropic | openai_compatible (local) | mock |
|---|---|---|---|---|
| Correction and translation | yes | yes | model-dependent (degraded for small models) | echo or scripted only |
| Explanations in the explanation language | yes | yes | model-dependent | scripted |
| Challenge generation and assessment | yes | yes | model-dependent | scripted |
| Works offline | no | no | **yes** (loopback) | yes |
| Prompt text leaves the device | yes (to Claude Code's provider) | yes | no (loopback) | no |
| Credential held by English Buddy | no | yes | optional | no |
| Usable outside Claude Code (`ebuddy transform`) | **no** (needs a host) | yes | yes | yes |

`ebuddy transform` with provider `host` exits non-zero with: "the provider is `host` (Claude Code runs the model). For the CLI choose another: `ebuddy set provider anthropic`, `openai_compatible` (e.g. local Ollama) or `mock`". Over RPC, `transform.run` with `host` returns `invalid_params`.

## 6. Adding a provider

A new kind needs: a `ProviderKind` variant (domain change, reviewed), an entry in `NETWORK_ALLOWLIST.md`, `info_for` disclosure, a fake-server test (`testutil`) for success, auth failure, rate limit, timeout and malformed body, and a row in §5.
