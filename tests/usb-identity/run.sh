#!/usr/bin/env bash
# Linux hosted SDK test. Every invocation of a consumer starts a fresh USB fixture.
set -euo pipefail
suite=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$suite/../.." && pwd)
cd "$root"
lane=${1:?expected c, cpp, go, python, dart, node, jvm, zig, or dotnet}
scenario=${2:-identity}
if [[ $scenario != identity && !( $scenario == access && $lane =~ ^(c|cpp|dart|go|jvm|node|zig)$ ) ]]; then
    echo "Unknown USB test: $lane $scenario" >&2; exit 2
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export CMAKE_BUILD_PARALLEL_LEVEL=${CMAKE_BUILD_PARALLEL_LEVEL:-3}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$root/rust/target"}
cargo build --manifest-path rust/Cargo.toml -p allblue-ffi --no-default-features --features usb
cp "$CARGO_TARGET_DIR/debug/liballblue.so" "$tmp/liballblue_core_fixture.so"
cc -std=c11 -Wall -Wextra -Werror -fPIC -shared -I c/include "$suite/provider.c" "$suite/android_events.c" "$suite/access_provider.c" \
    -L"$tmp" -lallblue_core_fixture -Wl,-soname,liballblue.so '-Wl,-rpath,$ORIGIN' -o "$tmp/liballblue.so"
export ALLBLUE_LIB_DIR="$tmp" LD_LIBRARY_PATH="$tmp${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
unset USB_FIXTURE_ACCESS USB_FIXTURE_REPLY
if [[ $scenario == access ]]; then
    export USB_FIXTURE_ACCESS=1
    if [[ $lane == c ]]; then
        cc -std=c11 -Wall -Wextra -Werror -I c/include "$suite/native_access.c" \
            -L"$CARGO_TARGET_DIR/debug" -lallblue -o "$tmp/native-access"
        LD_LIBRARY_PATH="$CARGO_TARGET_DIR/debug" "$tmp/native-access"
    fi
fi
repeat() {
    if [[ $scenario == access ]]; then
        "$@"
        USB_FIXTURE_REPLY=denied "$@"
        USB_FIXTURE_REPLY=timeout "$@"
        if [[ $lane == cpp || $lane == go || $lane == zig ]]; then
            LD_LIBRARY_PATH="$CARGO_TARGET_DIR/debug:$LD_LIBRARY_PATH" "$@" --native-fd
        elif [[ $lane == dart || $lane == jvm ]]; then
            ALLBLUE_LIB_DIR="$CARGO_TARGET_DIR/debug" LD_LIBRARY_PATH="$CARGO_TARGET_DIR/debug:$LD_LIBRARY_PATH" \
                USB_NATIVE_FD=8 "$@" --native-fd 8</dev/null
        fi
    else
        env -u USB_FIXTURE_SERIAL "$@"
        USB_FIXTURE_SERIAL=DUPLICATE "$@"
    fi
}
case "$lane" in
    c|cpp)
        if [[ $lane == c ]]; then compiler=cc; dialect=c11; else compiler=c++; dialect=c++17; fi
        "$compiler" -std="$dialect" -Wall -Wextra -Werror -I c/include "$suite/$scenario.$lane" \
            -L"$tmp" -lallblue -lallblue_core_fixture -pthread -o "$tmp/probe"
        repeat "$tmp/probe"
        if [[ $lane == cpp ]]; then
            source=nothrow.cpp
            [[ $scenario != access ]] || source=access.cpp
            c++ -std=c++17 -fno-exceptions -fno-rtti -I c/include "$suite/$source" \
                -L"$tmp" -lallblue -lallblue_core_fixture -pthread -o "$tmp/noexcept"
            repeat "$tmp/noexcept"
        fi ;;
    go)
        cd go
        CGO_LDFLAGS="-L$tmp -lallblue -lallblue_core_fixture" go build -p 3 -o "$tmp/probe" "$suite/$scenario.go"
        repeat "$tmp/probe" ;;
    python)
        export PYTHONPATH="$root/python/allblue/src"
        repeat uv run --python '>=3.12' --with cffi python "$suite/identity.py"
        repeat uv run --python '>=3.12' --with cffi python "$suite/identity.py" async ;;
    dart)
        cd dart
        "${DART:-dart}" pub get
        repeat "${DART:-dart}" --packages=.dart_tool/package_config.json "$suite/$scenario.dart" ;;
    node)
        cd ts
        pnpm install --frozen-lockfile --ignore-scripts
        pnpm --workspace-concurrency=1 --filter @allbluex/node... run build
        if [[ $scenario == access ]]; then
            repeat node --test --test-name-pattern 'Node native Access prepares the exact hosted USB attachment' packages/node/test/access.test.mjs
        else
            repeat node "$suite/identity.mjs"
        fi ;;
    zig)
        "${ZIG:-zig}" build-exe -lc -L"$tmp" -lallblue -lallblue_core_fixture \
            --dep allblue -Mroot="$suite/$scenario.zig" -I c/include -Mallblue=zig/src/root.zig \
            -femit-bin="$tmp/probe"
        repeat "$tmp/probe" ;;
    dotnet)
        "${DOTNET:-dotnet}" build "$suite/dotnet/Identity.csproj" -m:3 \
            -p:EnableSourceControlManagerQueries=false -o "$tmp/net"
        repeat "${DOTNET:-dotnet}" "$tmp/net/Identity.dll" ;;
    jvm)
        jvm/gradlew --max-workers="$CMAKE_BUILD_PARALLEL_LEVEL" -p "$suite/jvm" -PallbluePublishing installDist
        jars="$suite/jvm/build/install/usb-identity/lib/*"
        entry=Identity
        [[ $scenario != access ]] || entry=Access
        repeat java -Xcheck:jni -cp "$jars" "$entry"
        repeat java -Xcheck:jni -cp "$jars" "${entry}Kt" ;;
    *) echo "Unknown lane $lane" >&2; exit 2 ;;
esac
