#!/usr/bin/env bash
set -euo pipefail

export CARGO_BUILD_JOBS=4
root=$(cd "$(dirname "$0")/.." && pwd)
version=0.29.2
case "${1:-}" in
    ''|--verify) ;;
    *) echo "usage: $0 [--verify]" >&2; exit 2 ;;
esac
if [[ $# -gt 1 ]]; then exit 2; fi

if command -v cbindgen >/dev/null && [[ $(cbindgen --version) == "cbindgen $version" ]]; then
    generator=$(command -v cbindgen)
else
    cache="${XDG_CACHE_HOME:-$HOME/.cache}/allblue/cbindgen-$version"
    generator="$cache/bin/cbindgen"
    if [[ ! -x "$generator" ]]; then
        cargo install --locked --version "$version" --root "$cache" cbindgen
    fi
fi
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
for package in allblue allblue-hid; do
    crate="$root/rust/crates/$package-ffi"
    header="$root/c/include/allblue/${package//-/_}.h"
    "$generator" --config "$crate/cbindgen.toml" --output "$tmp" "$crate"
    cc -std=c11 -Wall -Wextra -Wpedantic -Wstrict-prototypes -Werror -x c -fsyntax-only "$tmp"
    c++ -std=c++17 -Wall -Wextra -Wpedantic -Werror -x c++ -fsyntax-only "$tmp"
    if [[ ${1:-} == --verify ]]; then
        diff -u "$header" "$tmp"
    else
        mkdir -p "$(dirname "$header")"
        cp "$tmp" "$header"
    fi
done
