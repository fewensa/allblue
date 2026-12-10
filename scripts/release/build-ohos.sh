#!/usr/bin/env bash
set -euo pipefail

: "${VERSION:?expected VERSION}"
: "${OHOS_NDK_HOME:?expected OHOS_NDK_HOME}"
: "${OHOS_NDK_WRAPPERS:?expected OHOS_NDK_WRAPPERS}"

llvm_bin="${OHOS_NDK_HOME}/llvm/bin"
strip_tool="${llvm_bin}/llvm-strip"
readelf="${llvm_bin}/llvm-readelf"
nm_tool="${llvm_bin}/llvm-nm"

mkdir -p dist
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

dart_symbols=(
  allblue_dart_post_packet
  allblue_dart_post_submitted
  allblue_dart_post_net
  allblue_dart_complete_net
  allblue_dart_post_classic
  allblue_dart_complete_classic
)

check_needed() {
  local lib=$1 expected=$2
  "$readelf" -d "$lib" | grep -Fq "Shared library: [${expected}]" || {
    echo "Missing DT_NEEDED ${expected} in ${lib}" >&2
    exit 1
  }
}

check_forbidden_needed() {
  local lib=$1 forbidden=$2
  if "$readelf" -d "$lib" | grep -Fq "Shared library: [${forbidden}]"; then
    echo "Forbidden DT_NEEDED ${forbidden} in ${lib}" >&2
    exit 1
  fi
}

check_export() {
  local lib=$1 symbol=$2
  "$nm_tool" --dynamic --defined-only --extern-only --format=just-symbols "$lib" \
    | grep -Fxq "$symbol" || {
      echo "Missing exported symbol ${symbol} in ${lib}" >&2
      exit 1
    }
}

build_abi() {
  local abi=$1 triple=$2 cc_target=$3
  scripts/build-slim-ffi.sh "$triple" allblue-ffi allblue-hid-ffi
  local out="rust/target/${triple}/release-ffi"
  ALLBLUE_OHOS_LIB_DIR="${PWD}/${out}" scripts/build-slim-ffi.sh "$triple" allblue-ohos-napi

  local native_abi="$stage/native/$abi"
  mkdir -p "$native_abi"
  for lib in liballblue.so liballblue_hid.so liballblue_ohos_napi.so; do
    cp "$out/$lib" "$native_abi/$lib"
    "$strip_tool" --strip-unneeded "$native_abi/$lib"
  done

  check_forbidden_needed "$native_abi/liballblue.so" libace_napi.z.so
  check_forbidden_needed "$native_abi/liballblue_hid.so" libace_napi.z.so
  check_export "$native_abi/liballblue.so" allblue_ohos_register_host
  check_export "$native_abi/liballblue_hid.so" allblue_ohos_register_host
  for symbol in "${dart_symbols[@]}"; do
    check_export "$native_abi/liballblue.so" "$symbol"
  done
  check_needed "$native_abi/liballblue_ohos_napi.so" liballblue.so
  check_needed "$native_abi/liballblue_ohos_napi.so" liballblue_hid.so
  check_needed "$native_abi/liballblue_ohos_napi.so" libace_napi.z.so
  "$readelf" -S "$native_abi/liballblue_ohos_napi.so" | grep -Fq ".init_array" || {
    echo "Missing .init_array registration section in liballblue_ohos_napi.so ($abi)" >&2
    exit 1
  }

  local pkg_stage="$stage/archive-$abi"
  mkdir -p "$pkg_stage/lib" "$pkg_stage/include/allblue"
  cp "$native_abi/"*.so "$pkg_stage/lib/"
  for hdr in allblue.h allblue_hid.h allblue_ohos.h; do
    python3 scripts/public_headers.py stage "c/include/allblue/${hdr}" "$pkg_stage/include/allblue/${hdr}"
  done

  # Verify the staged C11 headers and OHOS shared libraries link cleanly with OHOS NDK clang.
  "${OHOS_NDK_WRAPPERS}/${cc_target}-clang" -std=c11 -Wall -Wextra -Werror \
    -I"$pkg_stage/include" c/tests/ohos_host.c \
    -L"$pkg_stage/lib" -Wl,-rpath,'$ORIGIN' -lallblue -lallblue_hid -ldl \
    -o "$stage/ohos_host_${abi}"

  tar -C "$pkg_stage" -czf "dist/allblue-v${VERSION}-ohos-${abi}.tar.gz" lib include

  python3 scripts/check-size-budgets.py --profile ohos-core --shared "$native_abi/liballblue.so"
  python3 scripts/check-size-budgets.py --shared "$native_abi/liballblue_hid.so"
  python3 scripts/check-size-budgets.py --profile ohos-napi --shared "$native_abi/liballblue_ohos_napi.so"
}

build_abi arm64-v8a aarch64-unknown-linux-ohos aarch64-linux-ohos
build_abi x86_64 x86_64-unknown-linux-ohos x86_64-linux-ohos

python3 arkts/build-har.py --portable --version "$VERSION" \
  --native-dir "$stage/native" --output-dir dist
python3 scripts/check-size-budgets.py --har "dist/allblue-v${VERSION}-ohos-arkts.har"
