#!/usr/bin/env bash
set -euo pipefail
export IPHONEOS_DEPLOYMENT_TARGET=13.0
export MACOSX_DEPLOYMENT_TARGET=10.15
rm -rf stage-xcf dist
split=()
if [[ ${RELEASE_NATIVE_SPLITS:-0} == 1 ]]; then split=(--split-ios); fi
./scripts/build-xcframework.sh --out-dir stage-xcf ${split[@]+"${split[@]}"}
mkdir -p dist
budget_status=0

for pkg in allblue allblue-hid; do
  stem=${pkg//-/_}
  module=ALLBlue
  profile=apple-core
  if [ "$pkg" = "allblue-hid" ]; then
    module=ALLBlueHid
    profile=default
  fi
  arm_dir="rust/target/aarch64-apple-darwin/release-ffi"
  x64_dir="rust/target/x86_64-apple-darwin/release-ffi"
  ./scripts/slim-staticlib.sh --crate "$pkg" --target aarch64-apple-darwin \
    --input "$arm_dir/lib${stem}.a" --output "$arm_dir/lib${stem}.slim.a"
  ./scripts/slim-staticlib.sh --crate "$pkg" --target x86_64-apple-darwin \
    --input "$x64_dir/lib${stem}.a" --output "$x64_dir/lib${stem}.slim.a"

  python3 scripts/check-size-budgets.py --profile "$profile" --check-apple-layout \
    --xcframework "stage-xcf/${module}.xcframework" \
    --shared "$arm_dir/lib${stem}.dylib" --shared "$x64_dir/lib${stem}.dylib" \
    --static "$arm_dir/lib${stem}.slim.a" --static "$x64_dir/lib${stem}.slim.a" || budget_status=1
  archive="dist/${pkg}-v${VERSION}-apple-universal.xcframework.zip"
  (cd stage-xcf && zip -9rqy "../$archive" "${module}.xcframework")
  unzip -tq "$archive"
  wc -c "$archive"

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
if [[ ${RELEASE_NATIVE_SPLITS:-0} == 1 ]]; then
  for profile in full wireless bluetooth net; do
    package=allblue
    folder=stage-xcf
    if [[ "$profile" != full ]]; then
      package="allblue-$profile"
      folder="stage-xcf/$profile"
      ./scripts/build-xcframework.sh --out-dir "$folder" --package allblue --profile "$profile" --split-ios
      (cd "$folder" && zip -9rqy "../../dist/${package}-v${VERSION}-apple-universal.xcframework.zip" ALLBlue.xcframework)
      python3 scripts/check-size-budgets.py --profile apple-core --check-apple-layout \
        --xcframework "$folder/ALLBlue.xcframework" || budget_status=1
    fi
    (cd "$folder/ios" && zip -9rqy "$OLDPWD/dist/${package}-v${VERSION}-ios.xcframework.zip" ALLBlue.xcframework)
    python3 scripts/check-size-budgets.py --profile apple-ios --check-apple-layout --ios-only \
      --xcframework "$folder/ios/ALLBlue.xcframework" || budget_status=1
  done
fi
exit "$budget_status"
