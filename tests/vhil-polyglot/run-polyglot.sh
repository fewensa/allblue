#!/usr/bin/env bash
set -euo pipefail

suite=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$suite/../.." && pwd)
selected=all
strict=0
while (($#)); do
    case "$1" in
        --sdk) selected=${2:?missing SDK name}; shift 2 ;;
        --strict) strict=1; shift ;;
        --help)
            echo "Usage: $0 [--sdk name|all] [--strict]"
            echo "JSON goes to stdout. Build logs and the Markdown table go to stderr."
            echo "Each SDK gets a fresh PTY. VHIL_KERNEL_BUSES=1 also starts Linux kernel twins."
            echo "For existing twins set VHIL_BLE_ADDR, VHIL_SPP_ADDR, or VHIL_{USB,HID}_{VID,PID}."
            exit ;;
        *) echo "Unknown argument: $1" >&2; exit 2 ;;
    esac
done
sdks=(rust c_cpp go python zig dart ts_node jvm dotnet swift)
if [[ $selected != all ]]; then
    case "$selected" in
        rust|c_cpp|go|python|zig|dart|ts_node|jvm|dotnet|swift) ;;
        *) echo "Unknown SDK: $selected" >&2; exit 2 ;;
    esac
    sdks=("$selected")
fi

export CARGO_BUILD_JOBS=4
export CARGO_TARGET_DIR
CARGO_TARGET_DIR=$(realpath -m "${CARGO_TARGET_DIR:-$root/rust/target}")
export VHIL_ROOT="$root" VHIL_SUITE="$suite"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export VHIL_TMP="$tmp"
# Only accept fallback executables installed by this user or root. A shared
# temporary directory may also contain toolchains belonging to other users.
trusted_tool() {
    [[ -f $1 && -x $1 ]] || return 1
    local entry
    entry=$(realpath "$1") || return 1
    while [[ $entry != / && $entry != /tmp ]]; do
        [[ -O $entry || $(stat -c %u "$entry") == 0 ]] || return 1
        [[ -z $(find "$entry" -maxdepth 0 -perm /002 -print) ]] || return 1
        entry=$(dirname "$entry")
    done
}
tool_path() {
    local tool=$1 candidate
    shift
    command -v "$tool" && return
    for candidate in "$@"; do
        if trusted_tool "$candidate"; then echo "$candidate"; return; fi
    done
    return 1
}
tmpbase=${TMPDIR:-/tmp}
export VHIL_DART VHIL_ZIG VHIL_DOTNET VHIL_SWIFT
VHIL_DART=$(tool_path dart "$HOME/fvm/default/bin/dart" || :)
for candidate in "$VHIL_DART" "$HOME"/fvm/versions/*/bin/cache/dart-sdk/bin/dart; do
    [[ $selected == dart || $selected == all ]] || break
    [[ -n $candidate ]] && trusted_tool "$candidate" || continue
    if "$candidate" --version 2>&1 | grep -Eq 'Dart (SDK|VM) version: (3\.(9|[1-9][0-9])|[4-9]\.)'; then
        VHIL_DART=$candidate
        break
    fi
done
VHIL_ZIG=$(tool_path zig "$tmpbase"/zig*/zig "$tmpbase"/*/zig*/zig || :)
VHIL_DOTNET=$(tool_path dotnet "$HOME/.dotnet/dotnet" /usr/share/dotnet/dotnet "$tmpbase"/dotnet*/dotnet || :)
VHIL_SWIFT=$(tool_path swift /usr/local/swift/usr/bin/swift "$tmpbase"/*/usr/bin/swift || :)

prepare() {
    cargo build --manifest-path "$suite/fixture/Cargo.toml" || return 1
    if [[ -z ${ALLBLUE_LIB_DIR:-} ]]; then
        cargo build --manifest-path "$root/rust/Cargo.toml" --profile release-ffi \
            -p allblue-ffi -p allblue-hid-ffi || return 1
        export ALLBLUE_LIB_DIR="$CARGO_TARGET_DIR/release-ffi"
    fi
    ALLBLUE_LIB_DIR=$(realpath "$ALLBLUE_LIB_DIR") || return 1
    export ALLBLUE_LIB_DIR
    mkdir "$tmp/lib" || return 1
    local name file
    for name in allblue allblue_hid; do
        file="$ALLBLUE_LIB_DIR/lib$name.so"
        [[ -f $file ]] || file="$ALLBLUE_LIB_DIR/lib${name}_ffi.so"
        [[ -f $file ]] || { echo "Missing native library: $file" >&2; return 1; }
        ln -s "$(realpath "$file")" "$tmp/lib/lib$name.so" || return 1
    done
    export LD_LIBRARY_PATH="$tmp/lib:$ALLBLUE_LIB_DIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
}

missing_tool() {
    local tools=() t
    case "$1" in
        rust) tools=(cargo) ;;
        c_cpp) tools=(cc c++) ;;
        go) tools=(go cc) ;;
        python) tools=(uv) ;;
        zig) [[ -n $VHIL_ZIG ]] || echo zig ;;
        dart) [[ -n $VHIL_DART ]] || echo dart ;;
        ts_node) tools=(pnpm node cmake cc) ;;
        jvm) tools=(java javac cmake cc) ;;
        dotnet) [[ -n $VHIL_DOTNET ]] || echo dotnet ;;
        swift) [[ -n $VHIL_SWIFT ]] || echo swift ;;
    esac
    for t in "${tools[@]}"; do command -v "$t" >/dev/null || echo "$t"; done
}

buses="PTY"
if [[ ${VHIL_KERNEL_BUSES:-${ALLBLUE_VHIL_REQUIRE_ALL:-0}} == 1 ]]; then
    buses+=" BLE SPP USB HID"
else
    [[ -z ${VHIL_BLE_ADDR:-} ]] || buses+=" BLE"
    [[ -z ${VHIL_SPP_ADDR:-} ]] || buses+=" SPP"
    [[ -z ${VHIL_USB_VID:-} ]] || buses+=" USB"
    [[ -z ${VHIL_HID_VID:-} ]] || buses+=" HID"
fi
ready=0
prepare >&2 && ready=1
for sdk in "${sdks[@]}"; do
    missing=$(missing_tool "$sdk" | paste -sd, -)
    if [[ -n $missing ]]; then
        status=skip; reason="missing $missing"
        if ((strict)); then status=fail; fi
    elif (( ! ready )); then
        status=fail; reason="fixture or native library build failed"
    elif bash "$suite/driver.sh" "$sdk" >&2; then
        status=pass; reason="live $buses"
    else
        rc=$?; status=fail; reason="driver exited $rc"
    fi
    printf '%s\t%s\t%s\n' "$sdk" "$status" "$reason" >> "$tmp/results"
done
python3 - "$tmp/results" <<'PY'
import csv
import json
import os
import sys

with open(sys.argv[1]) as results:
    rows = list(csv.DictReader(results, fieldnames=["sdk", "status", "detail"], delimiter="\t"))
print(json.dumps(rows, indent=2))
table = ["| SDK | Result | Detail |", "| --- | --- | --- |"]
table.extend("| {sdk} | {status} | {detail} |".format(**r) for r in rows)
markdown = "\n".join(table)
print(markdown, file=sys.stderr)
if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
    with open(summary, "a") as out:
        print(markdown, file=out)
sys.exit(any(row["status"] == "fail" for row in rows))
PY
