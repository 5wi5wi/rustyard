#!/usr/bin/env bash
# Sets the workspace version in Cargo.toml and Cargo.lock.
# semantic-release runs this before it commits and tags a release.
set -euo pipefail

version=${1:?usage: scripts/set-version.sh <version>}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] || { echo "not a version: $version" >&2; exit 1; }

cd "$(dirname "$0")/.."
# Only the line under [workspace.package] starts with `version =`.
perl -0pi -e 's/^version = "[^"]*"/version = "'"$version"'"/m' Cargo.toml
grep -q "^version = \"$version\"" Cargo.toml
cargo update --workspace --quiet
