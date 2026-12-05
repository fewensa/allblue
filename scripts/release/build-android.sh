#!/usr/bin/env bash
set -euo pipefail
ndk_version="27.2.12479018"
yes | "${ANDROID_HOME}/cmdline-tools/latest/bin/sdkmanager" --licenses >/dev/null || true
"${ANDROID_HOME}/cmdline-tools/latest/bin/sdkmanager" "ndk;${ndk_version}" "platforms;android-35"
export ANDROID_NDK_HOME="${ANDROID_HOME}/ndk/${ndk_version}"
llvm_bin="${ANDROID_NDK_HOME}/toolchains/llvm/prebuilt/linux-x86_64/bin"
readelf="$llvm_bin/llvm-readelf"

mkdir -p dist
stage=$(mktemp -d)
trap 'rm -rf "$stage" platforms/android/src/main/jniLibs' EXIT
android_target() {
  case "$1" in
    arm64-v8a) echo aarch64-linux-android ;;
    armeabi-v7a) echo armv7-linux-androideabi ;;
    x86_64) echo x86_64-linux-android ;;
    x86) echo i686-linux-android ;;
  esac
}

check_alignment() {
  "$readelf" -l "$1" | awk '/^[[:space:]]*LOAD/{n++; if ($NF != "0x4000") bad=1} END{exit (!n || bad)}'
}

abis=(arm64-v8a armeabi-v7a x86_64 x86)
for pkg in allblue allblue-hid; do
  stem=${pkg//-/_}
  rm -rf platforms/android/src/main/jniLibs
  for abi in "${abis[@]}"; do
    triple=$(android_target "$abi")
    scripts/build-slim-ffi.sh "$triple" "${pkg}-ffi"
    so="platforms/android/src/main/jniLibs/${abi}/lib${stem}.so"
    mkdir -p "$(dirname "$so")"
    cp "rust/target/$triple/release-ffi/lib${stem}.so" "$so"
    if [[ "$pkg" == allblue ]]; then
      build="$RUNNER_TEMP/jni-android-$abi"
      cmake -S jvm/allblue-jni/src/main/native -B "$build" -DCMAKE_BUILD_TYPE=MinSizeRel \
        -DCMAKE_TOOLCHAIN_FILE="$ANDROID_NDK_HOME/build/cmake/android.toolchain.cmake" \
        -DANDROID_ABI="$abi" -DANDROID_PLATFORM=android-21 -DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON \
        -DCMAKE_C_VISIBILITY_PRESET=hidden -DCMAKE_INTERPROCEDURAL_OPTIMIZATION=ON
      cmake --build "$build" --parallel 4
      cp "$build/liballblue_jni.so" "$(dirname "$so")/"
    fi
    "$llvm_bin/llvm-strip" --strip-unneeded "$(dirname "$so")"/*.so
    if [ "$abi" = "arm64-v8a" ] || [ "$abi" = "x86_64" ]; then
      for library in "$(dirname "$so")"/*.so; do
        check_alignment "$library"
      done
    fi
    if [[ "$pkg" == allblue && ${RELEASE_NATIVE_SPLITS:-0} == 1 ]]; then
      mkdir -p "$stage/full/$abi"
      cp "$so" "$stage/full/$abi/"
    fi
  done

  extra=()
  tasks=(clean assembleRelease)
  if [[ "$pkg" == allblue ]]; then
    extra=(-I "$PWD/scripts/release/android-sdk.gradle")
    tasks+=(verifyConsumerRules)
  fi
  gradle "${extra[@]}" --max-workers=2 -p platforms/android -PallblueArtifact="$pkg" "${tasks[@]}" --no-daemon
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
  unzip -l "$aar"
  unzip -v "$aar" | awk '/classes[.]jar|jni\/.*[.]so$/'
  python3 scripts/check-size-budgets.py --aar "$aar"
done
if [[ ${RELEASE_NATIVE_SPLITS:-0} == 1 ]]; then
  for profile in wireless bluetooth net; do
    for abi in "${abis[@]}"; do
      triple=$(android_target "$abi")
      scripts/build-slim-ffi.sh "$triple" --no-default-features --features "$profile" allblue-ffi
      mkdir -p "$stage/$profile/$abi"
      so="$stage/$profile/$abi/liballblue.so"
      cp "rust/target/$triple/release-ffi/liballblue.so" "$so"
      "$llvm_bin/llvm-strip" --strip-unneeded "$so"
      if [[ "$abi" == arm64-v8a || "$abi" == x86_64 ]]; then check_alignment "$so"; fi
    done
  done
  python3 scripts/release/android_dist.py "$VERSION" "$stage" "$llvm_bin"
fi
