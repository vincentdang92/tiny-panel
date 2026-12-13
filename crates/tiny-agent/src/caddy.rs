//! Caddy Admin API & Domain/SSL management (F9).
//!
//! Communicates with Caddy strictly over its HTTP JSON Admin API
//! (`http://127.0.0.1:2019`) — never by shelling out or editing Caddyfiles.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use reqwest::Client;
use serde_json::{json, Value};

use crate::auth;
use crate::docker::DockerService;
use crate::store::{now_unix, Db, DomainRecord};

pub const DEFAULT_ADMIN_URL: &str = "http://127.0.0.1:2019";
pub const PANEL_DOMAIN_KEY: &str = "panel_domain";
pub const PANEL_UPSTREAM_KEY: &str = "panel_upstream";
pub const ENTRANCE_SLUG_KEY: &str = "panel_entrance_slug";
pub const GATE_SECRET_KEY: &str = "panel_gate_secret";
pub const ONBOARDING_HASH_KEY: &str = "panel_onboarding_hash";
pub const ONBOARDING_EXPIRES_KEY: &str = "panel_onboarding_expires";
pub const ONBOARDING_DONE_KEY: &str = "panel_onboarding_done";
const DEFAULT_PANEL_UPSTREAM: &str = "127.0.0.1:7878";
const TIMEOUT: Duration = Duration::from_secs(10);

pub fn validate_domain(raw: &str) -> Result<String> {
    let d = raw.trim().trim_end_matches('.').to_ascii_lowercase();
    if d.is_empty() || d.len() > 253 {
        bail!("Tên miền không hợp lệ");
    }
    if !d.contains('.') || d.starts_with('.') || d.contains("..") {
        bail!("Tên miền không hợp lệ: {d}");
    }
    for label in d.split('.') {
        if label.is_empty() || label.len() > 63 {
            bail!("Tên miền không hợp lệ: {d}");
        }
        let ok = !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !ok {
            bail!("Tên miền không hợp lệ: {d}");
        }
    }
    Ok(d)
}

fn client() -> Result<Client> {
    Client::builder()
        .timeout(TIMEOUT)
        .build()
        .context("không tạo được HTTP client")
}

pub async fn is_running(admin_url: &str) -> bool {
    let Ok(c) = client() else { return false };
    c.get(format!("{admin_url}/config/"))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

/// Returns `true` when `ip` is a globally routable IPv4 address (rejecting RFC 1918,
/// loopback, link-local/metadata `169.254.0.0/16`, CGNAT `100.64.0.0/10`, etc.).
pub fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    let is_cgnat = o[0] == 100 && (o[1] & 0xc0) == 64;
    !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_unspecified()
        && !ip.is_broadcast()
        && !ip.is_documentation()
        && !ip.is_multicast()
        && !is_cgnat
}

pub fn format_sslip_domain(ip: Ipv4Addr, nonce: u32) -> String {
    let o = ip.octets();
    format!(
        "tp-{nonce:08x}.{}-{}-{}-{}.sslip.io",
        o[0], o[1], o[2], o[3]
    )
}

pub fn generate_sslip_domain(ip: Ipv4Addr) -> Result<String> {
    if !is_public_ipv4(ip) {
        bail!("IP {ip} không phải địa chỉ IPv4 công khai");
    }
    let bytes = auth::random_bytes::<4>()?;
    let nonce = u32::from_be_bytes(bytes);
    Ok(format_sslip_domain(ip, nonce))
}

pub async fn vps_public_ipv4() -> Option<Ipv4Addr> {
    let c = Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .ok()?;
    let txt = c
        .get("https://api.ipify.org")
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;
    let ip: Ipv4Addr = txt.trim().parse().ok()?;
    is_public_ipv4(ip).then_some(ip)
}

/// Verifies that `domain` resolves in DNS and (unless `force`) points to this VPS.
pub async fn check_dns(domain: &str, force: bool) -> Result<Vec<IpAddr>> {
    let addrs: Vec<IpAddr> = tokio::net::lookup_host((domain, 80))
        .await
        .map_err(|_| {
            anyhow!("Domain '{domain}' chưa có bản ghi DNS A/AAAA. Hãy trỏ domain về IP VPS trước.")
        })?
        .map(|sa| sa.ip())
        .collect();
    if addrs.is_empty() {
        bail!("Domain '{domain}' chưa trỏ về IP nào.");
    }
    if !force {
        if let Some(pub_ip) = vps_public_ipv4().await {
            if !addrs.contains(&IpAddr::V4(pub_ip)) {
                let got: Vec<String> = addrs.iter().map(|ip| ip.to_string()).collect();
                bail!(
                    "Domain '{domain}' đang trỏ về {}, chưa trỏ về IP VPS này ({pub_ip}). (Nếu đang bật Cloudflare Proxy, hãy chọn bỏ qua kiểm tra IP.)",
                    got.join(", ")
                );
            }
        }
    }
    Ok(addrs)
}

pub fn validate_basic_user(raw: &str) -> Result<String> {
    let u = raw.trim();
    let ok = !u.is_empty()
        && u.len() <= 48
        && u.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    if !ok {
        bail!("Tên đăng nhập khoá domain chỉ gồm chữ, số, '_', '.', '-' (1–48 ký tự)");
    }
    Ok(u.to_string())
}

pub fn hash_basic_password(password: &str) -> Result<String> {
    if password.len() < 6 || password.len() > 128 {
        bail!("Mật khẩu khoá domain phải từ 6 đến 128 ký tự");
    }
    let hashed = bcrypt::hash_with_result(password, 10)
        .map_err(|e| anyhow!("không băm được mật khẩu: {e}"))?;
    Ok(hashed.format_for_version(bcrypt::Version::TwoA))
}

pub fn get_panel_domain(db: &Db) -> Result<Option<String>> {
    Ok(db
        .get_setting(PANEL_DOMAIN_KEY)?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty()))
}

/// Builds the full Caddy JSON config for all saved domains (including optional panel domain)
/// and pushes it to `/load`.
pub async fn sync(admin_url: &str, db: &Db, docker: &DockerService) -> Result<()> {
    let domains = db.list_domains_full()?;
    let panel_domain = get_panel_domain(db)?;
    let mut routes: Vec<Value> = Vec::with_capacity(domains.len() + 1);

    if let Some(ref pd) = panel_domain {
        let upstream = db
            .get_setting(PANEL_UPSTREAM_KEY)?
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_PANEL_UPSTREAM.to_string());
        routes.push(panel_route_json(pd, &upstream));
    }

    for d in &domains {
        if panel_domain.as_deref() == Some(d.domain.as_str()) {
            continue;
        }
        let upstream = match docker
            .resolve_upstream(&d.container_name, d.container_port)
            .await
        {
            Ok(u) => u,
            Err(e) => {
                tracing::warn!(domain = %d.domain, error = %e, "bỏ qua route chưa sẵn sàng");
                continue;
            }
        };
        let auth = match (&d.basic_auth_user, &d.basic_auth_hash) {
            (Some(u), Some(h)) => Some((u.as_str(), h.as_str())),
            _ => None,
        };
        routes.push(route_json(&d.domain, &upstream, auth));
    }

    let payload = config_json(routes);
    let c = client()?;
    let resp = c
        .post(format!("{admin_url}/load"))
        .json(&payload)
        .send()
        .await
        .context("không kết nối được Caddy Admin API (127.0.0.1:2019)")?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        bail!("Caddy trả lỗi ({status}): {body}");
    }
    Ok(())
}

/// Outcome of [`ensure_synced`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncState {
    /// Caddy Admin API is unreachable.
    NotRunning,
    /// No panel domain and no container domains: Caddy is left untouched.
    NothingToSync,
    /// Caddy already serves TinyPanel's config.
    InSync,
    /// TinyPanel's config was missing (e.g. Caddy restarted from its Caddyfile) and was pushed again.
    Resynced,
}

/// Returns `true` when Caddy's live config contains TinyPanel's `tinypanel` server and,
/// if `panel_domain` is set, a route matching that host.
pub fn config_has_tinypanel(cfg: &Value, panel_domain: Option<&str>) -> bool {
    let Some(srv) = cfg.pointer("/apps/http/servers/tinypanel") else {
        return false;
    };
    let Some(pd) = panel_domain else {
        return true;
    };
    srv.get("routes")
        .and_then(Value::as_array)
        .is_some_and(|routes| {
            routes.iter().any(|r| {
                r.pointer("/match/0/host")
                    .and_then(Value::as_array)
                    .is_some_and(|hosts| hosts.iter().any(|h| h.as_str() == Some(pd)))
            })
        })
}

/// Caddy keeps `/load`ed config only in memory: after a restart it falls back to its
/// Caddyfile and TinyPanel's routes (incl. HTTPS panel on :443) disappear. This checks the
/// live config and re-pushes it when TinyPanel's routes are missing.
pub async fn ensure_synced(admin_url: &str, db: &Db, docker: &DockerService) -> Result<SyncState> {
    let panel_domain = get_panel_domain(db)?;
    if panel_domain.is_none() && db.list_domains_full()?.is_empty() {
        return Ok(SyncState::NothingToSync);
    }
    let c = client()?;
    let Ok(resp) = c.get(format!("{admin_url}/config/")).send().await else {
        return Ok(SyncState::NotRunning);
    };
    if !resp.status().is_success() {
        return Ok(SyncState::NotRunning);
    }
    let cfg: Value = resp.json().await.unwrap_or(Value::Null);
    if config_has_tinypanel(&cfg, panel_domain.as_deref()) {
        return Ok(SyncState::InSync);
    }
    sync(admin_url, db, docker).await?;
    Ok(SyncState::Resynced)
}

pub fn route_json(domain: &str, upstream: &str, basic_auth: Option<(&str, &str)>) -> Value {
    let mut handlers: Vec<Value> = vec![json!({
        "handler": "headers",
        "response": {
            "deferred": true,
            "delete": ["Server", "X-Powered-By"],
            "set": {
                "Referrer-Policy": ["strict-origin-when-cross-origin"],
                "X-Content-Type-Options": ["nosniff"],
                "X-Frame-Options": ["SAMEORIGIN"]
            }
        }
    })];
    if let Some((username, hash)) = basic_auth {
        handlers.push(json!({
            "handler": "authentication",
            "providers": {
                "http_basic": {
                    "accounts": [{
                        "username": username,
                        "password": hash
                    }],
                    "hash": { "algorithm": "bcrypt" },
                    "hash_cache": {}
                }
            }
        }));
    }
    handlers.push(json!({
        "handler": "reverse_proxy",
        "headers": {
            "request": {
                "set": {
                    "X-Real-Client-Ip": ["{http.request.remote.host}"],
                    "X-Forwarded-Proto": ["{http.request.scheme}"]
                }
            }
        },
        "upstreams": [{ "dial": upstream }]
    }));

    json!({
        "match": [{ "host": [domain] }],
        "handle": [{
            "handler": "subroute",
            "routes": [{
                "handle": handlers
            }]
        }],
        "terminal": true
    })
}

/// Hardened Caddy reverse proxy route for the TinyPanel control plane & Magic MCP endpoint.
/// Overwrites `X-Real-Client-Ip` and `X-Forwarded-Proto` from Caddy's socket context so
/// clients cannot spoof IP/HTTPS headers, and sets strict security response headers.
pub fn panel_route_json(domain: &str, upstream: &str) -> Value {
    let handlers = vec![
        json!({
            "handler": "headers",
            "response": {
                "deferred": true,
                "delete": ["Server", "X-Powered-By"],
                "set": {
                    "Strict-Transport-Security": ["max-age=31536000"],
                    "X-Content-Type-Options": ["nosniff"],
                    "X-Frame-Options": ["DENY"],
                    "Referrer-Policy": ["no-referrer"],
                    "Content-Security-Policy": ["default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'"]
                }
            }
        }),
        json!({
            "handler": "reverse_proxy",
            "headers": {
                "request": {
                    "set": {
                        "X-Real-Client-Ip": ["{http.request.remote.host}"],
                        "X-Forwarded-Proto": ["{http.request.scheme}"]
                    }
                }
            },
            "upstreams": [{ "dial": upstream }]
        }),
    ];

    json!({
        "match": [{ "host": [domain] }],
        "handle": [{
            "handler": "subroute",
            "routes": [{
                "handle": handlers
            }]
        }],
        "terminal": true
    })
}

pub fn config_json(routes: Vec<Value>) -> Value {
    json!({
        "apps": {
            "http": {
                "servers": {
                    "tinypanel": {
                        "listen": [":80", ":443"],
                        "routes": routes
                    }
                }
            }
        }
    })
}

pub async fn add_domain(
    admin_url: &str,
    db: &Db,
    docker: &DockerService,
    raw_domain: &str,
    container: &str,
    port: u16,
    force_dns: bool,
) -> Result<DomainRecord> {
    let domain = validate_domain(raw_domain)?;
    if get_panel_domain(db)?.as_deref() == Some(domain.as_str()) {
        bail!("Domain '{domain}' đang được dùng cho bảng điều khiển TinyPanel");
    }
    if port == 0 {
        bail!("Port phải từ 1 đến 65535");
    }
    check_dns(&domain, force_dns).await?;
    // Verify container & port exist right now before saving.
    let _ = docker.resolve_upstream(container, port).await?;
    db.upsert_domain(&domain, container, port)?;
    if let Err(e) = sync(admin_url, db, docker).await {
        let _ = db.delete_domain(&domain);
        return Err(e);
    }
    Ok(DomainRecord {
        domain,
        container_name: container.to_string(),
        container_port: port,
        created_at: crate::store::now_unix(),
        basic_auth_user: None,
    })
}

/// Edits an existing container domain: rename it and/or point it at another container/port.
/// The basic-auth lock is kept. DNS is checked only when the name changes. If Caddy rejects
/// the new config, the database row is restored before returning the error.
#[allow(clippy::too_many_arguments)]
pub async fn update_domain(
    admin_url: &str,
    db: &Db,
    docker: &DockerService,
    raw_old: &str,
    raw_new: &str,
    container: &str,
    port: u16,
    force_dns: bool,
) -> Result<DomainRecord> {
    let old = validate_domain(raw_old)?;
    let new = validate_domain(raw_new)?;
    if port == 0 {
        bail!("Port phải từ 1 đến 65535");
    }
    let container = container.trim();
    if container.is_empty() {
        bail!("Vui lòng chọn container");
    }
    let all = db.list_domains_full()?;
    let prev = all
        .iter()
        .find(|d| d.domain == old)
        .ok_or_else(|| anyhow!("Không tìm thấy domain '{old}'"))?;
    if new != old {
        if get_panel_domain(db)?.as_deref() == Some(new.as_str()) {
            bail!("Domain '{new}' đang được dùng cho bảng điều khiển TinyPanel");
        }
        if all.iter().any(|d| d.domain == new) {
            bail!("Domain '{new}' đã tồn tại");
        }
        check_dns(&new, force_dns).await?;
    }
    let _ = docker.resolve_upstream(container, port).await?;

    db.update_domain(&old, &new, container, port)?;
    if is_running(admin_url).await {
        if let Err(e) = sync(admin_url, db, docker).await {
            let _ = db.update_domain(&new, &old, &prev.container_name, prev.container_port);
            return Err(e);
        }
    }
    db.list_domains()?
        .into_iter()
        .find(|d| d.domain == new)
        .ok_or_else(|| anyhow!("Không đọc lại được domain '{new}'"))
}

pub async fn update_domain_auth(
    admin_url: &str,
    db: &Db,
    docker: &DockerService,
    raw_domain: &str,
    auth: Option<(String, String)>,
) -> Result<()> {
    let domain = validate_domain(raw_domain)?;
    let changed = match &auth {
        Some((user, hash)) => {
            db.set_domain_basic_auth(&domain, Some(user.as_str()), Some(hash.as_str()))?
        }
        None => db.set_domain_basic_auth(&domain, None, None)?,
    };
    if !changed {
        bail!("Không tìm thấy domain '{domain}'");
    }
    if is_running(admin_url).await {
        sync(admin_url, db, docker).await?;
    }
    Ok(())
}

pub async fn remove_domain(
    admin_url: &str,
    db: &Db,
    docker: &DockerService,
    raw_domain: &str,
) -> Result<bool> {
    let domain = validate_domain(raw_domain)?;
    let deleted = db.delete_domain(&domain)?;
    if deleted && is_running(admin_url).await {
        sync(admin_url, db, docker).await?;
    }
    Ok(deleted)
}

/// Configures or clears the dedicated HTTPS domain for TinyPanel's UI & Magic MCP endpoint.
/// Validates DNS and rejects collisions with existing container domains. If Caddy Admin API
/// fails to apply the route, database settings are rolled back before returning the error.
pub async fn set_panel_domain(
    admin_url: &str,
    db: &Db,
    docker: &DockerService,
    raw_domain: Option<&str>,
    upstream: Option<&str>,
    force_dns: bool,
) -> Result<Option<String>> {
    let prev_domain = db.get_setting(PANEL_DOMAIN_KEY)?.unwrap_or_default();
    let prev_upstream = db.get_setting(PANEL_UPSTREAM_KEY)?.unwrap_or_default();

    let Some(raw) = raw_domain.map(str::trim).filter(|s| !s.is_empty()) else {
        db.set_setting(PANEL_DOMAIN_KEY, "")?;
        if is_running(admin_url).await {
            if let Err(e) = sync(admin_url, db, docker).await {
                let _ = db.set_setting(PANEL_DOMAIN_KEY, &prev_domain);
                return Err(e);
            }
        }
        return Ok(None);
    };

    let domain = validate_domain(raw)?;
    if db.list_domains_full()?.iter().any(|d| d.domain == domain) {
        bail!("Domain '{domain}' đang được gán cho một container");
    }
    check_dns(&domain, force_dns).await?;

    let chosen_upstream = upstream
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| (!prev_upstream.trim().is_empty()).then_some(prev_upstream.clone()))
        .unwrap_or_else(|| DEFAULT_PANEL_UPSTREAM.to_string());

    db.set_setting(PANEL_DOMAIN_KEY, &domain)?;
    db.set_setting(PANEL_UPSTREAM_KEY, &chosen_upstream)?;

    if is_running(admin_url).await {
        if let Err(e) = sync(admin_url, db, docker).await {
            let _ = db.set_setting(PANEL_DOMAIN_KEY, &prev_domain);
            let _ = db.set_setting(PANEL_UPSTREAM_KEY, &prev_upstream);
            return Err(e);
        }
    }
    ensure_entrance(db)?;
    Ok(Some(domain))
}

/// Generates an unguessable `tp-<hex8>.<ip>.sslip.io` domain from this VPS's public IPv4
/// and activates it via Caddy HTTPS.
pub async fn enable_auto_panel_domain(
    admin_url: &str,
    db: &Db,
    docker: &DockerService,
    upstream: Option<&str>,
) -> Result<String> {
    let pub_ip = vps_public_ipv4()
        .await
        .ok_or_else(|| anyhow!("Không xác định được IPv4 công khai của VPS"))?;
    let domain = generate_sslip_domain(pub_ip)?;
    set_panel_domain(admin_url, db, docker, Some(&domain), upstream, false)
        .await?
        .ok_or_else(|| anyhow!("Không lưu được panel domain"))
}

pub fn get_entrance_slug(db: &Db) -> Result<Option<String>> {
    Ok(db
        .get_setting(ENTRANCE_SLUG_KEY)?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty()))
}

pub fn get_entrance(db: &Db) -> Result<Option<(String, String)>> {
    let slug = db
        .get_setting(ENTRANCE_SLUG_KEY)?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let secret = db
        .get_setting(GATE_SECRET_KEY)?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok(slug.zip(secret))
}

/// Returns the existing `(slug, secret)` pair or generates and persists a new pair if missing.
pub fn ensure_entrance(db: &Db) -> Result<(String, String)> {
    if let Some(pair) = get_entrance(db)? {
        return Ok(pair);
    }
    rotate_entrance(db)
}

/// Generates a fresh 12-char Stealth Entrance slug and 64-char hex secret, immediately
/// invalidating any previously issued `tiny_gate` cookies.
pub fn rotate_entrance(db: &Db) -> Result<(String, String)> {
    let slug = auth::generate_entrance_slug()?;
    let secret = auth::hex(&auth::random_bytes::<32>()?);
    db.set_setting(ENTRANCE_SLUG_KEY, &slug)?;
    db.set_setting(GATE_SECRET_KEY, &secret)?;
    Ok((slug, secret))
}

/// Issues a one-time onboarding token (`tps_...`) valid for `minutes` (clamped to `1..=1440`)
/// and ensures a Stealth Entrance slug exists.
pub fn create_onboarding_token(db: &Db, minutes: u32) -> Result<(String, String, i64)> {
    let (slug, _) = ensure_entrance(db)?;
    let (raw, hash) = auth::new_onboarding_token()?;
    let mins = minutes.clamp(1, 1440) as i64;
    let expires_at = now_unix() + mins * 60;
    db.set_setting(ONBOARDING_HASH_KEY, &hash)?;
    db.set_setting(ONBOARDING_EXPIRES_KEY, &expires_at.to_string())?;
    db.set_setting(ONBOARDING_DONE_KEY, "0")?;
    Ok((slug, raw, expires_at))
}

/// Clears the active onboarding token and marks first-run public onboarding complete.
pub fn mark_onboarding_done(db: &Db) -> Result<()> {
    db.set_setting(ONBOARDING_DONE_KEY, "1")?;
    db.set_setting(ONBOARDING_HASH_KEY, "")?;
    db.set_setting(ONBOARDING_EXPIRES_KEY, "")?;
    Ok(())
}

/// Returns `true` when first-run public onboarding is still pending (`"0"`) and past expiry.
pub fn is_onboarding_expired(db: &Db, now: i64) -> bool {
    let pending = db
        .get_setting(ONBOARDING_DONE_KEY)
        .ok()
        .flatten()
        .is_some_and(|v| v.trim() == "0");
    if !pending {
        return false;
    }
    let exp = db
        .get_setting(ONBOARDING_EXPIRES_KEY)
        .ok()
        .flatten()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0);
    now > exp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_validation() {
        assert_eq!(
            validate_domain(" App.Example.COM. ").unwrap(),
            "app.example.com"
        );
        assert!(validate_domain("sub-1.my_site.vn").is_err());
        for bad in [
            "",
            "localhost",
            "http://a.com",
            "a.com/x",
            "a.com:80",
            "-a.com",
            "a..b.com",
        ] {
            assert!(validate_domain(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn detects_missing_tinypanel_config() {
        let pd = "tp-7f69ecdc.103-170-122-177.sslip.io";
        // Default Debian Caddyfile after a Caddy restart: TinyPanel routes are gone.
        let default_caddyfile = json!({"apps":{"http":{"servers":{"srv0":{"listen":[":80"],
            "routes":[{"handle":[{"handler":"vars","root":"/usr/share/caddy"},
            {"handler":"file_server","hide":["/etc/caddy/Caddyfile"]}]}]}}}}});
        assert!(!config_has_tinypanel(&default_caddyfile, Some(pd)));
        assert!(!config_has_tinypanel(&default_caddyfile, None));
        assert!(!config_has_tinypanel(&Value::Null, Some(pd)));

        let ours = config_json(vec![panel_route_json(pd, "127.0.0.1:7878")]);
        assert!(config_has_tinypanel(&ours, Some(pd)));
        assert!(config_has_tinypanel(&ours, None));
        assert!(!config_has_tinypanel(
            &ours,
            Some("tp-other.1-1-1-1.sslip.io")
        ));

        let no_panel = config_json(vec![route_json("app.vn", "127.0.0.1:3000", None)]);
        assert!(!config_has_tinypanel(&no_panel, Some(pd)));
        assert!(config_has_tinypanel(&no_panel, None));
    }

    #[test]
    fn caddy_payload_shape() {
        let cfg = config_json(vec![route_json(
            "app.vn",
            "127.0.0.1:3000",
            Some(("admin", "$2a$10$abc")),
        )]);
        let handle = &cfg["apps"]["http"]["servers"]["tinypanel"]["routes"][0]["handle"][0]
            ["routes"][0]["handle"];
        assert_eq!(handle[0]["handler"], "headers");
        assert_eq!(handle[1]["handler"], "authentication");
        assert_eq!(handle[2]["upstreams"][0]["dial"], "127.0.0.1:3000");

        let h = hash_basic_password("secret123").unwrap();
        assert!(h.starts_with("$2a$"));
    }

    #[test]
    fn public_ipv4_and_sslip_format() {
        assert!(is_public_ipv4(Ipv4Addr::new(1, 1, 1, 1)));
        for bad in [
            Ipv4Addr::new(127, 0, 0, 1),
            Ipv4Addr::new(10, 0, 0, 5),
            Ipv4Addr::new(172, 16, 0, 1),
            Ipv4Addr::new(192, 168, 1, 1),
            Ipv4Addr::new(169, 254, 169, 254),
            Ipv4Addr::new(100, 64, 0, 1),
            Ipv4Addr::new(203, 0, 113, 10),
            Ipv4Addr::new(0, 0, 0, 0),
        ] {
            assert!(!is_public_ipv4(bad), "{bad} must not be treated as public");
        }

        let d = format_sslip_domain(Ipv4Addr::new(1, 1, 1, 1), 0x0a1b2c3d);
        assert_eq!(d, "tp-0a1b2c3d.1-1-1-1.sslip.io");
        assert_eq!(validate_domain(&d).unwrap(), d);

        let route = panel_route_json(&d, "127.0.0.1:7878");
        let handle = &route["handle"][0]["routes"][0]["handle"];
        assert_eq!(
            handle[0]["response"]["set"]["Strict-Transport-Security"][0],
            "max-age=31536000"
        );
        assert_eq!(handle[0]["response"]["set"]["X-Frame-Options"][0], "DENY");
        assert_eq!(
            handle[1]["headers"]["request"]["set"]["X-Real-Client-Ip"][0],
            "{http.request.remote.host}"
        );
        assert_eq!(
            handle[1]["headers"]["request"]["set"]["X-Forwarded-Proto"][0],
            "{http.request.scheme}"
        );
    }

    #[test]
    fn entrance_rotation_and_onboarding_expiry() {
        let db = Db::open_in_memory().unwrap();
        assert!(get_entrance(&db).unwrap().is_none());

        let (s1, k1) = ensure_entrance(&db).unwrap();
        assert_eq!(s1.len(), 12);
        assert_eq!(ensure_entrance(&db).unwrap(), (s1.clone(), k1.clone()));

        let (s2, k2) = rotate_entrance(&db).unwrap();
        assert_ne!((s1, k1), (s2.clone(), k2));

        let (slug, tok, exp) = create_onboarding_token(&db, 15).unwrap();
        assert_eq!(slug, s2);
        assert!(auth::is_valid_setup_token_shape(&tok));
        assert!(!is_onboarding_expired(&db, exp - 10));
        assert!(is_onboarding_expired(&db, exp + 1));

        mark_onboarding_done(&db).unwrap();
        assert!(!is_onboarding_expired(&db, exp + 10_000));
    }
}
