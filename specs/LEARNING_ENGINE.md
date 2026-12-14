# Learning engine (`eb-learning`)

Pure logic over `eb-domain::learning` types: no I/O, no clock (callers pass timestamps). Persistence is `eb-storage`'s job; exercise generation and grading beyond the offline ones are the provider's. Section numbers are cited from code (`§2`, `§4`, `§6`); keep them stable.

Constants below are the values in `crates/eb-learning/src/*.rs` at the time of writing. They are judgement calls, not calibrated; the code is authoritative and this table must be updated with it.

## 1. Inputs

A `TransformOutcome` contributes to learning only when all of these hold (FR-040, FR-054):
- `detection.uncertain` is false;
- `Profile::learning_for(detected)` returns an entry that is not paused;
- the finding does not overlap a glossary term or other protected span (FR-062).

Per accepted prompt: `LanguageTotals.words += prose words of the original after masking`, `prompts += 1`, and each finding updates its concept (§3) and, if it counts (§6), its category total.

## 2. Concepts and categories

- A **concept** is a stable kebab-case key (`article-before-countable-noun`, `third-person-s`) supplied by the provider and normalised by the core (lowercase, `[a-z0-9-]`, ≤ 64 chars); malformed keys fall back to `<category>-other`.
- **Categories** (`FindingCategory`): `grammar`, `spelling`, `punctuation`, `vocabulary`, `phrasing`, `register`, `variant`, `translation`. All but `translation` are reported as skills.
- Concepts are per language: the same key in `en-GB` and `ja-JP` is two records, never merged (`schedule::observe` ignores stats of another language).

## 3. Spaced review (Leitner)

| Box | 1 | 2 | 3 | 4 | 5 |
|---|---|---|---|---|---|
| Interval until due | 1 day | 2 days | 4 days | 8 days | 16 days |

1. A new concept enters box 1, due in 1 day.
2. A recurrence in real writing increments `count`, sends it back to box 1, due in 1 day, and replaces the stored example and explanation.
3. A review (Challenge assessment) moves it up one box (max 5) when correct, to box 1 when wrong; due after the new box's interval. `last_seen` is not changed by reviews.
4. Promotion from writing alone (`decay_unseen`): the box earned is `1 + words_since_last_seen / 2,000`, capped at 5; it never demotes. Absence is weak evidence; the threshold is a judgement call.
5. `due_reviews` counts concepts with `due_at <= now` in non-paused languages.

## 4. Assistance levels and recommendations

| Level | Live typeahead | Explanations while writing | Challenge |
|---|---|---|---|
| `full` | on | every finding | available |
| `guided` | on | short hints; full text for recurring concepts | available |
| `independent` | off | after submission, on request (`/buddy explain`) | available |
| `challenge` | off | none | exercises and assessment |

Auto rewriting follows the transformation mode in every level; assistance only changes what the *learner* is shown.

Recommendations (`progress::recommend`, FR-044) move one step at a time and are **never applied**; the user decides with `/buddy set assistance <lang> <level>` (or `ebuddy set assistance …`).

| Suggestion | Condition |
|---|---|
| Less assistance (`full→guided→independent→challenge`) | overall rate < 2.0 per 100 words **and** improving since the checkpoint **and** confidence ≥ medium |
| More assistance (reverse direction) | overall rate > 6.0, or worsening since the checkpoint, with confidence ≥ low |
| None | otherwise, or insufficient confidence |

A trend is real only when the change exceeds ±10 % and both the checkpoint and the window since have ≥ 300 words.

## 5. Proficiency estimates

Per language and skill category, a smoothed rate of errors per 100 words, rounded to one decimal:

```
rate = (errors + α) / (words + β) × 100        α = 0.5 pseudo-errors, β = 100 pseudo-words
```

The overall rate uses α × 7 (number of skill categories). The prior is weak: it stops a handful of words producing 0 or 50 per 100 words and is outweighed after a few hundred words.

| Words observed | `Confidence` | Shown |
|---|---|---|
| < 300 | `insufficient` | no rate (`None`), "not enough writing yet" |
| 300–1,499 | `low` | rate, marked low confidence |
| 1,500–4,999 | `medium` | rate; `estimated_level` allowed |
| ≥ 5,000 | `high` | rate; `estimated_level` allowed |

`estimated_level` maps the overall rate to CEFR (≥ 12 → A1, 8–12 → A2, 5–8 → B1, 3–5 → B2, 1.5–3 → C1, < 1.5 → C2). It is always labelled "rough estimate from error rates, not a CEFR assessment". `NATIVE` is never estimated.

## 6. Severity: error versus style

| `Severity` | Counted in rates | Tracked as concept |
|---|---|---|
| `error` (objectively wrong) | yes | yes |
| `unnatural` (correct but not fluent) | yes | yes |
| `style` (preference, register) | no | yes, ranked below errors in reports |

`translation` findings are never counted: translating is a service, not a mistake. `register` concepts are treated as style-like in reports because `ConceptStats` keeps no severity.

## 7. Challenge mode

Challenge is independent of the transformation mode and of the conversation: `/buddy challenge` and `/buddy answer` run as mod command handlers, start no model turn in the session, and add nothing to the transcript (AT-011).

| `ExerciseKind` | Offline (no provider) |
|---|---|
| `rewriting`: rewrite one of the user's own past fragments | **yes** (`exercise::offline_exercise`: most overdue concept with an example and correction) |
| `grammar`, `vocabulary`, `translation`, `free_writing`, `professional`, `conversation`, `reading` | provider only (`challenge.prepare` → model → `challenge.finish`) |

Without arguments the language is the active learning language (`MULTILINGUAL_ARCHITECTURE.md` §4) and the kind is `rewriting` when concepts are due, else provider-generated `grammar` targeted at the top concepts. Instructions are localised into the explanation language by the core.

## 8. Assessment

- Offline: normalised comparison (case, whitespace, final punctuation ignored); exact match scores 100; otherwise a Dice token overlap (characters for unspaced scripts such as Japanese and Chinese), capped at 99. Targets count as mastered at ≥ 90.
- Provider: `score`, `summary` (explanation language), `findings`, `mastered`.
- Assessments move Leitner boxes (§3) but never change writing error rates (exercise text is not natural writing).

## 9. Professional track

Planned (not implemented): findings made while a professional context is active go to a separate per (language, context) track, with its own totals and estimates; general estimates exclude them (`PROFESSIONAL_CONTEXTS.md` §4). Today all findings feed the per-language track.

## 10. Out of scope

No streaks, leaderboards, notifications outside Claude Code, or sharing of progress.
