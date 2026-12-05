#!/usr/bin/env bash
set -euo pipefail
export IPHONEOS_DEPLOYMENT_TARGET=13.0
export MACOSX_DEPLOYMENT_TARGET=10.15
export CARGO_BUILD_JOBS=4
root=$(cd "$(dirname "$0")/.." && pwd)
assets="$root/platforms/apple"
out="$root/dist"
package=both
layout=false
split_ios=false
profile=full
while (($#)); do
    case "$1" in
        --validate-layout|--dry-run) layout=true; shift ;;
        --out-dir) out=${2:?missing output directory}; shift 2 ;;
        --package) package=${2:?missing package}; shift 2 ;;
        --profile) profile=${2:?missing native profile}; shift 2 ;;
        --split-ios) split_ios=true; shift ;;
        -h|--help)
            echo "Usage: $0 [--package allblue|allblue-hid] [--profile full|wireless|bluetooth|net] [--split-ios] [--out-dir DIR] [--validate-layout]"
            exit ;;
        *) echo "Unknown option: $1" >&2; exit 2 ;;
    esac
done
case "$package" in
    both) packages=(allblue allblue-hid) ;;
    allblue|allblue-hid) packages=("$package") ;;
    *) echo "Unknown package: $package" >&2; exit 2 ;;
esac
cargo_features=()
case "$profile" in
    full) ;;
    wireless|bluetooth|net)
        if [[ "$package" != allblue ]]; then
            echo "--profile $profile requires --package allblue" >&2
            exit 2
        fi
        cargo_features=(--no-default-features --features "$profile") ;;
    *) echo "Unknown profile: $profile" >&2; exit 2 ;;
esac
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
targets=(aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios aarch64-apple-darwin x86_64-apple-darwin)
slices=(ios-arm64 ios-arm64-sim ios-x86_64-sim macos-arm64 macos-x86_64)
target_dir=${CARGO_TARGET_DIR:-"$root/rust/target"}

build_slice() {
    local target=$1 binary=$2
    if "$layout"; then
        echo "$target" > "$binary"
    else
        "$root/scripts/slim-staticlib.sh" --crate "$pkg" --target "$target" \
            --input "$target_dir/$target/release-ffi/lib${stem}.a" --output "$binary"
    fi
}

bundle() {
    local group=$1 platform=$2
    shift 2
    local framework="$stage/$group/$module.framework" base resources
    base="$framework"
    if [[ "$platform" == MacOSX ]]; then base="$framework/Versions/A"; fi
    resources="$base"
    if [[ "$platform" == MacOSX ]]; then resources="$base/Resources"; fi
    mkdir -p "$base/Headers" "$base/Modules" "$resources"
    python3 "$root/scripts/public_headers.py" stage "$header" "$base/Headers/$stem.h"
    cp "$assets/$module.modulemap" "$base/Modules/module.modulemap"
    cp "$assets/PrivacyInfo.xcprivacy" "$resources/"
    local minimum_key=MinimumOSVersion minimum=$IPHONEOS_DEPLOYMENT_TARGET
    if [[ "$platform" == MacOSX ]]; then
        minimum_key=LSMinimumSystemVersion
        minimum=$MACOSX_DEPLOYMENT_TARGET
    fi
    sed -e "s/@MINIMUM_KEY@/$minimum_key/g" -e "s/@MINIMUM@/$minimum/g" -e "s/@MODULE@/$module/g" -e "s/@PLATFORM@/$platform/g" \
        "$assets/Info.plist.template" > "$resources/Info.plist"
    if [[ $# == 1 ]]; then
        cp "$1" "$base/$module"
    elif "$layout"; then
        cat "$@" > "$base/$module"
    else
        xcrun lipo -create "$@" -output "$base/$module"
        xcrun lipo "$base/$module" -verify_arch arm64 x86_64
    fi
    if [[ "$platform" == MacOSX ]]; then
        ln -s A "$framework/Versions/Current"
        for item in Headers Modules Resources "$module"; do
            ln -s "Versions/Current/$item" "$framework/$item"
        done
    fi
    framework_args+=(-framework "$framework")
    if "$layout"; then
        python3 - "$framework" "$module" "$stem.h" "$platform" <<'PY'
import plistlib
import sys
from pathlib import Path

path, module, header, platform = sys.argv[1:]
bundle = Path(path)
resources = bundle / "Resources" if platform == "MacOSX" else bundle
info = plistlib.loads((resources / "Info.plist").read_bytes())
privacy = plistlib.loads((resources / "PrivacyInfo.xcprivacy").read_bytes())
architectures = {
    "iPhoneOS": ["aarch64-apple-ios"],
    "iPhoneSimulator": ["aarch64-apple-ios-sim", "x86_64-apple-ios"],
    "MacOSX": ["aarch64-apple-darwin", "x86_64-apple-darwin"],
}
checks = [
    info["CFBundleExecutable"] == module,
    info["CFBundleSupportedPlatforms"] == [platform],
    privacy["NSPrivacyTracking"] is False,
    privacy["NSPrivacyCollectedDataTypes"] == privacy["NSPrivacyAccessedAPITypes"] == [],
    (bundle / "Headers" / header).is_file(),
    f'umbrella header "{header}"' in (bundle / "Modules/module.modulemap").read_text(),
    (bundle / module).read_text().splitlines() == architectures[platform],
]
if not all(checks):
    sys.exit(f"Invalid staged framework: {bundle}")
print(f"Validated {module}.framework for {platform}")
PY
    fi
}

if ! "$layout"; then
    rustup target add "${targets[@]}"
    ffi_packages=()
    for pkg in "${packages[@]}"; do
        header="$root/c/include/allblue/${pkg//-/_}.h"
        if [[ ! -f "$header" ]]; then echo "Missing public header: $header" >&2; exit 1; fi
        ffi_packages+=("$pkg-ffi")
    done
    for target in "${targets[@]}"; do
        CARGO_TARGET_DIR="$target_dir" "$root/scripts/build-slim-ffi.sh" "$target" ${cargo_features[@]+"${cargo_features[@]}"} "${ffi_packages[@]}"
    done
fi
for pkg in "${packages[@]}"; do
    stem=${pkg//-/_}
    module=ALLBlue
    if [[ "$pkg" == allblue-hid ]]; then module=ALLBlueHid; fi
    header="$root/c/include/allblue/$stem.h"
    if [[ ! -f "$header" ]]; then
        if "$layout" && [[ "$pkg" == allblue-hid ]]; then
            echo "Validating HID layout with a temporary header fixture."
            header="$stage/$stem.h"
            touch "$header"
        else
            echo "Missing public header: $header" >&2; exit 1
        fi
    fi
    if ! "$layout" && [[ -e "$out/$module.xcframework" ]]; then
        echo "Output already exists: $out/$module.xcframework" >&2; exit 1
    fi
    slice_dir="$stage/$pkg"
    mkdir -p "$slice_dir"
    for i in "${!targets[@]}"; do build_slice "${targets[i]}" "$slice_dir/${slices[i]}.a"; done
    framework_args=()
    bundle device iPhoneOS "$slice_dir/ios-arm64.a"
    bundle simulator iPhoneSimulator "$slice_dir/ios-arm64-sim.a" "$slice_dir/ios-x86_64-sim.a"
    if "$split_ios" && [[ "$pkg" == allblue ]] && ! "$layout"; then
        mkdir -p "$stage/ios"
        xcodebuild -create-xcframework "${framework_args[@]}" -output "$stage/ios/$module.xcframework"
    fi
    bundle desktop MacOSX "$slice_dir/macos-arm64.a" "$slice_dir/macos-x86_64.a"
    if ! "$layout"; then
        xcodebuild -create-xcframework "${framework_args[@]}" -output "$stage/$module.xcframework"
    fi
done
if ! "$layout"; then
    mkdir -p "$out"
    mv "$stage"/*.xcframework "$out/"
    if [[ -d "$stage/ios" ]]; then
        mkdir -p "$out/ios"
        mv "$stage/ios/"*.xcframework "$out/ios/"
    fi
fi
