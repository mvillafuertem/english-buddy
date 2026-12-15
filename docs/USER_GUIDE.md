# User guide

## Install (Nix)

English Buddy is built and installed with Nix. Nothing is installed globally by hand.

```sh
nix build github:mvillafuertem/english-buddy#ebuddy             # the core and CLI
nix build github:mvillafuertem/english-buddy#claude-code-mod    # the Claude Code mod
```

To build from a local clone instead, run the same commands with `.#ebuddy` and `.#claude-code-mod` inside it.

With home-manager, add the flake as an input and:
1. Put `english-buddy.packages.${system}.ebuddy` in `home.packages`.
2. Point Claude Code at the mod package:
   ```nix
   home.sessionVariables.CLAUDE_CODE_PLUGIN_DIRS =
     "${english-buddy.packages.${system}.claude-code-mod}";
   ```
   It is the same as `claude --plugin-dir <path>`, in every session. The mod package has the `ebuddy` store path baked in, so it never looks the binary up on `PATH`.

Without home-manager, use `claude --plugin-dir $(nix build …#claude-code-mod --print-out-paths)`.

Requirements and limits:
- The mod API is **early access** and may change between Claude Code releases. It has been verified with Claude Code 2.1.332.
- An organisation can disable mods with managed policy (`allowManagedModsOnly`, `disableAllHooks`). English Buddy then does nothing, and your prompts are sent unchanged.
- Normal Claude Desktop chat (not the Code tab) offers no way to intercept prompts, so English Buddy cannot work there.

## First run

```sh
ebuddy init --target en-GB --explain es-ES --learn en-GB --learn ja-JP
ebuddy status
```

The language settings are separate from each other:

| Setting | Meaning | Example |
|---|---|---|
| `target` | the language prompts are rewritten into | `en-GB` |
| `explain` | the language explanations are written in | `es-ES` |
| `ui` | the interface language (stored; the interface is English-only for now) | `es-ES` |
| `input` | `auto`, or a fixed input language | `auto` |
| `learn` | the languages you are learning, each with its own progress | `en-GB`, `ja-JP` |

Variants are distinct: `en-GB` and `en-US` are never treated as the same.

## In Claude Code

Type normally. When you press Enter:
1. Code blocks, `inline code`, links, paths, identifiers and your glossary terms are set aside, so they can never be changed.
2. The rest is rewritten into your `target` language: corrected if you wrote in that language, translated if not.
3. Claude reads only the rewrite. A band above the prompt says what happened and where the text went, for example `Buddy: es → en-GB, 3 changes · via Claude Code [ diff ] [ Hide ]`.

The band has two buttons, `diff` and `Hide`. Click one, or press `ctrl+x tab` to reach the band and then `d` or `h`. `diff` opens the same view as `/buddy diff` under the band and closes it again; it never enters the conversation. `Hide` hides the band until your next prompt. `ctrl+x ctrl+a` folds the whole band away and back.

Your original prompt is sent instead, and the band or a toast says why, when:
- the model call fails or times out (8 s by default);
- the reply cannot be read;
- a protected span was lost;
- the model is not confident the meaning is unchanged.

If English Buddy itself cannot run (the `ebuddy` binary is missing or fails), your prompts are sent unchanged. The band says `English Buddy is not working (…)`, and a toast tells you once per session.

| Command | What it does |
|---|---|
| `/buddy diff` | the original, the rewrite, the diff and explanations |
| `/buddy mode auto` · `review` · `off` | rewrite and send · send your original and show corrections · do nothing, for this session (see [Modes](#modes)) |
| `/buddy progress [lang]` | progress per learning language |
| `/buddy explain` | your most frequent recent mistakes |
| `/buddy challenge [kind] [topic]` | an exercise (free_writing, translation, rewriting, grammar, vocabulary, professional, conversation, reading) |
| `/buddy answer <text>` | your answer to the current exercise; you get a score and explanations |
| `/buddy set <key> <value>` | change a setting (`ebuddy set keys` lists the keys) |
| `/buddy context <id>` · `none` | switch professional context |
| `/buddy capabilities` | what each language supports with your provider, honestly rated |
| `/buddy export` · `/buddy delete --confirm` | export or delete all local data |

While you type, the typeahead may offer English Buddy rows. They come from your own past spelling corrections and from en-GB/en-US variant rules. Take one with Tab, or ignore it. This is off for languages where you chose `independent` or `challenge` assistance.

Prompts sent by scripts (`claude -p`, SDK hosts) are left untouched unless you run `ebuddy set scripted_prompts on`. Slash commands are never rewritten.

`/buddy` output is shown to you only; Claude never reads it. Claude Code still records the command line itself, so English Buddy trims it to `/buddy <subcommand>`: what you type after `/buddy answer` or `/buddy set` never reaches the conversation. `/buddy answer` repeats your answer in its output so you can still see it.

## Modes

The mode decides what happens to a prompt: `auto` rewrites it and sends the rewrite, `review` sends your original and shows the corrections afterwards, and `off` does nothing at all (no model call, nothing stored).

Like Claude Code's own settings, the mode can be set at several levels, and the most specific one wins:

| Level | Set with | Applies to |
|---|---|---|
| Session | `/buddy mode off` | this session only |
| Project | `/buddy mode off --project` | every session in this project (its root folder) |
| User | `/config` → English Buddy → Mode | every project |
| English Buddy | `/buddy set mode off` | everywhere, and the `ebuddy` CLI; `auto` unless you change it |

`default` clears a level: `/buddy mode default`, `/buddy mode default --project`, or `default` in `/config`. `/buddy mode` on its own shows the mode in force, which level it comes from and every level. `/buddy status` names the level as well.

For example, to practise everywhere except work repositories, leave the user level at `auto` and run `/buddy mode off --project` once in each work repository. To practise only where you choose, set the user level to `off` and run `/buddy mode auto --project` where you want it.

A project's mode is kept in your English Buddy data (`profile.json`), never in the repository. Claude Code does not let a repository configure a mod, and English Buddy follows the same rule (ADR-0003).

## Colours

`/buddy` output is drawn with a style per part: titles, labels, each correction's original and fix, the word diff, levels and scores. The mod option `palette` picks the colours:

| Value | Colours |
|---|---|
| `theme` (default) | Claude Code's theme colours, so it reads in a light or a dark theme |
| `catppuccin-latte` | [Catppuccin](https://catppuccin.com/palette) Latte, for light terminals |
| `catppuccin-frappe` | Catppuccin Frappé, for dark terminals |
| `catppuccin-macchiato` | Catppuccin Macchiato, for dark terminals |
| `catppuccin-mocha` | Catppuccin Mocha, for dark terminals |

The Catppuccin palettes follow its [style guide](https://github.com/catppuccin/catppuccin/blob/main/docs/style-guide.md): section titles bold in Subtext 1, the result bold in the body colour, labels in Subtext 0, secondary text in Overlay 1, success Green, warnings Yellow, errors Red, commands Blue. The headword (Mauve), a correction's kind (Lavender, quieter than the guide's Blue for tags) and examples (Teal) are English Buddy's own choices. The colour goes to the corrections; the structure around them stays quiet.

Change it in `/config`, or in settings:

```json
{ "pluginConfigs": { "english-buddy": { "options": { "palette": "catppuccin-mocha" } } } }
```

For one session only: `claude --plugin-dir … --settings '<that JSON>'`. In a terminal without colour (`NO_COLOR`) the output is plain text.

## Professional contexts

A context protects your terminology and sets the register. Save it as JSON:

```json
{ "id": "cardiology", "name": "Cardiology ward", "formality": "formal",
  "glossary": [{ "term": "tachyarrhythmia" }, { "term": "NSTEMI", "case_sensitive": true }],
  "style_notes": ["Clinical, concise"] }
```

Then add it and switch to it:

```sh
ebuddy context add cardiology.json
ebuddy set context cardiology
ebuddy set glossary "troponin I"     # adds a term to the active context
```

Glossary terms are never changed and never counted as mistakes.

## Providers and where your text goes

| Provider | Where text goes | Credential |
|---|---|---|
| `host` (default) | the model endpoint of your Claude Code session, via `$.model.complete`; billed in `/cost` | none held by English Buddy |
| `anthropic` | `api.anthropic.com` (or your `base_url`) | `ANTHROPIC_API_KEY`, or the macOS Keychain item `english-buddy` / `anthropic` |
| `openai_compatible` | your `base_url`, e.g. a local Ollama at `http://127.0.0.1:11434/v1` (nothing leaves the device) | optional `EB_OPENAI_API_KEY`, or the Keychain item `english-buddy` / `openai` |
| `mock` | nowhere (tests and demos) | none |

Provider and URL changes are accepted only from the CLI (`ebuddy set provider …`), never from the mod. `ebuddy transform` uses the provider directly from the terminal; it needs a provider other than `host`. To store a key in the Keychain:

```sh
security add-generic-password -s english-buddy -a anthropic -w
```

## Privacy

- English Buddy has no telemetry, no analytics, no account and no server of its own.
- Data stays in your data directory, created with mode 0700 and files 0600:
  - macOS: `~/Library/Application Support/english-buddy/`
  - Linux: `~/.local/share/english-buddy/`
  - or wherever `EB_DATA_DIR` points.
- History is kept for 90 days by default (`ebuddy set retention_days N`).
- `ebuddy set store_text off` stops storing prompt text: only categories, counts and explanations are kept.
- Note the trade-off: Claude Code's transcript holds only the rewrite, so with `store_text off` your original exists nowhere once it is sent.
- A remote provider processes your text under its own terms. Local storage does not make remote processing private.
- `ebuddy export`, and `ebuddy delete --confirm`, which removes every file English Buddy created.

## Honest limits

- Language quality is measured only by a 16-case regression set (`tests/bench/quality.sh`): Spanish → en-GB translation and en-GB learner corrections through real Claude Code (haiku), 16/16 in two runs. Other languages and providers are not benchmarked. `capabilities` says which rows are measured.
- Local language detection is heuristic and often cannot place short prompts. The model then names the language in its reply, and the prompt counts for learning in that language. Mixed prompts, and short ones the model does not place, count for nothing.
- Proficiency estimates are rough error rates with confidence levels, not CEFR assessments. They stay "insufficient" until you have written about 300 words.
- The interface text is English-only. The `ui` setting is stored for later.
