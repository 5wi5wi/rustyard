#!/usr/bin/env bash
# Checks that a pull request which changes only files under registry/ still
# fits the current main: it lays the pull request's changes over main's
# registry, merging modified files three ways, then validates the result.
#
# Usage: fits-main.sh <pull request number> <rustyard-registry binary>
# Run it from a clone of rustyardorg/rustyard whose `origin` is that
# repository, with `gh` signed in.
set -euo pipefail

pr=$1
bin=$2
repo=${GITHUB_REPOSITORY:-rustyardorg/rustyard}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# --depth would turn a full local clone into a shallow one.
depth=()
[ "$(git rev-parse --is-shallow-repository)" = true ] && depth=(--depth=1)

head=$(gh api "repos/$repo/pulls/$pr" --jq .head.sha 2> /dev/null)
git fetch -q ${depth[@]+"${depth[@]}"} origin main
main=$(git rev-parse FETCH_HEAD)
git fetch -q ${depth[@]+"${depth[@]}"} origin "$head"
base=$(gh api "repos/$repo/compare/$main...$head" --jq .merge_base_commit.sha)
git fetch -q ${depth[@]+"${depth[@]}"} origin "$base"

files=$(gh api "repos/$repo/pulls/$pr/files" --paginate --jq '.[] | [.status, .filename] | @tsv' 2> /dev/null)
if [ -z "$files" ]; then
  echo "Could not list the pull request's files."
  exit 1
fi

mkdir -p "$work/main" "$work/merged"
git archive "$main" registry | tar -x -C "$work/main"
git archive "$main" registry | tar -x -C "$work/merged"

ids=()
problems=()
while IFS=$'\t' read -r status f; do
  case "$status:$f" in
    added:registry/*)
      if git cat-file -e "$main:$f" 2> /dev/null; then
        problems+=("$f is already on main.")
        continue
      fi
      mkdir -p "$(dirname "$work/merged/$f")"
      git show "$head:$f" > "$work/merged/$f"
      if [[ $f =~ ^registry/apps/([a-z0-9-]+)\.toml$ ]]; then
        ids+=("${BASH_REMATCH[1]}")
      fi
      ;;
    modified:registry/*)
      git show "$base:$f" > "$work/base.toml"
      git show "$head:$f" > "$work/theirs.toml"
      if ! git merge-file -q "$work/merged/$f" "$work/base.toml" "$work/theirs.toml"; then
        problems+=("$f conflicts with main: merge main into the branch.")
      fi
      ;;
    *)
      problems+=("$f: only changes under registry/ can be checked this way.")
      ;;
  esac
done <<< "$files"

if [ "${#problems[@]}" -gt 0 ]; then
  printf '%s\n' "${problems[@]}"
  exit 1
fi
"$bin" validate "$work/merged/registry"
"$bin" partials "$work/main/registry" "$work/merged/registry" ${ids[@]+"${ids[@]}"}
