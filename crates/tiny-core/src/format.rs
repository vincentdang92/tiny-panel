//! Human-friendly formatting (Vietnamese where user-facing).

/// Percentage of `used` over `total`, 0 when total is 0.
pub fn percent(used: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        (used as f64 / total as f64 * 100.0) as f32
    }
}

/// Binary (IEC) units: `1536` -> `1.5 KiB`.
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{v:.1} {}", UNITS[i])
}

/// Coarse Vietnamese duration: `3 ngày 4 giờ`, `5 giờ 2 phút`, `12 phút`, `30 giây`.
pub fn human_duration_vi(secs: u64) -> String {
    let d = secs / 86_400;
    let h = (secs % 86_400) / 3_600;
    let m = (secs % 3_600) / 60;
    let s = secs % 60;
    if d > 0 {
        format!("{d} ngày {h} giờ")
    } else if h > 0 {
        format!("{h} giờ {m} phút")
    } else if m > 0 {
        format!("{m} phút")
    } else {
        format!("{s} giây")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes() {
        assert_eq!(human_bytes(0), "0 B");
        assert_eq!(human_bytes(1023), "1023 B");
        assert_eq!(human_bytes(1024), "1.0 KiB");
        assert_eq!(human_bytes(1536), "1.5 KiB");
        assert_eq!(human_bytes(1 << 30), "1.0 GiB");
    }

    #[test]
    fn durations() {
        assert_eq!(human_duration_vi(30), "30 giây");
        assert_eq!(human_duration_vi(12 * 60 + 5), "12 phút");
        assert_eq!(human_duration_vi(5 * 3600 + 120), "5 giờ 2 phút");
        assert_eq!(human_duration_vi(3 * 86_400 + 4 * 3600), "3 ngày 4 giờ");
    }

    #[test]
    fn percents() {
        assert_eq!(percent(1, 0), 0.0);
        assert_eq!(percent(50, 200), 25.0);
    }
}
