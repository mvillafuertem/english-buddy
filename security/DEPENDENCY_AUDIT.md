# Dependency audit

Date: 2026-12-14. Lockfile: `Cargo.lock`, with 139 packages in all and 71 crates in the runtime graph of `ebuddy`. Machine-readable inventory: `security/SBOM/ebuddy.cdx.json` (CycloneDX 1.3, 112 components). Regenerate it with `tests/security/run.sh`.

## Direct dependencies

| Crate | Version | Used by | Why | Native code |
|---|---|---|---|---|
| serde, serde_json | 1.0.230, 1.0.157 | all | data model, RPC, storage | no |
| thiserror | 2.0.21 | all | error types | no |
| rusqlite (`bundled`) | 0.44.0 (libsqlite3-sys 0.41.0) | eb-storage | local store | SQLite. Cargo builds use the bundled 3.55.0; Nix links nixpkgs SQLite 3.54.0 |
| ureq (rustls, json) | 3.6.0 | eb-providers | HTTPS to the `anthropic` and `openai_compatible` providers only | via rustls → aws-lc |
| rustls (via ureq) | 0.23.49 | eb-providers | TLS; aws-lc-rs 1.20.0 gives post-quantum key exchange | aws-lc-sys 0.48.0. Nix links nixpkgs aws-lc 5.14.0 |
| clap (`derive`, `env`) | 4.6.10 | ebuddy | CLI parsing | no |
| tempfile (dev only) | 3.27.0 | tests | throwaway directories | no |

Not used anywhere: async runtimes, logging frameworks, telemetry or analytics SDKs, and HTTP servers. The only network-capable crate is `ureq`, and only `crates/eb-providers/src/{http,anthropic,openai}.rs` uses it. `tests/security/run.sh` checks this statically.

## Licences

`cargo deny check licenses` passes against the allowlist in `deny.toml`. The licences found in the runtime graph are:
- MIT, Apache-2.0 and their dual forms (most crates);
- ISC (also in combinations with other permissive licences, in the aws-lc and ring crates);
- BSD-3-Clause, Zlib, Unicode-3.0 and CDLA-Permissive-2.0 (webpki-roots data).

All are permissive and compatible with this project's `MIT OR Apache-2.0`.

## Advisories

| ID | Crate | Severity | Status |
|---|---|---|---|
| RUSTSEC-2026-0459 / CVE-2026-119375 | libsqlite3-sys 0.35.0 (bundled SQLite 3.50.2) | medium (CVSS 6.8, local) | **Fixed** in 2686f38 by upgrading to rusqlite 0.44 / libsqlite3-sys 0.41 (bundled SQLite 3.55.0). Nix builds link nixpkgs SQLite 3.54.0, the first fixed release. |

After the fix, `cargo audit`, `cargo deny check advisories` and `osv-scanner` report no known vulnerabilities (see SECURITY_TEST_RESULTS.md). cargo-deny warns about duplicate crate versions (`bans.multiple-versions = "warn"`), which are not vulnerabilities.

## Provenance

- Every package comes from crates.io. `deny.toml` refuses unknown registries and git sources.
- `Cargo.lock` pins checksums, and Nix verifies them again when it vendors the crates (`importCargoLock`).
- The toolchain and the system libraries (aws-lc, SQLite) are pinned by `flake.lock`.

## Limits of this audit

- Scanners only match known advisories. They say nothing about unknown flaws or malicious code that has not been reported.
- No manual review was done of the transitive crates' source.
- The C libraries are trusted as packaged by crates.io or nixpkgs.
