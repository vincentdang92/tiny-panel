# Security Policy

TinyPanel is designed for small public VPS deployments with strict defense-in-depth defaults.

## Reporting a Vulnerability

Please **do not** open public GitHub Issues for undisclosed security vulnerabilities.

- Use GitHub Security Advisories (**Security → Advisories → Report a vulnerability**) on this repository so details remain confidential while a fix is prepared.
- Include reproduction steps, affected component (`tiny-agent`, `tiny-core`, `install.sh`, or `ui`), and impact assessment.

## Security Guarantees & Invariants

Every release is checked against automated tests and `cargo clippy -- -D warnings`:

- **No shell execution in agent code:** Docker, Caddy, and filesystem management use explicit Rust APIs (`bollard`, `reqwest` over `127.0.0.1:2019`, explicit `Command::new` argv arrays).
- **Mandatory secret redaction:** `tiny_core::redact` scrubs API keys, `tp_` tokens, JWTs, private keys, and connection credentials before external LLM/Telegram egress or SQLite KB storage.
- **Anti-spoofing reverse proxy trust:** Forwarded client IP (`X-Real-Client-Ip`) and protocol (`X-Forwarded-Proto`) headers are honored only over loopback connections from Caddy, where Caddy overwrites those headers per request.
- **CSRF & brute-force protection:** Browser `Origin`/`Sec-Fetch-Site: cross-site` requests to `/api/mcp*` are blocked (`403`), Host headers pass a dynamic `RwLock` allowlist, and failed logins or MCP token probes trigger per-IP rate limiting.
- **Release artifact integrity:** `install.sh` verifies `SHA256SUMS` for every binary download before execution.
