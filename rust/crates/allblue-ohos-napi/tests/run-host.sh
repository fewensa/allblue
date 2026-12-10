#!/usr/bin/env bash
# Build the addon against Node's compatible N-API for marshaling and lifetime checks on Linux.
set -euo pipefail

crate="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
repo="$(cd "$crate/../../.." && pwd)"
lib_dir="${1:?Usage: run-host.sh DIRECTORY_WITH_LIBALLBLUE_AND_LIBALLBLUE_HID}"
lib_dir="$(cd "$lib_dir" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
node_headers="${NODE_INCLUDE_DIR:-$(dirname "$(command -v node)")/../include/node}"
abi_headers="${ALLBLUE_OHOS_ABI_INCLUDE:-$repo/c/include}"

printf '#[path = "%s/src/host.rs"]\nmod host;\n' "$crate" > "$work/host.rs"
rustc --edition=2021 --crate-type staticlib -Dunsafe-op-in-unsafe-fn "$work/host.rs" -o "$work/libhost.a"
"${CC:-cc}" -DALLBLUE_NAPI_HOST_TEST -D_POSIX_C_SOURCE=200809L -std=c11 -Wall -Wextra -Werror -fPIC -shared \
    -I "$node_headers" -I "$repo/c/include" -I "$abi_headers" "$crate"/native/*.c \
    "$work/libhost.a" -L "$lib_dir" -Wl,-rpath,"$lib_dir" -lallblue -lallblue_hid -ldl -lpthread -lm \
    -o "$work/allblue_ohos_napi.node"
ALLBLUE_NAPI_TEST_ADDON="$work/allblue_ohos_napi.node" node --test "$crate/tests/native.test.mjs"
