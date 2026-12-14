# Network allow-list

Every outbound destination English Buddy can cause, by provider kind. Anything not listed here is a defect (AT-027). There is no telemetry, update check or project server.

## 1. The `ebuddy` binary

| Provider kind | Destination | Port / scheme | Data sent | Credential | Notes |
|---|---|---|---|---|---|
| `host` (default) | **none** | — | — | — | The binary opens no socket and performs no DNS lookup. |
| `mock` | **none** | — | — | — | Reads only the local file named by `EB_MOCK_REPLIES`. |
| `anthropic` | `api.anthropic.com` (default), or the HTTPS `base_url` the user configured | 443/HTTPS | Masked prompt, instructions, glossary/style data; `/v1/messages` | `x-api-key` from `ANTHROPIC_API_KEY` or Keychain `english-buddy`/`anthropic` | `anthropic-version: 2023-06-01`; aliases `haiku`/`sonnet`/`opus` sent as `claude-haiku-5-5`/`claude-sonnet-5-5`/`claude-opus-5-5` |
| `openai_compatible`, loopback | `127.0.0.1:11434` (Ollama default), or any loopback `base_url` (`127.0.0.0/8`, `::1`, `localhost`) | HTTP allowed | same, `/chat/completions` | optional `Authorization: Bearer` from `EB_OPENAI_API_KEY` or Keychain `english-buddy`/`openai` | Counts as offline (`remote = false`) |
| `openai_compatible`, remote | the HTTPS `base_url` the user configured | 443/HTTPS (or explicit port) | same | optional bearer key | `remote = true`, shown in the band |

Rules enforced in `eb-providers::http`:
- `https` everywhere; plain `http` only for loopback hosts.
- No user info, query or fragment in `base_url`; errors never echo the URL.
- No redirects are followed (`max_redirects(0)`), so a redirect cannot carry the key elsewhere.
- User agent `english-buddy`; no other identifying headers.
- Response bodies are read up to 4 MiB; timeouts are `provider.timeout_ms` (default 8,000 ms) clamped to 100 ms–600 s.
- Loopback endpoints bypass any proxy. Remote endpoints use the HTTP client's default proxy handling, which may honour proxy environment variables (e.g. `HTTPS_PROXY`); in that case the proxy is an additional hop that sees the destination host (TLS is end to end). Not yet verified against `ureq` 3 defaults, and not stated in `/buddy status` (Planned).

## 2. The Claude Code mod

| Call | Destination | Notes |
|---|---|---|
| `$.model.complete` (provider `host`) | "The model endpoint of your Claude Code session (Anthropic API, or Bedrock, Vertex or a gateway if Claude Code is configured for one)", as `status` and the band say: `api.anthropic.com` in a default setup; Amazon Bedrock, Google Vertex AI or a corporate gateway (`ANTHROPIC_BASE_URL`) when Claude Code is configured that way | Made by Claude Code with its own client and credentials; counts in `/cost`. With another provider, prompt rewrites run in `ebuddy` instead (§1); `/buddy challenge` and `/buddy answer` still use this call whatever the provider |
| `$.process.run` | Local only (`ebuddy` by store path) | Not a network path |
| `$.http.*` | **never used** | No such call in `adapters/claude-code/hooks/`; an automated forbidden-code scan is Planned |

## 3. Development and build (not runtime)

| Tool | Destination | When |
|---|---|---|
| Nix | `cache.nixos.org`, `github.com` (nixpkgs input), `crates.io` / `static.crates.io` (vendored crates by hash) | `nix build`, `nix develop` |
| `cargo audit`, `cargo deny` | `github.com/RustSec/advisory-db` | security scan (`tests/security/run.sh`) |
| `osv-scanner` | `api.osv.dev` | security scan |
| e2e tests | Claude Code's model endpoint | `tests/e2e/claude-code.sh`, developer-initiated |
| CI | GitHub Actions runners, plus the Nix destinations above | `.github/workflows/ci.yml` |

These never run as part of the product.

## 4. Verification

- `tests/security/run.sh` runs a full host-delegated round trip, `progress.get` and `export` with networking denied by the kernel (macOS `sandbox-exec`, Linux `unshare -rn`), so `host` needs no network (AT-027); `mock` is in-process and has no network code. An `strace` run is not done.
- The same script checks statically that only `crates/eb-providers/src/{http,anthropic,openai,testutil}.rs` use a network client.
- The HTTP providers are tested only against an in-process local server, never against the real APIs.
- The mod never calls `$.http` (by inspection; the automated scan is Planned).
- Any change to this file requires owner approval (`docs/CONTRIBUTING.md`).
