#!/bin/sh
set -eu
dir=$(mktemp -d)
fixture=
cleanup() {
    if [ -n "$fixture" ]; then kill "$fixture" 2>/dev/null || true; fi
    rm -rf "$dir"
}
trap cleanup EXIT
cc "$(dirname "$0")/inquiry.c" -o "$dir/inquiry" $(pkg-config --cflags --libs gio-2.0)
LD_LIBRARY_PATH="$(pkg-config --variable=libdir gio-2.0):${LD_LIBRARY_PATH:-}" "$dir/inquiry" &
fixture=$!
gdbus wait --session --timeout 5 org.bluez
DBUS_SYSTEM_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" "$@"
