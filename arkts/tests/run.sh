#!/usr/bin/env bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
build=$(mktemp -d)
trap 'rm -rf -- "$build"' EXIT

for file in "$root"/src/main/ets/*.ets; do
  cp "$file" "$build/$(basename "$file" .ets).ts"
done

npm exec --yes --package typescript@5.9.3 -- tsc --strict --noUnusedLocals --noUnusedParameters \
  --target ES2022 --module commonjs --outDir "$build/out" "$build"/*.ts
ALLBLUE_ARKTS_TEST_BUILD="$build/out" node --test "$root"/tests/*.test.cjs
