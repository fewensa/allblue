#!/usr/bin/env bash
set -euo pipefail
export IPHONEOS_DEPLOYMENT_TARGET=13.0
export MACOSX_DEPLOYMENT_TARGET=10.15
rm -rf stage-xcf dist
./scripts/build-xcframework.sh --out-dir stage-xcf
mkdir -p dist
budgets=()

for pkg in allblue allblue-hid; do
  stem=${pkg//-/_}
  module=ALLBlue
  if [ "$pkg" = "allblue-hid" ]; then module=ALLBlueHid; fi
  arm_dir="rust/target/aarch64-apple-darwin/release-ffi"
  x64_dir="rust/target/x86_64-apple-darwin/release-ffi"
  ./scripts/slim-staticlib.sh --crate "$pkg" --target aarch64-apple-darwin \
    --input "$arm_dir/lib${stem}.a" --output "$arm_dir/lib${stem}.slim.a"
  ./scripts/slim-staticlib.sh --crate "$pkg" --target x86_64-apple-darwin \
    --input "$x64_dir/lib${stem}.a" --output "$x64_dir/lib${stem}.slim.a"

  budgets+=(--xcframework "stage-xcf/${module}.xcframework" \
    --shared "$arm_dir/lib${stem}.dylib" --shared "$x64_dir/lib${stem}.dylib" \
    --static "$arm_dir/lib${stem}.slim.a" --static "$x64_dir/lib${stem}.slim.a")
  (cd stage-xcf && zip -9rqy "../dist/${pkg}-v${VERSION}-apple-universal.xcframework.zip" "${module}.xcframework")

  stage=$(mktemp -d)
  mkdir -p "$stage/lib" "$stage/include/allblue"
  xcrun lipo -create "$arm_dir/lib${stem}.dylib" "$x64_dir/lib${stem}.dylib" \
    -output "$stage/lib/lib${stem}.dylib"
  xcrun install_name_tool -id "@rpath/lib${stem}.dylib" "$stage/lib/lib${stem}.dylib"
  codesign --force --sign - "$stage/lib/lib${stem}.dylib"
  xcrun lipo -create "$arm_dir/lib${stem}.slim.a" "$x64_dir/lib${stem}.slim.a" \
    -output "$stage/lib/lib${stem}.a"
  xcrun lipo "$stage/lib/lib${stem}.dylib" -verify_arch arm64 x86_64
  xcrun lipo "$stage/lib/lib${stem}.a" -verify_arch arm64 x86_64
  python3 scripts/public_headers.py stage "c/include/allblue/${stem}.h" "$stage/include/allblue/${stem}.h"
  tar -C "$stage" -czf "dist/${pkg}-v${VERSION}-macos-universal.tar.gz" lib include
  rm -rf "$stage"
done
python3 scripts/check-size-budgets.py "${budgets[@]}"
