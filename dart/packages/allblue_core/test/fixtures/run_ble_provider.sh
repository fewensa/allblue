#!/usr/bin/env bash
# Linux provider fixture, linked to the native library under test.
set -euo pipefail
cd "$(dirname "$0")/../.."
native_dir=$(realpath "${ALLBLUE_LIB_DIR:?set ALLBLUE_LIB_DIR to the native build directory}")
fixture_dir=$(mktemp -d)
trap 'rm -rf "$fixture_dir"' EXIT
cc -std=c11 -Wall -Wextra -Werror -fPIC -shared -I ../../../c/include -I ../../../c/examples \
  test/fixtures/ble_advertisement.c test/fixtures/ble_gatt.c -Wl,--no-as-needed "$native_dir/liballblue.so" \
  -o "$fixture_dir/liballblue.so"
export ALLBLUE_LIB_DIR="$fixture_dir"
dart test -j 1 test/fixtures/ble_advertisement.dart
if [[ ${1:-} == --discovery-only ]]; then exit 0; fi
cd ../allblue_ble
dart test -j 1 test/ble_native_provider.dart
