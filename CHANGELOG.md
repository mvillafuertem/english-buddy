# Changelog

All notable changes to English Buddy are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html): while the version is 0.x, a change that breaks existing behaviour raises the minor number.

## [Unreleased]

## [0.2.2] - 2026-12-15

### Changed

- **The band's buttons look like buttons again.** The terminal draws `[ diff ] [ Hide ]` instead of `d: diff h: Hide`; `d` and `h` still press them once the band has the focus. The line no longer ends in `· /buddy diff`, which the diff button replaces and which left no room for the buttons on an 80-column terminal.

### Fixed

- **Missing accents no longer change what a sentence means.** "si hazlo asi se ve mas limpio" (yes, do it like this) reached the assistant as "If you do it like this, it looks cleaner", and its explanation called the meaning unchanged. The model now reads a missing accent as a typing shortcut and lets the grammar decide (an order cannot follow "if"); when two readings with different meanings remain, your original is sent and the reason given. Against haiku, that sentence went from wrong in 4 of 4 runs to right in 10 of 10, and real conditionals stay conditionals. The rule adds about 100 tokens to each rewrite request.

## [0.2.1] - 2026-12-15

### Added

- **The band has a diff button.** `d: diff` opens the last prompt's diff under the band's line, drawn as `/buddy diff` draws it, and closes it again. It stays out of the conversation, so the model never sees it. `Hide` becomes `h: Hide`. Click a button, or press `ctrl+x tab` to reach the band and then its key. A new prompt closes the diff.

## [0.2.0] - 2026-12-15

### Added

- **The mode has levels, like Claude Code's settings.** `/buddy mode off` used to turn English Buddy off in every session and project. Now the most specific level wins: this session (`/buddy mode <mode>`), this project (`/buddy mode <mode> --project`), the user (`/config` → English Buddy → Mode, a new mod option), then English Buddy's own setting (`/buddy set mode`, `ebuddy set mode`). `default` clears a level, and `/buddy mode` with no value shows every level. A project's mode is kept in your data, never in the repository: Claude Code ignores a mod's options in project settings, and English Buddy follows the same rule (ADR-0003).
- **Short prompts count for learning.** When the model names the language of a prompt the local detector could not place, the detection is settled (`confirmed_by_model`) and the prompt's mistakes count towards `/buddy progress`, `/buddy explain` and exercises. Without a language from the model, nothing is recorded, as before.
- **Every `/buddy` output reads like a dictionary.** In a terminal with colour, the mod draws the core's text with a style per part: bold titles and results (green, or amber when the original was kept), dim labels in a column with values that wrap under themselves, dim asides, a correction's original in red and its fix in bold green, kinds in dim italics, examples in italics, the word diff with removed words red and struck through and added words green, capability levels and exercise scores in green, amber or red, a warning colour when text leaves the device, and entries with a hanging indent. The stored row, the CLI and a terminal without colour (`NO_COLOR`) keep the plain text.
- **Colour palettes.** A mod option, `palette`, picks the colours: `theme` (the default) follows Claude Code's theme and adds an accent to titles and commands; `catppuccin-latte`, `-frappe`, `-macchiato` and `-mocha` use Catppuccin's flavours (official palette v1.8.0, roles from its style guide: titles in Subtext 1, the result in the body colour; a correction's kind in Lavender, quieter than the guide's Blue), Latte for light terminals and the others for dark ones.

### Changed

- **`/buddy mode <mode>` now lasts for the session.** Use `/buddy set mode <mode>` for the old, everywhere behaviour, or `/buddy mode <mode> --project` for one project.
- **Off is silent.** With the mode `off` the band no longer says `Buddy skipped this prompt` on every prompt, and typeahead offers nothing, so the mod can be loaded everywhere with `off` as the default and switched on where you want it.
- **`/buddy help` lines up** its descriptions in one column and says that an answer is scored 0-100.
- **CI:** `actions/checkout` moves to v7.0.1, which runs on Node 24.

### Fixed

- **Short English prompts were shown as translations from Catalan.** The local detector cannot place short texts (`hi mate how ar yo` ties Catalan, English and Spanish) and its tie-break picked Catalan, so the diff and the corrections were hidden and the band said `ca → en-GB`. The model now names the language of the text in every reply; when local detection is uncertain, that language is the best guess for the band, the diff and the translation check. Corrections are asked for whenever detection is uncertain.

## [0.1.2] - 2026-12-14

### Added

- **Offline exercise text in the explanation language.** The instructions and the local assessment were English only. They are now in English, Spanish, French, German, Italian, and European or Brazilian Portuguese.
- **Quality benchmark.** `tests/bench/quality.sh` runs 16 cases through real Claude Code (Spanish → en-GB translation, en-GB corrections, protected spans, text left alone, an injected instruction). Result: 16/16 in two runs. `ebuddy capabilities` cites it for host + English only; every other row still says it is not benchmarked.

### Changed

- **Offline exercises use the whole sentence.** They were the two-word fragment a finding recorded (`explain me`). The sentence is taken from the stored history, and the reference applies every correction recorded in it. Code, long sentences and `store_text off` fall back as before.

## 0.1.1 - 2026-12-14

Found by checking the interactive Claude Code session and by new stress and randomised tests. Not published separately: the public history starts at 0.1.2.

### Added

- **A notice when English Buddy cannot run.** The band, and one toast per session, say that prompts are sent unchanged.
- **Added tests:**
  - randomised tests of protect/restore and the RPC boundary;
  - `tests/stress/concurrent.sh` (AT-037);
  - mod tests for the band, the command-line trimming and an unreachable core.

### Changed

- **The band is shorter and fits 80 columns**, e.g. `Buddy: es → en-GB, 3 changes · via Claude Code · /buddy diff`. The review-mode reason now points to `/buddy diff`.
- **CI:** actions are pinned to commit SHAs.

### Fixed

- **`/buddy` lines reached the model with their arguments.** Command output was already display-only, but Claude Code records the typed line as a row the next request carries, so `/buddy answer <text>` sent the answer into the conversation. The mod now keeps only `/buddy <subcommand>` in that row (`session.append`). `/buddy answer` repeats the answer in its own output.
- **`profile.json` could be left empty** when several sessions wrote settings at once. The shared temporary file is replaced with a unique one per write.
- **Lost updates and `database is locked` under concurrent sessions.** Each record is one `BEGIN IMMEDIATE` transaction. The busy timeout is 5 s. The retention purge never fails a stored record. A vanished `-wal` or `-shm` file is ignored on open.
- **Model-made exercises could show their answers** in brackets after each gap. The prompt forbids it, and a parser guard removes bracketed notes that match the reference.
- **The assessment penalised one-line answers**, which `/buddy answer` forces.

## 0.1.0 - 2026-12-14

First release candidate. Not published separately: the public history starts at 0.1.2.

### Added

- **Claude Code mod.** Prompts a person types are rewritten into the writing target before Claude reads them, through `prompt.submit`. It fails open on any error, and the model call goes through the session's own client (`$.model.complete`). Also:
  - a band above the prompt;
  - typeahead from your own corrections and en-GB/en-US variant rules;
  - a due review offered as ghost text;
  - the `/buddy` commands.
- **Core (`ebuddy`).** Protects code, links, paths, identifiers and glossary terms byte for byte, and:
  - detects the language, flagging uncertain or mixed text;
  - applies the ADR-0002 decision rules (rewritten, unchanged, original kept, skipped);
  - shows a diff;
  - explains mistakes in the explanation language;
  - tracks mistakes per learning language with Leitner review;
  - estimates proficiency with confidence levels;
  - recommends an assistance level;
  - runs Challenge mode (offline from history, or generated by the model);
  - supports professional contexts;
  - offers host, Anthropic, OpenAI-compatible and mock providers;
  - stores data in a local SQLite store with export, deletion, retention and a `store_text` switch.
- **Packaging.** A Nix flake with the dev shell, `ebuddy`, the mod with its binary path baked in, and checks.

### Security

- **Security.** RPC input validation; provider changes are CLI-only; no telemetry; works with networking denied for host and mock. Fixed RUSTSEC-2026-0459 (SQLite) by upgrading rusqlite.

Known limits: see the README status table and docs/ROADMAP.md.

[Unreleased]: https://github.com/mvillafuertem/english-buddy/compare/v0.2.2...HEAD
[0.2.2]: https://github.com/mvillafuertem/english-buddy/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/mvillafuertem/english-buddy/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/mvillafuertem/english-buddy/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/mvillafuertem/english-buddy/releases/tag/v0.1.2
