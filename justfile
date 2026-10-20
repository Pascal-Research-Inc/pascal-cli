default:
    @just --list

# Format Rust code
fmt:
    cargo fmt --all

# Check formatting
fmt-check:
    cargo fmt --all -- --check

# Lint every target
lint:
    cargo clippy --all-targets --locked -- -D warnings

# Run tests
test:
    cargo test --locked

# Run the same checks as CI
ci: fmt-check lint test
