//! Self-learning incident-to-resolution tracker (Tier 2 Knowledge Memory).
//!
//! Tracks recent failing/diagnosed containers on RAM (bounded to 64 entries)
//! and verifies whether a corrective action (RAM increase, config tweak,
//! image update, rollback, or disk cleanup) kept the container healthy after
//! settling (~45s). Verified resolutions are redacted and persisted to SQLite.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use tiny_core::diagnose::DiagnosticContext;
use tiny_core::kb::incident_fingerprint;
use tiny_core::redact::redact_text;

use crate::docker::DockerService;
use crate::store::{Db, LearnedKbInput, LearnedKbRecord};

const MAX_OPEN_INCIDENTS: usize = 64;
const INCIDENT_TTL: Duration = Duration::from_secs(30 * 60);
const VERIFY_DELAY: Duration = Duration::from_secs(45);

#[derive(Debug, Clone)]
pub struct OpenIncident {
    pub container: String,
    pub stack: Option<String>,
    pub image: String,
    pub fingerprint: String,
    pub title: String,
    pub symptom: String,
    pub is_disk_issue: bool,
    pub seen_at: Instant,
}

#[derive(Clone, Default)]
pub struct IncidentTracker {
    open: Arc<Mutex<HashMap<String, OpenIncident>>>,
}

/// Extracts compose project prefix when container names look like `stack-service-1`.
pub fn infer_stack_name(container_name: &str) -> Option<String> {
    let trimmed = container_name.trim().trim_start_matches('/');
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() >= 3
        && parts
            .last()
            .is_some_and(|p| p.chars().all(|c| c.is_ascii_digit()))
    {
        let candidate = parts[..parts.len() - 2].join("-");
        if !candidate.is_empty() {
            return Some(candidate);
        }
    }
    None
}

impl IncidentTracker {
    /// Records an unhealthy container / crash so subsequent fixes can be verified.
    pub fn record_incident_from_ctx(&self, ctx: &DiagnosticContext) {
        let mut combined_tail = ctx.log.head.clone();
        combined_tail.extend(ctx.log.tail.clone());
        let fingerprint =
            incident_fingerprint(&ctx.image, ctx.exit_code, ctx.oom_killed, &combined_tail);
        let rules = tiny_core::kb::match_diagnostic(ctx);
        let is_disk_issue = rules.iter().any(|r| r.suggest_clean);

        let title = if let Some(top) = rules.first() {
            format!("{} — {}", top.title_vi, ctx.container)
        } else if ctx.oom_killed || ctx.exit_code == Some(137) {
            format!("Hết RAM (exit 137) — {}", ctx.container)
        } else {
            format!(
                "Lỗi {} ({})",
                ctx.container,
                ctx.exit_code
                    .map_or_else(|| "crash".into(), |c| format!("exit {c}"))
            )
        };

        let last_err = ctx
            .log
            .tail
            .iter()
            .rev()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.trim())
            .unwrap_or("");
        let symptom = redact_text(&format!(
            "image={} exit={:?} oom={} {}",
            ctx.image, ctx.exit_code, ctx.oom_killed, last_err
        ));

        let key = ctx
            .container
            .trim()
            .trim_start_matches('/')
            .to_ascii_lowercase();
        if key.is_empty() {
            return;
        }
        let stack = infer_stack_name(&key);
        let now = Instant::now();

        let mut map = self.open.lock().unwrap_or_else(|p| p.into_inner());
        map.retain(|_, v| now.duration_since(v.seen_at) < INCIDENT_TTL);
        if map.len() >= MAX_OPEN_INCIDENTS && !map.contains_key(&key) {
            if let Some(oldest_key) = map
                .iter()
                .min_by_key(|(_, v)| v.seen_at)
                .map(|(k, _)| k.clone())
            {
                map.remove(&oldest_key);
            }
        }
        map.insert(
            key,
            OpenIncident {
                container: ctx.container.clone(),
                stack,
                image: ctx.image.clone(),
                fingerprint,
                title: redact_text(&title),
                symptom,
                is_disk_issue,
                seen_at: now,
            },
        );
    }

    /// Finds matching non-expired open incidents for a fixed stack/container (`"*"` matches disk issues).
    pub fn matching_incidents(&self, target: &str) -> Vec<OpenIncident> {
        let now = Instant::now();
        let needle = target.trim().trim_start_matches('/').to_ascii_lowercase();
        let mut map = self.open.lock().unwrap_or_else(|p| p.into_inner());
        map.retain(|_, v| now.duration_since(v.seen_at) < INCIDENT_TTL);
        map.values()
            .filter(|inc| {
                if needle == "*" {
                    return inc.is_disk_issue;
                }
                let c = inc.container.trim_start_matches('/').to_ascii_lowercase();
                c == needle
                    || c.starts_with(&format!("{needle}-"))
                    || c.starts_with(&format!("{needle}_"))
                    || inc.stack.as_deref() == Some(needle.as_str())
            })
            .cloned()
            .collect()
    }

    pub fn clear_matching(&self, target: &str) {
        let needle = target.trim().trim_start_matches('/').to_ascii_lowercase();
        let mut map = self.open.lock().unwrap_or_else(|p| p.into_inner());
        map.retain(|_, inc| {
            if needle == "*" {
                return !inc.is_disk_issue;
            }
            let c = inc.container.trim_start_matches('/').to_ascii_lowercase();
            !(c == needle
                || c.starts_with(&format!("{needle}-"))
                || c.starts_with(&format!("{needle}_"))
                || inc.stack.as_deref() == Some(needle.as_str()))
        });
    }

    /// Schedules a lightweight background health check (~45s) if there is an open incident for `target`.
    pub fn spawn_verify_resolution(
        &self,
        db: Db,
        docker: DockerService,
        target: impl Into<String>,
        fix_summary: impl Into<String>,
    ) {
        let target = target.into();
        let fix_summary = redact_text(&fix_summary.into());
        let matches = self.matching_incidents(&target);
        if matches.is_empty() || fix_summary.trim().is_empty() {
            return;
        }
        let tracker = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(VERIFY_DELAY).await;
            let Ok(containers) = docker.list(false).await else {
                return;
            };
            let needle = target.trim().trim_start_matches('/').to_ascii_lowercase();
            for inc in &matches {
                let target_match = |c_name: &str, proj: Option<&str>| -> bool {
                    if needle == "*" {
                        return c_name.eq_ignore_ascii_case(&inc.container);
                    }
                    let low = c_name.trim_start_matches('/').to_ascii_lowercase();
                    low == needle
                        || low.starts_with(&format!("{needle}-"))
                        || low.starts_with(&format!("{needle}_"))
                        || proj.is_some_and(|p| p.eq_ignore_ascii_case(&needle))
                };
                let matching: Vec<_> = containers
                    .iter()
                    .filter(|c| target_match(&c.name, c.compose_project.as_deref()))
                    .collect();
                if !matching.is_empty() && matching.iter().all(|c| c.is_running()) {
                    let _ = confirm_resolution(&db, inc, &fix_summary);
                }
            }
            tracker.clear_matching(&target);
        });
    }
}

pub fn confirm_resolution(
    db: &Db,
    incident: &OpenIncident,
    fix_summary: &str,
) -> Result<LearnedKbRecord> {
    let app_hint = tiny_core::kb::find_playbook(&incident.image)
        .or_else(|| tiny_core::kb::find_playbook(&incident.container))
        .map(|p| p.id.to_string())
        .or_else(|| incident.stack.clone())
        .unwrap_or_default();

    db.upsert_kb_learned(&LearnedKbInput {
        fingerprint: incident.fingerprint.clone(),
        app_hint,
        title: incident.title.clone(),
        symptom: incident.symptom.clone(),
        solution: fix_summary.to_string(),
        source: "auto_fix".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_captures_matches_and_persists_redacted_resolution() {
        let tracker = IncidentTracker::default();
        let ctx = DiagnosticContext::builder("wordpress-wordpress-1", "wordpress:php8.3-apache")
            .exit_code(137)
            .oom_killed(true)
            .log("Out of memory: Killed process password=TopSecretValue999")
            .build();
        tracker.record_incident_from_ctx(&ctx);

        let matched = tracker.matching_incidents("wordpress");
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].stack.as_deref(), Some("wordpress"));

        let db = Db::open_in_memory().unwrap();
        let rec = confirm_resolution(
            &db,
            &matched[0],
            "Tăng giới hạn RAM stack lên 512m và giữ DB_PASSWORD=Hidden999",
        )
        .unwrap();
        assert_eq!(rec.app_hint, "wordpress");
        assert_eq!(rec.verified_count, 1);
        assert!(!rec.symptom.contains("TopSecretValue999"));
        assert!(!rec.solution.contains("Hidden999"));

        tracker.clear_matching("wordpress");
        assert!(tracker.matching_incidents("wordpress").is_empty());
    }
}
