#!/usr/bin/env bash
set -euo pipefail
ndk_version="27.2.12479018"
yes | "${ANDROID_HOME}/cmdline-tools/latest/bin/sdkmanager" --licenses >/dev/null || true
"${ANDROID_HOME}/cmdline-tools/latest/bin/sdkmanager" "ndk;${ndk_version}" "platforms;android-35"
export ANDROID_NDK_HOME="${ANDROID_HOME}/ndk/${ndk_version}"
llvm_bin="${ANDROID_NDK_HOME}/toolchains/llvm/prebuilt/linux-x86_64/bin"
readelf="$llvm_bin/llvm-readelf"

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
        "$readelf" -l "$library" | awk '/^[[:space:]]*LOAD/{if ($NF != "0x4000") exit 1}'
      done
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
rm -rf platforms/android/src/main/jniLibs
