#!/usr/bin/env bash
# Build the previous release's consumers once, then replace only their shared libraries.
set -euo pipefail
candidate=$(cd -- "${1:?usage: test-legacy-abi.sh CANDIDATE_LIBRARY_DIRECTORY}" && pwd)
for library in liballblue.so liballblue_hid.so; do
    test -f "$candidate/$library" || { echo "Missing candidate $library" >&2; exit 1; }
done
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
tag=v0.2.5
git clone --quiet --depth 1 --branch "$tag" https://github.com/fewensa/allblue.git "$work/legacy"
unset ALLBLUE_LIB_DIR ALLBLUE_MIRROR_URL ALLBLUE_OFFLINE ALLBLUE_BUILD_FROM_SOURCE
export ALLBLUE_CACHE_DIR="$work/cache"
cmake -S "$work/legacy/c" -B "$work/build" -DCMAKE_SKIP_RPATH=ON \
    -DALLBLUE_BUILD_TESTS=ON -DALLBLUE_STATIC=OFF
cmake --build "$work/build" --parallel 2

# With no embedded search path and the old cache removed from its link-time
# location, require every ALLBlue dependency to resolve to the candidate.
mv "$work/cache" "$work/released-cache"
export LD_LIBRARY_PATH="$candidate${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
echo "Running frozen consumer binaries from $tag ($(git -C "$work/legacy" rev-parse HEAD))"
sha256sum "$candidate"/liballblue{,_hid}.so
for test in test_c11_loopback test_cpp17_raii test_cpp17_noexcept test_c11_net test_cpp17_net; do
    binary="$work/build/$test"
    links=$(ldd "$binary")
    grep -F "liballblue.so => $candidate/liballblue.so " <<< "$links" >/dev/null
    if grep -F 'liballblue_hid.so' <<< "$links" >/dev/null; then
        grep -F "liballblue_hid.so => $candidate/liballblue_hid.so " <<< "$links" >/dev/null
    fi
    "$binary"
    echo "Passed $test"
done
