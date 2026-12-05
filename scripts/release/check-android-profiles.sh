#!/usr/bin/env bash
set -euo pipefail

temp=$(mktemp -d)
remote=/data/local/tmp/allblue-profiles
trap 'rm -rf "$temp"; adb shell rm -rf "$remote"' EXIT
adb shell mkdir -p "$remote"
for profile in full wireless bluetooth net; do
    package="allblue-$profile"
    diagnostic=()
    case "$profile" in
        full) package=allblue; mask=46 ;;
        wireless) mask=38 ;;
        bluetooth) mask=6 ;;
        net) mask=32 ;;
    esac
    if [[ "$profile" != full ]]; then
        diagnostic=("'not included in this ALLBlue build'")
    fi
    unzip -p "dist/$package-v$VERSION-android-universal.aar" jni/x86_64/liballblue.so > "$temp/liballblue.so"
    if [[ "$profile" == full ]]; then
        "${ANDROID_HOME}/ndk/27.2.12479018/toolchains/llvm/prebuilt/linux-x86_64/bin/x86_64-linux-android21-clang" \
            -I c/include scripts/release/profile_probe.c -L "$temp" -lallblue -o "$temp/probe"
        adb push "$temp/probe" "$remote/probe"
        adb shell chmod 755 "$remote/probe"
    fi
    adb push "$temp/liballblue.so" "$remote/liballblue.so"
    adb shell "LD_LIBRARY_PATH=$remote $remote/probe $mask ${diagnostic[*]}"
done
