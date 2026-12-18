#!/usr/bin/env bash
# Builds the front page's search (crates/site-search) for the browser into
# target/site-search, for `rustyard-site <index.json> <out-dir> target/site-search`.
# Needs the wasm32-unknown-unknown target; installs the wasm-bindgen CLI of the
# version Cargo.lock holds when it is missing.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(awk '/^name = "wasm-bindgen"$/ { getline; gsub(/version = |"/, ""); print }' Cargo.lock)
if [ "$(wasm-bindgen --version 2>/dev/null)" != "wasm-bindgen $version" ]; then
  cargo install -q wasm-bindgen-cli --version "=$version" --locked
fi
cargo build -q -p rustyard-site-search --release --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir target/site-search --out-name site-search \
  target/wasm32-unknown-unknown/release/rustyard_site_search.wasm
