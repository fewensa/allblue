#!/usr/bin/env bash
set -euo pipefail
cd "$VHIL_ROOT"
suite=$VHIL_SUITE
tmp=$VHIL_TMP
run() { timeout --kill-after=5s 120s "$CARGO_TARGET_DIR/debug/vhil-pty" "$@"; }

case "$1" in
    rust)
        cargo build --manifest-path "$suite/rust/Cargo.toml"
        run "$CARGO_TARGET_DIR/debug/vhil-rust" ;;
    c_cpp)
        cc -std=c11 -I c/include -c "$suite/c_cpp/abi.c" -o "$tmp/abi.o"
        c++ -std=c++17 -pthread -I c/include "$suite/c_cpp/smoke.cpp" "$tmp/abi.o" \
            -L"$tmp/lib" -lallblue -lallblue_hid -o "$tmp/c_cpp"
        run "$tmp/c_cpp" --c11
        run "$tmp/c_cpp" ;;
    go)
        cd go
        GOEXPERIMENT=cgocheck2 CGO_LDFLAGS="-L$tmp/lib" go build -o "$tmp/go" "$suite/go/smoke.go"
        run "$tmp/go" ;;
    python)
        export PYTHONPATH="$PWD/python/allblue/src:$PWD/python/allblue-hid/src"
        uv run --with cffi python -c 'import cffi'
        run uv run --with cffi python "$suite/python/smoke.py" ;;
    zig)
        "$VHIL_ZIG" build-exe -lc -L"$tmp/lib" -lallblue -lallblue_hid \
            --dep allblue --dep allblue_hid -Mroot="$suite/zig/smoke.zig" \
            -I c/include -Mallblue=zig/src/root.zig -I c/include -Mallblue_hid=zig/src/hid/root.zig \
            -femit-bin="$tmp/zig"
        run "$tmp/zig" ;;
    dart)
        cd dart
        "$VHIL_DART" pub get
        run "$VHIL_DART" --packages=.dart_tool/package_config.json "$suite/dart/smoke.dart" ;;
    ts_node)
        cd ts
        pnpm install --frozen-lockfile --ignore-scripts
        pnpm --filter @allbluex/node... --filter @allbluex/hid build
        run node "$suite/ts_node/smoke.mjs" ;;
    jvm)
        jvm/gradlew --max-workers=4 -p jvm :allblue-java:jar :allblue-hid:jar
        jars=(jvm/allblue-{api,jni,java,hid}/build/libs/*.jar)
        cp=$(IFS=:; echo "${jars[*]}")
        javac -cp "$cp" -d "$tmp" "$suite/jvm/Smoke.java"
        run java -ea -cp "$tmp:$cp" Smoke ;;
    dotnet)
        "$VHIL_DOTNET" build "$suite/dotnet/Smoke.csproj" -p:EnableSourceControlManagerQueries=false -o "$tmp/dotnet"
        run "$VHIL_DOTNET" "$tmp/dotnet/Smoke.dll" ;;
    swift)
        "$VHIL_SWIFT" build --package-path "$suite/swift/consumer" --jobs 4
        bin=$("$VHIL_SWIFT" build --package-path "$suite/swift/consumer" --show-bin-path)
        run "$bin/Smoke" ;;
esac
