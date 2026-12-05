#!/usr/bin/env bash
# Called in the installed consumer after the TCP smoke. Reuse its resolved packages.
set -euo pipefail
lane=${1:?expected a native consumer lane}
tagged=${2:?expected matching source tag}
libdir=${3:-}
fixtures=$(cd -- "$(dirname -- "$0")" && pwd)
suite="$tagged/tests/ble-dotnet-zig"
provider="$suite/provider.py"
run_ble() {
    dbus-run-session -- "${BLUEZ_PYTHON:-/usr/bin/python3}" "$provider" "$@"
}
case "$lane" in
  rust|dart|c_cpp|go|python|ts-node)
    if [[ -z ${ALLBLUE_BLE_FIXTURE:-} ]]; then
      cargo build --manifest-path "$tagged/rust/Cargo.toml" --target-dir "$tagged/fixture-target" \
        --jobs 2 -p allblue-hwsim --example ble_sdk_fixture
      ALLBLUE_BLE_FIXTURE="$tagged/fixture-target/debug/examples/ble_sdk_fixture"
    else
      test "$(cat "$(dirname "$ALLBLUE_BLE_FIXTURE")/tag-commit")" = "$(git -C "$tagged" rev-parse HEAD)"
    fi
    ;;
esac
case "$lane" in
  rust)
    mkdir -p src/bin
    cp "$fixtures/ble.rs" src/bin/ble.rs
    cargo add "allblue@=$VERSION" --no-default-features --features ble,net,async
    cargo build --locked --bin ble --jobs 2
    "$ALLBLUE_BLE_FIXTURE" target/debug/ble
    ;;
  dart)
    cp "$fixtures/published_ble_smoke_test.dart" integration_test/
    "$ALLBLUE_BLE_FIXTURE" flutter test integration_test/published_ble_smoke_test.dart -d "$FLUTTER_DEVICE"
    ;;
  c_cpp)
    for mode in c11 cpp17 cpp17-nothrow; do
      compiler=(cc -x c -std=c11)
      header=ble_fixture.h
      if [[ $mode == cpp17* ]]; then
        compiler=(c++ -x c++ -std=c++17)
        header=ble_fixture.hpp
        if [[ $mode == cpp17-nothrow ]]; then compiler+=(-fno-exceptions); fi
      fi
      printf '#include "%s"\nint main(void) { test_ble_fixture(); return 0; }\n' "$header" | \
        "${compiler[@]}" -I"$tagged/c/tests" -I"$libdir/../include" -I"$tagged/c/include" - \
          -L"$libdir" -Wl,-rpath,"$libdir" -lallblue -o "$mode-ble"
      "$ALLBLUE_BLE_FIXTURE" "./$mode-ble"
    done
    ;;
  go)
    cp "$tagged/go/ble_capability_test.go" .
    CGO_LDFLAGS="-L$PWD/native" go test -c -o ble-consumer.test ble_capability_test.go
    "$ALLBLUE_BLE_FIXTURE" ./ble-consumer.test -test.v
    ;;
  python)
    cp "$tagged/python/allblue/tests/test_ble.py" .
    venv/bin/python -m pip --isolated install --index-url https://pypi.org/simple pytest
    "$ALLBLUE_BLE_FIXTURE" venv/bin/python -I -m pytest -q test_ble.py \
      -k 'public_native_bluez or native_ivt_credit_exhaustion'
    ;;
  ts-node)
    cp "$tagged/ts/packages/node/test/ble.test.mjs" .
    "$ALLBLUE_BLE_FIXTURE" node --test ble.test.mjs
    ;;
  dotnet)
    cp "$suite/dotnet/Program.cs" "$suite/dotnet/Targeted.cs" .
    dotnet build --no-restore --maxcpucount:2
    run_ble dotnet run --no-build
    ;;
  jvm)
    src="$tagged/tests/sdk-contract/runners/jvm/src/main"
    mkdir -p src/main/{java,kotlin}/contract
    cp "$src/java/contract/BluezConsumer.java" src/main/java/contract/
    cp "$src/kotlin/contract/BluezKotlin.kt" "$src/kotlin/contract/TargetedCutoff.kt" src/main/kotlin/contract/
    "$fixtures/../../jvm/gradlew" --offline --no-daemon --max-workers=2 -p "$PWD" installDist
    for main in BluezConsumer BluezKotlinKt; do
      run_ble --paced-ivt-only java -Xcheck:jni -cp 'build/install/consumer/lib/*' "contract.$main"
    done
    ;;
  zig)
    zig build-exe -lc -j2 -L "$libdir" -lallblue -rpath "$libdir" --dep allblue \
      "-Mroot=$suite/ble.zig" -I "$libdir/../include" "-Mallblue=$tagged/zig/src/root.zig" -femit-bin=ble-consumer
    run_ble ./ble-consumer
    ;;
  *) exit 2 ;;
esac
git -C "$tagged" rev-parse HEAD > ble-fixture-commit
