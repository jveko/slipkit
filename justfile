# List available recipes
default:
    @just --list

# Install pinned tools and git hooks
setup:
    mise install
    hk install

# Run every linter on all files
check:
    hk check --all

# Auto-fix formatting and lint issues on all files
fix:
    hk fix --all

# Format Rust code
fmt:
    cargo fmt --all

# Lint Rust code, warnings are errors
lint:
    cargo clippy --workspace --all-targets --all-features -- -D warnings

# Check dependency licenses, advisories, bans and sources
deny:
    cargo deny --locked check

# Check dependency policy without advisories
deny-policy:
    cargo deny --locked check bans licenses sources

# Check dependency advisories
deny-advisories:
    cargo deny --locked check advisories

# Run the test suite
test:
    cargo test --workspace --all-features --locked
    cargo test -p slipkit-core --no-default-features --locked
    cargo test -p slipkit-render --no-default-features --locked
    cargo test -p slipkit --no-default-features --locked
    cargo test -p slipkit --no-default-features --features raster,builtin-profiles --locked
    cargo test --workspace --no-default-features --doc --locked

# Build the C ABI and run the C smoke test against it
# Reads CARGO_TARGET_DIR when set, otherwise target
ffi-smoke:
    #!/usr/bin/env bash
    set -euo pipefail
    target_dir="${CARGO_TARGET_DIR:-target}"
    cargo build -p slipkit-ffi --locked
    cc -std=c11 -Wall -Wextra -Werror \
        -I crates/slipkit-ffi/include \
        crates/slipkit-ffi/tests/c/smoke.c \
        -o "$target_dir/slipkit-ffi-smoke" \
        -L "$target_dir/debug" -lslipkit_ffi
    LD_LIBRARY_PATH="$target_dir/debug${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
    DYLD_LIBRARY_PATH="$target_dir/debug${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}" \
        "$target_dir/slipkit-ffi-smoke"

# Prove slipkit-core builds without the standard library
no-std:
    RUSTFLAGS="-D warnings" cargo build -p slipkit-core --no-default-features --features builtin-profiles --target thumbv7em-none-eabihf --locked

# Check rustdoc for warnings
#
# The second line checks the default features, which plain `cargo doc` and a
# docs.rs build use. `--all-features` does not cover that combination.
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps --locked
    RUSTDOCFLAGS="-D warnings" cargo doc -p slipkit --no-deps --locked

# Check every feature combination, warnings are errors
#
# The transport features are checked on their own instead of in the powerset.
# `tcp` enables `transport`, so the full powerset triples the builds for
# combinations that add no coverage. The powerset keeps every combination of
# the document, drawing, profile and schema features, and the explicit runs
# cover `transport` and `tcp` with and without the default features.
features:
    RUSTFLAGS="-D warnings" cargo hack check --feature-powerset --exclude-features transport,tcp --all-targets --locked
    RUSTFLAGS="-D warnings" cargo hack check -p slipkit --features transport --all-targets --locked
    RUSTFLAGS="-D warnings" cargo hack check -p slipkit --features tcp --all-targets --locked
    RUSTFLAGS="-D warnings" cargo hack check -p slipkit --no-default-features --features transport --all-targets --locked
    RUSTFLAGS="-D warnings" cargo hack check -p slipkit --no-default-features --features tcp --all-targets --locked
    cargo hack test -p slipkit --feature-powerset --exclude-features transport,tcp --locked
    cargo hack test -p slipkit --features transport --locked
    cargo hack test -p slipkit --features tcp --locked
    cargo hack test -p slipkit --no-default-features --features transport --locked
    cargo hack test -p slipkit --no-default-features --features tcp --locked

# Regenerate bundled ESC/POS profiles from the pinned escpos-printer-db commit
profiles *args:
    cargo xtask profiles {{ args }}

# Regenerate the document JSON Schema
schema:
    cargo xtask schema

# Regenerate the Dart package's fixtures from the Rust builder
flutter-fixtures:
    cargo xtask flutter-fixtures

# Format, analyze and test the Dart package
flutter-check:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -p slipkit-cli --locked
    cli="${CARGO_TARGET_DIR:-$PWD/target}/debug/slipkit"
    cd bindings/flutter
    # `dart pub` cannot resolve the example's `flutter_test` SDK dependency; `flutter pub` can.
    flutter pub get
    dart format --output=none --set-exit-if-changed lib test tool hook
    dart analyze --fatal-warnings --fatal-infos lib test tool hook
    SLIPKIT_CLI="$cli" dart test

# Analyze, test and build the Flutter example for Linux
flutter-example:
    #!/usr/bin/env bash
    set -euo pipefail
    cd bindings/flutter/example
    flutter pub get
    flutter analyze --fatal-infos
    flutter test
    flutter build linux

# Fuzz one target, libFuzzer flags go after the target
fuzz target="document" *args:
    cargo +nightly fuzz run {{ target }} -- {{ if args == "" { "-max_total_time=60" } else { args } }}

# List cargo-fuzz targets
fuzz-list:
    cargo fuzz list

# Stable check of the separate fuzz workspace
fuzz-check:
    cargo clippy --manifest-path fuzz/Cargo.toml --all-targets --locked -- -D warnings
    cargo fmt --manifest-path fuzz/Cargo.toml -- --check

# Format the separate fuzz workspace
fuzz-fmt:
    cargo fmt --manifest-path fuzz/Cargo.toml

# CI checks that run locally
ci: check test no-std doc
