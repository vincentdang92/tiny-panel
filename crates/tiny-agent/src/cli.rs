use std::net::SocketAddr;

use clap::{Parser, Subcommand};

/// TinyPanel — panel Docker siêu nhẹ cho VPS nhỏ, có bác sĩ AI.
#[derive(Debug, Parser)]
#[command(name = "tiny", version, about)]
pub struct Cli {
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
    /// Đặt lại mật khẩu admin
    ResetPassword,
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
