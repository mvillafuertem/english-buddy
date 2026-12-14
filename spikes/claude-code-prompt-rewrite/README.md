# Spike: Claude Code prompt rewrite (phase 2)

This is throwaway experiment code; it is not part of the product. Absolute paths were replaced with `<POC_DIR>`, `<SCRATCH>`, `<encoded-poc-dir>` and `<user>`. To re-run it, substitute your own paths.

- `settings-*.json`, `hook.sh`: `UserPromptSubmit` variants for runs 1–3, loaded with `claude -p --settings <file>`.
- `canary-mod/`: rewrites `ORIGINAL-CANARY-1` into `TRANSFORMED-CANARY-2` (run 4), loaded with `--plugin-dir`.
- `resubmit-mod/`: tries `$.prompt.submit` from inside `prompt.submit`, which is refused (run 5).
- `logs/`: raw `-p` JSON outputs and mod and hook logs. The debug logs were left out because they are large and environment-specific.

Full commands and results: `specs/CLAUDE_CODE_INTEGRATION.md`.
