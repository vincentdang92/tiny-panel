#!/bin/sh
# Smoke test against the real Docker daemon (socket mounted at /var/run/docker.sock).
set -u
rustup component add rustfmt >/dev/null 2>&1
cargo fmt --all
cargo build -q -p tiny-agent 2>&1 | tail -n 20
T=./target/debug/tiny
echo "== tiny status";            $T status 2>&1 | head -n 14
echo "== tiny logs (tail 3)";     $T logs tiny-smoke-ok -n 3 2>&1
echo "== tiny logs crash";        $T logs tiny-smoke-crash 2>&1
echo "== tiny logs bad ref";      $T logs '../etc' 2>&1; echo "exit=$?"
echo "== tiny logs missing";      $T logs no-such-container 2>&1; echo "exit=$?"
