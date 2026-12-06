# Contributing to TinyPanel

Thank you for helping make small-VPS self-hosting fast, safe, and accessible!

## Project Layout

- `crates/tiny-core` — Pure, I/O-free logic: secret redaction (`redact.rs`), log slicing (`diagnose.rs`), static Knowledge Base & Micro-RAG (`kb.rs`), Compose security inspection & hardening (`compose.rs`).
- `crates/tiny-agent` — Static `tiny` binary: CLI (`cli.rs`), HTTP/WebSocket server (`server.rs`), Caddy Admin API client (`caddy.rs`), Docker client (`docker.rs`), SQLite store (`store.rs`), native MCP server (`mcp.rs`).
- `ui/` — Preact + TypeScript + Tailwind CSS frontend bundled into the Rust binary via `rust-embed`.
- `installer/install.sh` — POSIX shell installer with SHA-256 verification and systemd hardening.
- `deploy/cloudflare-get/` — Optional Cloudflare Worker gateway for branded `install.sh` hosting.

## Local Checks Before Opening a PR

1. **Build the UI** (must run before Cargo so `rust-embed` picks up latest assets):
   ```sh
   cd ui && npm ci && npm run build
   ```
2. **Lint shell scripts** (`shellcheck` must pass with zero warnings):
   ```sh
   shellcheck installer/install.sh scripts/*.sh
   ```
3. **Run Rust formatting, Clippy, and all tests**:
   ```sh
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

## Contribution Rules

- Keep the agent lean (`~5 MB` RSS target) — avoid heavy crates or OpenSSL (`rustls` only).
- Never delete Docker volumes automatically.
- Keep user-facing UI strings synchronized across both `dict.vi` and `dict.en` in `ui/src/i18n.ts`.
- Keep all contributions compatible with **Apache-2.0**.
