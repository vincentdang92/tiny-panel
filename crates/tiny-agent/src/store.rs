//! Local storage (SQLite): settings, admin account, sessions, audit log.
//!
//! The connection is shared behind a mutex; all queries are tiny, so they run
//! inline. Never hold the lock across an `.await`.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::auth::sha256_hex;

pub const DB_FILE: &str = "tinypanel.db";
const AUDIT_GENESIS: &str = "genesis";

/// Append-only list. Never edit an applied migration; add a new one.
const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE admin (
    id            INTEGER PRIMARY KEY CHECK (id = 1),
    username      TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);
CREATE TABLE sessions (
    token_hash TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    ip         TEXT,
    user_agent TEXT
);
CREATE INDEX sessions_expires ON sessions (expires_at);
CREATE TABLE audit_log (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    ts        INTEGER NOT NULL,
    actor     TEXT NOT NULL,
    action    TEXT NOT NULL,
    target    TEXT,
    detail    TEXT,
    prev_hash TEXT NOT NULL,
    hash      TEXT NOT NULL
);
CREATE TRIGGER audit_no_update BEFORE UPDATE ON audit_log
BEGIN SELECT RAISE(ABORT, 'audit_log is append-only'); END;
CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit_log
BEGIN SELECT RAISE(ABORT, 'audit_log is append-only'); END;
"#,
    r#"
CREATE TABLE diagnoses (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    ts             INTEGER NOT NULL,
    container_id   TEXT NOT NULL,
    container_name TEXT NOT NULL,
    provider       TEXT NOT NULL,
    model          TEXT NOT NULL,
    exit_code      INTEGER,
    oom_killed     INTEGER NOT NULL,
    diagnosis      TEXT NOT NULL
);
CREATE INDEX diagnoses_container ON diagnoses (container_id, ts DESC);
"#,
    r#"
CREATE TABLE alerts (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    ts      INTEGER NOT NULL,
    kind    TEXT NOT NULL,
    target  TEXT NOT NULL,
    message TEXT NOT NULL,
    sent    INTEGER NOT NULL
);
CREATE INDEX alerts_ts ON alerts (ts DESC);
"#,
    r#"
CREATE TABLE domains (
    domain         TEXT PRIMARY KEY,
    container_name TEXT NOT NULL,
    container_port INTEGER NOT NULL,
    created_at     INTEGER NOT NULL
);
"#,
    r#"
ALTER TABLE domains ADD COLUMN basic_auth_user TEXT;
ALTER TABLE domains ADD COLUMN basic_auth_hash TEXT;
"#,
    r#"
CREATE TABLE kb_learned (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    fingerprint    TEXT NOT NULL UNIQUE,
    app_hint       TEXT NOT NULL DEFAULT '',
    title          TEXT NOT NULL,
    symptom        TEXT NOT NULL,
    solution       TEXT NOT NULL,
    source         TEXT NOT NULL,
    verified_count INTEGER NOT NULL DEFAULT 1,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL,
    last_hit_at    INTEGER NOT NULL
);
CREATE INDEX kb_learned_rank ON kb_learned (verified_count DESC, updated_at DESC);
"#,
    r#"
CREATE TABLE api_tokens (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT NOT NULL,
    token_prefix TEXT NOT NULL,
    token_hash   TEXT NOT NULL UNIQUE,
    scope        TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER,
    expires_at   INTEGER
);
CREATE INDEX api_tokens_hash ON api_tokens (token_hash);
"#,
    r#"
CREATE TABLE chat_messages (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    ts             INTEGER NOT NULL,
    role           TEXT NOT NULL,
    content        TEXT NOT NULL,
    lane           TEXT NOT NULL DEFAULT '',
    trace_json     TEXT NOT NULL DEFAULT '[]',
    plan_json      TEXT NOT NULL DEFAULT '[]',
    followups_json TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX chat_messages_ts ON chat_messages (id DESC);
"#,
];

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(unix)]
pub fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
pub fn set_mode(_path: &Path, _mode: u32) -> std::io::Result<()> {
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Admin {
    pub username: String,
    pub password_hash: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditEntry {
    pub id: i64,
    pub ts: i64,
    pub actor: String,
    pub action: String,
    pub target: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatRecord {
    pub id: i64,
    pub ts: i64,
    pub role: String,
    pub content: String,
    pub lane: String,
    pub trace_json: String,
    pub plan_json: String,
    pub followups_json: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosisRecord {
    pub id: i64,
    pub ts: i64,
    pub container_id: String,
    pub container_name: String,
    pub provider: String,
    pub model: String,
    pub exit_code: Option<i64>,
    pub oom_killed: bool,
    pub diagnosis: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AlertRecord {
    pub id: i64,
    pub ts: i64,
    pub kind: String,
    pub target: String,
    pub message: String,
    pub sent: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DomainRecord {
    pub domain: String,
    pub container_name: String,
    pub container_port: u16,
    pub created_at: i64,
    pub basic_auth_user: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DomainStored {
    pub domain: String,
    pub container_name: String,
    pub container_port: u16,
    pub basic_auth_user: Option<String>,
    pub basic_auth_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LearnedKbRecord {
    pub id: i64,
    pub fingerprint: String,
    pub app_hint: String,
    pub title: String,
    pub symptom: String,
    pub solution: String,
    pub source: String,
    pub verified_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_hit_at: i64,
}

#[derive(Debug, Clone)]
pub struct LearnedKbInput {
    pub fingerprint: String,
    pub app_hint: String,
    pub title: String,
    pub symptom: String,
    pub solution: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiTokenRecord {
    pub id: i64,
    pub name: String,
    pub token_prefix: String,
    pub scope: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub expires_at: Option<i64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum AuditCheck {
    Intact(usize),
    /// First entry whose hash does not match the chain.
    Broken(i64),
}

fn audit_hash(
    prev: &str,
    ts: i64,
    actor: &str,
    action: &str,
    target: Option<&str>,
    detail: Option<&str>,
) -> String {
    let payload = format!(
        "{prev}\x1f{ts}\x1f{actor}\x1f{action}\x1f{}\x1f{}",
        target.unwrap_or(""),
        detail.unwrap_or("")
    );
    sha256_hex(payload.as_bytes())
}

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    /// Opens (creating if needed) `<dir>/tinypanel.db`. Dir is 0700, file 0600.
    pub fn open_in_dir(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("không tạo được thư mục dữ liệu {}", dir.display()))?;
        set_mode(dir, 0o700).ok();
        let path = dir.join(DB_FILE);
        let conn =
            Connection::open(&path).with_context(|| format!("không mở được {}", path.display()))?;
        set_mode(&path, 0o600).ok();
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        migrate(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // A panic while holding the lock cannot corrupt SQLite state; recover.
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    // ---- settings ----

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // ---- diagnoses ----

    #[allow(clippy::too_many_arguments)]
    pub fn save_diagnosis(
        &self,
        container_id: &str,
        container_name: &str,
        provider: &str,
        model: &str,
        exit_code: Option<i64>,
        oom_killed: bool,
        diagnosis: &str,
    ) -> Result<i64> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO diagnoses (ts, container_id, container_name, provider, model, exit_code, oom_killed, diagnosis)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                now_unix(),
                container_id,
                container_name,
                provider,
                model,
                exit_code,
                i64::from(oom_killed),
                diagnosis,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_diagnoses(&self, container_id: &str, limit: usize) -> Result<Vec<DiagnosisRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, ts, container_id, container_name, provider, model, exit_code, oom_killed, diagnosis
             FROM diagnoses WHERE container_id = ?1 OR container_name = ?1
             ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![container_id, limit as i64], |r| {
            let oom: i64 = r.get(7)?;
            Ok(DiagnosisRecord {
                id: r.get(0)?,
                ts: r.get(1)?,
                container_id: r.get(2)?,
                container_name: r.get(3)?,
                provider: r.get(4)?,
                model: r.get(5)?,
                exit_code: r.get(6)?,
                oom_killed: oom != 0,
                diagnosis: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    // ---- alerts ----

    pub fn save_alert(&self, kind: &str, target: &str, message: &str, sent: bool) -> Result<i64> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO alerts (ts, kind, target, message, sent) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![now_unix(), kind, target, message, i64::from(sent)],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_alerts(&self, limit: usize) -> Result<Vec<AlertRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, ts, kind, target, message, sent FROM alerts ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            let sent: i64 = r.get(5)?;
            Ok(AlertRecord {
                id: r.get(0)?,
                ts: r.get(1)?,
                kind: r.get(2)?,
                target: r.get(3)?,
                message: r.get(4)?,
                sent: sent != 0,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    // ---- domains ----

    pub fn upsert_domain(&self, domain: &str, container: &str, port: u16) -> Result<()> {
        self.lock().execute(
            "INSERT INTO domains (domain, container_name, container_port, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(domain) DO UPDATE SET
               container_name = excluded.container_name,
               container_port = excluded.container_port",
            params![domain, container, i64::from(port), now_unix()],
        )?;
        Ok(())
    }

    /// Changes a domain's name and/or target in place, keeping its basic-auth lock.
    /// Returns `false` when `old` does not exist.
    pub fn update_domain(&self, old: &str, new: &str, container: &str, port: u16) -> Result<bool> {
        let n = self.lock().execute(
            "UPDATE domains SET domain = ?2, container_name = ?3, container_port = ?4
             WHERE domain = ?1",
            params![old, new, container, i64::from(port)],
        )?;
        Ok(n > 0)
    }

    pub fn delete_domain(&self, domain: &str) -> Result<bool> {
        let n = self
            .lock()
            .execute("DELETE FROM domains WHERE domain = ?1", params![domain])?;
        Ok(n > 0)
    }

    pub fn list_domains(&self) -> Result<Vec<DomainRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT domain, container_name, container_port, created_at, basic_auth_user
             FROM domains ORDER BY domain ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let p: i64 = r.get(2)?;
            Ok(DomainRecord {
                domain: r.get(0)?,
                container_name: r.get(1)?,
                container_port: p.clamp(1, 65535) as u16,
                created_at: r.get(3)?,
                basic_auth_user: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn list_domains_full(&self) -> Result<Vec<DomainStored>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT domain, container_name, container_port, basic_auth_user, basic_auth_hash
             FROM domains ORDER BY domain ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let p: i64 = r.get(2)?;
            Ok(DomainStored {
                domain: r.get(0)?,
                container_name: r.get(1)?,
                container_port: p.clamp(1, 65535) as u16,
                basic_auth_user: r.get(3)?,
                basic_auth_hash: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn set_domain_basic_auth(
        &self,
        domain: &str,
        user: Option<&str>,
        hash: Option<&str>,
    ) -> Result<bool> {
        let n = self.lock().execute(
            "UPDATE domains SET basic_auth_user = ?2, basic_auth_hash = ?3 WHERE domain = ?1",
            params![domain, user, hash],
        )?;
        Ok(n > 0)
    }

    // ---- admin ----

    pub fn get_admin(&self) -> Result<Option<Admin>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT username, password_hash FROM admin WHERE id = 1",
                [],
                |r| {
                    Ok(Admin {
                        username: r.get(0)?,
                        password_hash: r.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn set_admin(&self, username: &str, password_hash: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO admin (id, username, password_hash, created_at, updated_at)
             VALUES (1, ?1, ?2, ?3, ?3)
             ON CONFLICT(id) DO UPDATE SET
               username = excluded.username,
               password_hash = excluded.password_hash,
               updated_at = excluded.updated_at",
            params![username, password_hash, now_unix()],
        )?;
        Ok(())
    }

    // ---- sessions ----

    pub fn create_session(
        &self,
        token_hash: &str,
        expires_at: i64,
        ip: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<()> {
        self.lock().execute(
            "INSERT INTO sessions (token_hash, created_at, expires_at, ip, user_agent)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![token_hash, now_unix(), expires_at, ip, user_agent],
        )?;
        Ok(())
    }

    pub fn session_valid(&self, token_hash: &str, now: i64) -> Result<bool> {
        Ok(self
            .lock()
            .query_row(
                "SELECT 1 FROM sessions WHERE token_hash = ?1 AND expires_at > ?2",
                params![token_hash, now],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    pub fn delete_session(&self, token_hash: &str) -> Result<()> {
        self.lock().execute(
            "DELETE FROM sessions WHERE token_hash = ?1",
            params![token_hash],
        )?;
        Ok(())
    }

    pub fn delete_all_sessions(&self) -> Result<usize> {
        Ok(self.lock().execute("DELETE FROM sessions", [])?)
    }

    pub fn purge_expired_sessions(&self, now: i64) -> Result<usize> {
        Ok(self
            .lock()
            .execute("DELETE FROM sessions WHERE expires_at <= ?1", params![now])?)
    }

    // ---- audit log ----

    /// Appends a hash-chained entry. Never put secrets in `target`/`detail`.
    pub fn audit(
        &self,
        actor: &str,
        action: &str,
        target: Option<&str>,
        detail: Option<&str>,
    ) -> Result<()> {
        let conn = self.lock();
        let tx = conn.unchecked_transaction()?;
        let prev: String = tx
            .query_row(
                "SELECT hash FROM audit_log ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or_else(|| AUDIT_GENESIS.to_string());
        let ts = now_unix();
        let hash = audit_hash(&prev, ts, actor, action, target, detail);
        tx.execute(
            "INSERT INTO audit_log (ts, actor, action, target, detail, prev_hash, hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![ts, actor, action, target, detail, prev, hash],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Like [`Db::audit`] but only logs on failure: auditing must never
    /// break the user-facing action.
    pub fn audit_best_effort(
        &self,
        actor: &str,
        action: &str,
        target: Option<&str>,
        detail: Option<&str>,
    ) {
        if let Err(e) = self.audit(actor, action, target, detail) {
            tracing::error!(error = %e, action, "không ghi được audit log");
        }
    }

    pub fn list_audit(&self, limit: usize) -> Result<Vec<AuditEntry>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, ts, actor, action, target, detail
             FROM audit_log ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(AuditEntry {
                id: r.get(0)?,
                ts: r.get(1)?,
                actor: r.get(2)?,
                action: r.get(3)?,
                target: r.get(4)?,
                detail: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn verify_audit_chain(&self) -> Result<AuditCheck> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, ts, actor, action, target, detail, prev_hash, hash
             FROM audit_log ORDER BY id ASC",
        )?;
        let mut rows = stmt.query([])?;
        let mut expected_prev = AUDIT_GENESIS.to_string();
        let mut count = 0usize;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            let ts: i64 = r.get(1)?;
            let actor: String = r.get(2)?;
            let action: String = r.get(3)?;
            let target: Option<String> = r.get(4)?;
            let detail: Option<String> = r.get(5)?;
            let prev: String = r.get(6)?;
            let hash: String = r.get(7)?;
            let recomputed = audit_hash(
                &prev,
                ts,
                &actor,
                &action,
                target.as_deref(),
                detail.as_deref(),
            );
            if prev != expected_prev || recomputed != hash {
                return Ok(AuditCheck::Broken(id));
            }
            expected_prev = hash;
            count += 1;
        }
        Ok(AuditCheck::Intact(count))
    }

    // ---- self-learning knowledge base ----

    pub fn upsert_kb_learned(&self, input: &LearnedKbInput) -> Result<LearnedKbRecord> {
        let title = tiny_core::redact::redact_text(input.title.trim())
            .chars()
            .take(160)
            .collect::<String>();
        let solution = tiny_core::redact::redact_text(input.solution.trim())
            .chars()
            .take(2000)
            .collect::<String>();
        if title.is_empty() || solution.is_empty() {
            bail!("Tiêu đề và cách khắc phục không được để trống");
        }
        let symptom = tiny_core::redact::redact_text(input.symptom.trim())
            .chars()
            .take(400)
            .collect::<String>();
        let app_hint = tiny_core::redact::redact_text(input.app_hint.trim())
            .to_ascii_lowercase()
            .chars()
            .take(64)
            .collect::<String>();
        let source = input.source.trim().chars().take(32).collect::<String>();
        let source = if source.is_empty() {
            "manual".to_string()
        } else {
            source
        };

        let raw_fp = tiny_core::redact::redact_text(input.fingerprint.trim());
        let fp = if raw_fp.is_empty() {
            let slug: String = tiny_core::kb::normalize_vi(&format!("{app_hint} {title}"))
                .replace(' ', "-")
                .chars()
                .take(48)
                .collect();
            let h = sha256_hex(format!("{app_hint}|{title}").as_bytes());
            format!("manual:{slug}:{}", &h[..12])
        } else {
            raw_fp.chars().take(160).collect()
        };

        let now = now_unix();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO kb_learned
                (fingerprint, app_hint, title, symptom, solution, source, verified_count, created_at, updated_at, last_hit_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?7, ?7)
             ON CONFLICT(fingerprint) DO UPDATE SET
                title = excluded.title,
                symptom = CASE WHEN excluded.symptom != '' THEN excluded.symptom ELSE kb_learned.symptom END,
                solution = excluded.solution,
                app_hint = CASE WHEN excluded.app_hint != '' THEN excluded.app_hint ELSE kb_learned.app_hint END,
                verified_count = kb_learned.verified_count + 1,
                updated_at = excluded.updated_at,
                last_hit_at = excluded.last_hit_at",
            params![fp, app_hint, title, symptom, solution, source, now],
        )?;
        conn.execute(
            "DELETE FROM kb_learned WHERE id NOT IN (
                SELECT id FROM kb_learned ORDER BY verified_count DESC, updated_at DESC LIMIT 500
             )",
            [],
        )?;
        let rec = conn.query_row(
            "SELECT id, fingerprint, app_hint, title, symptom, solution, source, verified_count, created_at, updated_at, last_hit_at
             FROM kb_learned WHERE fingerprint = ?1",
            params![fp],
            row_to_learned_kb,
        )?;
        Ok(rec)
    }

    pub fn list_kb_learned(&self, limit: usize) -> Result<Vec<LearnedKbRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, fingerprint, app_hint, title, symptom, solution, source, verified_count, created_at, updated_at, last_hit_at
             FROM kb_learned ORDER BY verified_count DESC, updated_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], row_to_learned_kb)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn search_kb_learned(
        &self,
        query: &str,
        app_hint: Option<&str>,
        limit: usize,
    ) -> Result<Vec<LearnedKbRecord>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let all = self.list_kb_learned(500)?;
        let hint_norm = app_hint
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty());
        let has_query = !query.trim().is_empty();
        let mut scored: Vec<(u32, LearnedKbRecord)> = Vec::new();
        for rec in all {
            let mut sc = if has_query {
                tiny_core::kb::score_query(
                    query,
                    &rec.title,
                    &format!("{} {}", rec.app_hint, rec.fingerprint),
                    &format!("{} {}", rec.symptom, rec.solution),
                )
            } else {
                0
            };
            if let Some(h) = &hint_norm {
                if !rec.app_hint.is_empty()
                    && (h.contains(&rec.app_hint) || rec.app_hint.contains(h.as_str()))
                {
                    sc += 10;
                }
            }
            if sc >= 9 {
                scored.push((sc, rec));
            }
        }
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.verified_count.cmp(&a.1.verified_count))
                .then_with(|| b.1.updated_at.cmp(&a.1.updated_at))
        });
        Ok(scored.into_iter().take(limit).map(|(_, r)| r).collect())
    }

    pub fn update_kb_learned(
        &self,
        id: i64,
        title: &str,
        symptom: &str,
        solution: &str,
        app_hint: &str,
    ) -> Result<bool> {
        let title = tiny_core::redact::redact_text(title.trim())
            .chars()
            .take(160)
            .collect::<String>();
        let solution = tiny_core::redact::redact_text(solution.trim())
            .chars()
            .take(2000)
            .collect::<String>();
        if title.is_empty() || solution.is_empty() {
            bail!("Tiêu đề và cách khắc phục không được để trống");
        }
        let symptom = tiny_core::redact::redact_text(symptom.trim())
            .chars()
            .take(400)
            .collect::<String>();
        let app_hint = tiny_core::redact::redact_text(app_hint.trim())
            .to_ascii_lowercase()
            .chars()
            .take(64)
            .collect::<String>();
        let n = self.lock().execute(
            "UPDATE kb_learned SET title = ?2, symptom = ?3, solution = ?4, app_hint = ?5, updated_at = ?6 WHERE id = ?1",
            params![id, title, symptom, solution, app_hint, now_unix()],
        )?;
        Ok(n > 0)
    }

    pub fn delete_kb_learned(&self, id: i64) -> Result<bool> {
        let n = self
            .lock()
            .execute("DELETE FROM kb_learned WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }

    // ---- scoped API tokens (MCP) ----

    pub fn create_api_token(
        &self,
        name: &str,
        token_prefix: &str,
        token_hash: &str,
        scope: &str,
        expires_at: Option<i64>,
    ) -> Result<ApiTokenRecord> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 {
            bail!("Tên API token phải từ 1–64 ký tự");
        }
        if !matches!(scope, "read" | "deploy" | "admin") {
            bail!("Quyền token không hợp lệ");
        }
        let now = now_unix();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO api_tokens (name, token_prefix, token_hash, scope, created_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![name, token_prefix, token_hash, scope, now, expires_at],
        )?;
        let id = conn.last_insert_rowid();
        Ok(ApiTokenRecord {
            id,
            name: name.to_string(),
            token_prefix: token_prefix.to_string(),
            scope: scope.to_string(),
            created_at: now,
            last_used_at: None,
            expires_at,
        })
    }

    pub fn list_api_tokens(&self) -> Result<Vec<ApiTokenRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, token_prefix, scope, created_at, last_used_at, expires_at
             FROM api_tokens ORDER BY id DESC",
        )?;
        let rows = stmt.query_map([], row_to_api_token)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn verify_api_token(&self, token_hash: &str, now: i64) -> Result<Option<ApiTokenRecord>> {
        let conn = self.lock();
        let rec: Option<ApiTokenRecord> = conn
            .query_row(
                "SELECT id, name, token_prefix, scope, created_at, last_used_at, expires_at
                 FROM api_tokens
                 WHERE token_hash = ?1 AND (expires_at IS NULL OR expires_at > ?2)",
                params![token_hash, now],
                row_to_api_token,
            )
            .optional()?;
        if let Some(mut r) = rec {
            let _ = conn.execute(
                "UPDATE api_tokens SET last_used_at = ?2 WHERE id = ?1",
                params![r.id, now],
            );
            r.last_used_at = Some(now);
            return Ok(Some(r));
        }
        Ok(None)
    }

    pub fn delete_api_token(&self, id: i64) -> Result<bool> {
        let n = self
            .lock()
            .execute("DELETE FROM api_tokens WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }

    // ---- persistent chat thread (bounded + redacted) ----

    pub fn append_chat_message(
        &self,
        role: &str,
        content: &str,
        lane: &str,
        trace_json: &str,
        plan_json: &str,
        followups_json: &str,
    ) -> Result<i64> {
        let role = if role == "assistant" {
            "assistant"
        } else {
            "user"
        };
        let content = tiny_core::redact::redact_text(content.trim())
            .chars()
            .take(4000)
            .collect::<String>();
        let lane = lane.trim().chars().take(32).collect::<String>();
        let trace_json = tiny_core::redact::redact_text(trace_json);
        let followups_json = tiny_core::redact::redact_text(followups_json);
        let now = now_unix();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO chat_messages (ts, role, content, lane, trace_json, plan_json, followups_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![now, role, content, lane, trace_json, plan_json, followups_json],
        )?;
        let id = conn.last_insert_rowid();
        let _ = conn.execute(
            "DELETE FROM chat_messages WHERE id NOT IN (SELECT id FROM chat_messages ORDER BY id DESC LIMIT 60)",
            [],
        );
        Ok(id)
    }

    pub fn list_chat_messages(&self, limit: usize) -> Result<Vec<ChatRecord>> {
        let limit = limit.clamp(1, 60) as i64;
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, ts, role, content, lane, trace_json, plan_json, followups_json
             FROM chat_messages ORDER BY id DESC LIMIT ?1",
        )?;
        let mut items: Vec<ChatRecord> = stmt
            .query_map(params![limit], |r| {
                Ok(ChatRecord {
                    id: r.get(0)?,
                    ts: r.get(1)?,
                    role: r.get(2)?,
                    content: r.get(3)?,
                    lane: r.get(4)?,
                    trace_json: r.get(5)?,
                    plan_json: r.get(6)?,
                    followups_json: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        items.reverse();
        Ok(items)
    }

    pub fn clear_chat_messages(&self) -> Result<usize> {
        let n = self.lock().execute("DELETE FROM chat_messages", [])?;
        Ok(n)
    }
}

fn row_to_api_token(r: &rusqlite::Row<'_>) -> rusqlite::Result<ApiTokenRecord> {
    Ok(ApiTokenRecord {
        id: r.get(0)?,
        name: r.get(1)?,
        token_prefix: r.get(2)?,
        scope: r.get(3)?,
        created_at: r.get(4)?,
        last_used_at: r.get(5)?,
        expires_at: r.get(6)?,
    })
}

fn row_to_learned_kb(r: &rusqlite::Row<'_>) -> rusqlite::Result<LearnedKbRecord> {
    Ok(LearnedKbRecord {
        id: r.get(0)?,
        fingerprint: r.get(1)?,
        app_hint: r.get(2)?,
        title: r.get(3)?,
        symptom: r.get(4)?,
        solution: r.get(5)?,
        source: r.get(6)?,
        verified_count: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
        last_hit_at: r.get(10)?,
    })
}

fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version.max(0) as usize) {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)
            .with_context(|| format!("migration {} lỗi", i + 1))?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_domain_renames_and_keeps_lock() {
        let db = Db::open_in_memory().unwrap();
        db.upsert_domain("old.vn", "web", 80).unwrap();
        db.set_domain_basic_auth("old.vn", Some("admin"), Some("$2a$10$h"))
            .unwrap();

        assert!(db.update_domain("old.vn", "new.vn", "api", 3000).unwrap());
        let all = db.list_domains_full().unwrap();
        assert_eq!(all.len(), 1);
        let d = &all[0];
        assert_eq!(d.domain, "new.vn");
        assert_eq!((d.container_name.as_str(), d.container_port), ("api", 3000));
        assert_eq!(d.basic_auth_user.as_deref(), Some("admin"));
        assert_eq!(d.basic_auth_hash.as_deref(), Some("$2a$10$h"));

        assert!(!db.update_domain("missing.vn", "x.vn", "web", 80).unwrap());
        // Renaming onto an existing domain violates the primary key.
        db.upsert_domain("taken.vn", "web", 80).unwrap();
        assert!(db.update_domain("new.vn", "taken.vn", "web", 80).is_err());
    }

    #[test]
    fn migrations_are_idempotent() {
        let db = Db::open_in_memory().unwrap();
        migrate(&db.lock()).unwrap();
        let v: i64 = db
            .lock()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(v, MIGRATIONS.len() as i64);
    }

    #[test]
    fn file_db_persists() {
        let dir = std::env::temp_dir().join(format!("tiny-test-{}", std::process::id()));
        {
            let db = Db::open_in_dir(&dir).unwrap();
            db.set_admin("admin", "h").unwrap();
        }
        let db = Db::open_in_dir(&dir).unwrap();
        assert_eq!(db.get_admin().unwrap().unwrap().username, "admin");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn admin_upsert() {
        let db = Db::open_in_memory().unwrap();
        assert!(db.get_admin().unwrap().is_none());
        db.set_admin("admin", "h1").unwrap();
        db.set_admin("root", "h2").unwrap();
        let a = db.get_admin().unwrap().unwrap();
        assert_eq!(
            (a.username.as_str(), a.password_hash.as_str()),
            ("root", "h2")
        );
    }

    #[test]
    fn sessions_expire_and_revoke() {
        let db = Db::open_in_memory().unwrap();
        db.create_session("a", 100, None, None).unwrap();
        db.create_session("b", 200, Some("127.0.0.1"), Some("ua"))
            .unwrap();
        assert!(db.session_valid("a", 50).unwrap());
        assert!(!db.session_valid("a", 100).unwrap());
        assert!(!db.session_valid("zzz", 0).unwrap());
        assert_eq!(db.purge_expired_sessions(150).unwrap(), 1);
        db.delete_session("b").unwrap();
        assert!(!db.session_valid("b", 0).unwrap());
        db.create_session("c", 999, None, None).unwrap();
        assert_eq!(db.delete_all_sessions().unwrap(), 1);
    }

    #[test]
    fn audit_chain_detects_tampering() {
        let db = Db::open_in_memory().unwrap();
        db.audit("admin", "login", None, Some("127.0.0.1")).unwrap();
        db.audit("admin", "container_restart", Some("api"), None)
            .unwrap();
        db.audit("cli", "reset_password", None, None).unwrap();
        assert_eq!(db.verify_audit_chain().unwrap(), AuditCheck::Intact(3));
        assert_eq!(db.list_audit(10).unwrap()[0].action, "reset_password");

        // Triggers block edits through normal SQL.
        let err = db
            .lock()
            .execute("UPDATE audit_log SET action = 'x' WHERE id = 2", []);
        assert!(err.is_err());
        assert!(db.lock().execute("DELETE FROM audit_log", []).is_err());

        // Someone with raw file access drops the trigger and edits a row.
        db.lock()
            .execute_batch(
                "DROP TRIGGER audit_no_update; UPDATE audit_log SET target = 'db' WHERE id = 2;",
            )
            .unwrap();
        assert_eq!(db.verify_audit_chain().unwrap(), AuditCheck::Broken(2));
    }

    #[test]
    fn kb_learned_redacts_reinforces_and_searches() {
        let db = Db::open_in_memory().unwrap();
        let rec1 = db
            .upsert_kb_learned(&LearnedKbInput {
                fingerprint: "wordpress|oom|oom_137".into(),
                app_hint: "wordpress".into(),
                title: "WordPress hết RAM".into(),
                symptom: "password=supersecret123 OOMKilled".into(),
                solution: "Tăng mem_limit lên 512m".into(),
                source: "auto_fix".into(),
            })
            .unwrap();
        assert_eq!(rec1.verified_count, 1);
        assert!(!rec1.symptom.contains("supersecret123"));

        let rec2 = db
            .upsert_kb_learned(&LearnedKbInput {
                fingerprint: "wordpress|oom|oom_137".into(),
                app_hint: "wordpress".into(),
                title: "WordPress hết RAM".into(),
                symptom: "".into(),
                solution: "Tăng mem_limit lên 512m".into(),
                source: "auto_fix".into(),
            })
            .unwrap();
        assert_eq!(rec2.id, rec1.id);
        assert_eq!(rec2.verified_count, 2);

        let found = db.search_kb_learned("wordpress het ram", None, 5).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, rec1.id);

        assert!(db
            .update_kb_learned(
                rec1.id,
                "WordPress OOM 512m",
                "OOMKilled",
                "Nâng lên 512m",
                "wordpress"
            )
            .unwrap());
        assert!(db.delete_kb_learned(rec1.id).unwrap());
        assert!(db.list_kb_learned(10).unwrap().is_empty());
    }

    #[test]
    fn api_tokens_lifecycle_and_expiry() {
        let db = Db::open_in_memory().unwrap();
        let rec = db
            .create_api_token("cursor-ide", "tp_Ab3DefG...", "hash1", "deploy", Some(200))
            .unwrap();
        assert_eq!(rec.scope, "deploy");
        assert!(db.verify_api_token("hash1", 100).unwrap().is_some());
        assert!(db.verify_api_token("hash1", 200).unwrap().is_none());
        assert!(db.verify_api_token("unknown", 100).unwrap().is_none());
        assert_eq!(db.list_api_tokens().unwrap().len(), 1);
        assert!(db.delete_api_token(rec.id).unwrap());
        assert!(db.list_api_tokens().unwrap().is_empty());
    }

    #[test]
    fn chat_messages_redact_and_bound() {
        let db = Db::open_in_memory().unwrap();
        db.append_chat_message(
            "user",
            "password=hunter2 token=tp_AbCdEf0123456789GhIjKlMn setup=tps_AbCdEf0123456789GhIjKlMn",
            "",
            r#"[{"tool":"read_logs","summary":"Bearer secret123"}]"#,
            "[]",
            r#"["check tp_AbCdEf0123456789GhIjKlMn"]"#,
        )
        .unwrap();
        let first = &db.list_chat_messages(10).unwrap()[0];
        assert!(!first.content.contains("hunter2"));
        assert!(!first.content.contains("tp_AbCdEf"));
        assert!(!first.content.contains("tps_AbCdEf"));
        assert!(!first.trace_json.contains("secret123"));
        assert!(!first.followups_json.contains("tp_AbCdEf"));

        for i in 0..70 {
            db.append_chat_message(
                "assistant",
                &format!("msg {i}"),
                "kb_fast",
                "[]",
                "[]",
                "[]",
            )
            .unwrap();
        }
        let all = db.list_chat_messages(100).unwrap();
        assert_eq!(all.len(), 60);
        assert_eq!(all.last().unwrap().content, "msg 69");

        assert_eq!(db.clear_chat_messages().unwrap(), 60);
        assert!(db.list_chat_messages(10).unwrap().is_empty());
    }
}
