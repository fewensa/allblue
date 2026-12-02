#!/usr/bin/env bash
set -euo pipefail
mkdir -p native-stage rust/target/wasm32-unknown-unknown/release-ffi
for archive in dist/*-linux-x86_64-gnu.tar.gz; do
  tar -xzf "$archive" -C native-stage
done
for wasm_archive in dist/*-wasm32.tar.gz; do
  tar -xzf "$wasm_archive" -C native-stage
done
if [ -f native-stage/lib/allblue_wasm.wasm ]; then
  cp native-stage/lib/allblue_wasm.wasm rust/target/wasm32-unknown-unknown/release-ffi/allblue_wasm.wasm
fi
echo "ALLBLUE_LIB_DIR=${PWD}/native-stage/lib" >> "$GITHUB_ENV"
echo "LD_LIBRARY_PATH=${PWD}/native-stage/lib:${LD_LIBRARY_PATH:-}" >> "$GITHUB_ENV"
