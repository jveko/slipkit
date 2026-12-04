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
    cargo clippy --workspace --all-targets -- -D warnings

# Run the test suite
test:
    cargo test --workspace
