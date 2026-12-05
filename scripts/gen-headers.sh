#!/usr/bin/env bash
set -euo pipefail

export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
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
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for package in allblue allblue-hid; do
    crate="$root/rust/crates/$package-ffi"
    name="${package//-/_}.h"
    "$generator" --config "$crate/cbindgen.toml" --output "$tmp/full.h" "$crate"
    headers=("$name")
    if [[ $package == allblue ]]; then
        python3 "$root/scripts/public_headers.py" split "$tmp/full.h" "$tmp"
        headers+=(detail/abi_types.h)
    else
        cp "$tmp/full.h" "$tmp/$name"
    fi
    python3 "$root/scripts/public_headers.py" stage "$tmp/$name" "$tmp/dist.h"
    cmp "$tmp/full.h" "$tmp/dist.h"
    cc -std=c11 -Wall -Wextra -Wpedantic -Wstrict-prototypes -Werror -x c -fsyntax-only "$tmp/$name"
    c++ -std=c++17 -Wall -Wextra -Wpedantic -Werror -x c++ -fsyntax-only "$tmp/$name"
    for dir in "$root/c/include/allblue" "$root/go/internal/ffi/include/allblue"; do
        for header in "${headers[@]}"; do
            if [[ ${1:-} == --verify ]]; then
                diff -u "$dir/$header" "$tmp/$header"
            else
                mkdir -p "$(dirname "$dir/$header")"
                cp "$tmp/$header" "$dir/$header"
            fi
        done
    done
done
