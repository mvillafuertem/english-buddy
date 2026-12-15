# Contributing

## 1. Before you start

- Read `README.md`, `docs/ARCHITECTURE.md`, the ADRs in `docs/DECISIONS/`, and the spec for the area you are touching.
- Find the requirement (FR/NFR/SEC) and acceptance test (AT) your change serves in `docs/TRACEABILITY.md`. A change with no requirement needs one first (spec PR), or it is out of scope.
- Set up with `nix develop` (`docs/DEVELOPMENT.md`). Nothing else should be installed.

## 2. Change checklist

- [ ] Tests first where practical; every test uses `// g i v e n`, `// w h e n`, `// t h e n`.
- [ ] `cargo test --workspace`, `nix flake check` pass.
- [ ] Mod changes: `claude plugin test adapters/claude-code` passes on the Mac, `claude plugin validate adapters/claude-code` (which runs `tsc`) passes; run `tests/e2e/claude-code.sh` when the submit path changes.
- [ ] `tests/security/run.sh` passes (cargo deny, cargo audit, osv-scanner, gitleaks, no-network and privacy checks).
- [ ] No prompt text, findings text or credentials in logs, errors or test output.
- [ ] No new network destination, unless `security/NETWORK_ALLOWLIST.md` is updated in the same change and the owner approves.
- [ ] RPC changes update `shared/contracts/RPC.md`; incompatible ones bump `v`.
- [ ] Domain changes go in `eb-domain` only, with serde round-trip tests.
- [ ] `docs/TRACEABILITY.md`, `specs/ACCEPTANCE_CRITERIA.md` and `docs/TEST_RESULTS.md` updated when an AT starts passing.
- [ ] Docs in UK English.

## 3. Dependencies

A new crate (direct or a feature that pulls new transitive ones) needs:
1. A reason no existing dependency or the standard library suffices.
2. A licence on the `deny.toml` allow-list.
3. An entry in `security/DEPENDENCY_AUDIT.md` (purpose, licence, native code), and a regenerated SBOM (`tests/security/run.sh`).
4. No build scripts that download anything; no proc-macros from unknown authors without review.

The mod takes no npm dependencies.

## 4. Reusing third-party code

Only after a review entry in `security/THIRD_PARTY_REVIEW.md` (identity, licence, red flags, network behaviour). Copied code keeps its licence notice and a provenance comment: repository, commit SHA, file, licence. Code from repositories without a licence (for example `kakha13/claude`) is never copied; ideas only.

## 5. Decisions

Record significant decisions as ADRs in `docs/DECISIONS/NNNN-title.md` (status, context, evidence, decision, consequences). Claims about Claude Code behaviour must cite either documentation or a reproducible spike under `spikes/`, labelled [DOC], [EXP] or [INF] as in `specs/CLAUDE_CODE_INTEGRATION.md`.

## 6. Commits and reviews

- Commit messages in UK English, imperative, scoped (`feat(eb-text): …`, `fix(mod): …`, `docs(specs): …`).
- One logical change per commit; spec and code for the same requirement may travel together.
- A user-visible change adds an entry under `## [Unreleased]` in `CHANGELOG.md` (Keep a Changelog). Releases are cut with `scripts/release.sh` (`docs/DEVELOPMENT.md` §8).
- Reviews check: requirement link, tests, privacy (no text in logs), fail-open behaviour on the submit path, and honesty of any capability claim.

## 7. Security issues

Report privately to the maintainer; do not open a public issue with exploit details. Include affected version, steps, and impact. Never include real prompts or keys in reports.
