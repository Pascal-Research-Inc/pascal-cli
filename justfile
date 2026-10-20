default:
    @just --list

# Format Rust code
fmt:
    cargo fmt --all

# Check formatting
fmt-check:
    cargo fmt --all -- --check

# Lint every target and check installer syntax
lint:
    cargo clippy --all-targets --locked -- -D warnings
    sh -n install.sh

# Run tests
test:
    cargo test --locked
    python3 -m unittest discover -s tests -p test_install.py

# Run the same checks as CI
ci: fmt-check lint test
