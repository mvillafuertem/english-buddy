# ADR-0002: Intent preservation policy for automatic rewrites

- Status: Accepted (2026-12-14)

## Decision

1. Automatic rewriting is limited to form: grammar, spelling, phrasing, and translation into the target language. Code, commands, identifiers, paths, URLs and structured data are masked before transformation and restored byte-for-byte afterwards.
2. If the transformer reports doubt that the meaning, a constraint or the intent is preserved, the **original** prompt is submitted, with a visible note explaining why.
3. Every rewrite stores the original, the transformed text and the diff locally, so the user can inspect them. The transcript no longer contains the original (ADR-0001). Retention is configurable and deletion is supported (AT-032).
4. Users can switch automatic transformation off, or choose original submission or other modes (AT-005).

## Rejected alternative

Silent replacement with no record. One of the reference projects does this. We rejected it because it violates "never silently change the user's intent" and makes the original unrecoverable.
