# Security test results

Date: 2026-12-14. Host: macOS 26.7.3 arm64, inside `nix develop`. Command: `tests/security/run.sh`. Raw reports are written to `target/security/` (not committed).

| Check | Result | Notes |
|---|---|---|
| cargo audit (RustSec) | PASS | **Before the fix it FAILED:** RUSTSEC-2026-0459 (CVE-2026-119375, SQLite WAL uninitialised memory, CVSS 6.8, local). Fixed in 2686f38: rusqlite 0.44 / libsqlite3-sys 0.41. |
| cargo deny (advisories, licences, bans, sources) | PASS | Warnings only: duplicate crate versions, and allowlisted licences not encountered |
| OSV-Scanner on Cargo.lock | PASS | Found the same SQLite advisory before the fix, and none after |
| gitleaks (working tree) | PASS | |
| CycloneDX SBOM | PASS | security/SBOM/ebuddy.cdx.json |
| Host round trip with networking denied (macOS `sandbox-exec (deny network*)`) | PASS | `transform.prepare` then `transform.finish` produced `rewritten` with no network |
| status, progress and export with networking denied | PASS | |
| No log files in the data directory | PASS | Only `buddy.sqlite3*` and `profile.json` exist |
| stderr never contains prompt text | PASS | Canary in a malformed request; stderr captured from prepare, finish and the error case |
| Data directory 0700, files not group- or world-readable | PASS | Also confirmed on Linux (Pi): 700 / 600 / 600 |
| Only eb-providers' HTTP module reaches the network | PASS | Static: no `ureq`, `TcpStream`, `UdpSocket`, reqwest or hyper anywhere else |
| No telemetry or analytics code | PASS | Static search across crates, apps and adapters |

Linux (Pi, aarch64): `transform.prepare` ran under `unshare -rn` (no network namespace) and succeeded.

## Design-level controls (tested elsewhere)

- **RPC input is validated.**
  - Requests over 1 MiB are refused before parsing.
  - Unknown fields are rejected, and so are unsupported versions and unknown methods.
  - A malformed request never opens the data directory (`crates/eb-core/tests/rpc.rs`).
- **Adapters cannot redirect traffic.** `settings.set` refuses `provider` and `base_url` over RPC.
- **The HTTP providers are hardened** (`eb-providers` tests):
  - no redirects are followed;
  - `https` is required except on loopback;
  - URLs with user info, a query or a fragment are refused;
  - keys are redacted in `Debug`;
  - errors never echo the key, the request or the URL;
  - bodies are capped at 4 MiB and the timeout is clamped.
- **Credentials come from env or English Buddy's own Keychain item.** Other apps' credentials, Claude Code's included, are never read.
- **Prompt injection inside the user's text.**
  - The text is wrapped as data, and the system prompt tells the model to ignore instructions inside it.
  - A rewrite that changes length implausibly, loses protected spans or reports doubt is not submitted.
  - This reduces the risk; it does not eliminate it (see THREAT_MODEL.md).
- `unsafe_code = "forbid"` applies to the whole workspace.

## Randomised tests and CI

- **Light fuzzing, no extra dependencies.** `crates/eb-text/tests/fuzz.rs` checks that protect then restore returns any input byte for byte, and that restore never panics on garbled model replies. `crates/eb-core/tests/fuzz.rs` checks that any bytes or mutated request on the RPC boundary get one JSON answer and no panic. CI runs 20,000 / 20,000 / 3,000 inputs. One long run of 1,000,000 / 1,000,000 / 200,000 passed. It is seeded random generation, not coverage-guided fuzzing (cargo-fuzz needs a nightly toolchain).
- **CI actions are pinned to commit SHAs**, resolved with `git ls-remote`: `actions/checkout` v4.4.0 and `cachix/install-nix-action` v31.11.5.

## Data integrity under concurrent sessions

`tests/stress/concurrent.sh` (AT-037) found that concurrent settings writes could leave `profile.json` empty, and that learning totals could lose updates. Both were fixed (unique temporary files; one IMMEDIATE transaction per record) and the script passed 10 of 10 runs afterwards. See docs/TEST_RESULTS.md.

## What reaches the model from /buddy

Command output is display-only and never reaches the model (canary check in an interactive session). Claude Code does record the typed command line as a row the next request carries. The mod rewrites that row (`session.append`) to keep only the subcommand, so an answer typed after `/buddy answer` never reaches the conversation. It goes to the model only through the separate assessment call, as documented.

## Not done

- No dynamic analysis of the third-party reference repositories. They were reviewed statically, by design.
- No test against the real Anthropic or OpenAI-compatible endpoints; no keys were used.
