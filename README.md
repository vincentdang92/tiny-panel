# TinyPanel

> Panel Docker siêu nhẹ cho VPS 1GB, có bác sĩ AI. **Phiên bản v0.1.0 — cài 1 lệnh, sẵn sàng sử dụng.**

- 🪶 Một file binary tĩnh ~5MB, **RAM ~5MB** khi chạy (bản release)
- 🩺 **"Tại sao app chết?"** — AI chẩn đoán bằng tiếng Việt (Gemini/OpenAI/Anthropic/Ollama), tự che mật khẩu/token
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
sudo tiny reset-password          # quên mật khẩu admin
```

Panel chỉ lắng nghe `127.0.0.1:7878`. Truy cập từ máy bạn qua SSH tunnel:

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
