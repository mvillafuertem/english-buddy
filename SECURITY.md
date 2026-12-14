# Security policy

Please report vulnerabilities privately to the maintainers (see the repository's security advisories page) rather than in a public issue. Include steps to reproduce, and do not include real prompt text or credentials.

What is in scope:
- the `ebuddy` binary and its RPC interface;
- the Claude Code mod;
- handling of data at rest in the data directory;
- credential handling for the HTTP providers;
- the Nix packaging.

Security documentation lives in `security/`:
- threat model;
- data flow;
- network allowlist;
- dependency audit;
- third-party review;
- SBOM;
- test results.

Unresolved findings of critical or high severity block a release unless the maintainer has assessed, documented and accepted them.
