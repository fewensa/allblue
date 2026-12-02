#!/usr/bin/env bash
set -euo pipefail
ndk_version="27.2.12479018"
yes | "${ANDROID_HOME}/cmdline-tools/latest/bin/sdkmanager" --licenses >/dev/null || true
"${ANDROID_HOME}/cmdline-tools/latest/bin/sdkmanager" "ndk;${ndk_version}" "platforms;android-35"
export ANDROID_NDK_HOME="${ANDROID_HOME}/ndk/${ndk_version}"
readelf="${ANDROID_NDK_HOME}/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-readelf"

mkdir -p dist
for pkg in allblue allblue-hid; do
  stem=${pkg//-/_}
  rm -rf platforms/android/src/main/jniLibs
  for abi in arm64-v8a armeabi-v7a x86_64 x86; do
    case "$abi" in
      arm64-v8a) triple=aarch64-linux-android ;;
      armeabi-v7a) triple=armv7-linux-androideabi ;;
      x86_64) triple=x86_64-linux-android ;;
      x86) triple=i686-linux-android ;;
    esac
    scripts/build-slim-ffi.sh "$triple" "${pkg}-ffi"
    so="platforms/android/src/main/jniLibs/${abi}/lib${stem}.so"
    mkdir -p "$(dirname "$so")"
    cp "rust/target/$triple/release-ffi/lib${stem}_ffi.so" "$so"
    if [ "$abi" = "arm64-v8a" ] || [ "$abi" = "x86_64" ]; then
      "$readelf" -l "$so" | awk '/^[[:space:]]*LOAD/{if ($NF != "0x4000") exit 1}'
    fi
  done

  gradle --max-workers=4 -p platforms/android -PallblueArtifact="$pkg" clean assembleRelease --no-daemon
  aar="dist/${pkg}-v${VERSION}-android-universal.aar"
  cp platforms/android/build/outputs/aar/*-release.aar "$aar"
  aar_entries=$(unzip -l "$aar")
  for abi in arm64-v8a armeabi-v7a x86_64 x86; do
    if ! grep -Fq "jni/${abi}/lib${stem}.so" <<< "$aar_entries"; then
      echo "Missing jni/${abi}/lib${stem}.so in $aar" >&2
      exit 1
    fi
  done
  if [ "$pkg" = "allblue-hid" ]; then
    classes_jar=$(mktemp)
    unzip -p "$aar" classes.jar > "$classes_jar"
    jar_entries=$(jar tf "$classes_jar")
    rm -f "$classes_jar"
    if grep -q '^io/allblue/android/' <<< "$jar_entries"; then
      echo "Unexpected io/allblue/android/ classes in $aar" >&2
      exit 1
    fi
  fi
  python3 scripts/check-size-budgets.py --aar "$aar"
done
rm -rf platforms/android/src/main/jniLibs
