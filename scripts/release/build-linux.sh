#!/usr/bin/env bash
set -euo pipefail
mkdir -p dist
build_target() {
  local triple=$1 arch=$2 prefix=$3 multiarch=$4
  # Expose only the target D-Bus library. Zig supplies the glibc 2.17 sysroot.
  local dbus_dir="$RUNNER_TEMP/$multiarch-dbus"
  mkdir -p "$dbus_dir"
  ln -s "/usr/lib/$multiarch/libdbus-1.so" "$dbus_dir/libdbus-1.so"
  sed "s|^libdir=.*|libdir=$dbus_dir|" "/usr/lib/$multiarch/pkgconfig/dbus-1.pc" > "$dbus_dir/dbus-1.pc"
  export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_LIBDIR="$dbus_dir"
  local rustflags=${RUSTFLAGS:-}
  if [[ $triple == x86_64-unknown-linux-gnu ]]; then
    # Match the native GNU build: resolve unwinding through the system libgcc ABI.
    rustflags+=" -Clink-arg=$(gcc -print-file-name=libgcc_s.so.1) -Clink-arg=-Wl,--hash-style=gnu"
  fi
  RUSTFLAGS="$rustflags" scripts/build-slim-ffi.sh "${triple}.2.17" allblue-ffi allblue-hid-ffi
  local out="rust/target/${triple}/release-ffi"
  for pkg in allblue allblue-hid; do
    local stem=${pkg//-/_}
    LD="${prefix}ld" OBJCOPY="${prefix}objcopy" STRIP="${prefix}strip" \
      NM="${prefix}nm" AR="${prefix}ar" \
      ./scripts/slim-staticlib.sh --crate "$pkg" --target "$triple" \
        --input "$out/lib${stem}.a" --output "$out/lib${stem}.slim.a"
    local stage
    stage=$(mktemp -d)
    mkdir -p "$stage/lib" "$stage/include/allblue"
    cp "$out/lib${stem}.so" "$stage/lib/lib${stem}.so"
    cp "$out/lib${stem}.slim.a" "$stage/lib/lib${stem}.a"
    python3 scripts/public_headers.py stage "c/include/allblue/${stem}.h" "$stage/include/allblue/${stem}.h"
    tar -C "$stage" -czf "dist/${pkg}-v${VERSION}-linux-${arch}.tar.gz" lib include
    rm -rf "$stage"
  done
}
build_target x86_64-unknown-linux-gnu x86_64-gnu "" x86_64-linux-gnu
build_target aarch64-unknown-linux-gnu aarch64-gnu "aarch64-linux-gnu-" aarch64-linux-gnu
build_target armv7-unknown-linux-gnueabihf armv7-gnueabihf "arm-linux-gnueabihf-" arm-linux-gnueabihf
