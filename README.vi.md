# TinyPanel

[English](README.md) · **Tiếng Việt**

> **Giải pháp thay thế Coolify & Dokploy chỉ ~5 MB RAM cho VPS $4 (1 GB RAM).**
> Deploy ứng dụng hoặc đẩy thẳng mã nguồn từ **Cursor, Claude Code, Antigravity, Windsurf, hoặc n8n** lên web HTTPS tự động chỉ bằng **1 dòng Magic MCP URL (Zero-SSH)** — tích hợp sẵn Khiên bảo mật Container, Hoàn tác 1-click và Bác sĩ AI chẩn đoán `< 1 ms` không cần API key.

---

## Tại sao chọn TinyPanel?

- 🪶 Một file binary tĩnh ~5 MB, chạy nền chỉ tốn **~5 MB RAM** (Coolify/Dokploy thường yêu cầu từ 2 GB RAM trở lên).
- ✨ **Zero-SSH Cho No-Code / Low-Code:** Ở chế độ Standalone (Caddy), tự động cấp domain HTTPS ngẫu nhiên `https://tp-<hex>.<ip>.sslip.io` qua `tiny panel-domain --auto` (hoặc tên miền riêng) và tạo **Magic MCP URL** (`tiny mcp-setup`) dán 1 dòng vào Antigravity / Cursor / Claude / n8n — không cần SSH key hay mua tên miền; siết HSTS, CSP, chặn giả mạo `X-Real-Client-Ip`/`X-Forwarded-Proto`, rate-limit chống brute-force token, chặn CSRF `Origin`/`Sec-Fetch-Site: cross-site` và tự che `tp_...` trong mọi log.
- 🔌 **AI-Native MCP Server (`0 MB` RAM rỗi):** Kết nối AI Agent qua **Magic MCP URL** (`POST /api/mcp/<token>` chuẩn Streamable HTTP `2025-03-26`), HTTP Bearer (`POST /api/mcp`), hoặc SSH STDIO (`tiny mcp`) với **Scoped API Token (`tp_...`)** để AI cài app, chẩn đoán lỗi, hoặc build & deploy mã nguồn (`tiny_deploy_source`) trực tiếp từ IDE ra web HTTPS.
- 🧠 **Cẩm nang Nội bộ & Trợ lý AI Agentic (`v0.8.0`):** Định tuyến 3 làn (`< 1 ms` offline KB, đọc log/mount/rác trực tiếp không cần key, hoặc vòng lặp ReAct SafeRead 3 bước kèm tự sửa JSON), phát trực tiếp **Tool Trace (SSE)**, **Pre-Flight Risk Guard** chấm điểm rủi ro + cảnh báo RAM/Stateless, **tự xác minh container sau khi chạy** và lưu lịch sử hội thoại đã che bí mật trong SQLite.
- 🛡️ **Khiên Bảo Mật Container & Chống Stateless mất data:** 18 template siết `no-new-privileges`, `pids_limit`, `cap_drop: NET_RAW`, mạng DB `internal: true`; chặn Compose nguy hiểm (`privileged`, `docker.sock`, `/etc`…); cảnh báo mount ổ đĩa tránh mất dữ liệu khi cập nhật; Caddy thêm Security Headers & **Khoá mật khẩu ngoài cửa (Basic Auth)**.
- 📦 **Sao lưu & Khôi phục 1-Click:** Đóng gói cấu hình + volume thành `.tar.gz` stream trực tiếp không ngốn RAM; quản lý `.env`, giới hạn RAM, cập nhật & hoàn tác (Rollback) 1-click.
- 🤝 **2 chế độ linh hoạt:** **Standalone** (tự cài Swap 1 GB, Docker, UFW chặn SSRF Cloud Metadata, Caddy SSL) hoặc **Sidecar** (chạy kèm aaPanel / Coolify / Dokploy / Nginx hiện có mà không đụng port 80/443).

---

## Cài đặt & Kết nối AI trong 60 giây

Ubuntu / Debian / Alpine (`x86_64` hoặc `aarch64`, cần quyền root):

```sh
curl -fsSL https://github.com/vincentdang92/tiny-panel/releases/latest/download/install.sh | sudo sh
```

| Tuỳ chọn | Lệnh |
|---|---|
| Cài kèm Docker (khi chạy Sidecar) | `curl -fsSL …/install.sh \| sudo sh -s -- --sidecar --with-docker` |
| Cài phiên bản cụ thể | `… \| sudo sh -s -- --version v0.8.0` |
| Nâng cấp (giữ nguyên dữ liệu) | Chạy lại lệnh cài |
| Gỡ cài (giữ dữ liệu / xoá sạch) | `… \| sudo sh -s -- --uninstall [--purge]` |

Sau khi cài đặt trên VPS sạch (Standalone), bộ cài tự bật HTTPS cho Web UI (`https://tp-<hex>.<ip>.sslip.io`) kèm **cổng bí mật Stealth 404** (`/k9x4m2p7q8w3`) và **Link kích hoạt 1 lần sống 15 phút** — mọi bot/Shodan quét vào `/` hay `/api/auth/login` đều nhận `404` trắng rỗng. Để kết nối AI Agent không cần SSH:

```sh
sudo tiny mcp-setup
```

Copy đoạn JSON in ra màn hình và dán vào `mcp_config.json` của **Antigravity / Cursor / Claude / n8n**.

---

## Các lệnh CLI thường dùng

```sh
sudo tiny status                  # CPU/RAM/ổ đĩa + danh sách container
sudo tiny logs <container> -f     # Xem log realtime
sudo tiny panel-domain --auto     # Bật HTTPS tự động (sslip.io) cho Web UI
sudo tiny entrance [--rotate]     # Xem hoặc đổi đường dẫn bí mật (Stealth 404 Gate)
sudo tiny onboarding-link         # Cấp lại link kích hoạt 1 lần (15 phút)
sudo tiny mcp-setup               # Tạo Magic MCP URL dán 1 dòng (không cần SSH)
sudo tiny tunnel-cmd              # In lệnh SSH Tunnel giữ kết nối (Sidecar)
sudo tiny doctor <container>      # Chẩn đoán lỗi container (AI / Offline KB)
sudo tiny clean                   # Dọn rác Docker (không bao giờ xoá volume)
sudo tiny reset-password          # Đặt lại mật khẩu admin
```

Với chế độ **Sidecar** (hoặc khi tắt domain panel), truy cập Web UI qua SSH tunnel chống đứt kết nối:

```sh
ssh -N -o ServerAliveInterval=60 -o ServerAliveCountMax=3 -L 7878:127.0.0.1:7878 root@<IP-VPS>
# Sau đó mở http://localhost:7878
```

---

## TinyPanel Cloud (Sắp ra mắt) & Cam kết Open-Core

**Bản cài đơn lẻ `tiny-agent` miễn phí 100% và mở mã nguồn theo giấy phép [Apache-2.0](LICENSE) vĩnh viễn.**

> **TinyPanel Cloud ($5/tháng · Đang mở đăng ký sớm):**
> - **Cloud Tunnel chiều đi (0 mở port):** Mở Web UI trên điện thoại và dùng Magic MCP URL ngay cả khi chạy chế độ Sidecar hoặc VPS sau NAT/firewall gắt
> - **Dashboard tập trung nhiều VPS**
> - **Auto-Backup mã hoá lên Cloudflare R2 / S3** theo lịch
> - **Gói AI Credits sẵn có** cho Bác sĩ AI (không cần tự mua API key)
>
> 👉 **[Đăng ký Early Access Waitlist](https://forms.gle/tinypanel-cloud-waitlist)**

---

## Phát triển & Tài liệu

- Kiến trúc hệ thống: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- Đóng góp mã nguồn: [CONTRIBUTING.md](CONTRIBUTING.md) · Bảo mật: [SECURITY.md](SECURITY.md)

```sh
cd ui && npm ci && npm run build
cd .. && cargo test --workspace
```

## Ủng hộ

Nếu TinyPanel giúp VPS nhỏ của bạn chạy mượt hơn: **GitHub Sponsors · Ko-fi** *(sẽ cập nhật link)* — tặng 1 ⭐ Star trên GitHub để dự án phát triển tiếp nhé!

## Giấy phép

[Apache-2.0](LICENSE)
