#!/usr/bin/env bash
# Build the packaged native ABI without retaining Rust library exports.
set -euo pipefail
export CARGO_BUILD_JOBS=4
target=${1:?expected a Rust target triple}
shift
features=()
while [[ ${1:-} == --* ]]; do
    case "$1" in
        --no-default-features) features+=("$1"); shift ;;
        --features) features+=("$1" "${2:?expected Cargo feature}"); shift 2 ;;
        *) echo "Unsupported build option: $1" >&2; exit 2 ;;
    esac
done
root=$(cd "$(dirname "$0")/.." && pwd)
toolchain=nightly-2026-10-13
rustup toolchain install "$toolchain" --profile minimal --component rust-src

# Keep derived Debug formatting available to runtime diagnostics in dependencies.
# With -Zfmt-debug=none, a formatted derived enum prints an empty value.
export RUSTFLAGS="${RUSTFLAGS:-} -Zunstable-options -Cpanic=immediate-abort -Cforce-unwind-tables=no -Zlocation-detail=none -Zdefault-visibility=hidden"
case "$target" in
    *-linux-android*)
        types=cdylib
        cc_target=${target/armv7-linux-androideabi/armv7a-linux-androideabi}
        linker="${ANDROID_NDK_HOME:?}/toolchains/llvm/prebuilt/linux-x86_64/bin/${cc_target}21-clang"
        export RUSTFLAGS="$RUSTFLAGS -Clinker=$linker -Clink-arg=-Wl,-z,max-page-size=16384"
        ;;
    *-linux-ohos)
        types=cdylib
        cc_target=${target/-unknown-linux-ohos/-linux-ohos}
        linker="${OHOS_NDK_WRAPPERS:?}/${cc_target}-clang"
        export RUSTFLAGS="$RUSTFLAGS -Clinker=$linker"
        ;;
    *-linux-gnu*|*-apple-darwin) types=staticlib,cdylib ;;
    *-apple-ios*) types=staticlib ;;
    *) echo "Unsupported native package target: $target" >&2; exit 2 ;;
esac
compiler=(cargo +"$toolchain" rustc)
if [[ "$target" == *-apple-* ]]; then
    # Darwin's relocatable link loads whole archive members. Separate compiler
    # builtins so one arithmetic helper does not retain the entire runtime.
    compiler+=(--config 'profile.release-ffi.package.compiler_builtins.codegen-units=256')
fi
if [[ "$target" == *-linux-gnu*.2.17 ]]; then
    export RUSTUP_TOOLCHAIN="$toolchain"
    compiler=(cargo-zigbuild rustc)
fi
for package in "$@"; do
    codegen=()
    # Group functions after LTO in the Linux core object. Calls within that
    # section need no archive relocation. Keep dependency sections for GC.
    if [[ $target == x86_64-unknown-linux-gnu* && $package == allblue-ffi && ${#features[@]} == 0 ]]; then
        codegen=(-- -Zfunction-sections=no)
    elif [[ $target == *-linux-ohos ]]; then
        case "$package" in
            allblue-ffi) soname=liballblue.so ;;
            allblue-hid-ffi) soname=liballblue_hid.so ;;
            *) soname="lib${package//-/_}.so" ;;
        esac
        codegen=(-- -Clink-arg=-Wl,-soname,"$soname")
    fi
    "${compiler[@]}" --manifest-path "$root/rust/Cargo.toml" --profile release-ffi \
        --target "$target" -p "$package" --lib --crate-type="$types" ${features[@]+"${features[@]}"} \
        -Zbuild-std=std,panic_abort -Zbuild-std-features=optimize_for_size ${codegen[@]+"${codegen[@]}"}
done
