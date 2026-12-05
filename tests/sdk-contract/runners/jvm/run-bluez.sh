#!/usr/bin/env bash
# Production JNI and Linux BlueZ backend, hosted on a private D-Bus.
set -euo pipefail
suite=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$suite/../../../.." && pwd)
: "${ALLBLUE_LIB_DIR:?set to a directory containing a source-built liballblue.so}"
"$repo/jvm/gradlew" --max-workers=2 -PallbluePublishing -p "$suite" installDist
classpath="$suite/build/install/sdk-contract-jvm/lib/*"
provider="$repo/tests/ble-dotnet-zig/provider.py"
dbus-run-session -- "${PYTHON:-python3}" "$provider" --paced-ivt-only \
  "${JAVA8:-java}" -Xcheck:jni -cp "$classpath" contract.BluezConsumer
dbus-run-session -- "${PYTHON:-python3}" "$provider" --paced-ivt-only \
  java -Xcheck:jni -cp "$classpath" contract.BluezKotlinKt
