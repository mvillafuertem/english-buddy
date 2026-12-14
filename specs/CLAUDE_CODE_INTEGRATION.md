# Can Claude Code replace the user's prompt before the model sees it?

Claude Code 2.1.332 (macOS arm64). Docs fetched 2026-12-14 as `.md` from code.claude.com (local copies in `../docs/`).
Labels: **[DOC]** = stated in official docs, **[EXP]** = observed in the experiment below, **[INF]** = my inference.

## Verdict

1. **Replace the prompt: yes, officially supported, but only through a *mod*** (a plugin whose `hooks/hooks.json` lists a JS `modules` entry), via the `prompt.submit` event: `return next({ ...e, text: newText })`. **[DOC][EXP]**
   **Settings hooks (`UserPromptSubmit` in settings.json) cannot replace the prompt.** The docs say so in as many words, and the CLI logs extra fields as "unrecognized keys (ignored)". **[DOC][EXP]**
2. **Did the model get the transformed text?** With the mod, yes. The transcript `user` entry, the recorded API request blob and the answer all hold only `TRANSFORMED-CANARY-2`, and `ORIGINAL-CANARY-1` appears nowhere in that transcript. With the settings hook, no: the model got the original text, plus the context if one was injected. **[EXP]**
3. **Exactly once?** Yes. The mod hook ran once, the settings hook ran once (and received the already-rewritten text), there was one turn and no recursion. **[EXP]** This is n=1 per configuration in `-p` mode only.
4. **Best alternative if a mod is not allowed** (for example if managed settings set `allowManagedModsOnly`, `disableSideloadFlags` or `disableAllHooks`): a `UserPromptSubmit` settings hook with `additionalContext`. It *appends*, it does not replace, and the model sees both texts. In the control run the model obeyed the injected text, but that is the model complying, not a guarantee. The other alternative is `decision:"block"` plus the user retyping. There is **no** supported way for a *settings hook* to auto-resubmit. **[DOC][EXP]**

## Mechanism table

| Mechanism | Intercepts submitted prompt? | Can replace? | Can add context? | Can block? | Input-box UI / live suggestions? | Where it works | Source |
|---|---|---|---|---|---|---|---|
| Settings hook `UserPromptSubmit` (command/http/mcp_tool/prompt/agent) | Yes (stdin JSON `prompt`) | **No**: "can't replace the prompt; it only injects `additionalContext` alongside it" | Yes: `hookSpecificOutput.additionalContext`, or plain stdout on exit 0 | Yes: `decision:"block"` + `reason`, or exit 2 (stderr = reason). Also `suppressOriginalPrompt`, `sessionTitle` | No | CLI, `-p`, SDK, Desktop Code tab, VS Code | [hooks#userpromptsubmit](https://code.claude.com/docs/en/hooks#userpromptsubmit), [hooks: rewrite list](https://code.claude.com/docs/en/hooks#decision-control) |
| Settings hook `UserPromptExpansion` | Only `/command` and MCP-prompt expansions | No | Yes | Yes | No | same | [hooks#userpromptexpansion](https://code.claude.com/docs/en/hooks#userpromptexpansion) |
| Settings hook `SessionStart` | No | n/a. `initialUserMessage` supplies a *first* user message only in `-p`/SDK/VS Code/cloud sessions | Yes | No | No | `-p`, SDK, VS Code, cloud | [hooks#sessionstart-decision-control](https://code.claude.com/docs/en/hooks#sessionstart-decision-control) |
| Settings hook `MessageDisplay` | No (assistant output only) | Display-only rewrite of *assistant* text; "the transcript and what Claude sees keep the original" | No | No | No | CLI, `-p`, SDK | [hooks#messagedisplay](https://code.claude.com/docs/en/hooks#messagedisplay) |
| **Mod** `prompt.submit` (JS hooks module in a plugin) | **Yes** | **Yes**: `next({...e, text})`. "The transcript and your prompt history show the new text." Not applied when `e.command` is set (slash commands) | Yes: `next({...e, context:[...]})` | Yes: `{ drop: reason }` (text returns to the input box) | see next rows | CLI, Desktop **Code tab**, VS Code panel, `-p`/SDK (hooks run, no UI). Not in WSL/SSH Desktop sessions | [mods/events#rewrite-or-add-to-a-prompt](https://code.claude.com/docs/en/plugins/mods/events#rewrite-or-add-to-a-prompt), [mods/overview#where-mods-run](https://code.claude.com/docs/en/plugins/mods/overview#where-mods-run) |
| Mod `$.prompt.submit({text, asUser})` | n/a | Lets you submit a new prompt as the user. **Not callable from inside a `prompt.submit` hook** (see run 5); use `turn.complete` or another event | n/a | n/a | n/a | same; in `-p` it is subject to `--max-turns` | [mods/api#start-a-turn-from-a-background-job](https://code.claude.com/docs/en/plugins/mods/api#start-a-turn-from-a-background-job), [mods/api: refused in -p](https://code.claude.com/docs/en/plugins/mods/api#calls-refused-in-claude--p-runs-and-agent-sdk-sessions) |
| Mod `$.prompt.suggest` / event `prompt.suggest` | n/a | n/a | n/a | n/a | **Yes: dim ghost text, Tab to accept**. `isShown:false` while the box has text, a turn runs, headless, or in VS Code | Terminal, Desktop. Not VS Code | [mods/interface (VS Code note)](https://code.claude.com/docs/en/plugins/mods/interface#draw-in-the-vs-code-extension); full API only in the [type declarations](https://raw.githubusercontent.com/anthropics/claude-code/main/mods/types/claude-code.d.ts) |
| Mod `$.prompt.fill` / `prompt.read` / `prompt.edit` / `prompt.autocomplete` / `prompt.paint` | Live draft (before submit) | `fill` replaces, appends or inserts the draft. `prompt.edit` can rewrite keystrokes | n/a | n/a | **Yes: edit the draft, typeahead rows, decorations** | Interactive only (headless gives `isFilled:false`) | type declarations (above). **[DOC-types; not tested]**. The GitHub `main` copy may differ from 2.1.332 |
| Mod `ui.render` (`AbovePrompt`, `BesidePrompt`, `PromptHint`, panes) | No | No | No | No | Yes: bands, panes, hint line near the prompt | Terminal, Desktop Code tab, VS Code (partial) | [mods/reference#render-sites](https://code.claude.com/docs/en/plugins/mods/reference#render-sites) |
| Skills / custom slash commands | Only when invoked (`/name args`) | No; they expand into a prompt | Yes (their body) | No | `/` autocomplete only | CLI, Desktop, VS Code | [skills](https://code.claude.com/docs/en/skills) |
| MCP servers (Claude Code) | No; tools are model-called. MCP *prompts* are user-invoked `/mcp__server__prompt` templates | No | Via tool results | No | No | everywhere | [mcp#use-mcp-prompts-as-commands](https://code.claude.com/docs/en/mcp#use-mcp-prompts-as-commands) |
| Output styles | No | No (they change the system prompt) | System prompt only | No | No | CLI etc. | [output-styles](https://code.claude.com/docs/en/output-styles) |
| `--append-system-prompt` / `--system-prompt` | No | No | System prompt | No | No | CLI | [cli-reference](https://code.claude.com/docs/en/cli-reference) |
| Built-in prompt suggestions (`--prompt-suggestions`, `promptSuggestionEnabled`) | No | No | No | No | Built-in ghost text; in `-p` it emits a `prompt_suggestion` message | CLI, Desktop Code tab | [interactive-mode#prompt-suggestions](https://code.claude.com/docs/en/interactive-mode#prompt-suggestions) |
| Agent SDK host app | The host owns the text it sends, so it can transform before calling `query()` **[INF]**. SDK `UserPromptSubmit` callbacks have the same semantics (context, not replace) | Host-side yes **[INF]**; hook no | Yes | Yes | Host's own UI | SDK | [agent-sdk/hooks](https://code.claude.com/docs/en/agent-sdk/hooks) |
| **Claude Desktop, normal chat tab** | **No documented mechanism.** Local MCP / Desktop Extensions (.mcpb) expose tools (model-called), resources and prompts (user-picked). None runs on submit **[INF from absence]** | No | Only via tools Claude chooses to call | No | No | Desktop chat | [support: local MCP on Desktop](https://support.claude.com/en/articles/10949351-getting-started-with-local-mcp-servers-on-claude-desktop), [desktop extensions](https://claude.com/docs/connectors/custom/desktop-extensions). Mods are documented for the **Code tab** only: [desktop](https://code.claude.com/docs/en/desktop), [mods/overview](https://code.claude.com/docs/en/plugins/mods/overview#where-mods-run) |

Key quotes:
- hooks.md: "`UserPromptSubmit`: can't replace the prompt; it only injects `additionalContext` alongside it."
- hooks.md (UserPromptSubmit decision control): the allowed fields are `decision`, `reason`, `additionalContext`, `sessionTitle`, `suppressOriginalPrompt`. The type declarations list the same set: `UserPromptSubmit: 'additionalContext' | 'sessionTitle' | 'suppressOriginalPrompt'`.
- mods/events.md: "Rewrite a prompt typed as plain text. The transcript and your prompt history show the new text. → `next({ ...e, text: newText })`".
- Type declarations, `'prompt.submit'`: "`next(e)` runs the hooks beneath and the UserPromptSubmit settings hooks, then it enters. Rewrite with `next({ ...e, text })` (the user message on screen follows) … a broken plugin never blocks one." In other words, it **fails open**.
- mods/overview.md: "Change your session: rewrite a prompt or a tool call, submit a prompt as if you had typed it."

## Experiment

The working directory was this `poc/` dir. `~/.claude/settings.json` and project settings were not touched. User settings were excluded with `--setting-sources project`, and no project settings exist here. 5 `claude -p` runs in total.

Common flags: `claude -p "Reply with only the word ORIGINAL-CANARY-1" --model haiku --tools "" --setting-sources project --output-format json --debug-file logs/debug-N.log < /dev/null`

Files:
- `hook.sh <mode>`: a settings hook. It appends `{ts, mode, input}` to `logs/hook-invocations.jsonl` and emits JSON by mode.
- `settings-{rewrite-fields,additional-context,block,log}.json`: these register `hook.sh <mode>` on `UserPromptSubmit`.
- `canary-mod/`: a mod whose `prompt.submit` replaces `ORIGINAL-CANARY-1` with `TRANSFORMED-CANARY-2`, logs to `logs/mod-rewrite-*.json`, and calls `next({...e, text})`.
- `resubmit-mod/`: a mod that drops the prompt and calls `$.prompt.submit({text, asUser:true})`.
- `inspect.sh <session_id>`: a read-only summary of the transcript in `~/.claude/projects/-private-tmp-…-scratchpad-poc/`.
- `claude plugin validate` passed for both mods (only an icon warning).

### Results

| # | Config | `result` | turns | Transcript `user` entry | Canary in API request blob | Settings-hook calls |
|---|---|---|---|---|---|---|
| 1 | settings hook emits `prompt`, `updatedPrompt`, `hookSpecificOutput.{updatedPrompt,prompt,modifiedPrompt,updatedInput.prompt}` | `ORIGINAL-CANARY-1` | 1 | ORIGINAL | CANARY-1 only | 1 |
| 2 | settings hook `additionalContext` = "disregard … real request is: …TRANSFORMED-CANARY-2" | `TRANSFORMED-CANARY-2` | 1 | **ORIGINAL** (unchanged) | CANARY-1 **and** CANARY-2 (attachment `hook_additional_context`) | 1 |
| 3 | settings hook `decision:"block"` | "UserPromptSubmit operation blocked by hook:\nPoC: blocked…\n\nOriginal prompt: …ORIGINAL-CANARY-1" | 0, cost $0, exit 0, `is_error:false` | none (only a `system/informational` entry) | none (no API call) | 1 |
| 4 | `canary-mod` + settings hook in `log` mode | `TRANSFORMED-CANARY-2` | 1 | **TRANSFORMED** | CANARY-2 only; ORIGINAL appears nowhere in the transcript | 1 (it received `prompt: "…TRANSFORMED-CANARY-2"`) |
| 5 | `resubmit-mod` + settings hook in `log` mode, `--max-turns 2` | "Prompt dropped by a hook: PoC: replaced by resubmit" | 0 | none | none | 0 (the mod answered without `next`) |

### Raw evidence excerpts

Run 1, debug log:
```
Hooks: UserPromptSubmit [.../hook.sh rewrite-fields] finished with status 0 (452ms)
Successfully parsed and validated hook JSON output
Hook JSON output had unrecognized keys (ignored): prompt, updatedPrompt, hookSpecificOutput.updatedPrompt, hookSpecificOutput.prompt, hookSpecificOutput.modifiedPrompt, hookSpecificOutput.updatedInput.
```
Run 2, debug log: `Hook UserPromptSubmit (... additional-context) provided additionalContext (116 chars)`. The transcript `user` content is still `"Reply with only the word ORIGINAL-CANARY-1"`.

Run 3, debug log:
```
Hook UserPromptSubmit (... block) returned permissionDecision: deny (reason: PoC: blocked by UserPromptSubmit hook)
"prompt.submit: dropped (UserPromptSubmit operation blocked by hook: ...)"
```
This shows that settings `UserPromptSubmit` runs inside the mod `prompt.submit` chain, as the classic adapter `cc-plugin-sec-default … classic.UserPromptSubmit`. Note also that a block in `-p` gives **exit 0 and `is_error:false`**, so scripts must parse `result` or `num_turns:0`.

Run 4, mod log `logs/mod-rewrite-1-*.json`:
```json
{"n":1,"before":"Reply with only the word ORIGINAL-CANARY-1","after":"Reply with only the word TRANSFORMED-CANARY-2","origin":{"kind":"sdk"},"command":null,"isMeta":false}
```
Ordering in the debug log: mod `fs.write` (11:50:36.437), then `Hooks: UserPromptSubmit [... hook.sh log]` (36.549), then `canary-mod@inline prompt.submit settled … next() included` (36.591). The mod is outer, the settings hook is inner, and the settings hook saw the rewritten text. Transcript (`inspect.sh 8dacde58-…`):
```
{"type":"user","content":"Reply with only the word TRANSFORMED-CANARY-2"}
{"type":"assistant","content":"[\"TRANSFORMED-CANARY-2\"]"}
canary occurrences: user/api-request-blob/last-prompt/assistant: CANARY-2 only
```
The mod was admitted by the built-in guard: `plugin.register: canary-mod (user, canary-mod@inline), judged by cc-plugin-sec-default: admitted`.

Run 5, `logs/mod-resubmit-error-*.json`:
```
HooksError: resubmit-mod: prompt.submit: called from a prompt.submit hook, it would wait on the turn this hook is holding; answer { text } or next(e) instead, or submit from a later event (turn.complete) (host check)
```
So "block + resubmit" from inside the submit hook is refused by design. The host itself points to rewriting via `next(e)` instead.

### Block + resubmit feasibility

- **Settings hook:** not possible. Its outputs are block/reason/context/title only. Nothing submits text. **[DOC][EXP]**
- **Mod:** `$.prompt.submit({text, asUser:true})` exists, but it is refused inside `prompt.submit` (run 5). It could be deferred to `turn.complete` or a timer, but that is pointless when `next({...e, text})` replaces the prompt in one step. **[EXP][INF]**
- **Desktop chat:** no mechanism. **[INF]**

## Caveats and what was *not* tested

- All runs used `-p` (origin `sdk`). For interactive typing, the docs say the rewrite applies and that the on-screen user message, transcript and prompt history show the new text. Not verified live, because live GUI testing was avoided on purpose.
- The rewrite is **not applied to slash commands** (`e.command` set). For those, use `command.run` (`next({...e, args})`) or `skill.prompt`. **[DOC]**
- Mods **fail open**: if a mod's hook throws or times out before calling `next`, the original prompt goes through. A `.catch` handler is needed to fail closed. **[DOC]**
- The mod-only APIs for drafts and ghost text (`prompt.suggest`, `prompt.fill`, `prompt.edit`, `prompt.autocomplete`, `prompt.paint`) are documented mainly in the GitHub `claude-code.d.ts` (`main` branch), which may not match 2.1.332 exactly. The version-matched copy is written to `<mod>/.claude-plugin/types/` only in an interactive `--plugin-dir` session. Untested.
- Organisation policy can disable user mods: `allowManagedModsOnly`, `disableSideloadFlags` (which rejects `--plugin-dir`) and `disableAllHooks` ([mods/admin](https://code.claude.com/docs/en/plugins/mods/admin)). On a managed (MDM) Mac, `--plugin-dir` mods loaded fine during testing. Installed (non-sideloaded) mods were not tested.
- Run 2's TRANSFORMED answer reflects Haiku obeying the injected context on a trivial prompt. That is not a property to rely on: the original prompt is still sent.
- n=1 per configuration. "Exactly once" holds for these runs; queued or mid-turn prompts were not tested (the type declarations say a prompt typed mid-turn fires at Enter, carrying the running turn's id).
