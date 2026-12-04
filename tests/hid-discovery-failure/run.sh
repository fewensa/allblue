#!/usr/bin/env bash
# Run on Linux with the standalone HID shared library and the indicated SDK toolchains.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
suite="$root/tests/hid-discovery-failure"
actual=${ALLBLUE_LIB_DIR:?Set ALLBLUE_LIB_DIR to the directory containing liballblue_hid.so}
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cp "$actual/liballblue_hid.so" "$dir/libactual_hid.so"
"${CC:-cc}" -std=c11 -Wall -Wextra -Werror -fPIC -shared -I "$root/c/include" "$suite/provider.c" \
    -L "$dir" -Wl,--no-as-needed -lactual_hid '-Wl,-rpath,$ORIGIN' -o "$dir/liballblue_hid.so"
export ALLBLUE_LIB_DIR="$dir"
if (( $# == 0 )); then set -- go python swift dotnet zig; fi
for sdk in "$@"; do
    case "$sdk" in
        go) (cd "$root/go" && CGO_LDFLAGS="-L$dir -Wl,-rpath,$dir -Wl,--no-as-needed -lallblue_hid -lactual_hid" go run -p 2 "$suite/check.go") ;;
        python) PYTHONPATH="$root/python/allblue-hid/src" python3 "$suite/check.py" ;;
        dotnet) dotnet run --project "$suite/Check.csproj" -p:NuGetAudit=false -p:EnableSourceControlManagerQueries=false ;;
        zig) zig test -lc -L "$dir" -rpath "$dir" -lallblue_hid -lactual_hid --dep allblue_hid \
            -Mroot="$suite/check.zig" -I "$root/c/include" -Mallblue_hid="$root/zig/src/hid/root.zig" ;;
        node) ALLBLUE_HID_DISCOVERY_FAILURE_FIXTURE=1 node --test --test-name-pattern 'Node HID forwards terminal native discovery errors' "$root/ts/packages/hid/test/open-discovery.test.mjs" ;;
        swift)
            flags=(-j 2 -I "$root/swift/Sources/CALLBlueHid/include" -L "$dir" -Xlinker -rpath -Xlinker "$dir")
            swiftc "${flags[@]}" -module-name ALLBlueHid -emit-library -emit-module \
                -emit-module-path "$dir/ALLBlueHid.swiftmodule" "$root"/swift/Sources/ALLBlueHid/*.swift \
                -lallblue_hid -lactual_hid -o "$dir/libALLBlueHid.so"
            swiftc "${flags[@]}" -parse-as-library -I "$dir" -lALLBlueHid "$suite/check.swift" -o "$dir/check"
            timeout 10 "$dir/check" ;;
        *) echo "Usage: $0 go python swift dotnet zig node" >&2; exit 2 ;;
    esac
    echo "$sdk observed the terminal HID error"
done
