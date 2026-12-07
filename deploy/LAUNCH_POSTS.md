# TinyPanel Launch Copywriting Kit (`v0.7.0`)

Ready-to-paste, authentic launch posts tailored to each community's rules and tone, plus an engineering FAQ cheat-sheet for handling technical skepticism.

> **Before posting:** Make sure `docs/media/demo.gif` (or UI screenshots) and the real Google Form link in `README.md` / `ui/src/config.ts` are updated, and upload `docs/media/social-preview.png` under **GitHub → Settings → Social preview**.

---

## 1. Hacker News (`Show HN`)

**Timing tip:** Tuesday–Thursday, 08:00–10:30 AM US Eastern (`19:00–21:30` Vietnam time). Never use hype or marketing adjectives in the title.

**Title:**
`Show HN: TinyPanel – 5MB Rust Docker control panel and MCP server for 1GB VPS`

**URL:**
`https://github.com/vincentdang92/tiny-panel`

**Opening Comment (post immediately after submitting):**

```text
Hi HN, I built TinyPanel because I kept seeing people spin up 2GB+ VPS instances just to run Coolify/Dokploy alongside Traefik, Redis, and background workers for a couple of small apps or n8n workflows — or get stuck debugging SSH keys and reverse proxies from Cursor/Claude Code.

TinyPanel is a single ~5MB static musl binary (tiny-agent + tiny-core + Preact UI embedded via rust-embed) that idles around ~5MB RSS and stores state in bundled SQLite (WAL).

A few technical details that might be interesting:

1. Zero-SSH Auto-HTTPS + 4-Tier Stealth Gate:
   In Standalone mode, Caddy (managed strictly via its localhost:2019 JSON Admin API — never shell sed/Caddyfile edits) provisions a random `tp-<8hex>.<ip>.sslip.io` domain or custom domain. Unauthenticated public scanners hitting `/`, `/api/health`, or `/api/auth/login` receive an empty 0-byte `404` (`Cache-Control: no-store`). Only `GET /<12-char-slug>` unlocks an `HttpOnly; SameSite=Strict; Secure` gate cookie (`tiny_gate`), and fresh installs lock public onboarding after 15 minutes unless completed.

2. Native MCP Server (2025-03-26 Streamable HTTP + SSH STDIO):
   Instead of running a separate Node/Python MCP bridge, `tiny` exposes both `tiny mcp` (stdio over SSH) and `POST /api/mcp/<tp_token>` (1-line URL for Cursor, Claude Code, Antigravity, Windsurf, or n8n) with scoped SHA-256 hashed tokens (`read`, `deploy`, `admin`), Origin / `Sec-Fetch-Site: cross-site` CSRF blocking, proxied plain-HTTP rejection, and per-IP rate limiting (with loopback-only header trust so `X-Real-Client-Ip` can't be spoofed).

3. Embedded Offline KB & Container Shield:
   `tiny-core` ships with 18 hardened Compose templates (`no-new-privileges`, `pids_limit`, `cap_drop: NET_RAW`, internal DB networks), a Compose blocker against `privileged`/`docker.sock`/host `/etc` mounts, an anti-stateless volume check, and an offline `<1ms` diagnostic KB + redaction engine (`tp_`, `tps_`, JWTs, API keys, DB credentials) before anything reaches an LLM or Telegram.

4. Sidecar mode:
   If port 80/443 or Coolify/Dokploy/aaPanel/Nginx is already on the host, it drops into read/manage/diagnose Sidecar mode without touching host ports or firewall rules.

Single-node `tiny-agent` is Apache-2.0. Happy to answer questions about the Rust implementation, Caddy integration, or threat model!
```

---

## 2. Reddit — `r/selfhosted`

**Rule check:** Keep it honest, technical, non-spammy, highlight `Apache-2.0` clearly, and respect the `1 GB RAM` self-hoster ethos.

**Title:**
`I built TinyPanel (Apache-2.0): a ~5MB RAM Rust Docker panel with Zero-SSH HTTPS, Stealth 404 gate, and built-in MCP server for $4 VPS`

**Body:**

```markdown
Hey r/selfhosted!

I run lots of small side-projects and n8n automations on $4–$6 (1GB RAM) VPS boxes. Existing PaaS tools like Coolify and Dokploy are awesome, but they recommend 2GB+ RAM just for the control plane and take over ports 80/443.

So I wrote **TinyPanel** in Rust (**~5MB static musl binary, ~5MB idle RSS**, bundled SQLite, Preact UI embedded in the binary via `rust-embed`, licensed **Apache-2.0**).

### What makes it different for tiny boxes:
- **Two modes — Standalone or Sidecar:**
  - *Standalone (blank VPS):* sets up 1GB Swap (if <2GB RAM), Docker with `10MB x 3` log rotation, UFW (+ blocks Cloud Metadata SSRF `169.254.169.254`), Caddy HTTPS, and an unguessable `tp-<hex>.<ip>.sslip.io` domain.
  - *Sidecar (already running Nginx, aaPanel, Coolify, or Dokploy):* never touches ports `80`/`443` or firewall rules — monitors containers, runs Telegram crash alerts + offline doctor, prunes safely (never deletes Docker volumes), and streams `.tar.gz` backups.
- **Stealth 404 Gate + 15-Min Onboarding Link:**
  I didn't want a public login page sitting on `/` waiting for Shodan/bots. On public HTTPS installs, everything outside a 12-char secret path returns a **0-byte 404**. First-time setup links auto-expire in 15 minutes (`tiny onboarding-link` to re-issue, `tiny entrance --rotate` anytime, or `127.0.0.1:7878` SSH tunnel always works).
- **1-Line Magic MCP URL (or SSH STDIO):**
  Connect Cursor / Claude Code / Antigravity / n8n via `sudo tiny mcp-setup` (`POST /api/mcp/<scoped_token>`) or zero-port `ssh ... tiny mcp`. Supports `tiny_deploy_source` with a Compose Security Shield (blocks `privileged`, `docker.sock`, unsafe mounts), Anti-Stateless volume guard, and 1-click rollback.
- **Zero-API-Key Offline Doctor + BYOK:**
  Built-in `<1ms` diagnostics for 40+ Docker/OOM/SSL/DB failure signatures + self-learning SQLite incident memory (auto-redacts secrets before saving or sending to Telegram/LLMs).

GitHub: https://github.com/vincentdang92/tiny-panel

Single-node `tiny-agent` is free and Apache-2.0 forever. (Long-term I'm exploring an optional paid Cloud add-on for multi-VPS + zero-port outbound tunnels for Sidecar/NAT boxes, waitlisted separately.)

Would love brutal feedback from folks here — especially on the Caddy/Stealth-404 security model and Sidecar workflows!
```

---

## 3. Reddit — `r/cursor`, `r/ClaudeAI`, `r/n8n`

**Focus:** Solving the #1 pain for vibe-coders ("I built an app in Cursor/Claude Code, how do I put it on a cheap VPS without debugging SSH/Traefik/Docker for 3 hours?").

**Title:**
`Deploy apps straight from Cursor / Claude Code to a $4 VPS in 60 seconds (no SSH config, ~5MB RAM, auto HTTPS)`

**Body:**

```markdown
If you build apps with Cursor, Claude Code, or Antigravity (or self-host n8n), deploying to a cheap $4–$5 Ubuntu VPS usually means wrestling with SSH keys, buying a domain, editing Nginx/Traefik configs, and accidentally breaking Docker when RAM hits 1GB.

I open-sourced **TinyPanel** (Rust, Apache-2.0, ~5MB RAM) so you can connect your AI coding agent via a **single HTTPS Magic MCP URL** — zero SSH key setup needed on your laptop:

1. Run once on a fresh VPS:
   `curl -fsSL https://github.com/vincentdang92/tiny-panel/releases/latest/download/install.sh | sudo sh`
   `sudo tiny mcp-setup`
2. Paste the generated JSON (`"url": "https://tp-....sslip.io/api/mcp/tp_..."`) into `mcp_config.json`.
3. Tell Cursor / Claude Code:
   > *"Check my VPS RAM, inspect this repo, and deploy it live over HTTPS with persistent volumes."*

Under the hood, the MCP server:
- Automatically provisions free Let's Encrypt HTTPS (`sslip.io` or your custom domain)
- Runs every Compose file through a Security Shield (no accidental `privileged: true` or missing volumes that wipe your uploads on redeploy)
- Snapshots the previous working config so 1-click rollback works if a deploy crashes
- Hides the Web UI behind a Stealth 404 secret path (and locks uncompleted installs after 15 mins)

Repo (free & Apache-2.0): https://github.com/vincentdang92/tiny-panel

Curious what other MCP tools you'd want your coding agent to have when managing a live VPS!
```

---

## 4. Cộng đồng Việt Nam (Facebook Group n8n / Vibe-Coding / Indie Dev / Telegram)

**Tiêu đề / Mở đầu (Hook mạnh đúng nỗi đau):**

```text
Anh em hay dùng Cursor / Antigravity / Claude Code hoặc chạy n8n trên VPS 1GB ($4–$5) hẳn từng gặp cảnh:
❌ Cài Coolify / Dokploy thì bắt tối thiểu 2GB RAM, cài xong hết sạch tài nguyên chạy app.
❌ Config SSH key, mở tunnel, trỏ DNS, sửa Nginx/SSL gãy lên gãy xuống.
❌ Nửa đêm app chết OOM hoặc update WordPress/n8n quên mount ổ đĩa -> bay sạch dữ liệu.

Mình vừa build xong bản v0.7.0 của TinyPanel (viết thuần Rust, mã nguồn mở Apache-2.0):
🪶 Nhẹ khó tin: 1 file ~5MB, chạy nền ăn đúng ~5MB RAM (chạy mượt trên VPS 1GB, cài kèm Sidecar bên cạnh aaPanel/Dokploy không đụng port 80/443).
✨ Zero-SSH cho dân Vibe-Coding: Cài xong tự có domain HTTPS (`sslip.io` không cần mua tên miền) + chạy `sudo tiny mcp-setup` ra đúng 1 dòng Magic MCP URL dán thẳng vào Cursor / Antigravity / Claude / n8n.
🛡️ Bảo mật nhiều lớp:
  - Stealth 404 Gate: Bot hay Shodan quét vào `/` hay `/api/auth/login` chỉ nhận `404` trắng rỗng (chỉ ai có link bí mật 12 ký tự mới mở được).
  - Link kích hoạt 1 lần sống 15 phút (quá 15p chưa đổi pass tự khoá 404).
  - Tự chặn Compose nguy hiểm, cảnh báo mất dữ liệu Stateless, tự che mọi password/token trước khi lưu.
🧠 Bác sĩ AI `< 1ms` chạy offline không cần API key (hơn 40 bệnh Docker/SSL/DB + tự học lỗi đã sửa), kèm Telegram báo ngay app chết lúc 2h sáng.

Link GitHub (miễn phí 100%): https://github.com/vincentdang92/tiny-panel
Anh em kéo về test thử trên VPS 1GB hoặc cắm sidecar rồi cho mình xin 1 ⭐ Star và góp ý nhé! (Ngoài ra mình cũng đang mở waitlist bản TinyCloud $5/mo cho ai cần Cloud Tunnel không mở port trên Sidecar/NAT & Multi-VPS).
```

---

## 5. Engineering FAQ & Objection Cheat-Sheet

Keep these concise replies ready for comments on HN and `r/selfhosted`:

1. **"Exposing the web UI on port 443 with `sslip.io` is dangerous — bots will hammer the login page!"**
   - *Reply:* Agreed — exposing `/api/auth/login` directly was a non-starter for us too. That's why v0.7.0 puts a **4-Tier Stealth Gate** in front of the panel: unauthenticated requests to `/`, `/api/auth/login`, or wrong slugs get a **0-byte `404`** (`Cache-Control: no-store`). Fresh installs auto-lock after 15 minutes until setup finishes, `GET /<12-char-slug>` rotates via `tiny entrance --rotate`, and `127.0.0.1:7878` SSH tunnel stays available (`tiny tunnel-cmd`).

2. **"Why `sslip.io`? Doesn't a random `tp-<8hex>.<ip>.sslip.io` still leak in Certificate Transparency logs?"**
   - *Reply:* Great catch — CT logs do list issued certs, which is why the **subdomain alone is never the access control**: the 12-char **Stealth Entrance Path** (`/<slug>`), 15-min one-time setup expiry, Argon2id + 15-min IP rate limiting, and Caddy's anti-spoofing `X-Real-Client-Ip` overwrite protect against anyone discovering the hostname via CT logs. Users can also swap to any custom domain or Cloudflare Proxy (`--domain ... --force`) or disable public web access entirely (`tiny panel-domain --off`).

3. **"Putting an MCP token in the URL path (`/api/mcp/tp_...`) is less clean than an `Authorization` header."**
   - *Reply:* Totally fair — both `POST /api/mcp` (`Authorization: Bearer tp_...`) and `POST /api/mcp/<tp_...>` are supported! Path-token support exists specifically for MCP clients and no-code tools that only accept a single `url` field without custom headers. Because `/api/mcp/*` strictly rejects any `Origin` header or `Sec-Fetch-Site: cross-site` (`403`), enforces `X-Forwarded-Proto: https`, returns `Cache-Control: no-store` + `Referrer-Policy: no-referrer`, rate-limits brute force per `real_client_ip`, and `tiny-core::redact` scrubs `tp_...` across logs, exposure is kept minimal — and we default to 90-day expiry with 1-click revoke.

4. **"Why Apache-2.0 instead of AGPL/BSL/FSL? How will you avoid cloud providers wrapping it?"**
   - *Reply:* Single-node `tiny-agent` stays **Apache-2.0 forever** so individual self-hosters and contributors can inspect, audit, and deploy cleanly without licensing friction. The commercial layer (zero-port outbound Cloud Relay Tunnel for Sidecar/NAT hosts, Multi-VPS hub, scheduled S3/R2 backups, managed AI credits) lives separately as **TinyPanel Cloud** — similar to how Coolify and Dokploy operate.

5. **"How does TinyPanel compare to Coolify or Dokploy?"**
   - *Reply:* Coolify and Dokploy are full multi-server PaaS platforms with great CI/Git integrations if you have 2GB+ RAM and want them owning the box. TinyPanel targets the **$4 (1GB RAM) VPS** and **Sidecar** use case (~5MB idle RAM, single binary, zero-SSH MCP workflow, built-in offline diagnostics) — and can even sit *side-by-side* with Coolify/Dokploy to monitor crashes and prune safely without touching ports 80/443.

6. **"Can the AI agent run arbitrary shell commands on my host?"**
   - *Reply:* No. First, `tiny-agent` never spawns `sh -c` anywhere in its codebase; second, MCP tools are strictly scoped (`read`, `deploy`, `admin`) with explicit Compose Security Shield validation (`privileged`, `docker.sock`, `/etc` mounts rejected) and zero tools capable of deleting Docker volumes.
