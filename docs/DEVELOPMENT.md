# Development

Everything comes from the Nix flake. Do not install Rust, Node or scanners on the host; `nix develop` provides them (`cargo`, `rustc`, `clippy`, `rustfmt`, `rust-analyzer`, `cargo-audit`, `cargo-deny`, `cargo-cyclonedx`, `nodejs_24`, `typescript`, `sqlite`, `osv-scanner`, `gitleaks`, `nixfmt`).

## 1. Hosts

The repository may live on a Linux host; Claude Code runs on the developer Mac (`docs/ENVIRONMENT.md`).
- Rust work and crate tests run on either (tested on aarch64-darwin and aarch64-linux).
- Mod tests and e2e tests need Claude Code, so they run on the Mac. To test the Nix package of the mod, build it **on the Mac** (the baked store path must exist there).

## 2. Everyday commands

```sh
nix develop                          # enter the dev shell (flakes enabled)
cargo test --workspace               # crate tests and eb-core's pipeline and RPC tests; offline
cargo test -p eb-text                # one crate
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
nix flake check                      # build + tests in the sandbox, clippy -D warnings, rustfmt
nix build .#ebuddy .#claude-code-mod # release binary (./result/bin/ebuddy) and the mod with the ebuddy store path baked in
```

Tests never need network. Core tests script the model's replies; HTTP providers are tested against an in-process local server (`eb-providers::testutil`); the `mock` provider can replay replies from the JSON file named by `EB_MOCK_REPLIES`.

The Nix package links the system aws-lc 5.14.0 and SQLite 3.54.0 from nixpkgs; `cargo` builds bundle SQLite 3.55.0 (`security/DEPENDENCY_AUDIT.md`).

## 3. Isolating data

Always point the binary at a throwaway data directory when experimenting:

```sh
export EB_DATA_DIR="$(mktemp -d)"
echo '{"v":1,"id":"1","method":"status","params":{}}' | ./result/bin/ebuddy rpc
ebuddy set keys                      # lists every setting `ebuddy set` and `/buddy set` accept
```

Never use your real data directory for tests; the Rust tests use temporary directories, and the e2e and security scripts set `EB_DATA_DIR` to a throwaway one.

## 4. Mod tests and end-to-end runs

Mod tests (core and model stubbed beneath the plugin, no tokens spent), from the repository root:

```sh
claude plugin test adapters/claude-code
```

Type-check and validate the mod (this runs `tsc` and reports TypeScript errors):

```sh
claude plugin validate adapters/claude-code
```

End to end against a real Claude Code (signed in; spends a few tokens with `haiku`):

```sh
cargo build -p ebuddy
tests/e2e/claude-code.sh                         # source mod + target/debug/ebuddy (found on PATH)
MOD_DIR=$(nix build .#claude-code-mod --print-out-paths) \
  tests/e2e/claude-code.sh $(nix build .#ebuddy --print-out-paths)/bin/ebuddy   # the Nix packages
```

- The script uses a throwaway `EB_DATA_DIR` and working directory and loads the mod with `--plugin-dir` for its runs only; your Claude Code settings are not modified. `KEEP=1` keeps the work directory.
- `claude -p` prompts have origin `sdk`, which the core skips unless `scripted_prompts` is on; the script runs `ebuddy set scripted_prompts on` in its own data directory.
- It reads the session transcripts under `~/.claude/projects` (read only) and prints one PASS/FAIL line per check (17 checks: rewrite, learner corrections, a live challenge and answer, modes off and review, a core-run provider, slash commands).
- A blocked or dropped prompt in `-p` exits 0 with `is_error: false`; check `num_turns` and `result`.

Do not test the mod in your everyday interactive Claude Code sessions. Interactive checks (band, typeahead) follow the owner's checklist in a dedicated session, never by automating someone's live terminal.

## 5. Security checks

```sh
nix develop -c bash -c 'cargo build -p ebuddy && tests/security/run.sh'
```

It runs cargo audit, cargo deny, osv-scanner and gitleaks, regenerates the SBOM (`security/SBOM/ebuddy.cdx.json`), runs the binary with networking denied, checks that no prompt text reaches stderr or log files and that the data directory is private, and statically checks that only `eb-providers` reaches the network and that there is no telemetry code. Raw reports go to `target/security/`. CI runs the same script.

## 6. Conventions

- Docs and comments in UK English.
- Tests: `// g i v e n`, `// w h e n`, `// t h e n` in every test.
- Domain types only in `eb-domain`; the RPC contract changes only together with `shared/contracts/RPC.md` and a version bump when incompatible.
- No `unsafe` (forbidden at workspace level).
- No new dependency without a line in `security/DEPENDENCY_AUDIT.md` and a clean `cargo deny check`.
- Never print prompt text in logs or test failure messages; use lengths or hashes.
- The interface text is English-only for now; keep new product text in en-GB.

## 7. Troubleshooting

| Symptom | Check |
|---|---|
| Mod does nothing | `claude --debug-file` log for `plugin.register … admitted`; managed policy flags (`allowManagedModsOnly`, `disableAllHooks`, `disableSideloadFlags`); an `ebuddy doctor` command is Planned |
| Original prompt always sent | the toast or `english-buddy:` lines in the debug log; `ebuddy status`; `EB_DATA_DIR` permissions; `ebuddy rpc` run by hand with the same JSON |
| `claude -p` prompts never rewritten | `scripted_prompts` is off by default (`ebuddy set scripted_prompts on`) |
| Slow first prompt | first exec of a new store path; endpoint security software on managed Macs can delay it |
| `nix flake check` fails only on fmt | `cargo fmt --all` |

## 8. Releasing

Versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html); while the version is 0.x, a change that breaks existing behaviour raises the minor number. Every user-visible change adds an entry under `## [Unreleased]` in `CHANGELOG.md` ([Keep a Changelog](https://keepachangelog.com/en/1.1.0/): Added, Changed, Deprecated, Removed, Fixed, Security).

To release, from a clean `main` inside `nix develop`:

```sh
scripts/release.sh 0.3.0                   # version in Cargo.toml, Cargo.lock and plugin.json; dates the CHANGELOG; commits and tags v0.3.0
git push github HEAD:main && git push github v0.3.0
```

Pushing the tag runs `.github/workflows/release.yml`: it checks that the tag matches the sources, runs `nix flake check`, and publishes the GitHub release titled "English Buddy 0.3.0" with that version's CHANGELOG section as its notes (`scripts/changelog-section.sh 0.3.0`). Nix users can pin a release with `github:mvillafuertem/english-buddy/v0.3.0`.
