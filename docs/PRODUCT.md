# TinyPanel — Product

> Tài liệu định hướng. Phạm vi đang làm: [v0.1-scope.md](v0.1-scope.md).

## Định vị
**"Panel Docker cho VPS 1GB, có bác sĩ AI trực 24/7."**
Thông điệp demo: *App chết lúc 2h sáng → Telegram báo ngay kèm nguyên nhân bằng tiếng Việt.*

## Khách hàng
Indie dev, freelancer, sinh viên, agency nhỏ ở Việt Nam chạy 1–5 app (n8n, WordPress, bot, Node/Python, Laravel) trên VPS rẻ, không phải chuyên gia Linux.

## Nỗi đau giải quyết
Setup VPS lâu · gắn domain/SSL rắc rối · app chết mà không biết · đọc log không hiểu · VPS 1GB hay treo · ổ đầy âm thầm · panel hiện có quá nặng.

## Khác biệt
- Overhead < 50MB RAM (Coolify/Dokploy cần ≥ 2GB VPS).
- Chạy **kèm** panel có sẵn (Sidecar) — không bắt người dùng chuyển panel.
- Chẩn đoán AI có ngữ cảnh, che bí mật tự động, tiếng Việt.

## Trạng thái & kiếm tiền
Dự án **thử nghiệm**, mã nguồn mở **Apache-2.0**, chi phí vận hành 0đ.

| Bậc | Hình thức | Khi nào |
|---|---|---|
| 1 | Donate: GitHub Sponsors, Ko-fi, QR MoMo/ngân hàng | Từ v0.1 |
| 2 | Dịch vụ cài đặt / hỗ trợ VPS trả phí | Khi có người hỏi |
| 3 | Pro: giám sát từ ngoài, relay Telegram, quota AI (~59k/VPS/tháng hoặc 129k/3 VPS) | Khi ≥ 300 lượt cài hoạt động |
| 4 | Nội dung hướng dẫn, affiliate VPS | Song song |

## Thước đo (3 tháng sau v0.1)
≥ 100 sao GitHub · ≥ 50 lượt cài hoạt động · có donate hoặc yêu cầu hỗ trợ trả phí.

## Lộ trình sau v0.1
- **v0.2:** deploy từ template / Compose / `docker run`, TOTP, backup S3/R2, aarch64.
- **v0.3:** AI Auto-Fix (Plan → Approve → Execute + rollback), Web Terminal.
- **Sau:** TinyCloud (heartbeat từ ngoài, AI gateway, thanh toán VietQR), nhiều VPS, quét mã độc dạng add-on.
