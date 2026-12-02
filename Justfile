export CARGO_BUILD_JOBS := "4"

check-hygiene:
    python3 scripts/check-hygiene.py

fmt-check:
    cargo fmt --manifest-path rust/Cargo.toml --all -- --check

lint-rust:
    cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings

check-rust:
    cargo check --manifest-path rust/Cargo.toml --workspace --all-targets

test-rust:
    cargo test --manifest-path rust/Cargo.toml --workspace

test-core:
    cargo test --manifest-path rust/Cargo.toml -p allblue-core -p allblue-pal

gen-headers-verify:
    ./scripts/gen-headers.sh --verify

build-ffi $target="":
    python3 scripts/allblue_resolver.py --target "$target"

build-wasm:
    #!/usr/bin/env bash
    set -euo pipefail
    output="${CARGO_TARGET_DIR:-rust/target}"
    cargo build --manifest-path rust/Cargo.toml --target-dir "$output" --target wasm32-unknown-unknown -p allblue-wasm --profile release-ffi
    wasm="$output/wasm32-unknown-unknown/release-ffi/allblue_wasm.wasm"
    if command -v wasm-opt >/dev/null; then
        wasm-opt -Oz "$wasm" -o "$wasm.opt"
        mv "$wasm.opt" "$wasm"
    fi

build-xcframework:
    ./scripts/build-xcframework.sh

check-sizes $dist_dir="dist":
    python3 scripts/check-size-budgets.py "$dist_dir"

gen-manifest $version="0.1.0" $dist_dir="dist":
    python3 scripts/gen-manifest.py --version "$version" --commit "$(git rev-parse HEAD)" --dist-dir "$dist_dir"

sync-hashes $manifest="dist/manifest.json":
    python3 scripts/sync-sdk-hashes.py --manifest "$manifest"

prepare-release run_id:
    python3 scripts/prepare-release.py --run-id "{{run_id}}"

test-resolver-faults:
    python3 scripts/test-resolver-faults.py
