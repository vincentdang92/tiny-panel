//! Minimal DER reader for TLS certificates.
//!
//! Extracts only `notAfter` from a DER-encoded X.509 certificate, so the agent can warn
//! before a certificate expires without pulling in a full X.509 parser.

/// Reads one DER TLV from the start of `buf`: `(tag, content, rest)`.
fn tlv(buf: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = buf.split_first()?;
    let (&len0, mut rest) = rest.split_first()?;
    let len = if len0 & 0x80 == 0 {
        usize::from(len0)
    } else {
        let n = usize::from(len0 & 0x7f);
        if n == 0 || n > 4 || rest.len() < n {
            return None;
        }
        let len = rest[..n]
            .iter()
            .fold(0usize, |acc, &b| (acc << 8) | usize::from(b));
        rest = &rest[n..];
        len
    };
    if rest.len() < len {
        return None;
    }
    Some((tag, &rest[..len], &rest[len..]))
}

const SEQUENCE: u8 = 0x30;
const INTEGER: u8 = 0x02;
const VERSION: u8 = 0xa0;
const UTC_TIME: u8 = 0x17;
const GENERALIZED_TIME: u8 = 0x18;

/// Returns the certificate's `notAfter` as a Unix timestamp (UTC), or `None` if `der`
/// is not a well-formed certificate.
pub fn cert_not_after(der: &[u8]) -> Option<i64> {
    let (tag, cert, _) = tlv(der)?;
    if tag != SEQUENCE {
        return None;
    }
    let (tag, tbs, _) = tlv(cert)?;
    if tag != SEQUENCE {
        return None;
    }
    let mut cur = tbs;
    // Optional explicit [0] version (absent in v1 certificates).
    if tlv(cur)?.0 == VERSION {
        cur = tlv(cur)?.2;
    }
    // serialNumber, signature algorithm, issuer.
    for expected in [INTEGER, SEQUENCE, SEQUENCE] {
        let (tag, _, rest) = tlv(cur)?;
        if tag != expected {
            return None;
        }
        cur = rest;
    }
    let (tag, validity, _) = tlv(cur)?;
    if tag != SEQUENCE {
        return None;
    }
    let (_, _, after_not_before) = tlv(validity)?;
    let (tag, not_after, _) = tlv(after_not_before)?;
    parse_time(tag, not_after)
}

/// Parses DER `UTCTime` (`YYMMDDHHMMSSZ`) or `GeneralizedTime` (`YYYYMMDDHHMMSSZ`).
fn parse_time(tag: u8, raw: &[u8]) -> Option<i64> {
    let s = std::str::from_utf8(raw).ok()?.strip_suffix('Z')?;
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r).and_then(|p| p.parse::<i64>().ok());
    let (year, off) = match (tag, s.len()) {
        // RFC 5280: YY >= 50 means 19YY, otherwise 20YY.
        (UTC_TIME, 12) => {
            let yy = num(0..2)?;
            (if yy >= 50 { 1900 + yy } else { 2000 + yy }, 2)
        }
        (GENERALIZED_TIME, 14) => (num(0..4)?, 4),
        _ => return None,
    };
    let month = num(off..off + 2)?;
    let day = num(off + 2..off + 4)?;
    let hour = num(off + 4..off + 6)?;
    let min = num(off + 6..off + 8)?;
    let sec = num(off + 8..off + 10)?;
    let valid =
        (1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24 && min < 60 && sec < 61;
    if !valid {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + min * 60 + sec)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (H. Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Formats a Unix timestamp as a UTC date `dd/mm/yyyy` (Vietnamese order).
pub fn format_date_vi(ts: i64) -> String {
    let z = ts.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{day:02}/{month:02}/{year}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn der(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        let len = content.len();
        if len < 0x80 {
            out.push(len as u8);
        } else if len <= 0xff {
            out.extend([0x81, len as u8]);
        } else {
            out.extend([0x82, (len >> 8) as u8, len as u8]);
        }
        out.extend_from_slice(content);
        out
    }

    fn cert(with_version: bool, not_before: (u8, &str), not_after: (u8, &str)) -> Vec<u8> {
        let mut tbs = Vec::new();
        if with_version {
            tbs.extend(der(VERSION, &der(INTEGER, &[2])));
        }
        tbs.extend(der(INTEGER, &[0x01, 0x23, 0x45]));
        tbs.extend(der(SEQUENCE, &der(0x06, &[0x2a, 0x86, 0x48])));
        // Issuer long enough to force a long-form length.
        tbs.extend(der(SEQUENCE, &[0x31; 200]));
        let mut validity = der(not_before.0, not_before.1.as_bytes());
        validity.extend(der(not_after.0, not_after.1.as_bytes()));
        tbs.extend(der(SEQUENCE, &validity));
        tbs.extend(der(SEQUENCE, b"subject"));
        let mut body = der(SEQUENCE, &tbs);
        body.extend(der(SEQUENCE, b"sigalg"));
        body.extend(der(0x03, b"sig"));
        der(SEQUENCE, &body)
    }

    #[test]
    fn civil_days_known_dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 1, 1), 10_957);
        assert_eq!(days_from_civil(2024, 2, 29), 19_782);
        assert_eq!(format_date_vi(0), "01/01/1970");
        assert_eq!(format_date_vi(19_782 * 86_400 + 3_600), "29/02/2024");
        assert_eq!(format_date_vi(1_798_761_599), "31/12/2026");
    }

    #[test]
    fn reads_not_after_utc_and_generalized() {
        let c = cert(
            true,
            (UTC_TIME, "260101000000Z"),
            (UTC_TIME, "270315120000Z"),
        );
        let expected = days_from_civil(2027, 3, 15) * 86_400 + 12 * 3_600;
        assert_eq!(cert_not_after(&c), Some(expected));

        let c = cert(
            false,
            (UTC_TIME, "990101000000Z"),
            (GENERALIZED_TIME, "20501231235959Z"),
        );
        let expected = days_from_civil(2050, 12, 31) * 86_400 + 86_399;
        assert_eq!(cert_not_after(&c), Some(expected));

        // UTCTime years >= 50 are 19xx.
        let c = cert(
            true,
            (UTC_TIME, "500101000000Z"),
            (UTC_TIME, "991231000000Z"),
        );
        assert_eq!(
            cert_not_after(&c),
            Some(days_from_civil(1999, 12, 31) * 86_400)
        );
    }

    #[test]
    fn reads_real_lets_encrypt_certificate() {
        // Leaf certificate served by letsencrypt.org (fetched 2026-12-18).
        // Python's ssl module reports notAfter = "Mar  7 18:53:15 2027 GMT" = 1804445595.
        let der = include_bytes!("../testdata/letsencrypt-org.der");
        assert_eq!(cert_not_after(der), Some(1_804_445_595));
        assert_eq!(format_date_vi(1_804_445_595), "07/03/2027");
    }

    #[test]
    fn rejects_malformed_input() {
        assert_eq!(cert_not_after(&[]), None);
        assert_eq!(cert_not_after(&[0x30, 0x82, 0xff]), None);
        assert_eq!(cert_not_after(b"not a certificate"), None);
        let good = cert(
            true,
            (UTC_TIME, "260101000000Z"),
            (UTC_TIME, "270101000000Z"),
        );
        assert_eq!(cert_not_after(&good[..good.len() / 2]), None);
        for bad in [
            "271301000000Z",
            "27010100000Z",
            "2701010000+0Z",
            "270101000000",
        ] {
            let c = cert(true, (UTC_TIME, "260101000000Z"), (UTC_TIME, bad));
            assert_eq!(cert_not_after(&c), None, "{bad}");
        }
    }
}
