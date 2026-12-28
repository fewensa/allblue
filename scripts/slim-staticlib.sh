#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

usage() {
    cat <<'EOF'
Usage: slim-staticlib.sh --input archive [--output slim.a] [options]
  --target gnu|apple|TRIPLE  Linker family or Rust target triple (default: host)
  --crate allblue|allblue-hid
  --symbols FILE            One public C symbol per line (optional Apple underscore)
  --verify                  Check an existing archive supplied via --input
  --dry-run                 Show the link plan without modifying the archive
For cross-ELF links set LD, OBJCOPY, STRIP, NM and AR to target binutils or LLVM tools.
EOF
}

die() { echo "$*" >&2; exit 2; }
root=$(cd "$(dirname "$0")/.." && pwd)
target=$(uname -s)
crate=allblue
input= output= symbols= mode=build
while (($#)); do
    case "$1" in
        --target|--family) target=${2:?missing target}; shift 2 ;;
        --crate|--prefix) crate=${2:?missing crate}; shift 2 ;;
        --input) input=${2:?missing input}; shift 2 ;;
        --output) output=${2:?missing output}; shift 2 ;;
        --symbols|--symbol-list) symbols=${2:?missing symbol list}; shift 2 ;;
        --verify) mode=verify; shift ;;
        --dry-run) mode=plan; shift ;;
        -h|--help) usage; exit ;;
        *) die "Unknown option: $1" ;;
    esac
done
case "$target" in
    apple|Darwin|*-apple-*) family=apple ;;
    gnu|Linux|*-linux-*) family=gnu ;;
    *) die "Unsupported target: $target" ;;
esac
case "$crate" in
    allblue) stem=allblue ;;
    allblue-hid|allblue_hid) stem=allblue_hid ;;
    *) die "Unsupported crate: $crate" ;;
esac
[[ -f "$input" ]] || die "Missing input archive: $input"
[[ "$mode" == verify || -n "$output" ]] || die 'Specify --output for the slim archive.'
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

python3 - "$root/c/include/allblue/$stem.h" "$symbols" "$stem" "$family" > "$tmp/api" <<'PY'
import re
import subprocess
import sys
from pathlib import Path

header, override, stem, family = sys.argv[1:]
if override:
    names = {line.strip().removeprefix("_") for line in Path(override).read_text().splitlines()
             if line.strip()}
else:
    # Select platform declarations before collecting the public ABI roots.
    apple = "-D__APPLE__=1" if family == "apple" else "-U__APPLE__"
    text = subprocess.check_output(["cc", "-E", "-P", "-x", "c", apple, header], text=True)
    names = set(re.findall(r"\b(" + stem + r"_[a-zA-Z0-9_]+)\s*\((?!\s*\*)", text))
    names.update(f"{stem}_dart_{op}" for op in ("open", "close", "bell", "watch", "discovery"))
    if stem == "allblue":
        names.update(f"allblue_dart_{op}" for op in (
            "classic", "net", "subscriptions", "watch_count", "flow_bind", "flow_post", "flow_reply"))
if not names or any(not re.fullmatch(stem + r"_\w+", name, re.ASCII) for name in names):
    sys.exit("Empty or invalid public symbol list")
for name in sorted(names):
    print(("_" if family == "apple" else "") + name)
PY

verify() {
    if [[ "$family" == apple ]]; then
        xcrun nm -uj "$1" > "$tmp/undefined"
        if grep -E '^_?rust_' "$tmp/undefined" >&2; then
            die "Undefined Rust symbols in $1"
        fi
        xcrun nm -gjU "$1"
    else
        "${NM:-nm}" -g --defined-only -j "$1"
    fi | sed '/^[[:space:]]*$/d; /:$/d' | sort > "$tmp/defined"
    diff -u "$tmp/api" "$tmp/defined"
}

if [[ "$mode" == verify ]]; then verify "$input"; exit; fi
if [[ "$mode" == plan ]]; then
    echo "$family relocatable link: $input -> $output ($(wc -l < "$tmp/api") public symbols)"
    exit
fi
roots=()
while IFS= read -r name; do roots+=(-u "$name"); done < "$tmp/api"

if [[ "$family" == gnu ]]; then
    # Group live input sections so long Rust section names and relocation headers
    # do not dominate the archive. Keep TLS, unwind and read-only data distinct.
    cat > "$tmp/sections.ld" <<'EOF'
SECTIONS {
    .text : { *(.text .text.*) }
    .rodata : { *(.rodata .rodata.*) }
    .data.rel.ro : { *(.data.rel.ro .data.rel.ro.*) }
    .data : { *(.data .data.*) }
    .bss : { *(.bss .bss.*) }
    .tdata : { *(.tdata .tdata.*) }
    .tbss : { *(.tbss .tbss.*) }
    .gcc_except_table : { *(.gcc_except_table .gcc_except_table.*) }
    /DISCARD/ : { *(.llvmbc .llvmcmd) }
}
EOF
    "${LD:-ld}" -r --gc-sections -T "$tmp/sections.ld" "${roots[@]}" \
        --whole-archive "$input" --no-whole-archive -o "$tmp/api.o"
    "${OBJCOPY:-objcopy}" --keep-global-symbols="$tmp/api" --strip-debug "$tmp/api.o"
    "${STRIP:-strip}" --strip-unneeded "$tmp/api.o"
    "${AR:-ar}" rcsD "$tmp/slim.a" "$tmp/api.o"
else
    case "$target" in
        aarch64-*) arch=arm64 ;;
        x86_64-*) arch=x86_64 ;;
        *) arch=$(xcrun lipo -archs "$input") ;;
    esac
    link=(-r -arch "$arch")
    case "$target" in
        *-apple-darwin) platform=macos; sdk=macosx ;;
        *-apple-ios-sim|x86_64-apple-ios) platform=ios-simulator; sdk=iphonesimulator ;;
        *-apple-ios) platform=ios; sdk=iphoneos ;;
        *) platform= ;;
    esac
    if [[ -n "$platform" ]]; then
        deployment=$(rustc --target "$target" --print deployment-target)
        sdk_version=$(xcrun --sdk "$sdk" --show-sdk-version)
        link+=(-platform_version "$platform" "${deployment#*=}" "$sdk_version")
    fi
    # Feed the archive lazily. Only members reachable from the API roots enter
    # the partial link. Classic ld64 defers atom-level dead stripping to final link.
    api_link=("${link[@]}" -exported_symbols_list "$tmp/api" "${roots[@]}" "$input" -o "$tmp/api.o")
    if ! xcrun ld -dead_strip "${api_link[@]}" 2>"$tmp/ld.log"; then
        if ! grep -E '(-r.*-dead_strip|-dead_strip.*-r)' "$tmp/ld.log" | grep -Eiq "cannot|can't|incompatib|not supported"; then
            cat "$tmp/ld.log" >&2; exit 1
        fi
        xcrun ld "${api_link[@]}"
    fi
    # Inspect the native object before packaging. Older symbol readers may try
    # to decode embedded bitcode even when the native symbol table is present.
    xcrun otool -l "$tmp/api.o" > "$tmp/load-commands"
    objcopy="$(dirname "$(rustc --print target-libdir)")/bin/rust-objcopy"
    if grep -Eq '^[[:space:]]*segname __LLVM$' "$tmp/load-commands"; then
        if [[ -x "$objcopy" ]]; then
            DYLD_LIBRARY_PATH="$(rustc --print sysroot)/lib${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}" \
                "$objcopy" --wildcard --remove-section='__LLVM,*' "$tmp/api.o" "$tmp/native.o"
        else
            xcrun bitcode_strip "$tmp/api.o" -r -o "$tmp/native.o"
        fi
        mv "$tmp/native.o" "$tmp/api.o"
        xcrun otool -l "$tmp/api.o" > "$tmp/load-commands"
        if grep -Eq '^[[:space:]]*segname __LLVM$' "$tmp/load-commands"; then
            die 'The linked object still contains embedded bitcode.'
        fi
    fi
    xcrun strip -S -x "$tmp/api.o"
    # Some standard libraries supply the personality themselves. Only link the fallback
    # after stripping: compact-unwind relocations in the final native object may still need it.
    xcrun nm -uj "$tmp/api.o" > "$tmp/undefined"
    if grep -Fxq '_rust_eh_personality' "$tmp/undefined"; then
        case "$target" in
            *-apple-*) rust_target=$target ;;
            *) rust_target="${arch/arm64/aarch64}-apple-darwin" ;;
        esac
        source="$root/rust/crates/${stem//_/-}-ffi/src/personality.rs"
        rustc --target "$rust_target" --crate-type lib --emit=obj -C panic=abort -C opt-level=z \
            "$source" -o "$tmp/personality.o"
        xcrun ld "${link[@]}" -exported_symbols_list "$tmp/api" "$tmp/api.o" "$tmp/personality.o" -o "$tmp/resolved.o"
        mv "$tmp/resolved.o" "$tmp/api.o"
    fi
    # Darwin strip synthesizes numbered names for local function atoms. Their
    # relocation targets are symbol indices. Share one string-table entry while
    # keeping every atom, address, relocation and public symbol in the object.
    if [[ -x "$objcopy" ]]; then
        xcrun nm -m -p "$tmp/api.o" | awk '
            NF == 4 && $2 == "(__TEXT,__text)" && $3 == "non-external" && $4 ~ /^l[0-9]+$/ {
                print $4, "l_private"
            }' > "$tmp/local-functions"
        if [[ -s "$tmp/local-functions" ]]; then
            DYLD_LIBRARY_PATH="$(rustc --print sysroot)/lib${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}" \
                "$objcopy" --redefine-syms="$tmp/local-functions" "$tmp/api.o" "$tmp/compact.o"
            mv "$tmp/compact.o" "$tmp/api.o"
        fi
    fi
    xcrun libtool -static -o "$tmp/slim.a" "$tmp/api.o"
fi
verify "$tmp/slim.a"
mv -f "$tmp/slim.a" "$output"
