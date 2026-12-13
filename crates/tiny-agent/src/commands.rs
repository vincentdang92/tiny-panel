//! CLI commands that run locally (no HTTP): `tiny status`, `tiny logs`,
//! `tiny reset-password`, plus first-run admin bootstrap.

use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use sysinfo::System;
use tiny_core::format::{human_bytes, human_duration_vi, percent};

use crate::ai;
use crate::auth::{self, DEFAULT_ADMIN};
use crate::caddy;
use crate::docker::{CleanOptions, ContainerView, DockerService};
use crate::metrics::{Sampler, Snapshot};
use crate::store::{set_mode, Db};

pub const INITIAL_PASSWORD_FILE: &str = "initial-admin-password";

/// First run: create the admin with a random password written to a 0600 file
/// in the data dir (the installer prints it once). Never logs the password.
pub fn ensure_admin(db: &Db, data_dir: &Path) -> Result<()> {
    if db.get_admin()?.is_some() {
        return Ok(());
    }
    let password = auth::generate_password()?;
    db.set_admin(DEFAULT_ADMIN, &auth::hash_password(&password)?)?;
    let path = data_dir.join(INITIAL_PASSWORD_FILE);
    std::fs::write(
        &path,
        format!("username: {DEFAULT_ADMIN}\npassword: {password}\n"),
    )?;
    set_mode(&path, 0o600).ok();
    db.audit_best_effort("system", "admin_created", Some(DEFAULT_ADMIN), None);
    tracing::warn!(
        "đã tạo tài khoản admin; xem mật khẩu bằng: sudo cat {}",
        path.display()
    );
    Ok(())
}

/// Deleted once the admin sets their own password.
pub fn remove_initial_password(data_dir: &Path) {
    let _ = std::fs::remove_file(data_dir.join(INITIAL_PASSWORD_FILE));
}

fn valid_username(u: &str) -> bool {
    (1..=64).contains(&u.len())
        && u.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Returns `(username, generated password if any, revoked session count)`.
pub fn reset_password_in(
    data_dir: &Path,
    username: Option<String>,
    provided: Option<String>,
) -> Result<(String, Option<String>, usize)> {
    let db = Db::open_in_dir(data_dir)?;
    let username = username
        .or_else(|| db.get_admin().ok().flatten().map(|a| a.username))
        .unwrap_or_else(|| DEFAULT_ADMIN.to_string());
    if !valid_username(&username) {
        bail!("Tên đăng nhập chỉ gồm chữ, số, '_', '-', '.' (tối đa 64 ký tự)");
    }
    let (password, generated) = match provided {
        Some(p) => {
            auth::validate_new_password(&p).map_err(|e| anyhow!(e))?;
            (p, None)
        }
        None => {
            let p = auth::generate_password()?;
            (p.clone(), Some(p))
        }
    };
    db.set_admin(&username, &auth::hash_password(&password)?)?;
    let revoked = db.delete_all_sessions()?;
    db.audit("cli", "reset_password", Some(&username), None)?;
    remove_initial_password(data_dir);
    let _ = caddy::mark_onboarding_done(&db);
    Ok((username, generated, revoked))
}

pub fn reset_password(
    data_dir: &Path,
    username: Option<String>,
    password_stdin: bool,
) -> Result<()> {
    let provided = if password_stdin {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        Some(line.trim_end_matches(['\r', '\n']).to_string())
    } else {
        None
    };
    let (username, generated, revoked) = reset_password_in(data_dir, username, provided)?;
    println!("✅ Đã đặt lại mật khẩu cho tài khoản '{username}'.");
    if let Some(p) = generated {
        println!("   Mật khẩu mới: {p}");
        println!("   Hãy đổi lại sau khi đăng nhập.");
    }
    println!("   Đã huỷ {revoked} phiên đăng nhập cũ.");
    Ok(())
}

pub async fn status() -> Result<()> {
    let mut sampler = Sampler::new();
    // CPU usage needs two samples some time apart.
    tokio::time::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(300))).await;
    let snap = sampler.sample();
    print_host(&snap);

    let docker = DockerService::connect();
    match docker.list(true).await {
        Ok(list) => print_containers(&list),
        Err(e) => println!("\n⚠  {e}"),
    }
    Ok(())
}

fn print_host(s: &Snapshot) {
    println!(
        "TinyPanel {} — {} ({}), uptime {}",
        tiny_core::VERSION,
        System::host_name().unwrap_or_else(|| "?".into()),
        System::long_os_version().unwrap_or_else(|| "?".into()),
        human_duration_vi(s.uptime_secs),
    );
    println!();
    println!(
        "CPU   {:>5.1}%  ({} nhân, load {:.2} {:.2} {:.2})",
        s.cpu_percent, s.cpu_count, s.load_avg[0], s.load_avg[1], s.load_avg[2]
    );
    println!(
        "RAM   {} / {} ({:.0}%)",
        human_bytes(s.mem_used),
        human_bytes(s.mem_total),
        s.mem_percent()
    );
    if s.swap_total > 0 {
        println!(
            "Swap  {} / {} ({:.0}%)",
            human_bytes(s.swap_used),
            human_bytes(s.swap_total),
            percent(s.swap_used, s.swap_total)
        );
    } else {
        println!("Swap  không có");
    }
    for d in &s.disks {
        println!(
            "Disk  {:<10} {} / {} ({:.0}%)",
            d.mount,
            human_bytes(d.total.saturating_sub(d.available)),
            human_bytes(d.total),
            d.used_percent
        );
    }
}

fn print_containers(list: &[ContainerView]) {
    let running = list.iter().filter(|c| c.is_running()).count();
    println!("\nContainer ({running} đang chạy / {})", list.len());
    if list.is_empty() {
        return;
    }
    let w_name = list
        .iter()
        .map(|c| c.name.chars().count())
        .max()
        .unwrap_or(4)
        .max(4);
    let w_state = list
        .iter()
        .map(|c| c.state.len())
        .max()
        .unwrap_or(10)
        .max(10);
    println!(
        "{:<w_name$}  {:<w_state$}  {:>10}  IMAGE",
        "TÊN", "TRẠNG THÁI", "RAM"
    );
    for c in list {
        let mem = c.mem_usage.map(human_bytes).unwrap_or_else(|| "-".into());
        println!(
            "{:<w_name$}  {:<w_state$}  {:>10}  {}",
            c.name, c.state, mem, c.image
        );
    }
}

pub async fn logs(container: &str, tail: usize, follow: bool) -> Result<()> {
    let docker = DockerService::connect();
    let mut rx = docker.spawn_logs(container, tail, follow)?;
    while let Some(item) = rx.recv().await {
        let line = item?;
        if line.stream == "stderr" {
            eprintln!("{}", line.text);
        } else {
            println!("{}", line.text);
        }
    }
    Ok(())
}

pub async fn doctor(data_dir: &Path, container: &str) -> Result<()> {
    let docker = DockerService::connect();
    let ctx = docker.diagnostic_context(container).await?;
    println!("=== Ngữ cảnh đã che bí mật ===");
    println!("{}", ai::format_context(&ctx));

    let db = Db::open_in_dir(data_dir)?;
    let Some(cfg) = ai::load_config(&db)? else {
        println!("ℹ Chưa cấu hình AI. Mở Web UI -> Cài đặt AI để nhập API Key (hoặc Ollama).");
        return Ok(());
    };
    if cfg.provider.needs_key() && cfg.api_key.as_deref().unwrap_or("").is_empty() {
        println!(
            "ℹ Thiếu API Key cho {}. Mở Web UI -> Cài đặt AI.",
            cfg.provider.as_str()
        );
        return Ok(());
    }

    println!(
        "=== Bác sĩ AI ({} / {}) ===",
        cfg.provider.as_str(),
        cfg.model
    );
    let reply = ai::diagnose(&cfg, &ctx).await?;
    println!("{reply}");
    let _ = db.save_diagnosis(
        container,
        &ctx.container,
        cfg.provider.as_str(),
        &cfg.model,
        ctx.exit_code,
        ctx.oom_killed,
        &reply,
    );
    Ok(())
}

pub async fn clean(yes: bool) -> Result<()> {
    let docker = DockerService::connect();
    let p = docker.clean_preview().await?;
    let stopped = p
        .containers
        .total_count
        .saturating_sub(p.containers.active_count);
    let unused_imgs = p.images.total_count.saturating_sub(p.images.active_count);

    println!("Xem trước dung lượng có thể giải phóng:");
    println!(
        "  • Container đã dừng ({stopped}):  {}",
        human_bytes(p.containers.reclaimable_bytes)
    );
    println!(
        "  • Image không dùng ({unused_imgs}):     {}",
        human_bytes(p.images.reclaimable_bytes)
    );
    println!(
        "  • Build cache:              {}",
        human_bytes(p.build_cache.reclaimable_bytes)
    );
    println!(
        "  → Tổng sẽ giải phóng:       {}",
        human_bytes(p.reclaimable_total_bytes)
    );
    if !p.orphan_volumes.is_empty() {
        println!(
            "\nVolume không có container gắn ({}, KHÔNG tự xoá để tránh mất dữ liệu):",
            p.orphan_volumes.len()
        );
        for v in p.orphan_volumes.iter().take(10) {
            println!("  - {} ({})", v.name, human_bytes(v.size_bytes));
        }
    }

    if p.reclaimable_total_bytes == 0 {
        println!("\nKhông có rác Docker nào cần dọn.");
        return Ok(());
    }

    if !yes {
        use std::io::Write;
        print!("\nTiếp tục dọn container dừng, image thừa và build cache? [y/N]: ");
        std::io::stdout().flush()?;
        let mut ans = String::new();
        std::io::stdin().read_line(&mut ans)?;
        let a = ans.trim().to_ascii_lowercase();
        if a != "y" && a != "yes" {
            println!("Đã huỷ.");
            return Ok(());
        }
    }

    let res = docker.clean_run(CleanOptions::default()).await?;
    println!(
        "✅ Đã giải phóng {} (xoá {} container, {} image, {} build cache).",
        human_bytes(res.reclaimed_bytes),
        res.containers_deleted,
        res.images_deleted,
        res.caches_deleted
    );
    Ok(())
}

pub const MODE_SETTING_KEY: &str = "panel_mode";

pub fn effective_mode(db: &Db, cli_mode: &str) -> String {
    match db.get_setting(MODE_SETTING_KEY).ok().flatten().as_deref() {
        Some("standalone") => "standalone".to_string(),
        Some("sidecar") => "sidecar".to_string(),
        _ => cli_mode.to_string(),
    }
}

pub async fn domain_add(
    data_dir: &Path,
    mode: &str,
    domain: &str,
    container: &str,
    port: u16,
    force: bool,
) -> Result<()> {
    let db = Db::open_in_dir(data_dir)?;
    if effective_mode(&db, mode) != "standalone" {
        bail!("Chức năng Domain/SSL chỉ bật ở chế độ Standalone (bật trên Web UI hoặc chạy với --mode standalone).");
    }
    let docker = DockerService::connect();
    let rec = caddy::add_domain(
        caddy::DEFAULT_ADMIN_URL,
        &db,
        &docker,
        domain,
        container,
        port,
        force,
    )
    .await?;
    println!(
        "✅ Đã gắn https://{} -> {}:{}",
        rec.domain, rec.container_name, rec.container_port
    );
    Ok(())
}

pub async fn domain_rm(data_dir: &Path, mode: &str, domain: &str) -> Result<()> {
    let db = Db::open_in_dir(data_dir)?;
    if effective_mode(&db, mode) != "standalone" {
        bail!("Chức năng Domain/SSL chỉ bật ở chế độ Standalone.");
    }
    let docker = DockerService::connect();
    if caddy::remove_domain(caddy::DEFAULT_ADMIN_URL, &db, &docker, domain).await? {
        println!("✅ Đã gỡ domain {domain}.");
    } else {
        println!("Không tìm thấy domain {domain}.");
    }
    Ok(())
}

pub async fn domain_ls(data_dir: &Path) -> Result<()> {
    let db = Db::open_in_dir(data_dir)?;
    let list = db.list_domains()?;
    if list.is_empty() {
        println!("Chưa có domain nào.");
        return Ok(());
    }
    for d in list {
        println!(
            "https://{:<30} -> {}:{}",
            d.domain, d.container_name, d.container_port
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn panel_domain_cmd(
    data_dir: &Path,
    mode: &str,
    auto: bool,
    domain: Option<String>,
    force: bool,
    off: bool,
    show: bool,
    quiet: bool,
) -> Result<()> {
    let db = Db::open_in_dir(data_dir)?;
    if show || (!auto && domain.is_none() && !off) {
        let current = caddy::get_panel_domain(&db)?;
        if quiet {
            if let Some(d) = current {
                println!("{d}");
            }
        } else if let Some(d) = current {
            println!("HTTPS Panel UI: https://{d}");
        } else {
            println!("Chưa cấu hình panel domain. Chạy `sudo tiny panel-domain --auto` để bật.");
        }
        return Ok(());
    }

    let docker = DockerService::connect();
    if off {
        caddy::set_panel_domain(caddy::DEFAULT_ADMIN_URL, &db, &docker, None, None, false).await?;
        if !quiet {
            println!("✅ Đã tắt HTTPS domain cho bảng điều khiển.");
        }
        return Ok(());
    }

    if effective_mode(&db, mode) != "standalone" {
        if caddy::is_running(caddy::DEFAULT_ADMIN_URL).await {
            db.set_setting(MODE_SETTING_KEY, "standalone")?;
        } else {
            bail!("Cần chế độ Standalone và Caddy đang chạy (127.0.0.1:2019) để bật Auto-HTTPS.");
        }
    }

    let final_domain = if auto {
        caddy::enable_auto_panel_domain(caddy::DEFAULT_ADMIN_URL, &db, &docker, None).await?
    } else if let Some(ref d) = domain {
        caddy::set_panel_domain(caddy::DEFAULT_ADMIN_URL, &db, &docker, Some(d), None, force)
            .await?
            .unwrap_or_default()
    } else {
        unreachable!()
    };

    if quiet {
        println!("{final_domain}");
    } else {
        println!("✅ Đã bật HTTPS cho bảng điều khiển: https://{final_domain}");
    }
    Ok(())
}

pub async fn mcp_setup(data_dir: &Path, mode: &str, scope_str: &str, days: u32) -> Result<()> {
    let db = Db::open_in_dir(data_dir)?;
    let scope: auth::TokenScope = scope_str.parse().map_err(|e| anyhow::anyhow!("{e}"))?;

    let mut pd = caddy::get_panel_domain(&db)?;
    if pd.is_none() && caddy::is_running(caddy::DEFAULT_ADMIN_URL).await {
        if effective_mode(&db, mode) != "standalone" {
            db.set_setting(MODE_SETTING_KEY, "standalone")?;
        }
        let docker = DockerService::connect();
        pd = Some(
            caddy::enable_auto_panel_domain(caddy::DEFAULT_ADMIN_URL, &db, &docker, None).await?,
        );
    }
    let panel_domain = pd.ok_or_else(|| {
        anyhow::anyhow!(
            "Chưa có HTTPS panel domain. Chạy `sudo tiny panel-domain --auto` trước (cần Caddy đang chạy)."
        )
    })?;

    let (raw_tok, prefix, hash) = auth::new_api_token()?;
    let expires_at =
        (days > 0).then(|| crate::store::now_unix() + (days.min(3650) as i64) * 86_400);
    let tok_name = format!("mcp-setup-{}", scope.as_str());
    db.create_api_token(&tok_name, &prefix, &hash, scope.as_str(), expires_at)?;
    db.audit_best_effort(
        "cli",
        "api_token_created",
        Some(&tok_name),
        Some(scope.as_str()),
    );

    let magic_url = format!("https://{panel_domain}/api/mcp/{raw_tok}");
    let snippet = serde_json::json!({
        "mcpServers": {
            "tinypanel-vps": {
                "url": magic_url
            }
        }
    });

    println!("✅ Magic MCP URL (chỉ hiển thị 1 lần, giữ bí mật như mật khẩu!):");
    println!("  {magic_url}");
    println!("\nDán vào mcp_config.json (Antigravity / Cursor / Windsurf / Claude):");
    println!("{}", serde_json::to_string_pretty(&snippet)?);
    Ok(())
}

/// Makes sure Caddy actually serves the HTTPS panel route before we hand out a public link
/// (Caddy drops `/load`ed config on restart). Standalone mode only.
async fn ensure_panel_route(db: &Db, mode: &str, quiet: bool) -> Result<()> {
    if effective_mode(db, mode) != "standalone" {
        return Ok(());
    }
    let docker = DockerService::connect();
    match caddy::ensure_synced(caddy::DEFAULT_ADMIN_URL, db, &docker)
        .await
        .context("Không đồng bộ được route HTTPS của panel vào Caddy")?
    {
        caddy::SyncState::NotRunning => bail!(
            "Caddy không chạy (127.0.0.1:2019) nên link HTTPS sẽ không mở được. Chạy `systemctl start caddy && systemctl restart tiny-agent` rồi thử lại, hoặc dùng `tiny tunnel-cmd`."
        ),
        caddy::SyncState::Resynced if !quiet => {
            eprintln!("ℹ️  Caddy đã mất cấu hình TinyPanel (có thể vừa khởi động lại) — đã đồng bộ lại route HTTPS.");
        }
        _ => {}
    }
    Ok(())
}

pub async fn entrance_cmd(data_dir: &Path, mode: &str, rotate: bool, quiet: bool) -> Result<()> {
    let db = Db::open_in_dir(data_dir)?;
    if caddy::get_panel_domain(&db)?.is_some() {
        ensure_panel_route(&db, mode, quiet).await?;
    }
    let (slug, _) = if rotate {
        let res = caddy::rotate_entrance(&db)?;
        db.audit_best_effort("cli", "entrance_rotated", Some(&res.0), None);
        res
    } else {
        caddy::ensure_entrance(&db)?
    };
    let pd = caddy::get_panel_domain(&db)?;
    let display = match pd {
        Some(d) => format!("https://{d}/{slug}"),
        None => format!("/{slug}"),
    };
    if quiet {
        println!("{display}");
    } else if rotate {
        println!("✅ Đã xoay vòng cổng bí mật mới (link & cookie cũ đã bị huỷ):");
        println!("  {display}");
    } else {
        println!("Cổng bí mật Web UI (trả 404 rỗng với các truy cập khác):");
        println!("  {display}");
    }
    Ok(())
}

pub async fn onboarding_link_cmd(
    data_dir: &Path,
    mode: &str,
    minutes: u32,
    quiet: bool,
) -> Result<()> {
    let db = Db::open_in_dir(data_dir)?;
    let pd = caddy::get_panel_domain(&db)?.ok_or_else(|| {
        anyhow!(
            "Chưa có HTTPS panel domain. Chạy `sudo tiny panel-domain --auto` trước (cần Caddy đang chạy)."
        )
    })?;
    ensure_panel_route(&db, mode, quiet).await?;
    let (slug, tok, _exp) = caddy::create_onboarding_token(&db, minutes)?;
    db.audit_best_effort("cli", "onboarding_link_created", Some(&slug), None);
    let url = format!("https://{pd}/{slug}?setup={tok}");
    if quiet {
        println!("{url}");
    } else {
        let mins = minutes.clamp(1, 1440);
        println!("✅ Link kích hoạt 1 lần (hết hạn sau {mins} phút):");
        println!("  {url}");
        println!(
            "\nMở link này trên trình duyệt hoặc điện thoại để đổi mật khẩu admin. Nếu quá {mins} phút chưa kích hoạt, Web UI ngoài Internet sẽ tự khoá 404 (chạy lại `sudo tiny onboarding-link` hoặc dùng `sudo tiny tunnel-cmd`)."
        );
    }
    Ok(())
}

pub async fn tunnel_cmd() -> Result<()> {
    let host = caddy::vps_public_ipv4()
        .await
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| "<IP-VPS>".to_string());
    println!(
        "Mở SSH Tunnel (chống đứt kết nối) trên máy tính của bạn rồi vào http://localhost:7878 :"
    );
    println!(
        "  ssh -N -o ServerAliveInterval=60 -o ServerAliveCountMax=3 -o ExitOnForwardFailure=yes -L 7878:127.0.0.1:7878 root@{host}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("tiny-cmd-{tag}-{}", std::process::id()))
    }

    #[test]
    fn bootstrap_creates_admin_once() {
        let dir = temp_dir("boot");
        let db = Db::open_in_dir(&dir).unwrap();
        ensure_admin(&db, &dir).unwrap();
        let first = db.get_admin().unwrap().unwrap();
        let file = std::fs::read_to_string(dir.join(INITIAL_PASSWORD_FILE)).unwrap();
        let pw = file
            .lines()
            .nth(1)
            .unwrap()
            .trim_start_matches("password: ");
        assert!(auth::verify_password(pw, &first.password_hash));

        ensure_admin(&db, &dir).unwrap();
        assert_eq!(
            db.get_admin().unwrap().unwrap().password_hash,
            first.password_hash
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_password_rotates_and_revokes() {
        let dir = temp_dir("reset");
        {
            let db = Db::open_in_dir(&dir).unwrap();
            ensure_admin(&db, &dir).unwrap();
            db.create_session("x", i64::MAX, None, None).unwrap();
        }
        let (user, generated, revoked) = reset_password_in(&dir, None, None).unwrap();
        assert_eq!(user, "admin");
        assert_eq!(revoked, 1);
        assert!(!dir.join(INITIAL_PASSWORD_FILE).exists());
        let db = Db::open_in_dir(&dir).unwrap();
        let hash = db.get_admin().unwrap().unwrap().password_hash;
        assert!(auth::verify_password(&generated.unwrap(), &hash));

        assert!(reset_password_in(&dir, None, Some("short".into())).is_err());
        assert!(reset_password_in(&dir, Some("bad name".into()), None).is_err());
        let (user, generated, _) =
            reset_password_in(&dir, Some("ops".into()), Some("my-own-password".into())).unwrap();
        assert_eq!((user.as_str(), generated), ("ops", None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
