#!/usr/bin/env bash
# Linux only. Consumers run the production SDK and native Linux BLE backend on a private D-Bus.
set -euo pipefail
suite=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$suite/../.." && pwd)
cd "$repo"
lane=${1:?expected dotnet or zig}
: "${ALLBLUE_LIB_DIR:?set to a directory containing a source-built liballblue.so}"
tmp=$(mktemp -d)
trap 'rm -r "$tmp"' EXIT
case "$lane" in
  dotnet)
    "${DOTNET:-dotnet}" build "$suite/dotnet/Ble.csproj" -m:1 -p:EnableSourceControlManagerQueries=false -o "$tmp"
    consumer=("${DOTNET:-dotnet}" "$tmp/Ble.dll")
    ;;
  zig)
    "${ZIG:-zig}" build-exe -lc -j1 -L"$ALLBLUE_LIB_DIR" -lallblue -rpath "$ALLBLUE_LIB_DIR" \
      --dep allblue -Mroot="$suite/ble.zig" -I c/include -Mallblue=zig/src/root.zig -femit-bin="$tmp/consumer"
    consumer=("$tmp/consumer")
    ;;
  *) exit 2 ;;
esac
dbus-run-session -- "${PYTHON:-python3}" "$suite/provider.py" "${consumer[@]}"
