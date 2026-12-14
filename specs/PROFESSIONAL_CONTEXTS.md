# Professional contexts

Type: `eb_domain::ProfessionalContext`. A context describes a field of work (industry, profession, role, domain), its register (`formality`, `style_notes`, `examples`, `objectives`) and its protected terminology (`glossary`).

## 1. Requirements

| ID | Requirement | Status |
|---|---|---|
| PC-01 | Any number of contexts may exist; at most one is active (`active_context`); `None` means general writing. | Verified (`pipeline.rs::glossary_terms_are_never_penalised_at_031_013`) |
| PC-02 | `/buddy context <id>` activates a context and `/buddy context none` deactivates (also `ebuddy set context …`). Contexts are listed, added from a JSON file and removed with `ebuddy context list`, `add <file>`, `remove <id>`; `ebuddy set glossary <term>` (or `/buddy set glossary …`) adds a term to the active context. Listing and editing terms from `/buddy context` is Planned. | Implemented, untested |
| PC-03 | Glossary terms of the active context are masked as protected spans before any provider call and restored byte-for-byte (FR-004, FR-061). | Verified |
| PC-04 | Terminology is never penalised: a finding whose `original` overlaps a glossary term is dropped before display and before learning. Counting the drops for diagnostics is Planned. | Verified |
| PC-05 | Formality, style notes, objectives and examples are sent to the provider as constraints, delimited as data. | Verified (unit: `prompts.rs::transform_request_includes_the_professional_context_and_glossary`) |
| PC-06 | Professional proficiency is tracked separately from general proficiency (§4). | Planned (not implemented) |
| PC-07 | Contexts are global to the user profile, not per project or repository. | Implemented (one profile per data directory) |

## 2. Glossary matching

| Rule | Detail |
|---|---|
| Case | `case_sensitive: true` matches exact case only (`PSD2`, `AWS`); otherwise Unicode case-insensitive. |
| Boundaries | Whole-word match at Unicode word boundaries; multi-word terms match with any single run of whitespace between words. |
| Inflection | Not inferred. `chargeback` does not protect `chargebacks`; the user adds the plural if wanted. Rationale: guessing inflections in many languages would protect text the user did not ask to protect. |
| Overlap | The longest match wins; overlapping protected spans (glossary vs code) merge into one span. |
| Language | Glossary terms are protected whatever language surrounds them, including during translation: a term stays verbatim in the translated prompt. |
| Limits | ≤ 500 terms per context, ≤ 100 characters per term (to be added to `validate()`). |

## 3. Technical terminology outside the glossary

Even without a context, identifiers, commands, paths, URLs and code are protected spans (FR-004). Beyond that, the provider is instructed that domain jargon, product names and accepted technical English in other languages (e.g. "hacer un merge") are not mistakes. Any finding on a protected span is discarded (AT-031). Remaining false positives are handled by the user adding the term to a glossary; there is no global "ignore" list in 2.0.

## 4. General vs professional proficiency

| Track | Fed by | Reported in |
|---|---|---|
| General (per language) | Findings with no active context | `/buddy progress [<lang>]` |
| Professional (per language × context), Planned | Findings while a context is active; `professional` Challenge exercises | `/buddy progress <lang> --context <id>` (Planned) |

- Both tracks use the same estimators (`LEARNING_ENGINE.md` §5) and confidence tiers, computed independently. A user may be `high`-confidence B2 in general English and `insufficient` in a new professional context.
- Leitner concepts are shared per language (a grammar concept is the same mistake in any context), but the counts per track are kept separately.
- Register findings (`register` category) are only counted in the professional track when the context sets a formality; otherwise they are style.

## 5. Multiple contexts

- Switching context takes effect at the next prompt (profile read per call).
- A prompt is processed under exactly one context (or none). Storing the context id in the outcome is Planned (`TransformOutcome` has no context field yet).
- Deleting a context keeps its history records but removes its glossary from future protection; its professional track remains in export until data deletion.

## 6. Safety

Glossary entries, notes and examples come from the user's profile, but are still untrusted text inside a provider prompt: they are delimited, length-capped and never interpreted as instructions (`security/THREAT_MODEL.md` §5). A glossary term cannot widen what is protected beyond literal matching (no regular expressions in 2.0), so a malicious glossary cannot mask the whole prompt to dodge review; at worst it causes `skipped` (nothing left after masking), which is visible.
