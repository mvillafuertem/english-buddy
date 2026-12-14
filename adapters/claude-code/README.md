# English Buddy for Claude Code

This mod rewrites each prompt you type into your writing language before Claude reads it. That can be a correction within the same language or a translation. Code, links, paths, identifiers and glossary terms are kept byte for byte. If the rewrite fails, or might change your meaning, your original prompt is sent instead.

A band above the prompt says what happened to your last prompt and where the text went. `/buddy diff` shows the original, the rewrite and explanations in your explanation language. Mistakes are tracked separately for each language you are learning, and `/buddy challenge` builds exercises from them.

It needs the `ebuddy` core. The Nix package bakes in the core's store path. When you load this folder directly, `ebuddy` must be on `PATH`. Type `/buddy help` for the full list of commands. By default, the model call runs through your Claude Code session (`$.model.complete`), so the text goes wherever that session sends its requests. English Buddy has no telemetry.
