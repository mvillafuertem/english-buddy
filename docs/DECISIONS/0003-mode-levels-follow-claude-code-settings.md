# ADR-0003: Mode levels follow Claude Code's settings

- Status: Accepted (2026-12-15)

## Context

The mode (`auto`, `review`, `off`; ADR-0002) was one value in `profile.json`. `/buddy mode off` in one session turned English Buddy off in every session and every project. A user who wants it on while practising and off in work repositories had to keep switching, or load the mod only through a separate command.

Claude Code layers its own settings: a value set for a session beats one set for a project, which beats the user's. We wanted the mode to behave the same way.

We checked where Claude Code reads a mod's options (`pluginConfigs`) with a probe mod under `claude -p` (version 2.1.337):

- User settings (`~/.claude/settings.json`) and `--settings` reach the mod, merged key by key.
- Project settings (`.claude/settings.json`) and local settings (`.claude/settings.local.json`) are ignored, although the same file's `SessionStart` hook runs.

A repository therefore cannot configure a mod. The plugin documentation applies the same rule to `CLAUDE_CODE_PLUGIN_DIRS` ("never a project's settings").

## Decision

The mode in force is the most specific level that sets one:

| Level | Set with | Stored in |
|---|---|---|
| Session | `/buddy mode <mode>` | the session's state (`$.state`), gone when the session ends |
| Project | `/buddy mode <mode> --project` | the user's `profile.json` (`project_modes`), keyed by the session's project root (`$.session.root()`) |
| User | `/config` → English Buddy → Mode | Claude Code's user settings (`pluginConfigs`) |
| English Buddy | `/buddy set mode <mode>`, `ebuddy set mode <mode>` | `profile.json` (`mode`), default `auto` |

1. `default` clears a level: `/buddy mode default`, `/buddy mode default --project`, or `default` in `/config`.
2. A project's mode lives in the user's data, never in the repository. This matches Claude Code's rule that a repository cannot configure a mod, and how Claude Code keeps its own per-project state in the user's files.
3. The adapter sends the levels it knows as `layers` (`shared/contracts/RPC.md`); the core resolves them (`Profile::effective_mode`), so the CLI, the band and every adapter agree.
4. `/buddy mode` with no value shows the mode in force, the level it comes from and every level. `/buddy status` names the level too.
5. The profile's own `mode` stays the last level, so an existing setting keeps working.

## Rejected alternatives

- **A file in the repository** (for example `.claude/english-buddy.json`). It would look like Claude Code's project settings, but any cloned repository could turn English Buddy on or off for the user, which is exactly what Claude Code prevents for mods.
- **Keep `/buddy mode` global.** It is simpler, but one session's choice leaks into every other session and project.
- **Write the user's `~/.claude/settings.json` from the mod.** That file belongs to the user and Claude Code (and may be managed elsewhere, such as dotfiles). `/config` already edits the user level.
