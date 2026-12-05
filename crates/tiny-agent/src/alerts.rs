//! Alerts & Watchers (F7): Telegram bot + Webhook notifications,
//! Docker crash/OOM/restart-loop watcher (auto-runs AI Doctor), and RAM/Disk watchdogs.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tiny_core::diagnose::exit_code_hint;
use tiny_core::format::{human_bytes, percent};
use tiny_core::redact::redact_text;

use crate::ai;
use crate::docker::DockerService;
use crate::learn::IncidentTracker;
use crate::metrics::MetricsStore;
use crate::store::Db;

pub const ALERTS_SETTING_KEY: &str = "alerts_config";
const COOLDOWN: Duration = Duration::from_secs(10 * 60);
const RESTART_WINDOW: Duration = Duration::from_secs(5 * 60);
const RESTART_THRESHOLD: usize = 3;
const RAM_SUSTAIN: Duration = Duration::from_secs(5 * 60);
const RESOURCE_CHECK_INTERVAL: Duration = Duration::from_secs(30);
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);

fn default_ram() -> u8 {
    90
}
fn default_disk() -> u8 {
    80
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertsConfig {
    #[serde(default)]
    pub telegram_enabled: bool,
    #[serde(default)]
    pub bot_token: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
    #[serde(default)]
    pub webhook_url: Option<String>,
    #[serde(default = "default_ram")]
    pub ram_threshold: u8,
    #[serde(default = "default_disk")]
    pub disk_threshold: u8,
    #[serde(default = "default_true")]
    pub ai_on_crash: bool,
}

impl Default for AlertsConfig {
    fn default() -> Self {
        Self {
            telegram_enabled: false,
            bot_token: None,
            chat_id: None,
            webhook_url: None,
            ram_threshold: default_ram(),
            disk_threshold: default_disk(),
            ai_on_crash: true,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AlertsConfigView {
    pub telegram_enabled: bool,
    pub has_bot_token: bool,
    pub bot_token_preview: Option<String>,
    pub chat_id: Option<String>,
    pub has_webhook: bool,
    pub webhook_preview: Option<String>,
    pub ram_threshold: u8,
    pub disk_threshold: u8,
    pub ai_on_crash: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AlertsConfigUpdate {
    pub telegram_enabled: bool,
    #[serde(default)]
    pub bot_token: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
    #[serde(default)]
    pub webhook_url: Option<String>,
    #[serde(default)]
    pub clear_webhook: bool,
    #[serde(default = "default_ram")]
    pub ram_threshold: u8,
    #[serde(default = "default_disk")]
    pub disk_threshold: u8,
    #[serde(default = "default_true")]
    pub ai_on_crash: bool,
}

pub fn load_config(db: &Db) -> Result<AlertsConfig> {
    match db.get_setting(ALERTS_SETTING_KEY)? {
        Some(raw) => Ok(serde_json::from_str(&raw)?),
        None => Ok(AlertsConfig::default()),
    }
}

pub fn config_view(cfg: &AlertsConfig) -> AlertsConfigView {
    let tok = cfg.bot_token.as_deref().filter(|s| !s.is_empty());
    let wh = cfg.webhook_url.as_deref().filter(|s| !s.is_empty());
    AlertsConfigView {
        telegram_enabled: cfg.telegram_enabled,
        has_bot_token: tok.is_some(),
        bot_token_preview: tok.map(ai::mask_key),
        chat_id: cfg.chat_id.clone(),
        has_webhook: wh.is_some(),
        webhook_preview: wh.map(mask_url),
        ram_threshold: cfg.ram_threshold,
        disk_threshold: cfg.disk_threshold,
        ai_on_crash: cfg.ai_on_crash,
    }
}

fn mask_url(url: &str) -> String {
    let tail: String = url
        .chars()
        .rev()
        .take(6)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if let Some((scheme, rest)) = url.split_once("://") {
        let host = rest.split('/').next().unwrap_or("");
        format!("{scheme}://{host}/...{tail}")
    } else {
        format!("...{tail}")
    }
}

pub fn save_config(db: &Db, upd: AlertsConfigUpdate) -> Result<AlertsConfigView> {
    let existing = load_config(db)?;
    let bot_token = match upd.bot_token.map(|s| s.trim().to_string()) {
        Some(s) if !s.is_empty() => Some(s),
        _ => existing.bot_token,
    };
    let chat_id = upd
        .chat_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let webhook_url = if upd.clear_webhook {
        None
    } else {
        match upd.webhook_url.map(|s| s.trim().to_string()) {
            Some(s) if !s.is_empty() => {
                if !s.starts_with("https://") && !s.starts_with("http://") {
                    bail!("Webhook URL phải bắt đầu bằng http:// hoặc https://");
                }
                Some(s)
            }
            _ => existing.webhook_url,
        }
    };
    if upd.telegram_enabled && (bot_token.is_none() || chat_id.is_none()) {
        bail!("Vui lòng nhập đầy đủ Bot Token và Chat ID để bật Telegram");
    }

    let cfg = AlertsConfig {
        telegram_enabled: upd.telegram_enabled,
        bot_token,
        chat_id,
        webhook_url,
        ram_threshold: upd.ram_threshold.min(99),
        disk_threshold: upd.disk_threshold.min(99),
        ai_on_crash: upd.ai_on_crash,
    };
    db.set_setting(ALERTS_SETTING_KEY, &serde_json::to_string(&cfg)?)?;
    Ok(config_view(&cfg))
}

/// Deduplicates alerts by key within [`COOLDOWN`].
#[derive(Default)]
pub struct Cooldown {
    last: HashMap<String, Instant>,
}

impl Cooldown {
    pub fn allow_at(&mut self, key: &str, now: Instant) -> bool {
        if let Some(prev) = self.last.get(key) {
            if now.duration_since(*prev) < COOLDOWN {
                return false;
            }
        }
        if self.last.len() > 500 {
            self.last.retain(|_, t| now.duration_since(*t) < COOLDOWN);
        }
        self.last.insert(key.to_string(), now);
        true
    }
}

/// Counts container starts/restarts inside [`RESTART_WINDOW`].
#[derive(Default)]
pub struct RestartTracker {
    hits: HashMap<String, VecDeque<Instant>>,
}

impl RestartTracker {
    pub fn record_at(&mut self, name: &str, now: Instant) -> usize {
        let q = self.hits.entry(name.to_string()).or_default();
        while q
            .front()
            .is_some_and(|t| now.duration_since(*t) > RESTART_WINDOW)
        {
            q.pop_front();
        }
        q.push_back(now);
        q.len()
    }
}

#[derive(Default)]
pub struct RamHighTracker {
    since: Option<Instant>,
}

impl RamHighTracker {
    /// Returns true once RAM has stayed >= threshold for [`RAM_SUSTAIN`].
    pub fn check_at(&mut self, percent: f32, threshold: u8, now: Instant) -> bool {
        if threshold == 0 || percent < threshold as f32 {
            self.since = None;
            return false;
        }
        match self.since {
            None => {
                self.since = Some(now);
                false
            }
            Some(t) => now.duration_since(t) >= RAM_SUSTAIN,
        }
    }
}

fn http_client() -> Result<Client> {
    Client::builder()
        .timeout(HTTP_TIMEOUT)
        .user_agent(concat!("TinyPanel/", env!("CARGO_PKG_VERSION")))
        .build()
        .context("không tạo được HTTP client")
}

pub async fn send_telegram(token: &str, chat_id: &str, text: &str) -> Result<()> {
    let client = http_client()?;
    let url = format!("https://api.telegram.org/bot{token}/sendMessage");
    // Telegram limit is 4096 chars.
    let truncated: String = text.chars().take(3900).collect();
    let resp = client
        .post(&url)
        .json(&json!({
            "chat_id": chat_id,
            "text": truncated,
            "disable_web_page_preview": true,
        }))
        .send()
        .await
        .context("không kết nối được Telegram API")?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        let desc = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| v["description"].as_str().map(|s| s.to_string()))
            .unwrap_or(body);
        bail!("Telegram báo lỗi ({status}): {desc}");
    }
    Ok(())
}

pub async fn send_webhook(url: &str, kind: &str, target: &str, text: &str) -> Result<()> {
    let client = http_client()?;
    let resp = client
        .post(url)
        .json(&json!({
            "app": "TinyPanel",
            "kind": kind,
            "target": target,
            "content": text,
            "text": text,
        }))
        .send()
        .await
        .context("không gửi được Webhook")?;
    let status = resp.status();
    if !status.is_success() {
        bail!("Webhook trả về {status}");
    }
    Ok(())
}

/// Redacts, delivers to enabled channels, and logs to SQLite `alerts`.
pub async fn dispatch(
    db: &Db,
    cfg: &AlertsConfig,
    kind: &str,
    target: &str,
    raw_text: &str,
) -> Result<bool> {
    let text = redact_text(raw_text);
    let mut any_sent = false;
    let mut errs: Vec<String> = Vec::new();

    if cfg.telegram_enabled {
        if let (Some(tok), Some(cid)) = (cfg.bot_token.as_deref(), cfg.chat_id.as_deref()) {
            match send_telegram(tok, cid, &text).await {
                Ok(()) => any_sent = true,
                Err(e) => errs.push(e.to_string()),
            }
        }
    }
    if let Some(url) = cfg.webhook_url.as_deref().filter(|s| !s.is_empty()) {
        match send_webhook(url, kind, target, &text).await {
            Ok(()) => any_sent = true,
            Err(e) => errs.push(e.to_string()),
        }
    }

    if let Err(e) = db.save_alert(kind, target, &text, any_sent) {
        tracing::error!(error = %e, "không lưu được alert vào SQLite");
    }

    if !errs.is_empty() && !any_sent {
        return Err(anyhow!(errs.join("; ")));
    }
    for e in errs {
        tracing::warn!(error = %e, kind, target, "gửi cảnh báo lỗi một phần");
    }
    Ok(any_sent)
}

pub async fn send_test(db: &Db) -> Result<()> {
    let cfg = load_config(db)?;
    let has_tg = cfg.telegram_enabled && cfg.bot_token.is_some() && cfg.chat_id.is_some();
    let has_wh = cfg.webhook_url.as_deref().is_some_and(|s| !s.is_empty());
    if !has_tg && !has_wh {
        bail!("Chưa bật Telegram hoặc Webhook để gửi thử");
    }
    let host = sysinfo::System::host_name().unwrap_or_else(|| "vps".into());
    let msg = format!("✅ TinyPanel ({host}): thử kết nối cảnh báo thành công!");
    let sent = dispatch(db, &cfg, "test", &host, &msg).await?;
    if !sent {
        bail!("Không gửi được tin nhắn thử");
    }
    Ok(())
}

pub fn spawn_watchers(
    db: Db,
    docker: DockerService,
    metrics: Arc<MetricsStore>,
    learner: IncidentTracker,
) {
    let db_ev = db.clone();
    let docker_ev = docker.clone();
    tokio::spawn(async move {
        docker_events_loop(db_ev, docker_ev, learner).await;
    });

    tokio::spawn(async move {
        resource_watchdog_loop(db, metrics).await;
    });
}

async fn docker_events_loop(db: Db, docker: DockerService, learner: IncidentTracker) {
    let mut cooldown = Cooldown::default();
    let mut restarts = RestartTracker::default();

    loop {
        let Ok(stream) = docker.events_stream() else {
            tokio::time::sleep(Duration::from_secs(15)).await;
            continue;
        };
        let mut stream = Box::pin(stream);
        while let Some(item) = stream.next().await {
            let Ok(ev) = item else { break };
            let action = ev.action.as_deref().unwrap_or("");
            let Some(actor) = ev.actor else { continue };
            let id = actor.id.unwrap_or_default();
            let attrs = actor.attributes.unwrap_or_default();
            let name = attrs
                .get("name")
                .cloned()
                .unwrap_or_else(|| id.chars().take(12).collect());

            match action {
                "start" => {
                    let count = restarts.record_at(&name, Instant::now());
                    if count >= RESTART_THRESHOLD
                        && cooldown.allow_at(&format!("loop:{name}"), Instant::now())
                    {
                        let cfg = load_config(&db).unwrap_or_default();
                        let msg = format!(
                            "⚠️ Container `{name}` đang restart liên tục ({count} lần trong 5 phút)!"
                        );
                        let _ = dispatch(&db, &cfg, "restart_loop", &name, &msg).await;
                    }
                }
                "oom" => {
                    if cooldown.allow_at(&format!("oom:{name}"), Instant::now()) {
                        handle_container_crash(&db, &docker, &learner, &id, &name, Some(137), true)
                            .await;
                    }
                }
                "die" => {
                    let exit_code: Option<i64> = attrs.get("exitCode").and_then(|s| s.parse().ok());
                    // Ignore clean stop (exit 0) unless already handled by restart loop.
                    if exit_code == Some(0) {
                        continue;
                    }
                    if cooldown.allow_at(&format!("die:{name}"), Instant::now()) {
                        handle_container_crash(
                            &db, &docker, &learner, &id, &name, exit_code, false,
                        )
                        .await;
                    }
                }
                _ => {}
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

async fn handle_container_crash(
    db: &Db,
    docker: &DockerService,
    learner: &IncidentTracker,
    id: &str,
    name: &str,
    exit_code: Option<i64>,
    oom: bool,
) {
    let cfg = load_config(db).unwrap_or_default();
    let code_str = exit_code.map_or_else(|| "?".into(), |c| c.to_string());
    let hint = exit_code.and_then(exit_code_hint).unwrap_or("");

    let mut msg = if oom || exit_code == Some(137) {
        format!("🚨 Container `{name}` bị KILL vì hết RAM (OOM / exit {code_str})!")
    } else {
        format!("🚨 Container `{name}` vừa dừng đột ngột (exit {code_str})!")
    };
    if !hint.is_empty() {
        msg.push_str(&format!("\n• {hint}"));
    }

    if let Ok(ctx) = docker.diagnostic_context(id).await {
        learner.record_incident_from_ctx(&ctx);

        if cfg.ai_on_crash {
            let query = format!(
                "{} {} {}",
                ctx.image,
                ctx.exit_code.unwrap_or_default(),
                ctx.log.tail.join(" ")
            );
            let learned_hits: Vec<tiny_core::kb::LearnedHit> = db
                .search_kb_learned(&query, Some(&ctx.image), 2)
                .unwrap_or_default()
                .into_iter()
                .map(|r| tiny_core::kb::LearnedHit {
                    title: r.title,
                    symptom: r.symptom,
                    solution: r.solution,
                    verified_count: r.verified_count,
                })
                .collect();

            let usable_ai = ai::load_config(db).ok().flatten().filter(|c| {
                !c.provider.needs_key() || c.api_key.as_deref().is_some_and(|k| !k.is_empty())
            });

            if let Some(ai_cfg) = usable_ai {
                let rag =
                    tiny_core::kb::micro_rag_block(&query, Some(&ctx.image), &learned_hits, "vi");
                if let Ok(Ok(reply)) = tokio::time::timeout(
                    Duration::from_secs(25),
                    ai::diagnose_with_rag(&ai_cfg, &ctx, &rag, "vi"),
                )
                .await
                {
                    let _ = db.save_diagnosis(
                        id,
                        &ctx.container,
                        ai_cfg.provider.as_str(),
                        &ai_cfg.model,
                        ctx.exit_code,
                        ctx.oom_killed,
                        &reply,
                    );
                    msg.push_str(&format!("\n\n🩺 Bác sĩ AI:\n{reply}"));
                }
            } else {
                let local_diag = tiny_core::kb::format_local_diagnosis(&ctx, "vi", &learned_hits);
                let _ = db.save_diagnosis(
                    id,
                    &ctx.container,
                    "local-kb",
                    "offline-v1",
                    ctx.exit_code,
                    ctx.oom_killed,
                    &local_diag,
                );
                msg.push_str(&format!(
                    "\n\n📖 Chẩn đoán nhanh (Offline KB):\n{local_diag}"
                ));
            }
        }
    }

    if let Err(e) = dispatch(db, &cfg, "container_crash", name, &msg).await {
        tracing::warn!(error = %e, container = %name, "gửi cảnh báo crash thất bại");
    }
}

async fn resource_watchdog_loop(db: Db, metrics: Arc<MetricsStore>) {
    let mut cooldown = Cooldown::default();
    let mut ram_tracker = RamHighTracker::default();
    let mut tick = tokio::time::interval(RESOURCE_CHECK_INTERVAL);

    loop {
        tick.tick().await;
        let Some(snap) = metrics.latest() else {
            continue;
        };
        let Ok(cfg) = load_config(&db) else { continue };
        let now = Instant::now();

        let mem_pct = percent(snap.mem_used, snap.mem_total);
        if ram_tracker.check_at(mem_pct, cfg.ram_threshold, now)
            && cooldown.allow_at("ram_high", now)
        {
            let msg = format!(
                "⚠️ RAM VPS đang cao: {:.0}% ({} / {}) liên tục > 5 phút.",
                mem_pct,
                human_bytes(snap.mem_used),
                human_bytes(snap.mem_total),
            );
            let _ = dispatch(&db, &cfg, "ram_high", "vps", &msg).await;
        }

        if cfg.disk_threshold > 0 {
            for d in &snap.disks {
                let tier = if d.used_percent >= 95.0 {
                    95
                } else if d.used_percent >= 90.0 {
                    90
                } else if d.used_percent >= cfg.disk_threshold as f32 {
                    cfg.disk_threshold
                } else {
                    continue;
                };
                let key = format!("disk:{}:{tier}", d.mount);
                if cooldown.allow_at(&key, now) {
                    let msg = format!(
                        "⚠️ Ổ đĩa `{}` đã đầy {:.0}% (còn trống {}).",
                        d.mount,
                        d.used_percent,
                        human_bytes(d.available),
                    );
                    let _ = dispatch(&db, &cfg, "disk_high", &d.mount, &msg).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cooldown_blocks_duplicates_until_expiry() {
        let mut cd = Cooldown::default();
        let t0 = Instant::now();
        assert!(cd.allow_at("die:api", t0));
        assert!(!cd.allow_at("die:api", t0 + Duration::from_secs(60)));
        assert!(cd.allow_at("die:db", t0 + Duration::from_secs(60)));
        assert!(cd.allow_at("die:api", t0 + COOLDOWN + Duration::from_secs(1)));
    }

    #[test]
    fn restart_loop_detects_3_in_5_min() {
        let mut rt = RestartTracker::default();
        let t0 = Instant::now();
        assert_eq!(rt.record_at("web", t0), 1);
        assert_eq!(rt.record_at("web", t0 + Duration::from_secs(30)), 2);
        assert_eq!(rt.record_at("web", t0 + Duration::from_secs(60)), 3);
        // Old entries expire.
        assert_eq!(
            rt.record_at("web", t0 + RESTART_WINDOW + Duration::from_secs(120)),
            1
        );
    }

    #[test]
    fn ram_requires_sustained_high() {
        let mut t = RamHighTracker::default();
        let t0 = Instant::now();
        assert!(!t.check_at(92.0, 90, t0));
        assert!(!t.check_at(93.0, 90, t0 + Duration::from_secs(120)));
        assert!(t.check_at(91.0, 90, t0 + RAM_SUSTAIN));
        // Drops below -> resets.
        assert!(!t.check_at(70.0, 90, t0 + RAM_SUSTAIN + Duration::from_secs(5)));
        assert!(!t.check_at(95.0, 90, t0 + RAM_SUSTAIN + Duration::from_secs(10)));
    }

    #[test]
    fn config_masks_bot_token_and_webhook() {
        let db = Db::open_in_memory().unwrap();
        let v = save_config(
            &db,
            AlertsConfigUpdate {
                telegram_enabled: true,
                bot_token: Some("123456789:ABCdefGHIjklMNOpqrsTUVwxyz".into()),
                chat_id: Some("998877".into()),
                webhook_url: Some("https://discord.com/api/webhooks/111/secretToken123".into()),
                clear_webhook: false,
                ram_threshold: 90,
                disk_threshold: 85,
                ai_on_crash: true,
            },
        )
        .unwrap();
        assert!(v.has_bot_token);
        assert_eq!(v.bot_token_preview.as_deref(), Some("1234...wxyz"));
        assert!(v.has_webhook);
        assert!(v
            .webhook_preview
            .as_deref()
            .unwrap()
            .starts_with("https://discord.com/..."));
    }
}
