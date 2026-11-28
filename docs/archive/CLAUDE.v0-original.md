# CLAUDE.md — TinyPanel (Lightweight Rust VPS Control Panel & AI Ops Agent)

## 1. Product Vision, Positioning & Differentiation
- **Tên sản phẩm:** **TinyPanel** (Lệnh CLI: `tiny`) — Sản phẩm SaaS / Self-hosted độc lập, đóng gói siêu gọn (~15MB), chạy ngầm tốn **< 25MB RAM**, hỗ trợ cross-compile tĩnh (`musl`) cho cả `x86_64` và `aarch64`.
- **Định vị cốt lõi (Tiny Footprint, Smart Ops):** Đối lập hoàn toàn với các panel nặng nề truyền thống (aaPanel, CyberPanel, Dokploy ngốn hàng trăm MB đến vài GB RAM). TinyPanel chuyển dịch từ công cụ quản trị thụ động sang hệ thống chủ động **tự dẫn dắt – tự chẩn đoán – tự phòng thủ** (AI-first & Self-healing).
- **Chế độ triển khai (Hybrid Deployment):**
  1. **Primary — Standalone trên VPS trắng:** Cài đặt 1 dòng lệnh trên Ubuntu/Debian/AlmaLinux trần; tự động tối ưu hạ tầng (Swap, Docker, Reverse Proxy + Auto SSL, Firewall), giữ lại 98% RAM/CPU cho ứng dụng thật (chạy mượt ngay cả trên VPS 1GB–2GB RAM).
  2. **Secondary — Sidecar trên VPS có sẵn Docker/Dokploy:** Cài bổ trợ làm "bác sĩ cứu hộ" và "tấm khiên bảo mật" mà không xung đột hạ tầng hiện có.
- **3 USP chiến lược:**
  1. **Zero-Copy Diagnostics & Smart Log Slicing:** 1 cú click tự gom đủ ngữ cảnh (15 dòng `stderr` đầu + 25 dòng cuối đã khử trùng lặp, Exit Code, Env Keys đã che mật khẩu, Port, Docker Network) để AI chỉ thẳng nguyên nhân và tạo nút vá lỗi.
  2. **Guided Onboarding ("Cài xong làm gì tiếp?"):** Tự động dẫn dắt 3 bước tiếp theo ngay sau khi deploy app hoặc dán lệnh `docker run` (Gắn domain & SSL -> Bật auto-backup -> Bật cảnh báo sập/tràn RAM).
  3. **Built-in Lightweight Shield:** Tích hợp sẵn quét webshell/cryptominer (`yara-x`), chặn IP tấn công tự động (`nftables` + Abuse.ch) và khóa cứng Disk Quota mà không cần cài ClamAV hay Fail2Ban nặng nề.

---

## 2. Commercial Packaging & AI Gateway Model
- **Hybrid AI Connection:**
  - **Central Gateway (Mặc định):** Cài xong dùng được ngay với gói Free Tier (ví dụ: 30 lượt chẩn đoán/tháng), bảo vệ toàn bộ System Prompt, logic audit và rule bảo mật trên server trung tâm.
  - **BYOK (Bring Your Own Key):** Cho phép dev tự nhập API Key (OpenAI, Anthropic, Gemini hoặc Ollama nội bộ) trong phần Cài đặt.
- **Phân tầng gói cước:**
  - **Community Edition (Free):** Cài đặt 1-liner trên VPS trắng, quản lý container/domain/SSL, giám sát CPU/RAM/Disk Mount, Zero-Copy Diagnostics (Free Tier Gateway hoặc BYOK).
  - **Pro Edition ($9 – $15/tháng/VPS):** AI Auto-Fix không giới hạn (Plan-Approve-Execute + Auto-Rollback), YARA-X Malware Scanner + đồng bộ Threat Feed tự động, Auto-Backup volume/DB lên S3/Cloudflare R2 và quản lý Multi-Node.

---

## 3. Workspace Structure & Tech Stack

```text
tinypanel/
├── CLAUDE.md                  # File đặc tả kiến trúc & rule bảo mật
├── Cargo.toml                 # Workspace quản lý 2 binary + 1 thư viện lõi
├── crates/
│   ├── tiny-core/             # Dùng chung: SQLite models, Secret Redactor, Policy Guard
│   ├── tiny-proxy/            # Binary 1: Edge Reverse Proxy (80/443) + rustls-acme SSL
│   └── tiny-agent/            # Binary 2: CLI (`tiny`), Bootstrapper, Watchdog, Axum API, AI Engine
└── ui/                        # Preact + TypeScript + Tailwind + xterm.js (build ra dist/)
Core Crates & Frontend Stack
Process Separation (Zero-Downtime Updates):

tiny-proxy: Chỉ xử lý định tuyến HTTP/WebSocket ở port 80/443 và cấp SSL tự động (hyper + rustls-acme), hỗ trợ hot-reload route qua Unix Domain Socket (/run/tinypanel/proxy.sock) để việc update tiny-agent không bao giờ làm rớt traffic website của khách.

tiny-agent: Đóng gói kèm CLI tiny (tiny status, tiny doctor, tiny scan, tiny upgrade), Web UI, AI Ops Engine, Docker Socket, Disk Quota và Security Scanner.

Backend Crates: axum, tokio, clap (CLI parser), bollard (Docker Socket), jwalk (quét thư mục mount đa luồng), sysinfo, portable-pty, yara-x, ed25519-dalek (verify chữ ký Threat Feed), regex, sqlx + SQLite.

Frontend Stack (rust-embed): Preact + TypeScript + Tailwind CSS + Lucide Icons (Vite build ra bundle ~40–60KB). Dùng SSE (Server-Sent Events) cho AI chat streaming và WebSocket cho container logs + xterm.js Web Terminal.

4. Core Architecture & Modules
A. Self-Bootstrapper (Triển khai trên VPS trắng)
Tự nhận diện distro (apt / dnf) và kiến trúc CPU (x86_64 / aarch64).

Tự động tạo /swapfile (1–2GB) + vm.swappiness=10 nếu VPS có RAM < 2GB để chống OOMKilled khi build container.

Cài đặt Docker Engine kèm giới hạn log rotation (max-size: 10m, max-file: 3).

Cấu hình tường lửa (nftables/ufw): chỉ mở port 22, 80, 443 và port quản trị; khóa toàn bộ port container nội bộ về 127.0.0.1.

Tự đăng ký 2 systemd service độc lập (tiny-proxy.service và tiny-agent.service với Nice=19, IOSchedulingClass=idle).

B. Disk Mount Quota & Resource Watchdog
Kết hợp chặn cứng ở tầng OS (XFS Project Quota pquota) và daemon Rust quét đa luồng bằng jwalk mỗi 60 giây.

Bắn Webhook/thông báo cảnh báo ở mức 85% và tự động khóa ghi / dừng container khi chạm 100%.

Lắng nghe docker events thời gian thực để phát hiện container chết (die, oom) và chạy chẩn đoán trước khi khách kịp báo lỗi.

C. Zero-Copy Diagnostics & Guided Onboarding
Smart Log Slicing: Khử trùng lặp stack trace, trích xuất 15 dòng stderr đầu + 25 dòng cuối, kèm Exit Code (137, 1, 127...), danh sách Key biến môi trường (đã che Value), port và Docker network.

Post-Install Guided Flow: Sau khi deploy container hoặc chuyển đổi lệnh docker run sang Compose, tự động gợi ý 3 bước tiếp theo: (1) Gắn domain & SSL, (2) Bật auto-backup volume, (3) Bật cảnh báo sập/tràn RAM.

D. AI Chat Agent (Plan-Approve-Execute + Auto-Rollback)
Luồng hoạt động: User chat -> AI trả về JSON ExecutionPlan (Structured Output) -> UI hiển thị thẻ Plan & Diff -> User bấm [Approve] -> Rust thực thi an toàn.

Dead-Man's Switch (Auto-Rollback): Trước khi áp dụng thay đổi vào docker-compose.yml hoặc .env, hệ thống snapshot bản cũ vào SQLite. Nếu container không đạt trạng thái healthy hoặc crash trong 30 giây sau khi vá, Rust tự động khôi phục bản cũ.

Phân quyền Tool (Tool Tiering):

Tier 1 (SafeRead - Tự động chạy): Đọc log, check disk/RAM, kiểm tra DNS, đọc key biến môi trường.

Tier 2 (Mutating - Bắt buộc User bấm Approve): Sửa .env, deploy/update docker-compose.yml, restart container, gắn domain Proxy/SSL, cách ly file nghi nhiễm mã độc.

Tier 3 (Destructive - Cấm tuyệt đối): Xóa volume dữ liệu, xóa database, chạy lệnh shell tự do (sh -c).

E. Lightweight Threat & Malware Scanner
Pre-Deploy & Mount Scanner: Dùng yara-x + rules cộng đồng (YARA-Forge, PHP-Malware-Finder) quét webshell và cryptominer trong thư mục mount.

Network & Threat Feeds: Đồng bộ định kỳ danh sách IP botnet/brute-force từ Abuse.ch & Blocklist.de (xác thực chữ ký số Ed25519) để nạp thẳng vào nftables.

AI Security Auditor: Tích hợp quy trình audit mã nguồn mở của Cloudflare để rà soát lỗ hổng cấu hình/code trước khi deploy.

5. Strict Security & Coding Rules (Bắt buộc tuân thủ khi sinh code)
No Raw Shell Execution: Tuyệt đối không dùng Command::new("sh").arg("-c"). Mọi lệnh hệ thống phải gọi qua thư viện Rust hoặc truyền tham số mảng rời (Command::new("...").args([...])).

Path Traversal Guard: Mọi thao tác đọc/ghi file của user/tenant bắt buộc phải qua std::fs::canonicalize() và kiểm tra path.starts_with(allowed_tenant_root).

Secret Redaction: Mọi nội dung log hoặc file .env phải đi qua bộ lọc Regex che toàn bộ giá trị PASSWORD, SECRET, TOKEN, KEY, URI thành [REDACTED] trước khi rời khỏi VPS.

Prompt Injection Isolation: Dữ liệu lấy từ log hoặc source code của khách phải được bọc trong thẻ <untrusted_data>...</untrusted_data> khi đưa vào prompt LLM.

Immutable Audit Log: Mọi hành động trong ExecutionPlan, thao tác bấm nút Approve và sự kiện Auto-Rollback phải được ghi (INSERT only) vào bảng audit_logs trong SQLite.

Error Handling & Static Build: Không dùng .unwrap() ở các luồng xử lý request/IO của người dùng (dùng anyhow/thiserror). Đảm bảo toàn bộ dependencies tương thích với build tĩnh musl (rustls thay vì openssl hệ thống).

6. Development Roadmap
Phase 1 (Bootstrap, Core & Diagnostics): Khởi tạo Cargo workspace (tiny-core, tiny-agent, tiny-proxy), viết Self-Bootstrapper cho VPS trắng (Swap, Docker, Firewall), tích hợp bollard, jwalk disk quota watcher, Smart Log Slicing + Secret Redactor và Preact UI tối giản nhúng qua rust-embed.

Phase 2 (AI Agent, Auto-Rollback & Edge Proxy): Xây dựng ExecutionPlan parser, Policy Engine (Plan-Approve-Execute + 30s Auto-Rollback), tiny-proxy + rustls-acme SSL (giao tiếp qua Unix Socket) và Post-Install Guided Flow.

Phase 3 (Shield, Multi-Arch Release & Commercialization): Tích hợp yara-x malware scanner, nftables threat feed sync (Ed25519 verified), portable-pty Web Terminal, pipeline build tĩnh musl (x86_64/aarch64) + tiny upgrade và cơ chế License Key (Community vs. Pro).