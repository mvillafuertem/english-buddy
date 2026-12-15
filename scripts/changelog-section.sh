#!/usr/bin/env bash
# Prints the entries of one CHANGELOG.md section, without its heading or the
# blank lines around it: a version (`0.2.0`) or `Unreleased`. Fails when the
# section is missing or empty. The release workflow uses it for the notes.
set -euo pipefail

section=${1:?usage: scripts/changelog-section.sh <version|Unreleased> [file]}
file=${2:-CHANGELOG.md}

awk -v want="## [$section]" '
  index($0, want) == 1 { found = 1; next }
  found && (/^## / || /^\[[^]]+\]: /) { exit }
  found { lines[++n] = $0 }
  END {
    first = 1; while (first <= n && lines[first] ~ /^[[:space:]]*$/) first++
    last = n;  while (last >= first && lines[last] ~ /^[[:space:]]*$/) last--
    if (first > last) exit 1
    for (i = first; i <= last; i++) print lines[i]
  }
' "$file" || { echo "changelog-section: no entries for [$section] in $file" >&2; exit 1; }
