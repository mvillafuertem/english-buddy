#!/usr/bin/env bash
# Quality benchmark: runs every case in tests/bench/cases.json through a real
# Claude Code with the mod (the same path a typed prompt takes), then checks
# the text Claude received against the case's expectations. Needs `claude`
# signed in; spends a little on haiku. Nothing outside a throwaway data and
# working directory is touched.
#
# Usage: tests/bench/quality.sh [path/to/ebuddy]   (MOD_DIR= for the package)
# Writes a JSON report to $REPORT (default target/bench/quality.json).
set -euo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
bin=${1:-$repo/target/debug/ebuddy}
mod=${MOD_DIR:-$repo/adapters/claude-code}
model=${BENCH_MODEL:-haiku}
report=${REPORT:-$repo/target/bench/quality.json}
[[ -x $bin ]] || { echo "ebuddy binary not found at $bin"; exit 2; }

work=$(mktemp -d "${TMPDIR:-/tmp}/eb-bench.XXXXXX")
trap '[[ -n "${KEEP:-}" ]] || rm -rf "$work"' EXIT
export EB_DATA_DIR=$work/data
mkdir -p "$work/cwd" "$work/bin" "$(dirname "$report")"
ln -s "$bin" "$work/bin/ebuddy"
export PATH=$work/bin:$PATH

ebuddy init --target en-GB --explain es-ES --learn en-GB --provider host --force >/dev/null
ebuddy set scripted_prompts on >/dev/null
ebuddy set model "$model" >/dev/null

last_outcome() {
  ebuddy rpc <<<'{"v":1,"method":"last","params":{}}'
}

: >"$work/results.jsonl"
count=$(python3 -I -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["cases"]))' "$repo/tests/bench/cases.json")
for ((i = 0; i < count; i++)); do
  input=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["cases"][int(sys.argv[2])]["input"], end="")' "$repo/tests/bench/cases.json" "$i")
  before=$(last_outcome)
  # The reply to the prompt itself does not matter; one turn, no tools.
  (cd "$work/cwd" && claude -p --model "$model" --plugin-dir "$mod" --max-turns 1 \
    --disallowedTools=Bash,Edit,Write,Read,Glob,Grep,WebFetch,WebSearch,Task,NotebookEdit \
    "$input") >/dev/null 2>&1 || true
  after=$(last_outcome)
  python3 -I - "$repo/tests/bench/cases.json" "$i" "$before" "$after" >>"$work/results.jsonl" <<'PY'
import json, sys
case = json.load(open(sys.argv[1]))["cases"][int(sys.argv[2])]
before = (json.loads(sys.argv[3]).get("result") or {}).get("outcome") or {}
after = (json.loads(sys.argv[4]).get("result") or {}).get("outcome") or {}
problems = []
if not after or after.get("record_id") == before.get("record_id"):
    # Nothing recorded: the prompt was sent unchanged without a record.
    submitted, decision = case["input"], "no record"
else:
    submitted, decision = after.get("submit", ""), after["decision"]["kind"]
low = submitted.lower()
for s in case.get("exact", []):
    if s not in submitted:
        problems.append(f"protected text changed or missing: {s!r}")
for group in case.get("any_of", []):
    if not any(g.lower() in low for g in group):
        problems.append(f"expected one of {group}")
for s in case.get("absent", []):
    if s.lower() in low:
        problems.append(f"still contains {s!r}")
if case.get("same_as_input") and submitted != case["input"]:
    problems.append("a correct prompt was changed")
if len(submitted.split()) < case.get("min_words", 0):
    problems.append("rewrite too short (instruction followed instead of translated?)")
print(json.dumps({"id": case["id"], "kind": case["kind"], "decision": decision,
                  "submitted": submitted, "pass": not problems, "problems": problems},
                 ensure_ascii=False))
PY
  tail -1 "$work/results.jsonl" | python3 -I -c 'import json,sys; r=json.load(sys.stdin); print(("PASS " if r["pass"] else "FAIL ") + r["id"] + " (" + r["decision"] + ")" + ("" if r["pass"] else ": " + "; ".join(r["problems"])))'
done

python3 -I - "$work/results.jsonl" "$report" "$model" <<'PY'
import json, sys
rows = [json.loads(l) for l in open(sys.argv[1])]
passed = sum(r["pass"] for r in rows)
by_kind = {}
for r in rows:
    k = by_kind.setdefault(r["kind"], [0, 0]); k[0] += r["pass"]; k[1] += 1
json.dump({"model": sys.argv[3], "passed": passed, "total": len(rows),
           "by_kind": {k: f"{a}/{b}" for k, (a, b) in by_kind.items()}, "cases": rows},
          open(sys.argv[2], "w"), ensure_ascii=False, indent=2)
print(f"\n{passed}/{len(rows)} passed · " + ", ".join(f"{k} {a}/{b}" for k, (a, b) in by_kind.items()))
print(f"report: {sys.argv[2]}")
PY
