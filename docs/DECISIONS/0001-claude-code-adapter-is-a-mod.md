# ADR-0001: The Claude Code adapter is a mod

- Status: Accepted (2026-12-14)
- Context: The product requires the transformed prompt to replace the original before the model sees it (AT-021, AT-022, AT-023).

## Evidence

See `specs/CLAUDE_CODE_INTEGRATION.md` and `spikes/claude-code-prompt-rewrite/`. Test environment: Claude Code 2.1.332, `claude -p --model haiku`.

- A `UserPromptSubmit` settings hook cannot replace the prompt. The documentation says so, and the unknown output keys were ignored (run 1). `additionalContext` only appends text (run 2). Blocking exits with status 0, so the caller cannot detect it (run 3).
- A mod whose `prompt.submit` handler returns `next({ ...e, text })` replaced the prompt. The transcript contains only the transformed canary (the original appears 0 times), and the model answered it. There was one turn, the mod ran once, and nothing recursed (run 4).
- Blocking and resubmitting from `prompt.submit` is refused by design (run 5).

## Decision

The Claude Code adapter is a mod. Live suggestions (`$.prompt.suggest`) are also mod-only; they are untested because they need interactive mode.

## Consequences

- We depend on an early-access API, so the mod surface we use must be pinned and covered by contract tests.
- Managed policy (`allowManagedModsOnly`, `disableAllHooks`) can disable the adapter. The product must detect this and say so.
- Mods fail open. If the handler throws before calling `next`, the original prompt is sent. That is the safe direction, but it must be logged without content.
- The original prompt disappears from the transcript, so the adapter must store the original and the diff itself (see ADR-0002).
- Normal Claude Desktop chat has no documented interception mechanism, so it is blocked by the platform.
