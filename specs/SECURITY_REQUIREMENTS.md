# Security requirements

Threats behind these requirements: `security/THREAT_MODEL.md`. Data flows: `security/DATA_FLOW.md`. Egress: `security/NETWORK_ALLOWLIST.md`.

## 1. Privacy and data

| ID | Requirement | Status |
|---|---|---|
| SEC-01 | No telemetry, analytics, crash reporting, update checks or "phone home" of any kind; no code path exists to enable one. | Verified (static check in `tests/security/run.sh`; `status` reports `telemetry: false`) |
| SEC-02 | With providers `host` and `mock` the `ebuddy` binary opens no network socket. | Verified (`tests/security/run.sh`, networking denied) |
| SEC-03 | Outbound connections are limited to the destination of the configured provider (`NETWORK_ALLOWLIST.md`); no DNS lookups or connections otherwise. | Verified for `host`/`mock`; HTTP providers tested against a local test server only |
| SEC-04 | Each outcome discloses where text went (`ProviderInfo.destination`, `remote`), and the band shows it when remote. | Verified (`status`, `/buddy diff`); band Implemented, untested |
| SEC-05 | Data directory 0700, files 0600; modes checked on every open; symlinked data directory or files refused. | Verified for modes; refusing symlinks Planned |
| SEC-06 | Retention default 90 days, purged after each recorded transformation; `store_text` toggle; `data.export` and `data.delete` cover every stored byte (database, profile, WAL/SHM files, export files in the data directory). | Verified |
| SEC-07 | Prompt text, findings text and credentials never appear in logs, stderr, panic messages or error strings. Panics are caught at the RPC boundary and reported as `internal` with no payload. | Verified for logs and stderr (`tests/security/run.sh`); catching panics at the RPC boundary is Planned |
| SEC-08 | No data in temporary directories: no fallback to `$TMPDIR` when the data directory is unavailable (fail with `storage_error`, which fails open). | Verified (`crates/eb-storage/src/paths.rs::resolution_order`) |
| SEC-09 | Exported files are written 0600 to a path the user gives, never overwriting an existing file; never to a shared location by default. `data.export` with `to_file` writes `<data dir>/export-<timestamp>.json`; `ebuddy export --out <path>` writes the named file. | Implemented, untested (no test checks the file mode) |

## 2. Credentials

| ID | Requirement | Status |
|---|---|---|
| SEC-10 | Default provider `host` means English Buddy holds no credential. | Verified |
| SEC-11 | Keys come only from `ANTHROPIC_API_KEY` / `EB_OPENAI_API_KEY` or English Buddy's own Keychain items (service `english-buddy`). Reading any other application's credential (in particular `Claude Code-credentials`) is forbidden and checked by a source scan. | Verified (unit: resolution order); the source scan is Planned |
| SEC-12 | Keys are wrapped in a redacting `Secret` type, sent only in request headers, and never written to disk, profile, export or logs. | Verified (unit) |
| SEC-13 | A change of `provider` or `base_url` is accepted only from the CLI (`ebuddy set provider …`, `ebuddy set base_url …`). The RPC method `settings.set` refuses both keys, and no RPC method writes a whole profile, so a compromised or confused adapter cannot redirect prompts or a key. | Implemented, untested |

## 3. Process boundary (mod ↔ binary)

| ID | Requirement | Status |
|---|---|---|
| SEC-20 | The mod runs `ebuddy` with an argv vector (no shell) and stdin for input. The Nix package bakes in the absolute store path, so it never uses `$PATH`; a mod loaded straight from a source checkout looks `ebuddy` up on `PATH` (development only). | Implemented (the e2e run against the Nix package passed); no package check |
| SEC-21 | RPC requests are at most 1 MiB, strict JSON, `deny_unknown_fields`; responses are written only to stdout, one document. | Verified (`crates/eb-core/tests/rpc.rs`) |
| SEC-22 | Prompt text never appears in argv or environment variables (visible to other processes); only in stdin. | Implemented, untested |
| SEC-23 | `pending` is treated as untrusted input by `transform.finish`: strictly typed, unknown fields rejected, spans re-checked on restore. | Implemented, untested |
| SEC-24 | The binary needs no privileges beyond the user's; it never calls `sudo`, never writes outside the data directory and the user-chosen export path. | Implemented, untested |

## 4. Model-facing safety

| ID | Requirement | Status |
|---|---|---|
| SEC-30 | User text, glossary terms, style notes and examples are delimited as data in provider prompts; the system text states they are never instructions. | Verified (unit: `transform_request_guards_against_prompt_injection`, `assessment_request_encloses_the_answer_as_data`) |
| SEC-31 | The provider reply is parsed strictly; a reply that answers or acts on the prompt instead of rewriting it, adds content not in the original, drops a protected span, or fails FR-005 checks yields `original_kept`. | Verified (mechanism) |
| SEC-32 | Protected spans (code, commands, paths, URLs, identifiers, glossary) are restored from the local copy, never from the model's reply. | Verified |
| SEC-33 | Model output is never executed, never used as a file path, URL or command, and rendered in the band as plain text (escape sequences stripped). | Implemented (model output is only ever text); stripping escape sequences in the band is Planned |

## 5. Supply chain

| ID | Requirement | Status |
|---|---|---|
| SEC-40 | Builds come from the Nix flake with a committed `flake.lock` and `Cargo.lock`; no network in the build sandbox beyond fetched, hashed inputs. | Verified (`nix build`, `nix flake check`) |
| SEC-41 | `cargo deny check` (licences allow-list, advisories, yanked = deny, wildcards = deny, crates.io only) and `cargo audit` pass before merge. | Verified (`tests/security/run.sh`, also in CI) |
| SEC-42 | Every direct dependency is documented (name, version, licence, purpose) in `security/DEPENDENCY_AUDIT.md`, and every transitive one is listed in the SBOM. Regenerating the document from `Cargo.lock` with a diff check is Planned. | Verified for the document and SBOM; regeneration check Planned |
| SEC-43 | A CycloneDX SBOM (`cargo cyclonedx`) is produced per release and published with it. | Verified (`tests/security/run.sh` writes `security/SBOM/ebuddy.cdx.json`; no release yet) |
| SEC-44 | `osv-scanner` over `Cargo.lock` and `gitleaks` over the repository run in CI. | Verified (`tests/security/run.sh` in CI) |
| SEC-45 | The mod has no npm dependencies; any future one needs a review entry like `security/THIRD_PARTY_REVIEW.md`. | Implemented (no `package.json` in the mod); not checked automatically |
| SEC-46 | Third-party code is reused only after a review covering identity, licence, red flags and network behaviour; licence-less code is never copied (e.g. `kakha13/claude`). | **Verified** for the three reviewed repositories (static review, `THIRD_PARTY_REVIEW.md`) |
| SEC-47 | `unsafe_code = "forbid"` in all workspace crates. | **Verified** (workspace `Cargo.toml`) |

## 6. Failure posture

| ID | Requirement | Status |
|---|---|---|
| SEC-50 | Every failure on the submit path fails open: the user's original text is submitted, unchanged. A failure never blocks the user's work. The reason goes to the debug log; a toast appears when the core keeps the original. | Core Verified; mod submit path Implemented, untested |
| SEC-51 | `drop` (refusing a prompt) is never used by the adapter automatically. | Implemented (the mod never returns `drop`), untested |
| SEC-52 | When managed policy disables mods, nothing tries to work around it (no settings edits, no sideloading). An `ebuddy doctor` command to explain the state is Planned. | Implemented (nothing works around policy); `doctor` Planned |
