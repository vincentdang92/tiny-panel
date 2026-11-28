//! Request guard against DNS rebinding and cross-site requests.
//!
//! The panel is reachable only via allowed `Host` names, and any request that
//! carries an `Origin` header must come from an allowed host as well
//! (blocks CSRF and cross-site WebSocket hijacking from other websites).

pub const DEFAULT_ALLOWED_HOSTS: &[&str] = &["localhost", "127.0.0.1", "::1"];

/// `127.0.0.1:7878` -> `127.0.0.1`, `[::1]:7878` -> `::1`, lowercased.
pub fn host_without_port(h: &str) -> String {
    let h = h.trim();
    let host = if let Some(rest) = h.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        h.rsplit_once(':').map_or(h, |(host, _)| host)
    };
    host.to_ascii_lowercase()
}

/// `http://localhost:7878` -> `localhost`. `null` or malformed -> None.
pub fn origin_host(origin: &str) -> Option<String> {
    let rest = origin.split_once("://")?.1;
    let authority = rest.split('/').next()?;
    if authority.is_empty() {
        return None;
    }
    Some(host_without_port(authority))
}

pub fn is_allowed(host_header: Option<&str>, origin: Option<&str>, allowed: &[String]) -> bool {
    let host_ok = host_header
        .map(host_without_port)
        .is_some_and(|h| allowed.contains(&h));
    if !host_ok {
        return false;
    }
    match origin {
        None => true,
        Some(o) => origin_host(o).is_some_and(|h| allowed.contains(&h)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed() -> Vec<String> {
        DEFAULT_ALLOWED_HOSTS
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn hosts() {
        assert_eq!(host_without_port("127.0.0.1:7878"), "127.0.0.1");
        assert_eq!(host_without_port("[::1]:7878"), "::1");
        assert_eq!(host_without_port("LocalHost"), "localhost");
    }

    #[test]
    fn origins() {
        assert_eq!(
            origin_host("http://localhost:7878").as_deref(),
            Some("localhost")
        );
        assert_eq!(
            origin_host("https://evil.com/x").as_deref(),
            Some("evil.com")
        );
        assert_eq!(origin_host("null"), None);
    }

    #[test]
    fn guard_rules() {
        let a = allowed();
        assert!(is_allowed(Some("127.0.0.1:7878"), None, &a));
        assert!(is_allowed(
            Some("localhost:7878"),
            Some("http://localhost:7878"),
            &a
        ));
        assert!(!is_allowed(None, None, &a));
        assert!(!is_allowed(Some("attacker.com"), None, &a), "DNS rebinding");
        assert!(
            !is_allowed(Some("127.0.0.1:7878"), Some("https://evil.com"), &a),
            "CSRF"
        );
        assert!(!is_allowed(Some("127.0.0.1:7878"), Some("null"), &a));
    }
}
