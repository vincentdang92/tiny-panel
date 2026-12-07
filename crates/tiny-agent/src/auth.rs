//! Authentication primitives (F3): password hashing, session tokens,
//! cookies and login rate limiting.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::http::{header, HeaderMap};
use sha2::{Digest, Sha256};

pub const SESSION_COOKIE: &str = "tiny_session";
pub const GATE_COOKIE: &str = "tiny_gate";
pub const SETUP_COOKIE: &str = "tiny_setup";
pub const SESSION_TTL_SECS: i64 = 7 * 24 * 3600;
pub const GATE_TTL_SECS: i64 = 30 * 24 * 3600;
pub const ONBOARDING_DEFAULT_MINS: u32 = 15;
pub const MIN_PASSWORD_LEN: usize = 10;
pub const MAX_PASSWORD_LEN: usize = 128;
pub const DEFAULT_ADMIN: &str = "admin";

/// No look-alike characters (0/O, 1/l/I).
const PASSWORD_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
/// Lowercase URL-safe path alphabet without look-alike characters (0/o, 1/l/i).
const ENTRANCE_ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
const GENERATED_PASSWORD_LEN: usize = 18;
const ENTRANCE_SLUG_LEN: usize = 12;

fn random_from_alphabet(alphabet: &[u8], len: usize) -> Result<String> {
    let limit = (256 / alphabet.len() * alphabet.len()) as u8;
    let mut out = String::with_capacity(len);
    while out.len() < len {
        for b in random_bytes::<32>()? {
            if b < limit && out.len() < len {
                out.push(alphabet[b as usize % alphabet.len()] as char);
            }
        }
    }
    Ok(out)
}

pub fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|e| anyhow!("getrandom: {e}"))?;
    Ok(buf)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

/// Argon2id, OWASP profile "m=7 MiB, t=5, p=1" (equivalent strength to the
/// 19 MiB/t=2 default but a much smaller memory spike on 1GB VPS).
/// CPU heavy (~tens of ms): call from `spawn_blocking` in async code.
fn argon2() -> Argon2<'static> {
    let params = argon2::Params::new(7 * 1024, 5, 1, None).unwrap_or_default();
    Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
}

pub fn hash_password(password: &str) -> Result<String> {
    let salt = SaltString::encode_b64(&random_bytes::<16>()?).map_err(|e| anyhow!("salt: {e}"))?;
    let hash = argon2()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow!("argon2: {e}"))?;
    Ok(hash.to_string())
}

/// Parameters are read from the stored hash, so old hashes keep verifying.
pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|h| argon2().verify_password(password.as_bytes(), &h).is_ok())
        .unwrap_or(false)
}

/// Random human-typable password (~105 bits of entropy).
pub fn generate_password() -> Result<String> {
    // Rejection sampling keeps the distribution uniform.
    let limit = (256 / PASSWORD_ALPHABET.len() * PASSWORD_ALPHABET.len()) as u8;
    let mut out = String::with_capacity(GENERATED_PASSWORD_LEN);
    while out.len() < GENERATED_PASSWORD_LEN {
        for b in random_bytes::<32>()? {
            if b < limit && out.len() < GENERATED_PASSWORD_LEN {
                out.push(PASSWORD_ALPHABET[b as usize % PASSWORD_ALPHABET.len()] as char);
            }
        }
    }
    Ok(out)
}

pub fn validate_new_password(password: &str) -> Result<(), String> {
    let n = password.chars().count();
    if n < MIN_PASSWORD_LEN {
        return Err(format!("Mật khẩu cần ít nhất {MIN_PASSWORD_LEN} ký tự"));
    }
    if n > MAX_PASSWORD_LEN {
        return Err(format!("Mật khẩu tối đa {MAX_PASSWORD_LEN} ký tự"));
    }
    Ok(())
}

/// Returns `(token for the cookie, sha256 hash to store)`.
/// Only the hash is stored, so a leaked DB does not leak live sessions.
pub fn new_session_token() -> Result<(String, String)> {
    let token = hex(&random_bytes::<32>()?);
    let hash = sha256_hex(token.as_bytes());
    Ok((token, hash))
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum TokenScope {
    Read,
    Deploy,
    Admin,
}

impl TokenScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Deploy => "deploy",
            Self::Admin => "admin",
        }
    }

    pub fn allows(self, required: Self) -> bool {
        self >= required
    }
}

impl std::str::FromStr for TokenScope {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "read" => Ok(Self::Read),
            "deploy" => Ok(Self::Deploy),
            "admin" => Ok(Self::Admin),
            other => Err(format!(
                "Quyền token không hợp lệ: '{other}' (chỉ nhận read, deploy, admin)"
            )),
        }
    }
}

/// Generates a scoped API token (`tp_...`) along with its display prefix and SHA-256 hash.
pub fn new_api_token() -> Result<(String, String, String)> {
    let limit = (256 / PASSWORD_ALPHABET.len() * PASSWORD_ALPHABET.len()) as u8;
    let mut raw = String::with_capacity(35);
    raw.push_str("tp_");
    while raw.len() < 35 {
        for b in random_bytes::<32>()? {
            if b < limit && raw.len() < 35 {
                raw.push(PASSWORD_ALPHABET[b as usize % PASSWORD_ALPHABET.len()] as char);
            }
        }
    }
    let prefix = format!("{}...", &raw[..10]);
    let hash = sha256_hex(raw.as_bytes());
    Ok((raw, prefix, hash))
}

/// Validates that an API/MCP token matches the expected `tp_<alphanumeric>` shape.
pub fn is_valid_tp_token_shape(tok: &str) -> bool {
    tok.starts_with("tp_")
        && (23..=128).contains(&tok.len())
        && tok[3..].bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Generates a 12-character random lowercase entrance slug (`abcdefghjkmnpqrstuvwxyz23456789`).
pub fn generate_entrance_slug() -> Result<String> {
    random_from_alphabet(ENTRANCE_ALPHABET, ENTRANCE_SLUG_LEN)
}

/// Generates a one-time onboarding setup token (`tps_<32 alnum>`) and its SHA-256 hex digest.
pub fn new_onboarding_token() -> Result<(String, String)> {
    let body = random_from_alphabet(PASSWORD_ALPHABET, 32)?;
    let raw = format!("tps_{body}");
    let hash = sha256_hex(raw.as_bytes());
    Ok((raw, hash))
}

/// Validates that an onboarding setup token matches `tps_<20..=120 alnum>`.
pub fn is_valid_setup_token_shape(tok: &str) -> bool {
    tok.starts_with("tps_")
        && (24..=124).contains(&tok.len())
        && tok[4..].bytes().all(|b| b.is_ascii_alphanumeric())
}

pub fn gate_cookie_value(slug: &str, secret: &str) -> String {
    sha256_hex(format!("{slug}:{secret}").as_bytes())
}

/// Constant-time equality check for equal-length ASCII/byte strings.
pub fn ct_eq_str(a: &str, b: &str) -> bool {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    let tok = raw
        .strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))?
        .trim();
    if tok.is_empty() {
        None
    } else {
        Some(tok.to_string())
    }
}

pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

pub fn session_cookie(token: &str, secure: bool) -> String {
    format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={SESSION_TTL_SECS}{}",
        if secure { "; Secure" } else { "" }
    )
}

pub fn clear_session_cookie(secure: bool) -> String {
    format!(
        "{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0{}",
        if secure { "; Secure" } else { "" }
    )
}

pub fn gate_cookie(val: &str, secure: bool) -> String {
    format!(
        "{GATE_COOKIE}={val}; Path=/; HttpOnly; SameSite=Strict; Max-Age={GATE_TTL_SECS}{}",
        if secure { "; Secure" } else { "" }
    )
}

pub fn setup_cookie(token: &str, max_age_secs: i64, secure: bool) -> String {
    let max_age = max_age_secs.max(1);
    format!(
        "{SETUP_COOKIE}={token}; Path=/api/auth; HttpOnly; SameSite=Strict; Max-Age={max_age}{}",
        if secure { "; Secure" } else { "" }
    )
}

pub fn clear_setup_cookie(secure: bool) -> String {
    format!(
        "{SETUP_COOKIE}=; Path=/api/auth; HttpOnly; SameSite=Strict; Max-Age=0{}",
        if secure { "; Secure" } else { "" }
    )
}

#[derive(Debug, Clone, Copy)]
struct Attempts {
    failures: u32,
    window_start: Instant,
    locked_until: Option<Instant>,
}

/// Per-IP login throttle: `max_failures` within `window` locks the IP for `lockout`.
pub struct RateLimiter {
    entries: Mutex<HashMap<IpAddr, Attempts>>,
    max_failures: u32,
    window: Duration,
    lockout: Duration,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(
            5,
            Duration::from_secs(15 * 60),
            Duration::from_secs(15 * 60),
        )
    }
}

impl RateLimiter {
    pub fn new(max_failures: u32, window: Duration, lockout: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            max_failures,
            window,
            lockout,
        }
    }

    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, Attempts>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `Err(remaining)` while the IP is locked out.
    pub fn check_at(&self, ip: IpAddr, now: Instant) -> Result<(), Duration> {
        match self.map().get(&ip).and_then(|a| a.locked_until) {
            Some(until) if until > now => Err(until - now),
            _ => Ok(()),
        }
    }

    pub fn record_failure_at(&self, ip: IpAddr, now: Instant) {
        let mut map = self.map();
        if map.len() > 10_000 {
            let window = self.window;
            map.retain(|_, a| {
                a.locked_until.is_some_and(|u| u > now) || now - a.window_start < window
            });
        }
        let entry = map.entry(ip).or_insert(Attempts {
            failures: 0,
            window_start: now,
            locked_until: None,
        });
        if now - entry.window_start >= self.window {
            *entry = Attempts {
                failures: 0,
                window_start: now,
                locked_until: None,
            };
        }
        entry.failures += 1;
        if entry.failures >= self.max_failures {
            entry.locked_until = Some(now + self.lockout);
            entry.failures = 0;
            entry.window_start = now;
        }
    }

    pub fn record_success(&self, ip: IpAddr) {
        self.map().remove(&ip);
    }

    pub fn check(&self, ip: IpAddr) -> Result<(), Duration> {
        self.check_at(ip, Instant::now())
    }

    pub fn record_failure(&self, ip: IpAddr) {
        self.record_failure_at(ip, Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn password_roundtrip() {
        let h = hash_password("correct horse battery").unwrap();
        assert!(h.starts_with("$argon2id$v=19$m=7168,t=5,p=1$"));
        assert!(verify_password("correct horse battery", &h));
        assert!(!verify_password("wrong", &h));
        assert!(!verify_password("x", "not-a-hash"));
        assert_ne!(h, hash_password("correct horse battery").unwrap(), "salted");
    }

    #[test]
    fn generated_passwords() {
        let a = generate_password().unwrap();
        assert_eq!(a.len(), GENERATED_PASSWORD_LEN);
        assert!(a.bytes().all(|b| PASSWORD_ALPHABET.contains(&b)));
        assert_ne!(a, generate_password().unwrap());
        assert!(validate_new_password(&a).is_ok());
        assert!(validate_new_password("short").is_err());
    }

    #[test]
    fn tokens() {
        let (t, h) = new_session_token().unwrap();
        assert_eq!(t.len(), 64);
        assert_eq!(h, sha256_hex(t.as_bytes()));
    }

    #[test]
    fn cookies() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("theme=dark; tiny_session=abc123; x=y"),
        );
        assert_eq!(cookie_value(&h, SESSION_COOKIE).as_deref(), Some("abc123"));
        assert_eq!(cookie_value(&h, "missing"), None);
        let c = session_cookie("tok", false);
        assert!(c.contains("HttpOnly") && c.contains("SameSite=Strict") && !c.contains("Secure"));
        assert!(session_cookie("tok", true).ends_with("; Secure"));
    }

    #[test]
    fn rate_limiter_locks_and_expires() {
        let rl = RateLimiter::new(3, Duration::from_secs(60), Duration::from_secs(120));
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        let other: IpAddr = "10.0.0.2".parse().unwrap();
        let t0 = Instant::now();
        for _ in 0..2 {
            rl.record_failure_at(ip, t0);
        }
        assert!(rl.check_at(ip, t0).is_ok());
        rl.record_failure_at(ip, t0);
        assert!(rl.check_at(ip, t0).is_err());
        assert!(rl.check_at(other, t0).is_ok());
        assert!(rl.check_at(ip, t0 + Duration::from_secs(121)).is_ok());

        // Failures outside the window don't accumulate.
        rl.record_success(ip);
        rl.record_failure_at(ip, t0);
        rl.record_failure_at(ip, t0);
        rl.record_failure_at(ip, t0 + Duration::from_secs(61));
        assert!(rl.check_at(ip, t0 + Duration::from_secs(61)).is_ok());
    }

    #[test]
    fn stealth_entrance_and_onboarding_tokens() {
        let slug = generate_entrance_slug().unwrap();
        assert_eq!(slug.len(), 12);
        assert!(slug.bytes().all(|b| ENTRANCE_ALPHABET.contains(&b)));
        assert_ne!(slug, generate_entrance_slug().unwrap());

        let (tok, hash) = new_onboarding_token().unwrap();
        assert!(is_valid_setup_token_shape(&tok));
        assert!(!is_valid_setup_token_shape("tps_short"));
        assert!(!is_valid_setup_token_shape(
            "tp_wrongprefix0123456789abcdef"
        ));
        assert_eq!(hash, sha256_hex(tok.as_bytes()));

        let g1 = gate_cookie_value(&slug, "secret1");
        let g2 = gate_cookie_value(&slug, "secret2");
        assert!(ct_eq_str(&g1, &g1));
        assert!(!ct_eq_str(&g1, &g2));
        assert!(!ct_eq_str(&g1, "short"));

        let gc = gate_cookie(&g1, true);
        assert!(gc.contains("tiny_gate=") && gc.contains("Path=/") && gc.contains("; Secure"));
        let sc = setup_cookie(&tok, 900, true);
        assert!(
            sc.contains("tiny_setup=")
                && sc.contains("Path=/api/auth")
                && sc.contains("Max-Age=900")
                && sc.contains("; Secure")
        );
        assert!(clear_setup_cookie(false).contains("Max-Age=0"));
    }
}
