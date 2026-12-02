#!/usr/bin/env bash
# Build the packaged native ABI without retaining Rust library exports.
set -euo pipefail
export CARGO_BUILD_JOBS=4
target=${1:?expected a Rust target triple}
shift
toolchain=nightly-2026-10-13
rustup toolchain install "$toolchain" --profile minimal --component rust-src

export RUSTFLAGS="${RUSTFLAGS:-} -Zunstable-options -Cpanic=immediate-abort -Cforce-unwind-tables=no -Zlocation-detail=none -Zdefault-visibility=hidden"
case "$target" in
    *-linux-android*)
        types=cdylib
        cc_target=${target/armv7-linux-androideabi/armv7a-linux-androideabi}
        linker="${ANDROID_NDK_HOME:?}/toolchains/llvm/prebuilt/linux-x86_64/bin/${cc_target}21-clang"
        export RUSTFLAGS="$RUSTFLAGS -Clinker=$linker -Clink-arg=-Wl,-z,max-page-size=16384"
        ;;
    *-linux-gnu*) types=staticlib,cdylib ;;
    *) echo "Unsupported native package target: $target" >&2; exit 2 ;;
esac
compiler=(cargo +"$toolchain" rustc)
if [[ "$target" == *-linux-gnu*.2.17 ]]; then
    export RUSTUP_TOOLCHAIN="$toolchain"
    compiler=(cargo-zigbuild rustc)
fi
for package in "$@"; do
    "${compiler[@]}" --manifest-path rust/Cargo.toml --profile release-ffi \
        --target "$target" -p "$package" --lib --crate-type="$types" \
        -Zbuild-std=std,panic_abort -Zbuild-std-features=optimize_for_size
done
