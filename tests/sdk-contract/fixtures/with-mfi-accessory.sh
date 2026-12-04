#!/usr/bin/env bash
# Run one SDK consumer in a fresh Linux process against simulated accessories.
set -euo pipefail
root=$(cd "$(dirname "$0")/../../.." && pwd)
core=$(realpath "${ALLBLUE_LIB_DIR:?set ALLBLUE_LIB_DIR to the full native build}/liballblue.so")
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
cc -std=c11 -Wall -Wextra -Werror -fPIC -shared -I "$root/c/include" \
    "$root/tests/sdk-contract/fixtures/mfi_accessory.c" "$core" -o "$fixture/liballblue_ffi.so"
export ALLBLUE_LIB_DIR="$fixture" ALLBLUE_MFI_FIXTURE=1
"$@"
