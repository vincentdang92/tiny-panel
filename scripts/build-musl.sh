#!/bin/sh
# Builds a static x86_64 musl release locally and packages it like CI.
# Run inside: docker run --rm -v "$PWD:/app" -v tiny-cargo-registry:/usr/local/cargo/registry \
#   -v tiny-target:/app/target -w /app rust:1 sh scripts/build-musl.sh
set -eu
T=x86_64-unknown-linux-musl
apt-get update -qq >/dev/null && apt-get install -y -qq musl-tools >/dev/null
rustup target add "$T" >/dev/null 2>&1
export CC_x86_64_unknown_linux_musl=musl-gcc
cargo build --release -p tiny-agent --target "$T" 2>&1 | tail -n 3
rm -rf dist && mkdir -p dist/pkg
cp "target/$T/release/tiny" LICENSE README.md dist/pkg/
tar -czf "dist/tiny-$T.tar.gz" -C dist/pkg tiny LICENSE README.md
cp installer/install.sh dist/
(cd dist && sha256sum "tiny-$T.tar.gz" install.sh > SHA256SUMS)
ls -l "target/$T/release/tiny" "dist/tiny-$T.tar.gz"
file "target/$T/release/tiny" 2>/dev/null || true
cat dist/SHA256SUMS
