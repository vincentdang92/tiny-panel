//! Site watch (G1): probes every HTTPS domain served by Caddy once a minute and alerts on
//! outages (2 consecutive failures), recovery, and certificate expiry (≤ 14 / ≤ 3 days).
//!
//! Probes go to `127.0.0.1:443` with the real SNI/Host, so they test Caddy, the certificate
//! and the app behind it on this VPS. They cannot see a provider firewall that blocks
//! traffic from outside. Standalone mode only: Sidecar never touches 80/443.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use anyhow::Result;
use reqwest::redirect::Policy;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tiny_core::format::human_duration_vi;
use tiny_core::x509::{cert_not_after, format_date_vi};

use crate::alerts;
use crate::caddy;
use crate::commands;
use crate::store::{now_unix, Db};

pub const SITE_HEALTH_KEY: &str = "site_health";
const INTERVAL: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const FAIL_THRESHOLD: u32 = 2;
const REMIND_EVERY_SECS: i64 = 6 * 3_600;
/// Caddy needs a moment to obtain a certificate for a freshly attached domain.
const NEW_DOMAIN_GRACE_SECS: i64 = 10 * 60;
/// Warn once per tier, most urgent last.
const CERT_TIERS_DAYS: [i64; 2] = [3, 14];
const CADDY_TARGET: &str = "caddy";

/// Last probe result per domain, persisted in SQLite so the UI, `tiny mcp` and restarts see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteHealth {
    pub ok: bool,
    pub status: Option<u16>,
    pub error: Option<String>,
    pub cert_expires_at: Option<i64>,
    pub checked_at: i64,
    pub down_since: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Probe {
    pub status: Option<u16>,
    /// Vietnamese reason when the site counts as failing (no response or HTTP 5xx).
    pub error: Option<String>,
    pub cert_expires_at: Option<i64>,
}

impl Probe {
    pub fn ok(&self) -> bool {
        self.error.is_none()
    }

    fn failed(reason: impl Into<String>) -> Self {
        Self {
            status: None,
            error: Some(reason.into()),
            cert_expires_at: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Down { reason: String },
    StillDown { reason: String, since: i64 },
    Recovered { since: i64 },
    CertExpiring { days: i64, expires_at: i64 },
}

/// Per-domain state machine. Pure: time comes in as `now`.
#[derive(Debug, Default)]
pub struct Tracker {
    fails: u32,
    down_since: Option<i64>,
    alerted_at: Option<i64>,
    cert_tier: Option<i64>,
}

impl Tracker {
    pub fn observe(&mut self, p: &Probe, now: i64) -> Vec<Event> {
        let mut events = Vec::new();
        match &p.error {
            None => {
                if let (Some(since), Some(_)) = (self.down_since, self.alerted_at) {
                    events.push(Event::Recovered { since });
                }
                self.fails = 0;
                self.down_since = None;
                self.alerted_at = None;
            }
            Some(reason) => {
                self.fails += 1;
                let since = *self.down_since.get_or_insert(now);
                match self.alerted_at {
                    None if self.fails >= FAIL_THRESHOLD => {
                        events.push(Event::Down {
                            reason: reason.clone(),
                        });
                        self.alerted_at = Some(now);
                    }
                    Some(at) if now - at >= REMIND_EVERY_SECS => {
                        events.push(Event::StillDown {
                            reason: reason.clone(),
                            since,
                        });
                        self.alerted_at = Some(now);
                    }
                    _ => {}
                }
            }
        }
        if let Some(expires_at) = p.cert_expires_at {
            let days = (expires_at - now).div_euclid(86_400);
            let tier = CERT_TIERS_DAYS.iter().copied().find(|t| days <= *t);
            match tier {
                Some(t) if self.cert_tier.map_or(true, |prev| t < prev) => {
                    events.push(Event::CertExpiring { days, expires_at });
                    self.cert_tier = Some(t);
                }
                Some(_) => {}
                // Renewed (or still far away): arm the warnings again.
                None => self.cert_tier = None,
            }
        }
        events
    }

    pub fn down_since(&self) -> Option<i64> {
        self.down_since
    }
}

/// Turns a failed probe into a short Vietnamese reason the user can act on.
pub fn describe_failure(status: Option<u16>, error_chain: Option<&str>, timeout: bool) -> String {
    if let Some(s) = status {
        return match s {
            502..=504 => format!(
                "HTTP {s}: Caddy không gọi được app phía sau (container đã dừng, đang khởi động lại hoặc sai port)"
            ),
            _ => format!("HTTP {s}: app trả về lỗi máy chủ"),
        };
    }
    if timeout {
        return format!("Quá {} giây không phản hồi", PROBE_TIMEOUT.as_secs());
    }
    let chain = error_chain.unwrap_or("").to_ascii_lowercase();
    if chain.contains("certificate") || chain.contains("expired") {
        "Chứng chỉ HTTPS không hợp lệ hoặc đã hết hạn".into()
    } else if chain.contains("alert") || chain.contains("handshake") || chain.contains("tls") {
        "Bắt tay TLS thất bại: Caddy chưa có chứng chỉ cho domain này (DNS chưa trỏ về VPS hoặc cổng 80 bị chặn)".into()
    } else if chain.contains("refused") || chain.contains("connect") {
        "Không kết nối được cổng 443 (Caddy không nghe cổng này)".into()
    } else {
        let short: String = error_chain
            .unwrap_or("không rõ")
            .chars()
            .take(160)
            .collect();
        format!("Lỗi kết nối: {short}")
    }
}

fn error_chain(e: &reqwest::Error) -> String {
    let mut parts = vec![e.to_string()];
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        parts.push(s.to_string());
        src = s.source();
    }
    parts.join(": ")
}

/// One HTTPS request to `https://<domain>/` through the local Caddy, certificate verified.
pub async fn probe(domain: &str) -> Probe {
    probe_via(domain, SocketAddr::from(([127, 0, 0, 1], 443))).await
}

async fn probe_via(domain: &str, addr: SocketAddr) -> Probe {
    let client = Client::builder()
        .timeout(PROBE_TIMEOUT)
        .redirect(Policy::none())
        .tls_info(true)
        .resolve(domain, addr)
        .user_agent(concat!("TinyPanel-SiteWatch/", env!("CARGO_PKG_VERSION")))
        .build();
    let client = match client {
        Ok(c) => c,
        Err(e) => return Probe::failed(format!("Không tạo được HTTP client: {e}")),
    };
    match client.get(format!("https://{domain}/")).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let cert_expires_at = resp
                .extensions()
                .get::<reqwest::tls::TlsInfo>()
                .and_then(|i| i.peer_certificate())
                .and_then(cert_not_after);
            Probe {
                status: Some(status),
                error: (status >= 500).then(|| describe_failure(Some(status), None, false)),
                cert_expires_at,
            }
        }
        Err(e) => Probe::failed(describe_failure(
            None,
            Some(&error_chain(&e)),
            e.is_timeout(),
        )),
    }
}

#[derive(Debug, Clone)]
struct Target {
    domain: String,
    /// What the domain serves: `container:port`, or `TinyPanel` for the panel domain.
    upstream: String,
    container: Option<String>,
    created_at: Option<i64>,
}

fn collect_targets(db: &Db) -> Result<Vec<Target>> {
    let mut out = Vec::new();
    if let Some(pd) = caddy::get_panel_domain(db)? {
        out.push(Target {
            domain: pd,
            upstream: "TinyPanel".into(),
            container: None,
            created_at: None,
        });
    }
    for d in db.list_domains()? {
        if out.iter().any(|t| t.domain == d.domain) {
            continue;
        }
        out.push(Target {
            upstream: format!("{}:{}", d.container_name, d.container_port),
            container: Some(d.container_name),
            domain: d.domain,
            created_at: Some(d.created_at),
        });
    }
    Ok(out)
}

fn message(t: &Target, ev: &Event, now: i64) -> (&'static str, String) {
    let url = format!("https://{}", t.domain);
    let logs_hint = t
        .container
        .as_deref()
        .map(|c| format!("\n• Xem log: tiny logs {c}"))
        .unwrap_or_default();
    match ev {
        Event::Down { reason } => (
            "site_down",
            format!(
                "🔴 Site {url} đang lỗi\n• Lý do: {reason}\n• Phục vụ bởi: {}\n• Lỗi {FAIL_THRESHOLD} lần kiểm tra liên tiếp (mỗi phút){logs_hint}",
                t.upstream
            ),
        ),
        Event::StillDown { reason, since } => (
            "site_down",
            format!(
                "🔴 Site {url} vẫn lỗi sau {}\n• Lý do: {reason}\n• Phục vụ bởi: {}{logs_hint}",
                human_duration_vi((now - since).max(0) as u64),
                t.upstream
            ),
        ),
        Event::Recovered { since } => (
            "site_recovered",
            format!(
                "🟢 Site {url} đã hoạt động lại (lỗi trong {}).",
                human_duration_vi((now - since).max(0) as u64)
            ),
        ),
        Event::CertExpiring { days, expires_at } => (
            "cert_expiring",
            format!(
                "⚠️ Chứng chỉ HTTPS của {url} còn {days} ngày (hết hạn {}).\nCaddy thường tự gia hạn trước 30 ngày. Hãy kiểm tra domain còn trỏ về IP VPS và cổng 80, 443 còn mở.",
                format_date_vi(*expires_at)
            ),
        ),
    }
}

fn caddy_message(ev: &Event, domains: &[String], now: i64) -> (&'static str, String) {
    let list = domains.join(", ");
    match ev {
        Event::Down { .. } | Event::StillDown { .. } => (
            "site_down",
            format!(
                "🔴 Caddy không chạy: mọi domain HTTPS đang không truy cập được ({list}).\n• Khởi động lại: systemctl start caddy && systemctl restart tiny-agent"
            ),
        ),
        Event::Recovered { since } => (
            "site_recovered",
            format!(
                "🟢 Caddy đã chạy lại (ngừng trong {}).",
                human_duration_vi((now - since).max(0) as u64)
            ),
        ),
        Event::CertExpiring { .. } => ("site_down", String::new()),
    }
}

pub fn load_health(db: &Db) -> HashMap<String, SiteHealth> {
    db.get_setting(SITE_HEALTH_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_health(db: &Db, health: &HashMap<String, SiteHealth>) {
    match serde_json::to_string(health) {
        Ok(raw) => {
            if let Err(e) = db.set_setting(SITE_HEALTH_KEY, &raw) {
                tracing::warn!(error = %e, "failed to persist site health");
            }
        }
        Err(e) => tracing::warn!(error = %e, "failed to serialize site health"),
    }
}

async fn send(db: &Db, kind: &str, target: &str, msg: &str) {
    if msg.is_empty() {
        return;
    }
    let cfg = alerts::load_config(db).unwrap_or_default();
    if let Err(e) = alerts::dispatch(db, &cfg, kind, target, msg).await {
        tracing::warn!(error = %e, kind, target, "failed to send site alert");
    }
}

pub fn spawn(db: Db, cli_mode: String) {
    tokio::spawn(watch_loop(db, cli_mode));
}

async fn watch_loop(db: Db, cli_mode: String) {
    let mut trackers: HashMap<String, Tracker> = HashMap::new();
    let mut caddy_tracker = Tracker::default();
    let mut tick = tokio::time::interval(INTERVAL);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        if commands::effective_mode(&db, &cli_mode) != "standalone" {
            continue;
        }
        let targets = match collect_targets(&db) {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!(error = %e, "site watch: cannot read domains");
                continue;
            }
        };
        let now = now_unix();
        let mut health = HashMap::new();
        if targets.is_empty() {
            trackers.clear();
            save_health(&db, &health);
            continue;
        }

        // Caddy down takes every domain with it: one alert, not one per domain.
        if !caddy::is_running(caddy::DEFAULT_ADMIN_URL).await {
            let p = Probe::failed("Caddy không chạy (127.0.0.1:2019 không phản hồi)");
            let names: Vec<String> = targets.iter().map(|t| t.domain.clone()).collect();
            for ev in caddy_tracker.observe(&p, now) {
                let (kind, msg) = caddy_message(&ev, &names, now);
                send(&db, kind, CADDY_TARGET, &msg).await;
            }
            for t in &targets {
                health.insert(
                    t.domain.clone(),
                    SiteHealth {
                        ok: false,
                        status: None,
                        error: p.error.clone(),
                        cert_expires_at: None,
                        checked_at: now,
                        down_since: caddy_tracker.down_since(),
                    },
                );
            }
            save_health(&db, &health);
            continue;
        }
        let up = Probe {
            status: None,
            error: None,
            cert_expires_at: None,
        };
        for ev in caddy_tracker.observe(&up, now) {
            let (kind, msg) = caddy_message(&ev, &[], now);
            send(&db, kind, CADDY_TARGET, &msg).await;
        }

        for t in &targets {
            if t.created_at
                .is_some_and(|c| now - c < NEW_DOMAIN_GRACE_SECS)
            {
                continue;
            }
            let p = probe(&t.domain).await;
            let tracker = trackers.entry(t.domain.clone()).or_default();
            for ev in tracker.observe(&p, now) {
                let (kind, msg) = message(t, &ev, now);
                send(&db, kind, &t.domain, &msg).await;
            }
            health.insert(
                t.domain.clone(),
                SiteHealth {
                    ok: p.ok(),
                    status: p.status,
                    error: p.error,
                    cert_expires_at: p.cert_expires_at,
                    checked_at: now,
                    down_since: tracker.down_since(),
                },
            );
        }
        trackers.retain(|d, _| targets.iter().any(|t| &t.domain == d));
        save_health(&db, &health);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;

    fn ok(cert: Option<i64>) -> Probe {
        Probe {
            status: Some(200),
            error: None,
            cert_expires_at: cert,
        }
    }

    #[test]
    fn down_after_two_failures_then_recovers() {
        let mut t = Tracker::default();
        let fail = Probe::failed("HTTP 502");
        assert!(t.observe(&ok(None), 0).is_empty());
        assert!(t.observe(&fail, 60).is_empty(), "one blip is not an outage");
        assert_eq!(
            t.observe(&fail, 120),
            vec![Event::Down {
                reason: "HTTP 502".into()
            }]
        );
        assert_eq!(t.down_since(), Some(60));
        assert!(t.observe(&fail, 180).is_empty(), "no repeat every minute");
        assert_eq!(
            t.observe(&fail, 120 + REMIND_EVERY_SECS),
            vec![Event::StillDown {
                reason: "HTTP 502".into(),
                since: 60
            }]
        );
        assert_eq!(
            t.observe(&ok(None), 200 + REMIND_EVERY_SECS),
            vec![Event::Recovered { since: 60 }]
        );
        assert_eq!(t.down_since(), None);
    }

    #[test]
    fn single_blip_recovers_silently() {
        let mut t = Tracker::default();
        assert!(t.observe(&Probe::failed("timeout"), 0).is_empty());
        assert!(t.observe(&ok(None), 60).is_empty());
        assert!(t.observe(&Probe::failed("timeout"), 120).is_empty());
    }

    #[test]
    fn cert_warns_once_per_tier_and_rearms_after_renewal() {
        let mut t = Tracker::default();
        let now = 1_000 * DAY;
        assert!(t.observe(&ok(Some(now + 60 * DAY)), now).is_empty());
        assert_eq!(
            t.observe(&ok(Some(now + 14 * DAY)), now),
            vec![Event::CertExpiring {
                days: 14,
                expires_at: now + 14 * DAY
            }]
        );
        assert!(t.observe(&ok(Some(now + 10 * DAY)), now).is_empty());
        assert_eq!(
            t.observe(&ok(Some(now + 2 * DAY + 5)), now),
            vec![Event::CertExpiring {
                days: 2,
                expires_at: now + 2 * DAY + 5
            }]
        );
        assert!(t.observe(&ok(Some(now + DAY)), now).is_empty());
        // Renewed to 90 days, then nearing expiry again warns again.
        assert!(t.observe(&ok(Some(now + 90 * DAY)), now).is_empty());
        assert_eq!(
            t.observe(&ok(Some(now + 13 * DAY)), now).len(),
            1,
            "warnings re-armed after renewal"
        );
    }

    #[test]
    fn failure_reasons_are_actionable() {
        assert!(describe_failure(Some(502), None, false).contains("container"));
        assert!(describe_failure(Some(500), None, false).starts_with("HTTP 500"));
        assert!(describe_failure(None, Some("error sending request"), true).contains("10 giây"));
        assert!(
            describe_failure(None, Some("invalid peer certificate: Expired"), false)
                .contains("hết hạn")
        );
        assert!(
            describe_failure(None, Some("received fatal alert: InternalError"), false)
                .contains("chưa có chứng chỉ")
        );
        assert!(
            describe_failure(None, Some("tcp connect error: Connection refused"), false)
                .contains("cổng 443")
        );
        assert!(describe_failure(None, Some("weird"), false).starts_with("Lỗi kết nối"));
    }

    #[test]
    fn messages_name_the_app_and_next_step() {
        let t = Target {
            domain: "shop.vn".into(),
            upstream: "shop-web:3000".into(),
            container: Some("shop-web".into()),
            created_at: Some(0),
        };
        let (kind, msg) = message(
            &t,
            &Event::Down {
                reason: "HTTP 502: x".into(),
            },
            0,
        );
        assert_eq!(kind, "site_down");
        assert!(msg.contains("https://shop.vn") && msg.contains("shop-web:3000"));
        assert!(msg.contains("tiny logs shop-web"));
        let (kind, msg) = message(&t, &Event::Recovered { since: 0 }, 300);
        assert_eq!(kind, "site_recovered");
        assert!(msg.contains("5 phút"));
        let (_, msg) = message(
            &t,
            &Event::CertExpiring {
                days: 3,
                expires_at: 19_782 * DAY,
            },
            0,
        );
        assert!(msg.contains("còn 3 ngày") && msg.contains("29/02/2024"));
    }

    /// Real network: `cargo test -p tiny-agent sitewatch -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn probe_real_sites() {
        let ip = tokio::net::lookup_host(("letsencrypt.org", 443))
            .await
            .unwrap()
            .find(|a| a.is_ipv4())
            .unwrap();
        let p = probe_via("letsencrypt.org", ip).await;
        println!("ok: {p:?}");
        assert!(p.ok(), "{p:?}");
        assert!(p.cert_expires_at.unwrap() > now_unix());

        // Wrong certificate for the name.
        let p = probe_via("example.com", ip).await;
        println!("wrong name: {p:?}");
        assert!(p.error.unwrap().contains("Chứng chỉ"));

        // Nothing listening.
        let p = probe_via("letsencrypt.org", SocketAddr::from(([127, 0, 0, 1], 443))).await;
        println!("refused: {p:?}");
        assert!(p.error.unwrap().contains("cổng 443"));

        // Expired certificate.
        let ip = tokio::net::lookup_host(("expired.badssl.com", 443))
            .await
            .unwrap()
            .find(|a| a.is_ipv4())
            .unwrap();
        let p = probe_via("expired.badssl.com", ip).await;
        println!("expired: {p:?}");
        assert!(p.error.unwrap().contains("hết hạn"));
    }

    #[test]
    fn health_roundtrips_through_settings() {
        let db = Db::open_in_memory().unwrap();
        assert!(load_health(&db).is_empty());
        let mut h = HashMap::new();
        h.insert(
            "a.vn".to_string(),
            SiteHealth {
                ok: false,
                status: Some(502),
                error: Some("HTTP 502".into()),
                cert_expires_at: Some(5),
                checked_at: 9,
                down_since: Some(1),
            },
        );
        save_health(&db, &h);
        assert_eq!(load_health(&db), h);
    }
}
