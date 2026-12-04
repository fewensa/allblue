#!/usr/bin/env bash
# Called in the installed consumer after the TCP smoke. Reuse its resolved packages.
set -euo pipefail
lane=${1:?expected dotnet, jvm or zig}
tagged=${2:?expected matching source tag}
libdir=${3:-}
fixtures=$(cd -- "$(dirname -- "$0")" && pwd)
suite="$tagged/tests/ble-dotnet-zig"
provider="$suite/provider.py"
run_ble() {
    dbus-run-session -- "${BLUEZ_PYTHON:-/usr/bin/python3}" "$provider" "$@"
}
case "$lane" in
  dotnet)
    cp "$suite/dotnet/Program.cs" Program.cs
    dotnet build --no-restore --maxcpucount:2
    run_ble dotnet run --no-build
    ;;
  jvm)
    src="$tagged/tests/sdk-contract/runners/jvm/src/main"
    mkdir -p src/main/{java,kotlin}/contract
    cp "$src/java/contract/BluezConsumer.java" src/main/java/contract/
    cp "$src/kotlin/contract/BluezKotlin.kt" src/main/kotlin/contract/
    "$fixtures/../../jvm/gradlew" --offline --no-daemon --max-workers=2 -p "$PWD" installDist
    for main in BluezConsumer BluezKotlinKt; do
      run_ble java -Xcheck:jni -cp 'build/install/consumer/lib/*' "contract.$main"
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
