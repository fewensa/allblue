#!/usr/bin/env bash
set -euo pipefail
dist=${1:-dist}
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT

for profile in ${2:-full wireless bluetooth net}; do
    package="allblue-$profile"
    diagnostic=()
    case "$profile" in
        full) package=allblue; mask=62 ;;
        wireless) mask=38 ;;
        bluetooth) mask=6 ;;
        net) mask=32 ;;
    esac
    if [[ "$profile" != full ]]; then diagnostic=("not included in this ALLBlue build"); fi
    mkdir "$temp/$profile"
    unzip -q "$dist/$package-v$VERSION-apple-universal.xcframework.zip" -d "$temp/$profile"
    binary="$temp/$profile/ALLBlue.xcframework/macos-arm64_x86_64/ALLBlue.framework/Versions/A/ALLBlue"
    xcrun clang -I c/include scripts/release/profile_probe.c "$binary" \
        -framework Foundation -framework CoreFoundation -framework CoreBluetooth \
        -framework IOBluetooth -framework CoreWLAN -framework ExternalAccessory \
        -framework IOKit -framework Security -lobjc -o "$temp/probe"
    "$temp/probe" "$mask" ${diagnostic[@]+"${diagnostic[@]}"}
done
