# Environment (phase 0, 2026-12-14)

The PoC and the Claude Code adapter run on the developer Mac, which has Claude Code installed. The repository lives on a separate Linux host.

| Item | Value |
|---|---|
| Host OS | macOS 26.7.3, arm64 (managed: MDM + EDR) |
| Rust | rustc / cargo 1.89.0 (rustup 1.29.3) |
| Node.js | v24.22.3, npm 11.19.1 |
| Git | 2.50.1 |
| Claude Code | 2.1.332 |
| Containers | docker 29.9.3, colima 0.10.3 |
| Security scanners | None installed (cargo-audit, cargo-deny, osv-scanner, semgrep, trivy, syft, gitleaks are all missing) |

Consequence: phase 1 was static inspection only. No third-party code was executed on this host.
