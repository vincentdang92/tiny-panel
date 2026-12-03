//! Caddy Admin API & Domain/SSL management (F9).
//!
//! Communicates with Caddy strictly over its HTTP JSON Admin API
//! (`http://127.0.0.1:2019`) — never by shelling out or editing Caddyfiles.

use std::net::IpAddr;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use reqwest::Client;
use serde_json::{json, Value};

use crate::docker::DockerService;
use crate::store::{Db, DomainRecord};

pub const DEFAULT_ADMIN_URL: &str = "http://127.0.0.1:2019";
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

async fn vps_public_ipv4() -> Option<IpAddr> {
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
    txt.trim().parse().ok()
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
            if !addrs.contains(&pub_ip) {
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

/// Builds the full Caddy JSON config for all saved domains and pushes it to `/load`.
pub async fn sync(admin_url: &str, db: &Db, docker: &DockerService) -> Result<()> {
    let domains = db.list_domains_full()?;
    let mut routes: Vec<Value> = Vec::with_capacity(domains.len());

    for d in &domains {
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
}
