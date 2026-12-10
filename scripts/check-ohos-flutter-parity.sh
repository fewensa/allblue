#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
shared=platforms/ohos/src/main
flutter=dart/packages/allblue_flutter/ohos/src/main

diff -ru --exclude=AllblueFlutterPlugin.ets "$shared/ets" "$flutter/ets"
diff -ru "$shared/cpp/types" "$flutter/cpp/types"
