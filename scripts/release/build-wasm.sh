#!/usr/bin/env bash
set -euo pipefail
cargo build --manifest-path rust/Cargo.toml --target wasm32-unknown-unknown \
  -p allblue-wasm --profile release-ffi
wasm=rust/target/wasm32-unknown-unknown/release-ffi/allblue_wasm.wasm
wasm-opt -Oz --all-features --strip-debug --strip-producers "$wasm" -o "$wasm.opt"
mv "$wasm.opt" "$wasm"
python3 scripts/check-size-budgets.py --wasm "$wasm"

mkdir -p dist
stage=$(mktemp -d)
mkdir -p "$stage/lib"
cp "$wasm" "$stage/lib/allblue_wasm.wasm"
tar -C "$stage" -czf "dist/allblue-v${VERSION}-wasm32.tar.gz" lib
rm -rf "$stage"
