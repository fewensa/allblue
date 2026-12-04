#!/usr/bin/env bash
# Runs a public SDK test with a hosted Classic PIN/confirmation boundary.
set -euo pipefail
fixture=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$fixture/../../.." && pwd)
core=${ALLBLUE_LIB_DIR:?set ALLBLUE_LIB_DIR to the directory containing liballblue.so}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp "$core/liballblue.so" "$tmp/liballblue_core_fixture.so"
cc -std=c11 -Wall -Wextra -Werror -fPIC -shared -I "$root/c/include" "$fixture/classic_pairing.c" \
    -L"$tmp" -Wl,--no-as-needed -lallblue_core_fixture -ldl -Wl,-soname,liballblue.so '-Wl,-rpath,$ORIGIN' -o "$tmp/liballblue.so"
ALLBLUE_PAIRING_FIXTURE=1 ALLBLUE_LIB_DIR="$tmp" LD_LIBRARY_PATH="$tmp${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" "$@"
