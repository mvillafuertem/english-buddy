#!/usr/bin/env bash
# Prepares a release: sets the version in Cargo.toml, Cargo.lock and the
# mod's plugin.json, dates the [Unreleased] entries of CHANGELOG.md, then
# commits and tags. Run it inside `nix develop`, from a clean tree on main.
# Pushing the tag runs .github/workflows/release.yml, which publishes the
# GitHub release with that CHANGELOG section as its notes
# (docs/DEVELOPMENT.md, "Releasing").
set -euo pipefail

version=${1:?usage: scripts/release.sh <major.minor.patch>}
fail() { echo "release: $*" >&2; exit 1; }

[[ $version =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] ||
  fail "not a semantic version: $version"
cd "$(git rev-parse --show-toplevel)"
[[ -z $(git status --porcelain) ]] || fail "the working tree is not clean"
! git rev-parse -q --verify "refs/tags/v$version" >/dev/null || fail "tag v$version already exists"

current=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)
newest=$(printf '%s\n%s\n' "$current" "$version" | sort -V | tail -n1)
[[ $version != "$current" && $newest == "$version" ]] || fail "$version is not newer than $current"
scripts/changelog-section.sh Unreleased | grep -q '^- ' ||
  fail "CHANGELOG.md has no entries under [Unreleased]"

repo=https://github.com/mvillafuertem/english-buddy
today=$(date -u +%F)
plugin=adapters/claude-code/.claude-plugin/plugin.json

sed -i "0,/^version = \"$current\"$/s//version = \"$version\"/" Cargo.toml
sed -i "s/^  \"version\": \"$current\",$/  \"version\": \"$version\",/" "$plugin"
sed -i "s/^## \[Unreleased\]$/## [Unreleased]\n\n## [$version] - $today/" CHANGELOG.md
sed -i "s|^\[Unreleased\]: .*$|[Unreleased]: $repo/compare/v$version...HEAD\n[$version]: $repo/compare/v$current...v$version|" CHANGELOG.md
cargo update --workspace --offline --quiet

grep -q "^version = \"$version\"$" Cargo.toml &&
  grep -q "^  \"version\": \"$version\",$" "$plugin" &&
  scripts/changelog-section.sh "$version" >/dev/null &&
  ! scripts/changelog-section.sh Unreleased >/dev/null 2>&1 ||
  fail "the version was not set everywhere; inspect with git diff"

git commit -qam "chore(release): $version"
git tag -a "v$version" -m "English Buddy $version"
echo "Tagged v$version. Publish with: git push <remote> HEAD:main && git push <remote> v$version"
