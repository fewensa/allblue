#!/usr/bin/env bash
set -euo pipefail

if [[ ${1:-} == --contract ]]; then
    lane=${2:?missing contract lane}
    : "${ALLBLUE_LIB_DIR:?missing staged release libraries}"
    export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/rust/target}"
    case "$lane" in
        web)
            export ALLBLUE_TS_BUILT=1 ALLBLUE_WASM="$ALLBLUE_LIB_DIR/allblue_wasm.wasm"
            exec python3 scripts/run-sdk-contract.py --strict --lane dart-web --lane ts-web --lane ts-miniapp ;;
        python) exec uv run --with cffi python scripts/run-sdk-contract.py --lane python --strict ;;
        dart) lane=dart-vm ;;
        ts_node) export ALLBLUE_TS_BUILT=1 ;;
    esac
    exec python3 scripts/run-sdk-contract.py --lane "$lane" --strict
fi

case "${SDK_LANE:?missing SDK lane}" in
    c_cpp)
        for linkage in shared static; do
            flags=()
            if [[ $linkage == static ]]; then flags=(-DALLBLUE_STATIC=ON); fi
            build="build-c-$linkage"
            cmake -S c -B "$build" -DALLBLUE_BUILD_TESTS=ON -DALLBLUE_BUILD_EXAMPLES=ON \
                -DALLBLUE_LIB_DIR="$ALLBLUE_LIB_DIR" "${flags[@]}"
            cmake --build "$build" --parallel 4
            ctest --test-dir "$build" --output-on-failure
        done
        bash scripts/test-legacy-abi.sh "$ALLBLUE_LIB_DIR" ;;
    go)
        cd go
        go generate .
        GOEXPERIMENT=cgocheck2 go test -race -v ./... ;;
    dart)
        cd dart
        dart pub get
        dart analyze --fatal-infos
        for pkg in packages/*; do
            if [[ -d "$pkg/test" ]]; then (cd "$pkg" && dart test); fi
        done
        bash packages/allblue_core/test/fixtures/run_ble_provider.sh --discovery-only ;;
    python)
        python3 -m venv .venv-py
        .venv-py/bin/pip install --upgrade pip pytest hatchling
        .venv-py/bin/pip install -e python/allblue -e python/allblue-hid
        .venv-py/bin/pytest python/allblue/tests
        .venv-py/bin/pytest python/allblue-hid/tests ;;
    ts)
        cd ts
        pnpm install --frozen-lockfile
        pnpm build
        pnpm typecheck
        pnpm test ;;
    jvm)
        if [[ -x ${ANDROID_HOME:-}/cmdline-tools/latest/bin/sdkmanager ]]; then
            yes | "$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" --licenses >/dev/null || true
        fi
        jvm/gradlew --max-workers=4 -p jvm check assemble --no-daemon ;;
    zig)
        cd zig
        zig build test ;;
    dotnet)
        dotnet test dotnet/ALLBlue.sln -c Release ;;
    swift)
        swift test --package-path swift --jobs 4 ;;
    *)
        echo "Unknown SDK lane: $SDK_LANE" >&2
        exit 2 ;;
esac
