//! `tiny` — TinyPanel agent and CLI.

mod ai;
mod alerts;
mod assistant;
mod auth;
mod backup;
mod caddy;
mod cli;
mod commands;
mod docker;
mod guard;
mod learn;
mod mcp;
mod metrics;
mod server;
mod sitewatch;
mod stacks;
mod store;
mod ui;

use anyhow::{bail, Result};
use clap::Parser;
use tracing_subscriber::EnvFilter;

use cli::{Cli, Command, DomainCmd};

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    if matches!(cli.command, Command::Mcp) {
        // Keep stdout clean for MCP JSON-RPC frames.
        tracing_subscriber::fmt()
            .with_writer(std::io::stderr)
            .with_env_filter(filter)
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }

    match cli.command {
        Command::Serve {
            bind,
            allow_hosts,
            secure_cookie,
        } => {
            server::serve(server::ServeOptions {
                bind,
                allow_hosts,
                data_dir: cli.data_dir,
                secure_cookie,
                mode: cli.mode,
            })
            .await
        }
        Command::Version => {
            println!("tiny {}", tiny_core::VERSION);
            Ok(())
        }
        Command::Status => commands::status().await,
        Command::Logs {
            container,
            tail,
            follow,
        } => commands::logs(&container, tail, follow).await,
        Command::ResetPassword {
            username,
            password_stdin,
        } => commands::reset_password(&cli.data_dir, username, password_stdin),
        Command::Doctor { container } => commands::doctor(&cli.data_dir, &container).await,
        Command::Clean { yes } => commands::clean(yes).await,
        Command::Domain { cmd } => match cmd {
            DomainCmd::Add {
                domain,
                container,
                port,
                force,
            } => {
                commands::domain_add(&cli.data_dir, &cli.mode, &domain, &container, port, force)
                    .await
            }
            DomainCmd::Rm { domain } => {
                commands::domain_rm(&cli.data_dir, &cli.mode, &domain).await
            }
            DomainCmd::Ls => commands::domain_ls(&cli.data_dir).await,
        },
        Command::Mcp => mcp::run_stdio(cli.data_dir, cli.mode).await,
        Command::PanelDomain {
            auto,
            domain,
            force,
            off,
            show,
            quiet,
        } => {
            commands::panel_domain_cmd(
                &cli.data_dir,
                &cli.mode,
                auto,
                domain,
                force,
                off,
                show,
                quiet,
            )
            .await
        }
        Command::McpSetup { scope, days } => {
            commands::mcp_setup(&cli.data_dir, &cli.mode, &scope, days).await
        }
        Command::Entrance { rotate, quiet } => {
            commands::entrance_cmd(&cli.data_dir, &cli.mode, rotate, quiet).await
        }
        Command::OnboardingLink { minutes, quiet } => {
            commands::onboarding_link_cmd(&cli.data_dir, &cli.mode, minutes, quiet).await
        }
        Command::TunnelCmd => commands::tunnel_cmd().await,
        Command::Uninstall => not_yet("uninstall", "F1"),
    }
}

/// Placeholder for commands scheduled in docs/v0.1-scope.md.
fn not_yet(cmd: &str, feature: &str) -> Result<()> {
    bail!("`tiny {cmd}` chưa được triển khai (xem {feature} trong docs/v0.1-scope.md)")
}
