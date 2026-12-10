#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
(cd ../../dart && dart pub get)
mkdir -p build
dart compile js --packages=../../dart/.dart_tool/package_config.json dart-access.dart -o build/dart-access.js
cp "${ALLBLUE_LIB_DIR:-../../dart/packages/allblue/lib/wasm}/allblue_wasm.wasm" build/allblue_wasm.wasm
ALLBLUE_DART_ACCESS=1 pnpm exec playwright test "$@"
