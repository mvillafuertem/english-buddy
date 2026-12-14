#!/usr/bin/env bash
# Usage: inspect.sh <session_id> — summarises a PoC transcript (read-only).
T=~/.claude/projects/<encoded-poc-dir>/$1.jsonl
[ -f "$T" ] || { echo "no transcript $T"; exit 0; }
echo "== user/assistant/system entries"
jq -c 'select(.type=="user" or .type=="assistant" or .type=="system") | {type, isMeta, subtype, content:(.message.content // .content | if type=="string" then .[0:300] elif type=="array" then (map(.text // .content // .type)|tostring|.[0:300]) else tostring end)}' "$T"
echo "== canary occurrences per entry type"
while IFS= read -r line; do t=$(jq -r .type <<<"$line"); c=$(grep -o 'CANARY-[12]' <<<"$line" | sort | uniq -c | tr '\n' ' '); [ -n "$c" ] && echo "$t: $c"; done < "$T"
echo "== attachments"
jq -c 'select(.type=="attachment") | .attachment | {type, hookName, content: ((.content // .stdout // "")|tostring|.[0:200])}' "$T"
