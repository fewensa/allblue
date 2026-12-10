#!/usr/bin/env bash
set -euo pipefail
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

# Enforce the measured x86_64 budget. Track the cross-architecture packages separately.
for arch in x86_64-gnu aarch64-gnu armv7-gnueabihf; do
  mkdir -p "$stage/linux-core-$arch" "$stage/linux-hid-$arch"
  tar -xzf "dist/allblue-v${VERSION}-linux-${arch}.tar.gz" -C "$stage/linux-core-$arch"
  tar -xzf "dist/allblue-hid-v${VERSION}-linux-${arch}.tar.gz" -C "$stage/linux-hid-$arch"
  core_profile=linux-full
  hid_profile=linux-full
  if [[ "$arch" == x86_64-gnu ]]; then
    core_profile=linux-x86_64-core
    hid_profile=default
  fi
  python3 scripts/check-size-budgets.py --profile "$core_profile" \
    --shared "$stage/linux-core-$arch/lib/liballblue.so" \
    --static "$stage/linux-core-$arch/lib/liballblue.a"
  python3 scripts/check-size-budgets.py --profile "$hid_profile" \
    --shared "$stage/linux-hid-$arch/lib/liballblue_hid.so" \
    --static "$stage/linux-hid-$arch/lib/liballblue_hid.a"
done

# Validate Windows HID, Android AARs, and WASM under their default budgets,
# and full 4-transport Windows DLLs under the tracked linux-full profile (Issue #90).
for arch in x86_64 i686 aarch64; do
  mkdir -p "$stage/win-$arch"
  unzip -q "dist/allblue-v${VERSION}-windows-${arch}.zip" -d "$stage/win-$arch/core"
  unzip -q "dist/allblue-hid-v${VERSION}-windows-${arch}.zip" -d "$stage/win-$arch/hid"
  python3 scripts/check-size-budgets.py \
    --shared "$stage/win-$arch/hid/bin/allblue_hid.dll"
  python3 scripts/check-size-budgets.py --profile linux-full \
    --shared "$stage/win-$arch/core/bin/allblue.dll"
done

mkdir -p "$stage/wasm"
tar -xzf "dist/allblue-v${VERSION}-wasm32.tar.gz" -C "$stage/wasm"
python3 scripts/check-size-budgets.py \
  --wasm "$stage/wasm/lib/allblue_wasm.wasm" \
  --aar "dist/allblue-v${VERSION}-android-universal.aar" \
  --aar "dist/allblue-hid-v${VERSION}-android-universal.aar" \
  --har "dist/allblue-v${VERSION}-ohos-arkts.har"

for abi in arm64-v8a x86_64; do
  mkdir -p "$stage/ohos-$abi"
  tar -xzf "dist/allblue-v${VERSION}-ohos-${abi}.tar.gz" -C "$stage/ohos-$abi"
  python3 scripts/check-size-budgets.py --profile ohos-core \
    --shared "$stage/ohos-$abi/lib/liballblue.so"
  python3 scripts/check-size-budgets.py \
    --shared "$stage/ohos-$abi/lib/liballblue_hid.so"
  python3 scripts/check-size-budgets.py --profile ohos-napi \
    --shared "$stage/ohos-$abi/lib/liballblue_ohos_napi.so"
done

python3 scripts/check-size-budgets.py --split-release dist "$VERSION"
