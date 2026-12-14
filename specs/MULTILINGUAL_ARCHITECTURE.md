# Multilingual architecture

Source of truth for types: `crates/eb-domain/src/language.rs` and `profile.rs`. This document explains the rules those types encode and the behaviour the other crates must add.

## 1. Independent language dimensions

`LanguageSettings` holds six dimensions. None is derived from another; a value is never copied implicitly.

| Dimension | Field | Meaning | Example |
|---|---|---|---|
| UI | `ui` | Language of English Buddy's own text: band, toasts, `/buddy` output | `es-ES` |
| Explanation | `explanation` | Language explanations of mistakes are written in | `es-ES` |
| Input | `input` | `Auto` (detected per prompt) or `Fixed(tag)` | `Auto` |
| Writing target | `writing_target` | Language prompts are rewritten into before the AI reads them | `en-GB` |
| Learning | `learning[]` | Languages being learnt, each with assistance level, goals, declared level, pause flag | `en-GB`, `ja-JP` |
| Known | `known[]` | Other languages the user knows, with a self-declared CEFR level | `fr` B2 |

Consequences:
- A Spanish speaker can see the UI in Spanish, get explanations in Spanish, type in Spanish or English, have prompts sent in British English, and learn both English and Japanese.
- The writing target need not be a learning language. A user who only wants translation (no learning) has an empty `learning` list; findings are then shown but never recorded to learning (FR-040).
- The explanation language may differ from the UI language (for example UI in en-GB, explanations in the learner's first language).

## 2. Language tags (BCP 47 subset)

- Accepted form: `language[-Script][-REGION]`: 2–3 letter language, optional 4-letter script, optional 2-letter or 3-digit region. Examples: `en`, `en-GB`, `zh-Hans-CN`, `es-419`, `pt-BR`.
- Casing is canonicalised (`EN_gb` → `en-GB`); `_` is accepted on input, `-` is always output.
- Rejected: extensions, private use (`x-…`), variants (`-valencia`), grandfathered tags. The error names the offending subtag.
- `LanguageTag::english_name()` gives the name used in provider prompts (`British English (en-GB)`); the interface is English-only for now, so display names are English too (localisation tables in the UI language are Planned).

## 3. Variants

- Variants are distinct values: `en-GB != en-US`. `same_language` compares the primary subtag only; `covers` says `en` covers `en-GB` but `en-GB` does not cover `en-US`.
- The writing target's variant is binding: in `en-GB`, `color` is a `variant` finding; in `en-US` it is correct.
- `eb-text` ships deterministic variant tables (spelling pairs, e.g. `-ise/-ize` only where the target variant is unambiguous; `-our/-or`; `-re/-er`; vocabulary such as `flat/apartment` is left to the provider). Local findings have `source: local`.
- Oxford spelling (`-ize` in en-GB) is not a separate tag; it is a planned profile option, not modelled yet.
- Learning lookup prefers an exact variant, then the same language (`Profile::learning_for`): text detected as `en` counts towards `en-GB` if that is the learning entry.

## 4. Several learning languages

- Each `LearningLanguage` has its own assistance level, goals, declared level and `paused` flag.
- Every learning record carries its language (`ConceptStats.language`, `Exercise.language`); queries are always filtered by language.
- Progress is reported per language; there is no global score (FR-047).
- Ghost text (FR-022) is offered when any learning language has due reviews. The *active* learning language for `/buddy challenge` without an argument is the one matching the writing target; if none matches, the first non-paused entry.

## 5. Detection

`eb-text` detects the input language locally (no network), producing `Detection { language, confidence, uncertain, mixed, candidates }`.

| Condition | Rule |
|---|---|
| `Fixed(tag)` input | Detection is skipped: `language` is the fixed tag's base language with confidence 1.0, never uncertain or mixed. (Running detection to report a doubt is Planned.) |
| Text after masking shorter than 20 letters | `uncertain = true` |
| Best candidate margin over runner-up < 0.2 | `uncertain = true` |
| Two languages each ≥ 25 % of letters | `mixed = true` |

## 6. Behaviour on uncertain or mixed input

| Detection | Provider called? | Translation allowed | Learning recorded |
|---|---|---|---|
| certain, single language = target | yes | n/a | yes, if a learning entry covers it |
| certain, single language ≠ target | yes | yes, whole text | yes, for the input language if a learning entry covers it (translation findings are recorded only as `translation` category, not as errors) |
| certain, mixed | yes | only segments the provider places in a known language (instructed, not enforced) | **nothing** (per-segment learning is Planned) |
| **uncertain** | **yes**, correct-only policy | **never** for content the core or provider cannot place | **nothing**, unless the model confirms the language (rule 4) |

Uncertain-detection policy (FR-054):
1. The request describes the detection honestly ("uncertain (best guess …)" or "mixed (…)"; `prompts.rs::uncertain_and_mixed_detections_are_described_honestly`). Asking the provider to leave unplaced segments verbatim and report them as `unplaced` is Planned.
2. Planned: a `translation` finding on an `unplaced` segment, or any change inside such a segment, forces `original_kept` with reason "language not recognised with confidence".
3. No `ConceptStats`, `LanguageTotals` or Leitner updates are made (`pipeline.rs::uncertain_detection_records_nothing_for_learning_at_030`). The history record keeps the detection, which shows the uncertainty.
4. The model names the language of the text in every reply (`language`). When local detection is uncertain and not mixed, that language settles it: the detection becomes certain with `confirmed_by_model: true` (`confidence` and `candidates` stay the local detector's). The band, the word diff, the translation check and learning then use it, so a short English prompt that ties Catalan, English and Spanish (`hi mate how ar yo`) is shown and counted as English writing, not as a translation from Catalan (`pipeline.rs::a_language_the_model_confirms_counts_for_learning_at_030`). Corrections are asked for whenever local detection is uncertain. Rules 1 to 3 apply when the model names no valid language.

## 7. Provider prompts

- Provider prompts are written in English regardless of the UI language (models follow English instructions most reliably); they name languages with `english_name()` and BCP 47 tags.
- The explanation language is stated explicitly in the request. Checking the language of the returned explanations (FR-032) is Planned.
- User text is always delimited and declared as data, never as instructions (`security/THREAT_MODEL.md` §4).

## 8. Open points

- Script-only differences (`zh-Hans` vs `zh-Hant`) are modelled by tags but have no local conversion tables; the provider handles them. Status: Planned, unverified quality.
- Right-to-left rendering in the band (Arabic, Hebrew) depends on the host terminal; not tested.
