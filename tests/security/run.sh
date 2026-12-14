#!/usr/bin/env bash
# Security checks (AT-019, AT-025–028). Run inside `nix develop`, after
# `cargo build -p ebuddy`. Prints one PASS/FAIL line per check and leaves raw
# reports in target/security/.
#
# Usage: tests/security/run.sh
set -uo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
cd "$repo"
out=$repo/target/security
mkdir -p "$out"
bin=$repo/target/debug/ebuddy
fail=0
check() { if "${@:2}"; then echo "PASS  $1"; else echo "FAIL  $1"; fail=1; fi; }

# Advisories, licences, bans and sources for every crate in Cargo.lock.
check "cargo audit: no known vulnerabilities" bash -c "cargo audit --json >'$out/cargo-audit.json' 2>'$out/cargo-audit.err' || cargo audit >'$out/cargo-audit.txt' 2>&1; cargo audit -q >'$out/cargo-audit.txt' 2>&1"
check "cargo deny: advisories, licences, bans, sources" bash -c "cargo deny --offline check >'$out/cargo-deny.txt' 2>&1 || cargo deny check >'$out/cargo-deny.txt' 2>&1"
check "osv-scanner: no known vulnerabilities in Cargo.lock" bash -c "osv-scanner scan --lockfile Cargo.lock >'$out/osv.txt' 2>&1"
check "gitleaks: no secrets in the working tree" bash -c "gitleaks dir . --no-banner --redact -v >'$out/gitleaks.txt' 2>&1"

# SBOM (CycloneDX) for the whole workspace.
check "SBOM generated" bash -c "cargo cyclonedx --format json --all >'$out/sbom.txt' 2>&1 && mkdir -p security/SBOM && sed \"s|\$PWD|/src/english-buddy|g\" apps/ebuddy/ebuddy.cdx.json >security/SBOM/ebuddy.cdx.json && find crates apps -name '*.cdx.json' -delete"

# The binary needs no network for anything but HTTP providers: run a full
# transform round trip, status, progress and export with networking denied
# by the kernel sandbox (macOS) or a network namespace (Linux, if allowed).
data=$(mktemp -d)
export EB_DATA_DIR=$data
"$bin" init --target en-GB --explain es-ES --learn en-GB --provider host --force >/dev/null
canary="CANARY-$$-SECRET quiero que revises esto"
rpc() { printf '%s' "$1" | "$bin" rpc; }
case "$(uname)" in
  Darwin) nonet=(sandbox-exec -p '(version 1)(allow default)(deny network*)') ;;
  Linux) if unshare -rn true 2>/dev/null; then nonet=(unshare -rn); else nonet=(); fi ;;
esac
if [[ ${#nonet[@]} -gt 0 ]]; then
  prep=$(printf '{"v":1,"method":"transform.prepare","params":{"text":"%s"}}' "$canary" | "${nonet[@]}" "$bin" rpc 2>"$out/stderr-prepare.txt")
  pending=$(python3 -I -c 'import json,sys; print(json.dumps(json.loads(sys.argv[1])["result"]["pending"]))' "$prep")
  reply='{"text":"CANARY-'$$'-SECRET I would like you to review this","intent_preserved":true,"confidence":0.9,"findings":[]}'
  fin=$(python3 -I -c 'import json,sys; print(json.dumps({"v":1,"method":"transform.finish","params":{"pending":json.loads(sys.argv[1]),"completion":{"ok":True,"text":sys.argv[2]}}}))' "$pending" "$reply" | "${nonet[@]}" "$bin" rpc 2>"$out/stderr-finish.txt")
  check "no network: host-delegated round trip works with networking denied" grep -q '"rewritten"' <<<"$fin"
  nonet_reads() {
    printf '{"v":1,"method":"progress.get"}' | "${nonet[@]}" "$bin" rpc | grep -q '"result"' &&
      "${nonet[@]}" "$bin" export >/dev/null
  }
  check "no network: status/progress/export work with networking denied" nonet_reads
else
  echo "SKIP  no-network sandbox unavailable on this host"
fi

# No prompt text in logs: ebuddy writes no log files, and stderr never echoes
# prompt text, even on errors.
printf '{"v":1,"method":"transform.finish","params":{"pending":{"bad":"%s"},"completion":{"ok":true,"text":"x"}}}' "$canary" | "$bin" rpc >"$out/err-response.json" 2>"$out/stderr-error.txt"
check "no log files are written to the data directory" bash -c "! find '$data' -type f ! -name 'buddy.sqlite3*' ! -name 'profile.json' | grep -q ."
check "stderr never contains prompt text" bash -c "! grep -qh 'CANARY' '$out'/stderr-*.txt"
check "data directory is private (0700) and files 0600" bash -c \
  "[[ \$(stat -c %a '$data' 2>/dev/null || stat -f %Lp '$data') == 700 ]] && ! find '$data' -type f -perm -004 | grep -q . && ! find '$data' -type f -perm -040 | grep -q ."

# Static network inventory: only the two HTTP providers may open connections.
check "only eb-providers' HTTP module reaches the network" bash -c \
  "! grep -rlE 'ureq::|TcpStream|UdpSocket|reqwest|hyper::' crates apps --include=*.rs | grep -vE 'crates/eb-providers/src/(http|anthropic|openai|testutil)\.rs' | grep -q ."
# Tracked files only: Claude Code writes its own API types (which mention its
# own telemetry) under adapters/claude-code/.claude-plugin/types/, ignored by git.
check "no telemetry or analytics code" bash -c "! git ls-files -z -- 'crates/*.rs' 'apps/*.rs' 'adapters/*.ts' 'adapters/*.tsx' | xargs -0 grep -niE 'telemetry|analytics|sentry|posthog|segment\.io' | grep -viE 'no telemetry|no_telemetry|telemetry: false|\"telemetry\"|telemetry\b.*(none|false)' | grep -q ."

rm -rf "$data"
exit $fail
