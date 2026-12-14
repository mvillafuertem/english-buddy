# Third-party review: prompt-coaching plugins for Claude Code

Date: 2026-12-14. Static review only. Nothing from these repos was executed, installed, built or tested.
Clones: `git clone --no-checkout` + `git -c core.hooksPath=/dev/null checkout`, under
`.../scratchpad/audit/{english-buddy-for-claude,kakha13-claude,claude-grammar}/repo`.
Metadata via `gh api`. Files read with cat/sed/grep only.

Method limits: grep-based red-flag scans + a full read of every runtime code file (hooks/scripts). Tests, docs
HTML and long markdown skills were skimmed, not read line by line. A clean grep is NOT proof of safety: it
does not cover logic bugs, what the upstream does in a future commit (all three install from a moving
branch/marketplace), or behaviour of the Claude Code engine itself.

Legend: [V] verified in code/metadata; [I] inferred; [A] assumption.

## Key background: two different hook mechanisms

- **Classic command hooks** (`hooks/hooks.json` with `"type": "command"`): Claude Code runs an arbitrary shell
  command with full user privileges. `UserPromptSubmit` output can add context
  (`hookSpecificOutput.additionalContext`), show a `systemMessage`, or `decision: "block"`. It cannot rewrite the
  prompt text [I: from Claude Code hook docs as I know them; not re-verified today].
- **Function hooks / "mods"** (`hooks/hooks.json` = `{ "modules": ["./x.ts"] }`, early-access): a TS module the
  engine loads; "the module has no DOM or Node: `$` reaches everything outside it" [V: bundled plugin-authoring
  skill, CC 2.1.332]. `prompt.submit` CAN rewrite what the model reads: `next({ ...e, text })` -- "A rewrite passes
  it down"; `context[]` = "What the model reads beside the prompt and the user never sees" [V: types
  `claude-code.d.ts` L12673-12775]. `$.model.complete` runs "through the session's own API client and
  credentials", counted in `/cost` as `plugin_model_complete`, no per-call cap [V: L3395-3428].

---

## 1. xiaolai/english-buddy-for-claude

**Identity [V]**: exists. Owner `xiaolai` (account 2009, ~24k followers, 197 repos). Created 2026-04-01, last
push 2026-10-02. 64 commits; contributors xiaolai (63), zhongweili (1: Bedrock routing, PR #4). Not a fork.
38 stars, 9 forks. Release v0.1.0 only; tags v0.1.0/v0.7.0/v0.8.0. Plugin version 0.8.0 (renamed from
claude-english-buddy). Also ships a Codex CLI layout.

**Licence [V]**: ISC (LICENSE file, package.json, plugin.json agree). Permissive; reuse OK with notice.

**What it does / hook [V]**: classic command hooks.
```json
"UserPromptSubmit": [{ "matcher": "*", "hooks": [{ "type": "command",
  "command": "node \"${CLAUDE_PLUGIN_ROOT}/scripts/prompt-coach-hook.mjs\"", "timeout": 60 }]}],
"SessionEnd": [{ "hooks": [{ "type": "command",
  "command": "node \"${CLAUDE_PLUGIN_ROOT}/scripts/session-end-hook.mjs\"", "timeout": 3 }]}]
```
Modes: correct (>=85% ASCII), translate (otherwise), refine (`::` prefix); skips `/`, `$`, short prompts,
prompts starting with `https:`, `git@`, `sudo `, `cd `, etc.

Output shape -- it does NOT replace the prompt; it adds context and a user-visible message, or blocks:
```js
obj.hookSpecificOutput = { hookEventName: "UserPromptSubmit", additionalContext:
  "Coaching is supplementary. The original user prompt is authoritative; preserve literal code, names, constraints and intent.\n" + additionalContext };
...
emit({ additionalContext: `Corrected prompt: ${corrected}`, systemMessage: `User intends to say: ${corrected}\n${display}` });
emit({ decision: "block", reason: "Nothing to refine. Provide text after ::." });   // refine with empty text
emit({ decision: "block", reason: "Refinement failed." });                        // refine API failure
```
Marketing says "auto-corrects prompts"; code and README L232 say the original stays authoritative. Note
`summary_language` config injects an instruction into every prompt's context.

**Manifests/deps [V]**: package.json `private`, no dependencies, script `node --test`. No lockfile. Runtime
needs `node`, `curl`, macOS `security`, optionally `aws` CLI. Commands use `allowed-tools: Bash` (unscoped) and
run `node -e` inline snippets that import the plugin's own lib.

**Red flags**:
- **Credential access [V] -- the big one.** Reads the Claude Code OAuth token straight from the macOS keychain:
  ```js
  spawnSync("security", ["find-generic-password", "-s", "Claude Code-credentials", "-w"], ...)
  const token = creds?.claudeAiOauth?.accessToken;
  ```
  Order: `CLAUDE_CODE_OAUTH_TOKEN` -> `ANTHROPIC_API_KEY` -> keychain. Then uses it itself with
  `Authorization: Bearer` via `curl --config -` (stdin, not argv -- good hygiene). On a Mac with endpoint security (EDR) a
  node child running `security find-generic-password` is textbook credential-access (MITRE T1555.001) [I: likely
  to alert]. Re-using a subscription OAuth token outside Claude Code may also conflict with Anthropic's
  terms [A: not checked].
- **Network [V]**: `https://api.anthropic.com/v1/messages` by default; base URL overridable by env
  `CLAUDE_ENGLISH_BUDDY_BASE_URL` or `ANTHROPIC_BASE_URL` (HTTPS, or HTTP only on loopback; rejects userinfo/query).
  NOT overridable from project config (good: a hostile repo's `.english-buddy.json` cannot redirect the token)
  [V]. If `ANTHROPIC_BASE_URL` points at a corporate gateway, the keychain OAuth token goes there [I].
  Bedrock path shells out to `aws bedrock-runtime invoke-model` with temp files in `os.tmpdir()` (mode 0600,
  unlinked). No other hosts in code; docs/README hosts: github, shields.io, anthropic.com, aws.amazon.com,
  grammar reference sites (markdown only).
- **Env reads [V]**: CLAUDE_CODE_OAUTH_TOKEN, ANTHROPIC_API_KEY, CLAUDE_CODE_USE_BEDROCK/VERTEX/FOUNDRY,
  AWS_REGION, AWS_DEFAULT_REGION, CLAUDE_ENGLISH_BUDDY_{BASE_URL,MODEL,BEDROCK_MODEL}, ANTHROPIC_BASE_URL,
  CLAUDE_PLUGIN_DATA, CLAUDE_SESSION_ID, CODEX_HOME.
- **Data at rest [V]**: every corrected prompt (original + corrected, full text) appended to
  `$CLAUDE_PLUGIN_DATA/history/YYYY-MM-DD.jsonl`; **fallback `os.tmpdir()/english-buddy/history`** when the env is
  unset. Prompts can contain secrets/customer data -> plaintext, unbounded retention. Also local
  `coaching-metrics.jsonl` (timings; code calls it "telemetry", but it is local-only). Reads
  `~/.claude/hooks/prompt_coach.json` and `<cwd>/.english-buddy.json`.
- Every eligible prompt goes to Haiku by default (`coaching_mode: automatic`, `sample_rate: 1`), synchronously,
  blocking the prompt up to `timeout_seconds` (default 5, max 30; hook timeout 60).
- None found [V, grep]: eval/new Function, dynamic require of remote code, curl|sh, persistence
  (launchd/cron/rc edits), base64 blobs, bidi/zero-width chars, writes outside plugin data/tmp.

**Recent commits [V]** (all 2026-10-01..03): rename to english-buddy; bound coaching + on-demand mode; releases
0.6.0-0.6.2; Codex layout and fixes; hide dashboard commands from skill listing; shorten skill descriptions;
keep SessionEnd timeout within Codex cap; leave `/command` and `$skill` tokens uncorrected. Burst of 17 commits
on one day [I: AI-assisted development].

**Verdict: reuse ideas (and some small pure code), avoid running as-is.** ISC lets you copy; the detection,
annotation parsing, local history/stats and "original is authoritative" context framing are fine ideas. Do not
adopt the keychain-token + curl transport. Confidence ~80%.

---

## 2. kakha13/claude

**Identity [V]**: exists. Owner `kakha13` (Kakha Giorgashvili; account 2011, 24 followers). Created
2026-10-06, last push 2026-10-06 (commits dated 2026-10-06/07). 4 commits, 1 contributor. Not a fork. 14 stars,
0 forks. No releases/tags. Marketplace "kakha13" with two mods: `grammar-fix` 0.3.1, `georgian-bridge` 0.1.0, plus
two legacy skills.

**Licence [V]**: **none** (no LICENSE file, `license: null`). All rights reserved: no copying/reuse of code or
prompts. Ideas only.

**What it does / hook [V]**: function-hook mods (`hooks.json` = `{ "modules": ["./register.ts"] }`).
- `grammar-fix` **REPLACES the prompt** the model reads:
  ```ts
  on('prompt.submit', async ($, e, next) => {
    if (!FROM_PERSON.has(e.origin.kind)) return next(e)   // only 'composer' | 'bridge'
    ...
    const reply = await $.model.complete({ model: 'haiku', system: SYSTEM,
      prompt: `<prompt>\n${masked.text}\n</prompt>`, maxTokens: 4096, effort: 'low', timeoutMs: 10_000 })
    ...
    // Claude reads only the corrected prompt: no note, no original.
    const entered = await next({ ...e, text: fixed })
  ```
  Masks pasted content, fenced and inline code as `[Kept #n]` before sending to Haiku and requires each to come
  back exactly once; rejects replies whose length differs by > max(20, 40%); skips `/ ! #`, >4000 chars, Georgian.
  Shows fixes via `$.ui.log`. Toggle `/grammar-fix` stored in `$.store`. v0.3.0 deliberately removed the note
  telling Claude what was changed -> Claude cannot see the original or that it was edited.
- `georgian-bridge` does NOT replace: adds hidden context
  `next({ ...e, context: [...(e.context ?? []), noteFor(english)] })`, telling Claude to follow the original
  Georgian where the translation misses intent.

**Manifests/deps [V]**: no package.json, no lockfile, no deps. `tsconfig.json` extends an engine-generated file.
Tests `test/register.test.ts` (fake model).

**Red flags [V, grep + full read of both register.ts]**: none of process/fs/network/env/eval/child_process;
only engine `$.model/$.store/$.ui/$.command`. Model traffic goes through Claude Code's own client and account.
Legacy skill README recommends `npx skills add kakha13/skills` (remote installer, different repo -- not reviewed).
Design risk: silent semantic rewrite of instructions by Haiku (e.g. negations, identifiers in prose not in
backticks) with no audit trail for the model.

**Recent commits [V]**: 0.3.1 keep inline code out of proofreader; 0.3.0 send Claude only the corrected prompt;
0.2.0 keep pasted text and code out; initial add of both mods.

**Verdict: ideas only (licence blocks reuse).** Useful reference for the mods API (prompt replace vs context,
masking literals, length sanity check, origin filter). Confidence ~90% on the licence point; ~75% that silent
replacement is the wrong default for a learning tool.

---

## 3. jaklimoff/claude-grammar

**Identity [V]**: exists. Owner `jaklimoff` (Jack Klimov, jack.direct; account 2013, 20 followers). Created
2026-10-29, last push 2026-11-27. 18 commits; contributors jaklimoff (17), ploebb (1: desktop band, PR #1). Not
a fork. 30 stars, 4 forks. Releases v1.0.0-v1.6.0 (tagged by CI). Repo size 9 MB is the `media` branch (GIFs).

**Licence [V]**: MIT.

**What it does / hook [V]**: function-hook mod (`{ "modules": ["./grammar.tsx"] }`), ~2,100 lines of TS/TSX.
Does NOT replace the prompt:
```ts
on('prompt.submit', { text: /[A-Za-z]{2}/ }, async ($, e, next) => {
  const note = await checkForReply($, s, e).catch(() => undefined)
  if (note !== undefined) {
    return next({ ...e, context: [...(e.context ?? []), note] })   // Cowork only: ask Claude to append the fixes
  }
  await queue($, s, e).catch(() => undefined)                    // async check via $.clock.after, prompt not held
  return next(e)
})
```
Check runs in the background through `$.model.complete` (haiku, effort low by default; Sonnet for
`/grammar review|ask`); fixes drawn under the user message / band above prompt / toast via `ui.render` hooks.
`/grammar` subcommands: on/off, natural, ignore/skip lists, stats, review, ask (with 5-turn memory), history.
Rich `userConfig` (model, effort, dialect, min_words, max_chars 6000, etc.), saved through `$.config.set`.
Skips slash commands, `isMeta` prompts, headless runs (no surface) except Cowork. Backs off after MAX_FAILS.

**Manifests/deps [V]**: no package.json, no lockfile, no runtime deps. Dev tools (not loaded by the plugin):
`tools/import-history.ts` (bun; reads `~/.claude` transcripts, spawns `claude -p --safe-mode --tools ''`),
`docs/measure-cost.ts` (bun; reads `ANTHROPIC_API_KEY` from an env file, fetches api.anthropic.com),
`docs/render-tour.ts` / `render-cost.sh` (spawn headless Chrome, localhost DevTools). CI: GitHub Actions
installs `@anthropic-ai/claude-code`, `claude plugin validate --strict`, `claude plugin test`, auto-tags releases.

**Red flags [V for the hooks module]**: no Node APIs in `hooks/` (only `$`). Env reads via `$.env`:
CLAUDE_CONFIG_DIR, HOME, USERPROFILE, CLAUDE_CODE_ENTRYPOINT. File writes via `$.fs`:
`~/.claude/grammar-history.json` (fix fragments <=60 chars, 90 days, max 2000; not whole prompts),
`~/.claude/grammar.json`; reads `<project>/.claude/grammar.json`. Writes plugin settings through
`$.config.set`. No network beyond the engine model call. Dev tools do spawn processes and read API keys, but only
when a developer runs them with bun. Hosts in repo: api.anthropic.com, 127.0.0.1 (dev tools),
fonts.googleapis/gstatic (docs/tour.html), github, raw.githubusercontent, bun.sh, code.claude.com, jack.direct.
Costs: one Haiku call per typed prompt (up to 6000 chars, pasted text included) on the user's account.

**Recent commits [V]**: README related reading (11-27); Cowork fixes at end of reply 1.6.0; `/grammar ask`
1.5.0; clean-prompt check + streak 1.4.0; CONTRIBUTING tsconfig note; desktop band 1.3.0 (ploebb);
open-source housekeeping + CI releases; history/stats/review + import tool 1.2.0; settings/ignore/skip 1.1.0;
README cost card.

**Verdict: best candidate -- reuse code selectively (MIT) and ideas.** Non-blocking, never rewrites the prompt,
learner-oriented (history, stats, review), engine-mediated I/O. Caveat: it depends on the early-access mods API
("may change between releases"), so reuse = vendoring + tracking API churn. Confidence ~75%.

---

## Cross-cutting conclusions

1. Replace vs annotate: only kakha13/grammar-fix replaces the prompt (mods API). english-buddy (classic hook)
   cannot and does not; claude-grammar chooses not to. For a learning assistant, "show the fix, keep the original
   authoritative" is the safer default (no silent intent drift).
2. Credentials: only english-buddy touches secrets directly (keychain + env API keys). The mods route model calls
   through the session client, which avoids credential handling entirely -- at the price of an early-access API.
3. Privacy: all three send every typed prompt (including pastes for english-buddy/claude-grammar) to a model.
   On a corporate Mac that means corporate prompt content leaves via an extra call (same provider/account for
   mods; for english-buddy, same Anthropic account but plus a plaintext local copy).
4. Supply chain: all install from moving GitHub branches/marketplaces; pin a commit SHA if anything is ever
   installed, and re-review on update.

## Not verified
- Runtime behaviour (nothing executed); whether an EDR actually flags english-buddy's keychain read.
- Classic `UserPromptSubmit` inability to rewrite prompt text (from docs knowledge, not re-read today).
- Contents of the `media` branch beyond the URL scan; `kakha13/skills` repo; upstream changes after 2026-12-14.
- Anthropic ToS position on reusing the Claude Code OAuth token in third-party scripts.
