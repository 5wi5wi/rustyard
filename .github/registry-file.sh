#!/usr/bin/env bash
set -euo pipefail

name=$1
out=$2
fetch() { gh release download registry -p "$1" -O "$2" --clobber && [ -s "$2" ]; }
for pause in 10 30 60 0; do
  fetch "$name" "$out" && exit 0
  if [ "$name" = index.json ] && fetch index.json.gz "$out.gz" && gunzip -f "$out.gz"; then
    exit 0
  fi
  sleep "$pause"
done
rm -f "$out" "$out.gz"
echo "::error::$name could not be downloaded from the registry release. Run this again, or with first_run if it was never published."
exit 1
