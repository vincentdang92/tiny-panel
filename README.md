# TinyPanel

**English** · [Tiếng Việt](README.vi.md)

[![License](https://img.shields.io/badge/license-Apache--2.0-emerald.svg)](LICENSE)
[![Idle RAM](https://img.shields.io/badge/idle%20RAM-~5%20MB-0ea5e9.svg)](#why-tinypanel)
[![MCP](https://img.shields.io/badge/MCP-Streamable%20HTTP%20%2B%20STDIO-8b5cf6.svg)](#60-second-zero-ssh-mcp-setup)
[![Platforms](https://img.shields.io/badge/musl%20static-x86__64%20%7C%20aarch64-zinc.svg)](#install)

> **The ~5 MB Rust alternative to Coolify & Dokploy for $4 (1 GB RAM) VPS.**
> Deploy apps or raw source code straight from **Cursor, Claude Code, Antigravity, Windsurf, or n8n** to automatic HTTPS via a **1-line Zero-SSH Magic MCP URL** — with a built-in container security shield, instant rollback, and `< 1 ms` offline troubleshooting.

<!-- Drop a 25-second GIF showing: copy Magic MCP URL -> paste into Cursor/Antigravity -> deploy live HTTPS web app at docs/media/demo.gif -->

---

## Why TinyPanel?

Most modern self-hosted PaaS panels eat **2 GB+ RAM** just to boot Traefik, queues, and heavy runtimes — and force beginners through SSH keys, DNS panels, and Traefik labels. TinyPanel ships as a single **~5 MB static Rust binary** (`~5 MB` RSS idle) with a built-in Preact Bento UI, Docker Compose security guard, Caddy auto-SSL, and native MCP server.

```mermaid
flowchart LR
  IDE["Cursor / Claude Code / Antigravity / n8n"] -- "1-line HTTPS POST /api/mcp/<token>\n(or SSH STDIO)" --> CADDY["Caddy Auto-HTTPS\n(tp-hex.ip.sslip.io or custom domain)"]
  CADDY -- "X-Real-Client-Ip +\nHSTS / CSP / No-Sniff" --> AGENT["tiny-agent (~5 MB RAM)\nAxum + SQLite + Embedded UI + KB"]
  AGENT -- "Docker Socket\n(Security Shield + Rollback)" --> APPS["Hardened Containers\n(WordPress, n8n, Node, Python...)"]
```

| Capability | **TinyPanel (`v0.8.0`)** | Coolify | Dokploy | Portainer |
|---|---|---|---|---|
| **Idle Memory Footprint** | **~5 MB RAM** | 2 GB+ recommended | 2 GB+ recommended | ~150–300 MB |
| **Native AI Agent MCP Server** | **Built-in (`0 MB` extra)** | External / third-party | External / third-party | No |
| **Zero-SSH Auto-HTTPS + Stealth 404** | **1-click `sslip.io` + secret path (404 gate)** | Public login on `/` | Public login on `/` | Manual proxy |
| **Self-Verifying Support Agent** | **3-lane ReAct SafeRead + Pre-Flight Risk + Post-Verify** | No | No | No |
| **Runs Alongside Existing Panels** | **Sidecar mode (no port 80/443 conflict)** | Needs clean VPS | Needs clean VPS | Host Docker only |
| **Container Security Shield** | **Built-in Compose blocker & hardener** | Manual Compose | Manual Compose | Manual Compose |
| **Secret Redaction & Volume Guard** | **Automatic (`tp_`, JWT, keys, DB URLs)** | Partial | Partial | No |

---

## 60-Second Zero-SSH MCP Setup

Run on Ubuntu, Debian, or Alpine (`x86_64` or `aarch64`, root required):

```sh
curl -fsSL https://github.com/vincentdang92/tiny-panel/releases/latest/download/install.sh | sudo sh
```

*(Running alongside Coolify, aaPanel, Dokploy, or Nginx? Add `--sidecar` — TinyPanel detects existing proxies automatically and never touches ports `80`/`443`.)*

On a clean VPS (**Standalone mode**), the installer sets up 1 GB Swap (when RAM < 2 GB), Docker with `10 MB x 3` log rotation, UFW firewall (with Cloud Metadata SSRF protection), Caddy HTTPS, an unguessable HTTPS panel domain (`https://tp-<hex>.<ip>.sslip.io`), and a **1-time 15-minute setup link** behind a **12-char Stealth Entrance Path** (`/<slug>?setup=tps_...`). Scanners hitting `/` or `/api/auth/login` receive an empty `404`.

Next, generate your **1-Line Magic MCP URL**:

```sh
sudo tiny mcp-setup
```

Paste the printed JSON directly into **Antigravity**, **Cursor**, **Claude Code**, **Windsurf**, or **n8n** (`mcp_config.json`) — no SSH keys, no tunnels, no domain registrar needed:

```json
{
  "mcpServers": {
    "tinypanel-vps": {
      "url": "https://tp-a1b2c3d4.203-0-113-10.sslip.io/api/mcp/tp_your_secret_token"
    }
  }
}
```

Ask your AI coding agent: *"Check VPS health and deploy this project as a live HTTPS site with persistent storage"* — `tiny_deploy_source` uploads, builds, runs the Security Shield, snapshots a rollback point, and serves HTTPS automatically.

> Prefer zero open HTTP endpoints? Use **SSH STDIO mode** (`"command": "ssh", "args": ["root@<VPS_IP>", "tiny", "mcp"]`) or disable the panel domain anytime with `sudo tiny panel-domain --off`.

---

## Key Features

- **1-Click App Store (21 Hardened Templates):** WordPress, Ghost, PHP + File Manager, n8n, Node-RED, NocoDB, Uptime Kuma, Vaultwarden, Umami, Stirling-PDF, FileBrowser, Memos, Linkding, Gotify, Wallos, Gitea, PostgreSQL, MariaDB, MongoDB, Redis — auto-generated passwords, small-VPS memory caps, persistent volumes, and optional instant HTTPS domain.
- **Container Security Shield:** Rejects dangerous Compose directives (`privileged: true`, `docker.sock` mounts, host `/etc` binds, unsafe capabilities), enforces `no-new-privileges`, `pids_limit`, `cap_drop: NET_RAW`, internal DB networks, and optional Caddy Basic Auth password lock.
- **Anti-Stateless Volume Guard:** Inspects container mounts before updates and warns if user data lacks persistent volumes.
- **Embedded Knowledge Base & Self-Learning Memory (`< 1 ms`, `0 MB` idle):** 18 app playbooks + 40+ Docker/SSL/OOM/DB crash signatures work **100% offline without an LLM API key**, plus SQLite incident memory that learns verified fixes across restarts.
- **Agentic Support Helper (`AI Flow Engineering 20/80`):** Uses 3-lane routing (`kb_fast` <1ms, `offline_tools` live read-only inspection, `react_llm` bounded 3-step SafeRead ReAct + JSON auto-repair), streams live SSE **Tool Trace** steps, enforces a **Pre-Flight Risk Guard** (`Low`/`Medium`/`High` + low-RAM / Stateless warnings + per-action checkboxes), verifies live container health after execution, and persists redacted chat history in SQLite.
- **AI Doctor ("Why did my app crash?"):** Optional BYOK (Google Gemini, OpenAI, Anthropic, or local Ollama) with automatic secret redaction and Telegram / Webhook instant crash alerts.
- **1-Click Streaming Backups & Visual Stack Editor:** Streams configs + volumes into `.tar.gz` archives without buffering in RAM; inspect `.env` secrets, tune memory limits, update images, or roll back in 1 click.
- **Bilingual UI (English & Vietnamese):** Embedded into the binary via `rust-embed` with smooth real-time area charts.

---

## Defense-in-Depth Security

TinyPanel is built with strict invariants audited continuously in Rust (`cargo clippy -- -D warnings`):

1. **Zero Shell Injection:** Never invokes `sh -c` in the agent; all container, proxy, and build operations use Bollard APIs, Caddy JSON Admin API, or explicit `Command::new` argv arrays.
2. **Hardened Caddy & Anti-Spoofing Proxy:** Panel routes enforce `Strict-Transport-Security`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, strict CSP, and strip `Server`/`X-Powered-By`. Client IPs (`X-Real-Client-Ip`) and `X-Forwarded-Proto` are trusted **only** over loopback from Caddy.
3. **4-Tier Stealth Access (Invisible to Scanners & Shodan):**
   - *Tier 1 (15-Min One-Time Onboarding):* Fresh installs lock public Web UI access automatically after 15 minutes (`404`) if initial setup isn't completed (`tiny onboarding-link` re-issues).
   - *Tier 2 (Stealth 404 Secret Entrance):* Only `GET /<12-char-slug>` unlocks an `HttpOnly; Secure; SameSite=Strict` gate cookie (`tiny_gate`); every other unauthenticated path returns a 0-byte `404` (`tiny entrance --rotate` revokes old links instantly).
   - *Tier 3 (Hardened SSH Keepalive):* Direct `127.0.0.1:7878` SSH tunnels always bypass the public gate (`tiny tunnel-cmd`).
4. **Protected MCP Transport:** Supports MCP `2025-03-26` Streamable HTTP with `Origin` / `Sec-Fetch-Site: cross-site` CSRF rejection, proxied plain-HTTP rejection, per-IP brute-force rate limiting, scoped SHA-256 hashed tokens (`read`, `deploy`, `admin`), and `Cache-Control: no-store`.
5. **Automatic Secret Redaction:** `tiny_core::redact` scrubs `tp_`, `tps_`, JWTs, API keys, private keys, and DB credentials before logs reach LLMs, Telegram alerts, MCP callers, or SQLite memory.
6. **Tamper-Evident Audit Log & Argon2id Sessions:** SQLite hash-chained audit triggers + OWASP low-memory Argon2id (`7 MiB`, `t=5`) + `HttpOnly; SameSite=Strict` cookies.

See [SECURITY.md](SECURITY.md) for responsible disclosure and verification commands.

---

## Install Options & CLI Reference

| Action | Command |
|---|---|
| Standard install (auto-detects Standalone / Sidecar) | `curl -fsSL https://github.com/vincentdang92/tiny-panel/releases/latest/download/install.sh \| sudo sh` |
| Force Sidecar + install Docker only | `curl -fsSL …/install.sh \| sudo sh -s -- --sidecar --with-docker` |
| Upgrade (preserves SQLite data & containers) | Re-run the install command |
| Generate 1-line Magic MCP URL (no SSH) | `sudo tiny mcp-setup [--scope read\|deploy\|admin] [--days 90]` |
| Show / rotate Stealth 404 Secret Entrance | `sudo tiny entrance [--rotate]` |
| Re-issue 15-min one-time setup link | `sudo tiny onboarding-link [--minutes 15]` |
| Manage panel HTTPS domain (`sslip.io` or custom) | `sudo tiny panel-domain [--auto \| --domain panel.example.com \| --off \| --show]` |
| Print keepalive SSH tunnel command (Sidecar) | `sudo tiny tunnel-cmd` |
| Live host & container summary | `sudo tiny status` |
| AI crash diagnosis / Disk prune (never touches volumes) | `sudo tiny doctor <container>` · `sudo tiny clean` |
| Uninstall (keep data / purge all) | `curl -fsSL …/install.sh \| sudo sh -s -- --uninstall [--purge]` |

<details>
<summary>SSH Tunnel fallback (when Sidecar or panel-domain is off)</summary>

```sh
ssh -N -o ServerAliveInterval=60 -o ServerAliveCountMax=3 -L 7878:127.0.0.1:7878 root@<VPS_IP>
# Open http://localhost:7878
```

</details>

---

## TinyPanel Cloud (Early Access) & Open-Core Commitment

**Single-node `tiny-agent` is 100% free and open-source under [Apache-2.0](LICENSE) — forever.**

Building for multiple servers, clients, or teams behind strict firewalls?

> **TinyPanel Cloud ($5/mo · Coming Soon):**
> - Zero-port **Outbound Cloud Tunnel** (use mobile UI + Magic MCP URL even in Sidecar mode or behind NAT without opening ports 80/443)
> - Unified **Multi-VPS Dashboard**
> - Scheduled encrypted **Cloud Backups to Cloudflare R2 / S3**
> - Managed **AI Credits** for 24/7 crash diagnosis (no separate API keys required)
>
> 👉 **[Join the TinyPanel Cloud Early Access Waitlist](https://forms.gle/tinypanel-cloud-waitlist)**

---

## Development & Release Verification

```sh
# Build UI + verify Rust formatting, lints, and 100+ unit/integration tests
cd ui && npm ci && npm run build
cd .. && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

See [CONTRIBUTING.md](CONTRIBUTING.md) and [Architecture Overview](docs/ARCHITECTURE.md).

## Sponsor

If TinyPanel saves RAM or rescues a late-night outage on your VPS: **GitHub Sponsors · Ko-fi** *(links coming soon)* — starring the repo helps tiny servers go further!

## License

[Apache-2.0](LICENSE)
