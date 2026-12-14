# Product requirements

Status legend used in every spec, as in `docs/TEST_RESULTS.md`: **Verified** = an automated test passed; **Verified (mechanism)** = the safeguard is tested, language quality is not benchmarked; **Verified (`-p`)** = end to end in `claude -p` only; **Implemented, tested with stubs** = a mod test with the core and model stubbed passed, not tried interactively; **Implemented, untested** = the code exists, no automated test exercises it; **Planned** = not done; **Blocked** = not possible on the platform as documented today.

## 1. Problem

People who write to AI assistants in a language they are still learning face two costs: the assistant may misread a badly formed prompt, and the person learns nothing from the corrections the assistant silently absorbs. Existing Claude Code helpers either append coaching text beside the original prompt (the model still reads the original) or replace it silently with no record (see `security/THIRD_PARTY_REVIEW.md`).

## 2. Product

English Buddy 2.0 is a local-first writing assistant and language-learning companion:

- It rewrites a prompt (correction and, where needed, translation into the user's writing target) **before** the AI assistant reads it, while keeping the user's intent.
- It shows what changed, explains why in the user's explanation language, and remembers recurring mistakes per language.
- It turns that history into review, recommendations and exercises the user can take or ignore.

Despite the name, English is only the default writing target. Every language dimension is configurable (`specs/MULTILINGUAL_ARCHITECTURE.md`).

## 3. Users

| ID | Persona | Need |
|---|---|---|
| PER-1 | Engineer writing to Claude Code in a second language | Prompts that read as intended; no friction; terminology untouched |
| PER-2 | Learner of one or more languages | Explanations, progress, review and practice, separate per language |
| PER-3 | Professional in a regulated or specialised field | Domain terms never "corrected"; register suited to the audience |
| PER-4 | Security-conscious user on a managed machine | No telemetry, no hidden egress, inspectable local data, no credential scraping |

## 4. Product requirements

| ID | Requirement | Status |
|---|---|---|
| PR-01 | Rewrite plain-text prompts in Claude Code into the writing target before the model reads them, exactly once. | Verified (`-p`): e2e against real Claude Code 2.1.332; interactive typing not tested |
| PR-02 | Never silently change intent: on doubt, submit the original with a visible reason (ADR-0002). | Verified (mechanism) |
| PR-03 | Keep the original and the diff locally, because the transcript holds only the rewrite (ADR-0001). | Verified |
| PR-04 | Let the user choose `auto`, `review` or `off` at any time. | Verified (`-p`) |
| PR-05 | Offer live help while typing without interrupting it (typeahead, ghost text on an empty box). | Ghost text Implemented, tested with stubs; typeahead rows Implemented, untested; neither tried interactively |
| PR-06 | Explain mistakes in the user's explanation language and track recurring ones per language. | Verified |
| PR-07 | Recommend, never impose, an assistance level from observed progress. | Verified (unit) |
| PR-08 | Provide an independent Challenge mode with exercises and assessment. | Verified (offline and live e2e) |
| PR-09 | Protect professional terminology and keep professional proficiency separate from general proficiency. | Terminology protection Verified; separate professional proficiency Planned |
| PR-10 | Support several learning languages and regional variants (en-GB vs en-US) independently. | Verified |
| PR-11 | Work with the host's own model by default, so English Buddy holds no credential. | Verified (`-p`): the e2e runs use `$.model.complete` |
| PR-12 | Send no telemetry, ever; disclose every destination prompt text may reach. | Verified |
| PR-13 | Store data locally with restrictive permissions, bounded retention, export and deletion. | Verified |
| PR-14 | Say honestly what each platform and provider cannot do. | Verified for languages and providers; per-platform reporting Planned |
| PR-15 | Build, test and install reproducibly through the Nix flake, installing nothing globally on the host. | Verified (`nix build`, `nix flake check`, `nix develop`) |

## 5. Scope

In scope for 2.0: the Rust core and CLI (`ebuddy`), the Claude Code mod, providers `host`, `anthropic`, `openai_compatible`, `mock`, and the clipboard workflow `ebuddy transform` for hosts without interception.

Out of scope for 2.0: normal Claude Desktop chat (Blocked, `specs/PLATFORM_INTEGRATIONS.md`), browser extensions, OpenCode and ChatGPT adapters (Planned for later, gated on verification), mobile, cloud sync, accounts, any server operated by the project.

## 6. Principles

1. The user decides. The engine recommends; it never changes assistance level, mode or context on its own.
2. Fail open. Any failure submits the user's original prompt unchanged.
3. Local first. Nothing leaves the device except the provider call the user configured, and that is disclosed.
4. Form, not content. Rewrites change wording, never the task.
5. Honest capability reporting. Unsupported is said plainly, never emulated badly.

## 7. Success measures (local only, never reported anywhere)

| ID | Measure | Target |
|---|---|---|
| SM-1 | Rewrites the user later disables or overrides (`mode off` within 5 prompts of a rewrite) | Shown to the user in `/buddy status`, no target (Planned: not computed yet) |
| SM-2 | Prompts where a protected span changed | 0 (any occurrence is a defect, AT-012, AT-034) |
| SM-3 | p95 added latency on `prompt.submit` | Within NFR-001 |
| SM-4 | Recurring concept count per language trending down over 30 days | Displayed in `/buddy progress` |

These are computed on the device and shown to the user; they are never transmitted (NFR-020).

## 8. Key risks

| Risk | Consequence | Mitigation |
|---|---|---|
| Mods are early access; the API may change | Adapter breaks | Pin the tested Claude Code version; contract tests (`specs/TEST_STRATEGY.md`) |
| Managed policy disables mods | No interception | Detect and report (FR-092, Planned); clipboard workflow (`ebuddy transform`) |
| Rewriting model alters meaning | Wrong task executed | ADR-0002 checks, protected spans, review mode |
| Prompt text stored locally | Local exposure of secrets | 0600 files, retention, `store_text` toggle, delete |
| Model cost on the user's account | Unexpected spend | Disclosed in `/buddy status` and `/buddy capabilities` |
