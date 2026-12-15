# Language profiles

The profile is `profile.json` in the data directory (`shared/contracts/RPC.md`). Its schema is `eb_domain::Profile`; unknown fields are rejected (`deny_unknown_fields`), so a typo or an injected `"telemetry": true` fails validation instead of being ignored.

## 1. Lifecycle

| ID | Requirement | Status |
|---|---|---|
| LP-01 | With no `profile.json`, the core uses `Profile::starter()` in memory (all dimensions en-GB, one learning language en-GB, mode `auto`, provider `host`, store_text on, retention 90 days, `scripted_prompts` off) and writes it on the first settings change or `ebuddy init`. `/buddy status` says when starter settings are in use. A one-time onboarding band is Planned (UX-20). | Implemented, untested (onboarding band Planned) |
| LP-02 | Every change (`settings.set` over RPC, `ebuddy set` on the CLI, `ebuddy init`, `ebuddy context add`) validates with serde plus `Profile::validate()`; on any error nothing is written and every problem is returned. There is no RPC method that writes a whole profile. | Verified (`crates/eb-domain/src/profile.rs::validate_reports_every_problem`, `crates/eb-storage/src/profile.rs::invalid_profile_is_not_saved`) |
| LP-03 | Writes are atomic (temp file, `fsync`, rename) and 0600. | Verified (`crates/eb-storage/src/profile.rs::round_trip_is_atomic_and_private`) |
| LP-04 | `version` must equal `PROFILE_VERSION` (1). Future versions migrate forward explicitly; an unknown version is refused, never guessed. | Implemented, untested |
| LP-05 | The profile is read on every RPC call (one process per request), so changes from another session apply at the next prompt. | Implemented (by design of the one-shot process) |

## 2. Example

```json
{
  "version": 1,
  "languages": {
    "ui": "es-ES",
    "explanation": "es-ES",
    "input": { "kind": "auto" },
    "writing_target": "en-GB",
    "learning": [
      { "tag": "en-GB", "assistance": "guided", "goals": ["technical writing"], "declared_level": "B2" },
      { "tag": "ja-JP", "assistance": "challenge", "goals": ["JLPT N4"], "declared_level": "A2", "paused": false }
    ],
    "known": [ { "tag": "ca", "level": "C1" } ]
  },
  "contexts": [
    {
      "id": "payments",
      "name": "Payments engineering",
      "industry": "fintech",
      "formality": "neutral",
      "glossary": [
        { "term": "PSD2", "case_sensitive": true },
        { "term": "chargeback", "note": "keep in English" }
      ],
      "style_notes": ["Prefer active voice"]
    }
  ],
  "active_context": "payments",
  "mode": "auto",
  "project_modes": { "/Users/me/work/payments-api": "off" },
  "provider": { "kind": "host", "model": "haiku", "min_confidence": 0.6, "timeout_ms": 8000 },
  "privacy": { "store_text": true, "retention_days": 90 },
  "scripted_prompts": false
}
```

## 3. Field rules

| Field | Rule |
|---|---|
| `languages.*` tags | BCP 47 subset (`MULTILINGUAL_ARCHITECTURE.md` §2) |
| `languages.input` | `{ "kind": "auto" }` or `{ "kind": "fixed", "tag": "…" }` |
| `languages.learning` | No duplicate tags (validated). `en-GB` and `en-US` may both be present: they are separate tracks. |
| `languages.known[].level` | `A1`…`C2` or `NATIVE` |
| `learning[].assistance` | `full`, `guided`, `independent`, `challenge` (`LEARNING_ENGINE.md` §4) |
| `contexts[].id` | 1–64 chars of `[a-z0-9-]`, unique |
| `active_context` | Must name an existing context or be absent |
| `mode` | `auto`, `review`, `off`: English Buddy's own level, under session, project and user (ADR-0003) |
| `project_modes` | project root (absolute path) → `auto`, `review` or `off`; written by `/buddy mode <mode> --project`; left out when empty |
| `provider.kind` | `host`, `anthropic`, `openai_compatible`, `mock` |
| `provider.base_url` | Only for `openai_compatible`/`anthropic`; HTTPS, or HTTP on loopback only; no userinfo, query or fragment (Planned validation, not yet in `validate()`) |
| `provider.min_confidence` | 0–1 (validated) |
| `privacy.retention_days` | Days of history to keep; records are purged after each recorded transformation. 0 is meant to keep no history beyond the call that created it (only learning aggregates remain); this is untested |
| `provider.timeout_ms` | Default 8,000 ms; the hold on the submit path (FR-014) |
| `scripted_prompts` | `false` by default: prompts with origin `sdk` (`claude -p`, SDK hosts) are skipped |

Gaps between this table and `Profile::validate()` today: `base_url` rules (enforced by `eb-providers` when a request is built, not at validation) and glossary term length (≤ 100 chars, ≤ 500 terms per context) are not yet validated.

## 4. Commands that change the profile

| Command | Effect |
|---|---|
| `ebuddy init --target … --explain … --learn … [--ui …] [--provider …] [--force]` | Creates or replaces the profile |
| `/buddy set <key> <value>`, `ebuddy set <key> <value>` | Changes one setting; `ebuddy set keys` lists the keys (`target`, `explain`, `ui`, `input`, `learn`, `unlearn`, `pause`, `resume`, `assistance`, `mode`, `context`, `glossary`, `store_text`, `retention_days`, `scripted_prompts`, `provider`, `model`, `base_url`, `min_confidence`) |
| `/buddy context <id>` · `none` | Switches professional context (`PROFESSIONAL_CONTEXTS.md`) |
| `ebuddy context list`, `add <file>`, `remove <id>` | Manages contexts |
| `/buddy mode [auto` · `review` · `off` · `default] [--project]` | Sets the mode for this session or, with `--project`, for the session's project (ADR-0003) |

`provider` and `base_url` can be changed only from the CLI: `settings.set` over RPC refuses them (SEC-13). Assistance levels are set by the user (`set assistance <lang> <level>`); recommendations are shown, never applied. The `/buddy lang …` command family proposed earlier is not implemented; `set` covers it.

Every change reads the profile, modifies it, validates it and writes it atomically. Concurrent edits from two sessions: last writer wins; the second writer's change is complete, never merged field by field.

## 5. What the profile never contains

- Credentials or API keys (FR-071).
- Prompt text or history (that is in SQLite).
- Settings enabling telemetry (none exist, NFR-020).

## 6. Profile as an attack surface

A profile is user-controlled but may be edited by another tool or copied from elsewhere. Glossary terms, style notes and examples are inserted into provider prompts, so they are treated as data and delimited exactly like user text (`security/THREAT_MODEL.md` §5). A project-level profile (per repository) is intentionally **not** supported, so a hostile repository cannot change the provider, base URL or glossary.
