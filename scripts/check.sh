#!/bin/sh
# Usage (from repo root, on a host with Docker):
#   docker run --rm -v "$PWD:/app" -v tiny-cargo-registry:/usr/local/cargo/registry \
#     -v tiny-target:/app/target -w /app rust:1-slim sh scripts/check.sh
set -u
rustup component add clippy rustfmt >/dev/null 2>&1
echo "== fmt";    cargo fmt --all --check 2>&1 | head -n 80
echo "== clippy"; cargo clippy --workspace --all-targets -- -D warnings 2>&1 | grep -vE '^\s+(Compiling|Checking|Downloaded|Downloading)' | tail -n 120
echo "== test";   cargo test --workspace 2>&1 | grep -E 'test result|panicked|FAILED|error(\[|:)|warning:' | head -n 60
