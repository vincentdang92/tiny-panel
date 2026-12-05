# TinyPanel

> Panel Docker siêu nhẹ cho VPS 1GB, dành cho cả người no-code / low-code. **Phiên bản v0.6.1 — Auto-HTTPS Không Cần SSH (`sslip.io`) & 1-Click Magic MCP URL bảo mật chặt chẽ.**

- 🪶 Một file binary tĩnh ~5MB, **RAM ~5MB** khi chạy (bản release)
- ✨ **Zero-SSH Cho No-Code / Low-Code:** Ở chế độ Standalone (Caddy), tự động cấp domain HTTPS ngẫu nhiên `https://tp-<hex>.<ip>.sslip.io` qua `tiny panel-domain --auto` (hoặc tên miền riêng) và tạo **Magic MCP URL** (`tiny mcp-setup`) dán 1 dòng vào Antigravity / Cursor / Claude / n8n — không cần SSH key hay mua tên miền; siết HSTS, CSP, chặn spoofing `X-Real-Client-Ip`/`X-Forwarded-Proto`, rate-limit token brute-force, chặn CSRF `Origin`/`Sec-Fetch-Site: cross-site`, và tự động che `tp_...` trong mọi log
- 🔌 **AI-Native MCP Server (`0 MB` RAM rỗi):** Cắm thẳng **Antigravity / Cursor / Claude Code / n8n** qua **Magic MCP URL** (`POST /api/mcp/<token>` chuẩn Streamable HTTP `2025-03-26`), HTTP Bearer (`POST /api/mcp`), hoặc SSH STDIO (`tiny mcp`) với **Scoped API Token (`tp_...`)** để AI Agent cài app, chẩn đoán lỗi, hay build & deploy mã nguồn (`tiny_deploy_source`) trực tiếp từ IDE thành web HTTPS (tự qua Security Shield & chụp bản Rollback)
- 🧠 **Cẩm nang Nội bộ & Trí Nhớ Tự Học (`0 MB` RAM rảnh, `< 1 ms`):** Tích hợp sẵn hướng dẫn **18 ứng dụng**, **40+ bộ nhận diện lỗi Docker/SSL/DB**, **Bác sĩ Offline không cần API Key**, Micro-RAG tiết kiệm token, và **tự học qua SQLite** từ các ca sửa lỗi thành công trên VPS (tự che bí mật trước khi lưu)
- 🛡️ **Khiên Bảo Mật Container (0 MB RAM):** Toàn bộ 18 template siết `no-new-privileges`, `pids_limit`, `cap_drop: NET_RAW`, mạng DB `internal: true`; chặn Compose nguy hiểm (`privileged`, `docker.sock`, `/etc`…); Caddy tự thêm Security Headers & **Khoá mật khẩu ngoài cửa (Basic Auth)**; UFW chặn SSRF Cloud Metadata
- 📦 **Sao lưu & Khôi phục 1-Click:** Đóng gói cấu hình + volume thành file `.tar.gz` stream trực tiếp (tải về máy / upload khôi phục) mà không tốn RAM rảnh
- 🎛️ **Quản lý Stack không cần YAML:** Xem/chỉnh `.env` ẩn-hiện mật khẩu, đổi giới hạn RAM, **Cập nhật & Hoàn tác (Rollback)** 1-click
- 🎨 **Giao diện Bento + Sidebar gọn gàng:** Biểu đồ hiệu năng đường cong mượt realtime, thông số VPS, thanh đo sức chứa RAM trước khi cài và tiến trình Deploy 3 bước trực quan
- 🛍️ **Kho ứng dụng 1-Click (18+ app):** WordPress, Ghost, PHP + File Manager, n8n, Node-RED, NocoDB, Uptime Kuma, Vaultwarden, Umami, Stirling-PDF, FileBrowser, Memos, Gitea, Postgres/MariaDB/Mongo/Redis — tự sinh mật khẩu, giới hạn RAM, gắn Domain + SSL ngay lúc cài
- 💬 **Trợ lý Chat (Approve-to-Run):** Gõ tiếng Việt hoặc tiếng Anh để cài web, khởi động lại container, dọn ổ đĩa, chẩn đoán lỗi — bạn bấm **Thực hiện** mới chạy, an toàn tuyệt đối
- 🌐 **Song ngữ Việt / Anh** & giao diện tối ưu cho người không chuyên (no-code / low-code)
- 🩺 **"Tại sao app chết?"** — AI chẩn đoán bằng tiếng Việt/Anh (Gemini/OpenAI/Anthropic/Ollama), tự che mật khẩu/token
- 📣 **Telegram & Webhook** báo ngay khi container chết/OOM/restart liên tục, kèm nguyên nhân từ AI
- 🧹 **Dọn ổ đĩa 1 click** (xem trước dung lượng, không bao giờ tự xoá volume)
- 🔒 **Domain + SSL tự động** qua Caddy Admin API, kiểm tra DNS trước khi gắn
- 🤝 **2 chế độ:** Standalone (tự cài Swap, Docker, Tường lửa, Caddy) hoặc Sidecar (chạy kèm aaPanel/Coolify/Dokploy)

## Cài đặt

Ubuntu / Debian / Alpine… (x86_64 hoặc aarch64), cần root:

```sh
curl -fsSL https://github.com/vincentdang92/tiny-panel/releases/latest/download/install.sh | sudo sh
```

Installer sẽ: tải binary đúng kiến trúc → **kiểm tra SHA-256** → cài vào `/usr/local/bin/tiny` → tạo service systemd `tiny-agent` (giới hạn 64MB RAM) → in mật khẩu admin lần đầu.

| Tuỳ chọn | Lệnh |
|---|---|
| Cài kèm Docker (VPS trắng) | `curl -fsSL …/install.sh \| sudo sh -s -- --with-docker` |
| Cài phiên bản cụ thể | `… \| sudo sh -s -- --version v0.1.0-alpha.1` |
| Nâng cấp | chạy lại lệnh cài (giữ nguyên dữ liệu) |
| Gỡ cài (giữ dữ liệu) | `… \| sudo sh -s -- --uninstall` |
| Gỡ sạch | `… \| sudo sh -s -- --uninstall --purge` |

## Sử dụng

```sh
sudo tiny status                  # CPU/RAM/ổ đĩa + danh sách container
sudo tiny logs <container> -f     # log realtime
sudo tiny panel-domain --auto     # bật HTTPS tự động (sslip.io) cho Web UI
sudo tiny mcp-setup               # tạo Magic MCP URL dán 1 dòng (không cần SSH)
sudo tiny reset-password          # quên mật khẩu admin
```

Ở chế độ **Standalone**, bộ cài tự bật HTTPS qua `https://tp-<hex>.<ip>.sslip.io` để mở thẳng trên trình duyệt. Với chế độ **Sidecar** (hoặc khi tắt domain panel), panel chỉ lắng nghe `127.0.0.1:7878` qua SSH tunnel:

```sh
ssh -L 7878:127.0.0.1:7878 root@<IP-VPS>
# rồi mở http://localhost:7878/api/health
```

Xem [phạm vi v0.1](docs/v0.1-scope.md) · [kiến trúc](docs/ARCHITECTURE.md) · [định hướng](docs/PRODUCT.md).

## Phát triển

```sh
cargo test --workspace
cargo run -p tiny-agent -- --data-dir ./data serve   # http://127.0.0.1:7878
```

Phát hành: tăng `version` trong `Cargo.toml`, commit, rồi `git tag vX.Y.Z && git push --tags` — GitHub Actions build bản tĩnh (musl) cho x86_64 + aarch64 và tạo Release.

## Ủng hộ
Nếu TinyPanel giúp ích cho bạn: GitHub Sponsors · Ko-fi · QR MoMo/ngân hàng *(sẽ cập nhật link)*.

## Giấy phép
[Apache-2.0](LICENSE)
