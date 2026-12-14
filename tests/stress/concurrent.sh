#!/usr/bin/env bash
# AT-037: several ebuddy processes on one data directory at once, as with
# several Claude Code sessions. 8 writers × 125 transformations (mock
# provider, recorded in the core) race 4 processes flipping a setting.
# Passes when every call succeeds, the database passes integrity_check with
# exactly 1,000 records, and profile.json is still valid JSON.
#
# Usage: tests/stress/concurrent.sh path/to/ebuddy   (run inside nix develop)
set -euo pipefail
export EB=${1:?usage: $0 path/to/ebuddy}
work=$(mktemp -d "${TMPDIR:-/tmp}/eb-stress.XXXXXX")
trap 'rm -rf "$work"' EXIT
export EB_DATA_DIR=$work/data
"$EB" init --target en-GB --explain es-ES --learn en-GB --provider mock --force >/dev/null

writer() {
  local i
  for i in $(seq 1 125); do
    "$EB" rpc <<<"{\"v\":1,\"method\":\"transform.prepare\",\"params\":{\"text\":\"Writer $1 sends sentence $i about the color.\",\"origin\":\"user\"}}" |
      { out=$(cat); grep -q "\"action\":\"done\"" <<<"$out" || echo "writer $1 call $i failed: ${out:0:200}"; }
  done
}
setter() {
  local i v
  for i in $(seq 1 100); do
    v=$([[ $((i % 2)) -eq 0 ]] && echo auto || echo review)
    "$EB" rpc <<<"{\"v\":1,\"method\":\"settings.set\",\"params\":{\"key\":\"mode\",\"value\":\"$v\"}}" |
      grep -q '"error"' && echo "setter $1 call $i failed"
  done
  return 0
}
export -f writer setter
failures=$( (for w in 1 2 3 4 5 6 7 8; do writer "$w" & done; for s in 1 2 3 4; do setter "$s" & done; wait) )

fail=0
[[ -z $failures ]] || { echo "$failures"; fail=1; }
integrity=$(sqlite3 "$EB_DATA_DIR/buddy.sqlite3" 'PRAGMA integrity_check;')
records=$(sqlite3 "$EB_DATA_DIR/buddy.sqlite3" 'SELECT count(*) FROM transforms;')
python3 -I -c 'import json,sys; json.load(open(sys.argv[1]))' "$EB_DATA_DIR/profile.json" || fail=1
[[ $integrity == ok ]] || { echo "integrity_check: $integrity"; fail=1; }
[[ $records == 1000 ]] || { echo "records: $records (expected 1000)"; fail=1; }
leftovers=$(find "$EB_DATA_DIR" -name '*.tmp' | wc -l | tr -d ' ')
[[ $leftovers == 0 ]] || { echo "temporary files left: $leftovers"; fail=1; }
if [[ $fail == 0 ]]; then echo "PASS  1,000 concurrent records, integrity ok, profile valid, no temporary files"; else echo FAIL; fi
exit $fail
