export CARGO_BUILD_JOBS := env_var_or_default("CARGO_BUILD_JOBS", "4")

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
