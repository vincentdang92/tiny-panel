use std::net::SocketAddr;
use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// TinyPanel — panel Docker siêu nhẹ cho VPS nhỏ, có bác sĩ AI.
#[derive(Debug, Parser)]
#[command(name = "tiny", version, about)]
pub struct Cli {
    /// Thư mục dữ liệu (SQLite, mật khẩu khởi tạo)
    #[arg(
        long,
        global = true,
        env = "TINY_DATA_DIR",
        default_value = "/var/lib/tinypanel"
    )]
    pub data_dir: PathBuf,

    /// Chế độ hoạt động: standalone (VPS trắng, có Caddy) hoặc sidecar (chạy kèm panel khác)
    #[arg(long, global = true, env = "TINY_MODE", default_value = "sidecar")]
    pub mode: String,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Chạy agent + web panel (dùng bởi systemd)
    Serve {
        /// Địa chỉ lắng nghe. Mặc định chỉ localhost — truy cập qua SSH tunnel.
        #[arg(long, default_value = "127.0.0.1:7878")]
        bind: SocketAddr,
        /// Cho phép thêm Host/Origin (vd: domain của panel). Lặp lại được.
        #[arg(long = "allow-host")]
        allow_hosts: Vec<String>,
        /// Đặt cookie `Secure` (bật khi panel chạy sau HTTPS)
        #[arg(long)]
        secure_cookie: bool,
    },
    /// Tóm tắt tình trạng VPS và container
    Status,
    /// Chẩn đoán AI cho một container
    Doctor { container: String },
    /// Xem log của container
    Logs {
        container: String,
        /// Số dòng cuối cần xem
        #[arg(short = 'n', long, default_value_t = 200)]
        tail: usize,
        /// Theo dõi log realtime
        #[arg(short, long)]
        follow: bool,
    },
    /// Dọn ổ đĩa (image thừa, build cache, container đã dừng)
    Clean {
        /// Bỏ qua bước xác nhận
        #[arg(short, long)]
        yes: bool,
    },
    /// Quản lý domain + SSL (chế độ Standalone)
    Domain {
        #[command(subcommand)]
        cmd: DomainCmd,
    },
    /// Chạy MCP server (JSON-RPC 2.0 qua stdin/stdout — dùng với SSH cho AI Agent)
    Mcp,
    /// Đặt lại mật khẩu admin (huỷ mọi phiên đăng nhập)
    ResetPassword {
        /// Đổi luôn tên đăng nhập
        #[arg(long)]
        username: Option<String>,
        /// Đọc mật khẩu mới từ stdin thay vì sinh ngẫu nhiên
        #[arg(long)]
        password_stdin: bool,
    },
    /// Gỡ TinyPanel khỏi VPS
    Uninstall,
    /// In phiên bản
    Version,
}

#[derive(Debug, Subcommand)]
pub enum DomainCmd {
    /// Gắn domain vào container
    Add {
        domain: String,
        container: String,
        #[arg(long)]
        port: u16,
        /// Bỏ qua kiểm tra IP DNS (dùng khi bật Cloudflare Proxy)
        #[arg(long)]
        force: bool,
    },
    /// Gỡ domain
    Rm { domain: String },
    /// Liệt kê domain
    Ls,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn serve_defaults_to_localhost() {
        let cli = Cli::try_parse_from(["tiny", "serve"]).expect("parse");
        match cli.command {
            Command::Serve { bind, .. } => assert!(bind.ip().is_loopback()),
            other => panic!("unexpected {other:?}"),
        }
    }
}
