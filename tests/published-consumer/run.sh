#!/usr/bin/env bash
# Resolve published packages into an empty consumer directory. Keep resolution
# records alongside the receipt so an acceptance run can be inspected later.
set -euo pipefail
export VERSION=${1:?usage: run.sh VERSION LANE EMPTY_DIRECTORY}
lane=${2:?missing lane}
destination=${3:?missing empty consumer directory}
fixtures=$(cd -- "$(dirname -- "$0")" && pwd)
[[ "$VERSION" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || exit 2
mkdir -p -- "$destination"
cd -- "$destination"
[[ -z $(ls -A) ]] || { echo "Consumer directory must be empty" >&2; exit 2; }
unset ALLBLUE_LIB_DIR ALLBLUE_BUILD_FROM_SOURCE ALLBLUE_MIRROR_URL ALLBLUE_OFFLINE
unset ALLBLUE_LIB_FILENAME ALLBLUE_WHEEL_TAG NODE_PATH PYTHONPATH PYTHONOPTIMIZE
export ALLBLUE_CACHE_DIR="$PWD/native-cache" GOWORK=off
checkout_tag() {
    git clone --quiet --depth 1 --branch "v$VERSION" https://github.com/fewensa/allblue.git "${1:-tagged}"
}
tagged_native() {
    # Consume the exact public tag and its checksum-verified native release archive.
    checkout_tag
    lib=$(python3 - "$fixtures/../../scripts" "$VERSION" <<'PY'
import sys
sys.path.insert(0, sys.argv[1])
import allblue_resolver as resolver
print(resolver.resolve(sys.argv[2], "allblue", resolver.host_target(), None))
PY
)
    libdir=$(dirname "$lib")
}

case "$lane" in
  python)
    python3 -m venv venv
    venv/bin/python -m pip --isolated install --index-url https://pypi.org/simple --only-binary=:all: \
      --report resolution.json "allblue==$VERSION"
    cp "$fixtures/python_tcp.py" .
    python3 "$fixtures/tcp_peer.py" --connections 2 -- venv/bin/python -I python_tcp.py
    ;;
  ts-miniapp)
    npm init --yes >/dev/null
    npm install --registry=https://registry.npmjs.org --save-exact "allbluex@$VERSION" "@allbluex/miniapp@$VERSION"
    checkout_tag
    bash "$fixtures/miniapp-tests.sh" "$PWD/tagged"
    ;;
  ts-web)
    suite="$fixtures/../web-vhil"
    cp "$suite/"{package.json,*.ts,*.mjs} .
    npm install --registry=https://registry.npmjs.org --save-exact "allbluex@$VERSION" \
      "@allbluex/web@$VERSION" "@allbluex/hid@$VERSION"
    node build-harness.mjs --published
    browser_deps=()
    if [[ ${GITHUB_ACTIONS:-} == true ]]; then browser_deps+=(--with-deps); fi
    npx --no-install playwright install "${browser_deps[@]}" chromium
    ALLBLUE_PUBLISHED_TEST=1 npx --no-install playwright test --workers=1
    ;;
  ts-node)
    npm init --yes >/dev/null
    npm install --registry=https://registry.npmjs.org --save-exact "allbluex@$VERSION"
    cp "$fixtures/node_tcp.mjs" .
    python3 "$fixtures/tcp_peer.py" -- node node_tcp.mjs
    ;;
  go)
    module=github.com/fewensa/allblue/go
    export GOFLAGS="-p=2" CGO_ENABLED=1 GOPROXY=https://proxy.golang.org
    go mod init example.org/allblue-consumer
    cp "$fixtures/go_tcp.go" ./main.go
    go get "$module@v$VERSION"
    go list -m -json "$module" > resolution.json
    test "$(go list -m -f '{{.Version}}' "$module")" = "v$VERSION"
    go run "$module/cmd/allblue-setup@v$VERSION" -out "$PWD/native"
    CGO_LDFLAGS="-L$PWD/native" go build -o consumer .
    python3 "$fixtures/tcp_peer.py" -- ./consumer
    ;;
  rust)
    cargo init --bin --name published_consumer --vcs none .
    cp "$fixtures/tcp.rs" src/main.rs
    cargo add "allblue@=$VERSION" --no-default-features --features net,async
    cargo add futures-lite@2
    cargo build --locked --jobs 2
    python3 "$fixtures/tcp_peer.py" --connections 2 -- ./target/debug/published_consumer
    ;;
  c_cpp)
    tagged_native
    flags=(-L"$libdir" "-Wl,-rpath,$libdir" -lallblue)
    cc -std=c11 -I"$libdir/../include" "$fixtures/tcp.c" "${flags[@]}" -o c11
    python3 "$fixtures/tcp_peer.py" -- ./c11
    for mode in raii nothrow; do
      extra=()
      if [[ $mode == nothrow ]]; then extra+=(-fno-exceptions); fi
      c++ -std=c++17 "${extra[@]}" -Itagged/c/include "$fixtures/tcp.cpp" "${flags[@]}" -o "cpp17-$mode"
      python3 "$fixtures/tcp_peer.py" -- "./cpp17-$mode"
    done
    ;;
  dart)
    : "${FLUTTER_DEVICE:?Set FLUTTER_DEVICE to the target device ID}"
    flutter create --project-name published_consumer --no-pub .
    flutter pub add "allblue:$VERSION" "allblue_flutter:$VERSION"
    flutter pub add 'dev:integration_test:{"sdk":"flutter"}'
    flutter pub get
    mkdir -p integration_test
    cp "$fixtures/published_tcp_smoke_test.dart" integration_test/
    flutter test integration_test/published_tcp_smoke_test.dart -d "$FLUTTER_DEVICE"
    ;;
  swift)
    mkdir -p Sources/Smoke
    cp "$fixtures/tcp.swift" Sources/Smoke/main.swift
    cat > Package.swift <<EOF
// swift-tools-version: 6.0
import PackageDescription
let package = Package(
    name: "PublishedConsumer",
    platforms: [.macOS(.v13)],
    dependencies: [.package(url: "https://github.com/fewensa/allblue-swift.git", exact: "$VERSION")],
    targets: [.executableTarget(name: "Smoke", dependencies: [.product(name: "ALLBlue", package: "allblue-swift")])]
)
EOF
    swift package resolve
    swift build --jobs 2
    python3 "$fixtures/tcp_peer.py" -- "$(swift build --show-bin-path)/Smoke"
    ;;
  zig)
    tagged_native
    zig build-exe -lc -L "$libdir" -rpath "$libdir" -lallblue --dep allblue \
      "-Mroot=$fixtures/tcp.zig" -I "$libdir/../include" -Mallblue=tagged/zig/src/root.zig -femit-bin=consumer
    python3 "$fixtures/tcp_peer.py" -- ./consumer
    ;;
  jvm)
    mkdir -p src/main/{java,kotlin}
    cp "$fixtures/JavaTcp.java" src/main/java/
    cp "$fixtures/Tcp.kt" src/main/kotlin/
    cp "$fixtures/build.gradle.kts" .
    echo 'rootProject.name = "consumer"' > settings.gradle.kts
    "$fixtures/../../jvm/gradlew" --no-daemon --max-workers=2 -p "$PWD" \
      --write-locks installDist
    python3 "$fixtures/tcp_peer.py" --connections 2 -- build/install/consumer/bin/consumer
    ;;
  dotnet)
    dotnet new console --name Consumer --output . --no-restore
    cp "$fixtures/tcp.cs" Program.cs
    dotnet add package ALLBlue --version "[$VERSION]" --no-restore
    dotnet restore --use-lock-file --source https://api.nuget.org/v3/index.json
    dotnet build --no-restore --maxcpucount:2
    python3 "$fixtures/tcp_peer.py" -- dotnet run --no-build
    ;;
  *) echo "Unknown consumer lane: $lane" >&2; exit 2 ;;
esac
# The paired GATT/IVT consumers first ship in 0.2.6. Older tags can still replay TCP.
if [[ "$lane" =~ ^(rust|dart|c_cpp|go|python|ts-node|dotnet|jvm|zig)$ ]]; then
    if python3 -c 'import sys; sys.exit(tuple(map(int, sys.argv[1].split("."))) < (0, 2, 6))' "$VERSION"; then
        if [[ "$lane" == zig || "$lane" == c_cpp ]]; then
            source_tag="$PWD/tagged"
        else
            # Keep tagged SDK projects outside the .NET consumer's recursive source glob.
            source_tag=$(mktemp -d)
            trap 'rm -rf -- "$source_tag"' EXIT
            checkout_tag "$source_tag"
        fi
        bash "$fixtures/ble-host.sh" "$lane" "$source_tag" "${libdir:-}"
    fi
fi
python3 "$fixtures/receipt.py" "$lane" "$VERSION"
