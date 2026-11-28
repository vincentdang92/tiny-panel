# CLAUDE.md — TinyPanel

Lightweight Docker panel + AI doctor for small VPS (1–2GB RAM). Vietnamese market first.
**Current target: v0.1** — scope is fixed in [docs/v0.1-scope.md](docs/v0.1-scope.md). Do not build features outside it.

## Read first
- [docs/v0.1-scope.md](docs/v0.1-scope.md) — features F1–F11, acceptance criteria, weekly plan
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — components, data flow, security model
- [docs/PRODUCT.md](docs/PRODUCT.md) — positioning, pricing direction (context only)

## Commands
```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
cargo deny check                     # license/advisory gate
cargo run -p tiny-agent -- serve     # panel on 127.0.0.1:7878
# Release (Linux target):
cargo build --release --target x86_64-unknown-linux-musl -p tiny-agent
```
Dev on Windows without Rust: `scripts/check.sh` (fmt + clippy + test) and `scripts/smoke.sh` (real Docker, mount `/var/run/docker.sock`) run inside `docker run --rm -v "${PWD}:/app" -v tiny-cargo-registry:/usr/local/cargo/registry -v tiny-target:/app/target -w /app rust:1-slim sh scripts/<name>.sh`.
Release: bump `version` in root `Cargo.toml` → commit → `git tag v<version>` → push tag. `.github/workflows/release.yml` builds static musl binaries (x86_64, aarch64) with cargo-zigbuild and publishes `tiny-<target>.tar.gz`, `install.sh`, `SHA256SUMS`. Installer: `installer/install.sh` (must pass shellcheck; test with `scripts/test-installer-*.sh`).

## Layout
```text
crates/tiny-core/    pure logic, no I/O: redact.rs, diagnose.rs (log slicing, context), prompt.rs
crates/tiny-agent/   binary `tiny`: cli.rs (clap), server.rs (axum), later docker/, metrics/, alerts/, ai/
ui/                  Preact + TS + Tailwind (build `cd ui && npm ci && npm run build`), embedded via rust-embed
installer/           (planned) install.sh + systemd unit
docs/                scope, architecture, product; docs/archive = old specs, do not follow
```

## Two install modes
- **Sidecar**: VPS already has Docker/aaPanel/Coolify/Dokploy. Observe only: never touch ports 80/443, firewall, `daemon.json`.
- **Standalone**: blank VPS. Additionally installs Docker, swap, firewall, Caddy.
Any code that mutates host config MUST check the mode first.

## Security rules (non-negotiable)
1. **No shell strings.** Never `Command::new("sh").arg("-c")`. Use library APIs (bollard, Caddy admin API) or `Command::new(bin).args([...])`.
2. **Redact before egress.** Anything sent to an LLM, Telegram or webhook goes through `tiny_core::redact` (`redact_env_value` / `redact_text`). Add a test for every new secret pattern.
3. **Untrusted data in prompts** is wrapped with `tiny_core::prompt::wrap_untrusted`.
4. **AI never executes** in v0.1. Diagnoses are text suggestions only.
5. **Path guard.** User-supplied paths: `canonicalize()` then `starts_with(allowed_root)`.
6. **Panel binds 127.0.0.1 by default.** Exposing it requires HTTPS. Passwords: argon2. Rate-limit login.
7. **No destructive defaults.** Deleting volumes or data is never automatic; `clean` previews before acting and never removes volumes.

## Coding conventions
- Rust stable, edition 2021, MSRV 1.80. `anyhow` in binaries, `thiserror` in libraries.
- No `.unwrap()`/`.expect()` on request or I/O paths (allowed in tests and for static regex init).
- Deps must build static with musl: rustls only, never openssl. New deps must pass `cargo deny`.
- Keep `tiny-core` free of I/O and async so it stays unit-testable.
- Identifiers, comments, logs: English. **User-facing text (CLI output, UI, AI answers, alerts): Vietnamese.**
- Resource budget: agent ≤ 20MB RSS idle, binary ≤ 12MB. Don't add heavy crates (yara-x, wasmtime, full ORMs).
- Every feature PR: tests + update the checkbox in docs/v0.1-scope.md.

## License
Apache-2.0. SPDX headers optional. Never copy GPL/AGPL code into this repo.
