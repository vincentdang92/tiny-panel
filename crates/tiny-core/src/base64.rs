//! Pure-Rust RFC 4648 Base64 codec (no extra dependencies).

const ENCODE_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes bytes as standard RFC 4648 base64 with `=` padding.
pub fn encode(input: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(ENCODE_TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(ENCODE_TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(ENCODE_TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ENCODE_TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn decode_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// Decodes standard or URL-safe base64 (ignoring ASCII whitespace, optional `=` padding).
pub fn decode(input: &str) -> Result<Vec<u8>, String> {
    let mut vals: Vec<u8> = Vec::with_capacity(input.len());
    let mut saw_pad = false;
    for &b in input.as_bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            saw_pad = true;
            continue;
        }
        if saw_pad {
            return Err("Dữ liệu base64 không hợp lệ (ký tự sau dấu '=')".into());
        }
        let v = decode_val(b)
            .ok_or_else(|| format!("Dữ liệu base64 chứa ký tự không hợp lệ: '{}'", b as char))?;
        vals.push(v);
    }
    if vals.is_empty() {
        return Ok(Vec::new());
    }
    if vals.len() % 4 == 1 {
        return Err("Độ dài dữ liệu base64 không hợp lệ".into());
    }

    let mut out = Vec::with_capacity((vals.len() * 3) / 4);
    for chunk in vals.chunks(4) {
        let v0 = chunk[0] as u32;
        let v1 = chunk[1] as u32;
        out.push(((v0 << 2) | (v1 >> 4)) as u8);
        if chunk.len() >= 3 {
            let v2 = chunk[2] as u32;
            out.push((((v1 & 0x0f) << 4) | (v2 >> 2)) as u8);
            if chunk.len() == 4 {
                let v3 = chunk[3] as u32;
                out.push((((v2 & 0x03) << 6) | v3) as u8);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_standard_and_urlsafe_and_whitespace() {
        for sample in [
            b"".as_slice(),
            b"a",
            b"ab",
            b"abc",
            b"TinyPanel MCP v0.6.0!",
        ] {
            let enc = encode(sample);
            assert_eq!(decode(&enc).unwrap(), sample);
        }
        assert_eq!(decode(" SGVs\nbG8= \t").unwrap(), b"Hello");
        // URL-safe without padding
        let raw = vec![0xfb, 0xff, 0xbf];
        let std_enc = encode(&raw);
        let url_enc = std_enc
            .replace('+', "-")
            .replace('/', "_")
            .trim_end_matches('=')
            .to_string();
        assert_eq!(decode(&url_enc).unwrap(), raw);
        assert!(decode("@@@").is_err());
        assert!(decode("ab=c").is_err());
    }
}
