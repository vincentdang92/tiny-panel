//! Secret redaction.
//!
//! Every log line, env value or file excerpt MUST pass through this module
//! before it leaves the VPS (LLM providers, Telegram, webhooks).
//!
//! Two layers:
//! 1. Key-based: env vars whose name contains a sensitive segment
//!    (`DB_PASSWORD`, `apiKey`, ...) get their whole value replaced.
//! 2. Pattern-based: well-known secret shapes inside free text
//!    (JWT, `sk-...`, AWS keys, URIs with credentials, `password=...`).

use std::sync::OnceLock;

use regex::Regex;

pub const REDACTED: &str = "[REDACTED]";

/// Name segments that mark an env var as sensitive.
/// Matched per segment (split on `_`, `-`, `.` and camelCase), so
/// `MONKEY` or `KEYBOARD_LAYOUT` are NOT considered sensitive.
const SENSITIVE_SEGMENTS: &[&str] = &[
    "PASSWORD",
    "PASSWD",
    "PWD",
    "PASS",
    "SECRET",
    "SECRETS",
    "TOKEN",
    "TOKENS",
    "KEY",
    "APIKEY",
    "CREDENTIAL",
    "CREDENTIALS",
    "AUTH",
    "DSN",
    "PRIVATE",
    "COOKIE",
    "SESSION",
    "SALT",
];

/// Splits an identifier into upper-cased segments.
/// `dbPassword` -> ["DB", "PASSWORD"], `API_KEY` -> ["API", "KEY"].
fn segments(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for ch in name.chars() {
        if !ch.is_ascii_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
            continue;
        }
        if ch.is_ascii_uppercase() && prev_lower && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        prev_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        cur.push(ch.to_ascii_uppercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Returns true if an env var name looks like it holds a secret.
pub fn is_sensitive_key(name: &str) -> bool {
    segments(name)
        .iter()
        .any(|s| SENSITIVE_SEGMENTS.contains(&s.as_str()))
}

/// Redacts a single env var value: whole value if the key is sensitive,
/// otherwise pattern-based redaction (catches `DATABASE_URL=postgres://u:p@h`).
pub fn redact_env_value(key: &str, value: &str) -> String {
    if is_sensitive_key(key) {
        REDACTED.to_string()
    } else {
        redact_text(value)
    }
}

/// Redacts `KEY=VALUE` pairs.
pub fn redact_env<'a, I>(pairs: I) -> Vec<(String, String)>
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    pairs
        .into_iter()
        .map(|(k, v)| (k.to_string(), redact_env_value(k, v)))
        .collect()
}

struct Rule {
    re: Regex,
    replacement: &'static str,
}

fn rules() -> &'static [Rule] {
    static RULES: OnceLock<Vec<Rule>> = OnceLock::new();
    RULES.get_or_init(|| {
        // (pattern, replacement). Order matters: broad multi-line blocks first.
        let specs: &[(&str, &str)] = &[
            // PEM private keys
            (
                r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
                REDACTED,
            ),
            // password=..., "api_key": "...", token: ...
            (
                r#"(?i)([A-Za-z0-9_.\-]*(?:password|passwd|pwd|secret|token|api[_\-]?key|access[_\-]?key|private[_\-]?key)[A-Za-z0-9_.\-]*["']?\s*[=:]\s*)("[^"]*"|'[^']*'|[^\s,;&"']+)"#,
                "${1}[REDACTED]",
            ),
            // Authorization: Bearer xxx
            (r"(?i)(bearer\s+)[A-Za-z0-9._~+/\-]+=*", "${1}[REDACTED]"),
            // scheme://user:password@host
            (
                r"([A-Za-z][A-Za-z0-9+.\-]*://[^:/\s@]+:)[^@\s/]+@",
                "${1}[REDACTED]@",
            ),
            // JWT
            (
                r"eyJ[A-Za-z0-9_\-]{5,}\.[A-Za-z0-9_\-]{5,}\.[A-Za-z0-9_\-]{5,}",
                REDACTED,
            ),
            // OpenAI / Anthropic style keys (sk-..., sk-proj-..., sk-ant-...)
            (r"\bsk-[A-Za-z0-9_\-]{16,}", REDACTED),
            // AWS access key id
            (r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", REDACTED),
            // Google API key
            (r"\bAIza[0-9A-Za-z_\-]{35}", REDACTED),
            // GitHub tokens
            (r"\bgh[pousr]_[A-Za-z0-9]{36,}", REDACTED),
            // TinyPanel API / MCP tokens (`tp_<alnum>`), leaving `tp-<hex>` sslip hostnames intact.
            (r"\btp_[A-Za-z0-9]{20,}\b", REDACTED),
            // TinyPanel one-time onboarding setup tokens (`tps_<alnum>`).
            (r"\btps_[A-Za-z0-9]{20,}\b", REDACTED),
            // GitHub PATs
            (r"\bgithub_pat_[A-Za-z0-9_]{22,}", REDACTED),
            // Slack tokens
            (r"\bxox[abprs]-[A-Za-z0-9\-]{10,}", REDACTED),
            // Telegram bot token
            (r"\b\d{8,10}:[A-Za-z0-9_\-]{35}\b", REDACTED),
        ];
        specs
            .iter()
            .map(|(p, r)| Rule {
                // Patterns are static and covered by tests; a failure here is a programming bug.
                re: Regex::new(p).expect("invalid built-in redaction regex"),
                replacement: r,
            })
            .collect()
    })
}

/// Redacts well-known secret patterns in free text (logs, file excerpts).
pub fn redact_text(text: &str) -> String {
    let mut out = text.to_string();
    for rule in rules() {
        out = rule.re.replace_all(&out, rule.replacement).into_owned();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_keys_by_segment() {
        for k in [
            "DB_PASSWORD",
            "API_KEY",
            "apiKey",
            "JWT_SECRET",
            "GITHUB_TOKEN",
            "aws.secret.key",
            "SENTRY_DSN",
            "MYSQL_ROOT_PASSWORD",
        ] {
            assert!(is_sensitive_key(k), "{k} should be sensitive");
        }
        for k in [
            "MONKEY",
            "KEYBOARD_LAYOUT",
            "PORT",
            "NODE_ENV",
            "PASSENGER_COUNT",
            "TZ",
        ] {
            assert!(!is_sensitive_key(k), "{k} should not be sensitive");
        }
    }

    #[test]
    fn env_values() {
        let out = redact_env([
            ("DB_PASSWORD", "hunter2"),
            ("PORT", "3000"),
            ("DATABASE_URL", "postgres://app:s3cr3t@db:5432/app"),
        ]);
        assert_eq!(out[0].1, REDACTED);
        assert_eq!(out[1].1, "3000");
        assert_eq!(out[2].1, "postgres://app:[REDACTED]@db:5432/app");
    }

    #[test]
    fn assignments_in_logs() {
        assert_eq!(
            redact_text("connecting with password=hunter2 host=db"),
            "connecting with password=[REDACTED] host=db"
        );
        assert_eq!(
            redact_text(r#"{"api_key": "abc123", "user": "bob"}"#),
            r#"{"api_key": [REDACTED], "user": "bob"}"#
        );
    }

    #[test]
    fn known_token_shapes() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        assert_eq!(redact_text(&format!("auth ok {jwt}")), "auth ok [REDACTED]");
        assert_eq!(
            redact_text("using sk-proj-abcdefghijklmnop1234"),
            "using [REDACTED]"
        );
        assert_eq!(
            redact_text("key AKIAIOSFODNN7EXAMPLE end"),
            "key [REDACTED] end"
        );
        assert_eq!(
            redact_text("Authorization: Bearer abc.def.ghi"),
            "Authorization: Bearer [REDACTED]"
        );
    }

    #[test]
    fn private_key_block() {
        let pem = "before\n-----BEGIN RSA PRIVATE KEY-----\nMIIEow\nabc\n-----END RSA PRIVATE KEY-----\nafter";
        assert_eq!(redact_text(pem), "before\n[REDACTED]\nafter");
    }

    #[test]
    fn plain_text_untouched() {
        let s = "Error: listen EADDRINUSE: address already in use :::3000";
        assert_eq!(redact_text(s), s);
    }

    #[test]
    fn tp_tokens_redacted_preserving_sslip_host() {
        let raw = "https://tp-a1b2c3d4.1-1-1-1.sslip.io/api/mcp/tp_AbCdEf0123456789GhIjKlMn";
        assert_eq!(
            redact_text(raw),
            "https://tp-a1b2c3d4.1-1-1-1.sslip.io/api/mcp/[REDACTED]"
        );
        assert_eq!(
            redact_text("bearer tp_0123456789abcdef0123456789 ok"),
            "bearer [REDACTED] ok"
        );
        assert_eq!(
            redact_text("https://tp-a1b2c3d4.1-1-1-1.sslip.io/k9x4m2p7q8w3?setup=tps_AbCdEf0123456789GhIjKlMn"),
            "https://tp-a1b2c3d4.1-1-1-1.sslip.io/k9x4m2p7q8w3?setup=[REDACTED]"
        );
    }
}
