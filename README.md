# TinyPanel

> Panel Docker siêu nhẹ cho VPS 1GB, có bác sĩ AI. **Đang phát triển — v0.1 chưa phát hành.**

- 🪶 Overhead < 50MB RAM, một file binary `tiny`
- 🩺 "Tại sao app chết?" — AI chẩn đoán bằng tiếng Việt, tự che mật khẩu/token
- 📣 Telegram báo ngay khi container chết/OOM, kèm nguyên nhân
- 🧹 Dọn ổ đĩa 1 click, 🔒 domain + SSL tự động (Caddy)
- 🤝 Chạy kèm aaPanel / Coolify / Dokploy (chế độ Sidecar)

Xem [phạm vi v0.1](docs/v0.1-scope.md) · [kiến trúc](docs/ARCHITECTURE.md) · [định hướng](docs/PRODUCT.md).

## Phát triển

```sh
cargo test --workspace
cargo run -p tiny-agent -- serve   # http://127.0.0.1:7878/api/health
```

## Ủng hộ
Nếu TinyPanel giúp ích cho bạn: GitHub Sponsors · Ko-fi · QR MoMo/ngân hàng *(sẽ cập nhật link)*.

## Giấy phép
[Apache-2.0](LICENSE)
