//! Text helpers the parsers share: bytes as Latin-1, as UTF-8 or else Latin-1 (as text, as a source
//! metadata member, or as either form, [`Text`]), as base64 and as hexadecimal, a text up to its
//! first NUL, an index in canonical decimal, and the grammar of a decimal number.

use serde::Serialize;
use serde_json::{Value as J, json};

/// Bytes as Latin-1 (ISO 8859-1) text: each byte the character of its value.
pub fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// Bytes as text: UTF-8 if valid, else Latin-1.
pub fn utf8_or_latin1(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => latin1(b),
    }
}

/// Bytes as a source metadata text (conventions §6
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#6-source-metadata-as-json>):
/// UTF-8 when valid, else {"latin1": ...}.
pub fn text_json(b: &[u8]) -> J {
    match std::str::from_utf8(b) {
        Ok(s) => json!(s),
        Err(_) => json!({"latin1": latin1(b)}),
    }
}

/// A fixed-size character field: its bytes up to the first NUL, as a text value
/// (conventions §6
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#6-source-metadata-as-json>):
/// UTF-8 if valid, else {"latin1": ...}.
pub fn json_text(b: &[u8]) -> J {
    text_json(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])
}

/// A decimal integer without leading zeros, below `limit`.
pub fn canonical_index(s: &str, limit: u64) -> bool {
    !s.is_empty() && s.len() <= 17 && s.bytes().all(|c| c.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
        && s.parse::<u64>().is_ok_and(|v| v < limit)
}

/// Whether `t` is a decimal number, whole: `[+-]?([0-9]+(\.[0-9]*)?|\.[0-9]+)([eE][+-]?[0-9]+)?`.
pub fn is_decimal(t: impl AsRef<[u8]>) -> bool {
    decimal_grammar(t.as_ref(), false)
}

/// Whether `t` is a decimal number with digits on both sides of its point, whole:
/// `[+-]?[0-9]+(\.[0-9]+)?([eE][+-]?[0-9]+)?`.
pub fn is_strict_decimal(t: impl AsRef<[u8]>) -> bool {
    decimal_grammar(t.as_ref(), true)
}

fn decimal_grammar(b: &[u8], strict: bool) -> bool {
    let mut i = 0;
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - s
    };
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let int_digits = digits(&mut i);
    let mut frac_digits = None;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        frac_digits = Some(digits(&mut i));
    }
    let ok = if strict {
        int_digits > 0 && frac_digits != Some(0)
    } else {
        int_digits > 0 || frac_digits.is_some_and(|n| n > 0)
    };
    if !ok {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == b.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_by_grammar() {
        // (text, a decimal, a strict decimal)
        for (t, loose, strict) in [
            ("1", true, true),
            ("-1.5", true, true),
            ("+2.5e-3", true, true),
            ("1.", true, false),
            (".5", true, false),
            ("1.e3", true, false),
            ("1E+7", true, true),
            (".", false, false),
            ("", false, false),
            ("-", false, false),
            ("1e", false, false),
            ("1e+", false, false),
            ("1.5x", false, false),
            (" 1", false, false),
            ("nan", false, false),
        ] {
            assert_eq!((is_decimal(t), is_strict_decimal(t)), (loose, strict), "{t:?}");
        }
        assert_eq!((latin1(&[0x41, 0xb5]), utf8_or_latin1(&[0xb5]), utf8_or_latin1("é".as_bytes())), ("A\u{b5}".into(), "\u{b5}".into(), "é".into()));
        assert_eq!((text_json(b"a"), text_json(&[0xff])), (json!("a"), json!({"latin1": "\u{ff}"})));
    }

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(&[0xff, 0xfe, 0xfd, 0xfc]), "//79/A==");
    }
}

/// Bytes as base64 (RFC 4648 §4, with padding).
pub fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                s.push(A[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// The bytes of a base64 string (RFC 4648 §4, with padding).
pub fn from_base64(s: &str) -> Option<Vec<u8>> {
    let digits = s.trim_end_matches('=');
    if s.len() % 4 != 0 || s.len() - digits.len() > 2 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut bits, mut have) = (0u32, 0u32);
    for c in digits.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(v);
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    Some(out)
}

/// Bytes as lowercase hexadecimal.
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The bytes of hexadecimal (`hex`), a pair of digits that is none left out.
pub fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).filter_map(|k| u8::from_str_radix(&s[2 * k..2 * k + 2], 16).ok()).collect()
}

/// Text of a source, as source metadata has it (conventions §6
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#6-source-metadata-as-json>,
/// `infra::text::text_json`): its UTF-8, or its ISO 8859-1 characters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Text {
    Utf8(String),
    Latin1 { latin1: String },
}

impl Text {
    /// The text of bytes `b`, as `infra::text::text_json` writes it.
    pub fn of(b: &[u8]) -> Text {
        match std::str::from_utf8(b) {
            Ok(s) => Text::Utf8(s.to_string()),
            Err(_) => Text::Latin1 { latin1: crate::infra::text::latin1(b) },
        }
    }

    /// Its characters, whichever form.
    pub fn as_str(&self) -> &str {
        match self {
            Text::Utf8(s) | Text::Latin1 { latin1: s } => s,
        }
    }

    /// Its UTF-8, if it is UTF-8.
    pub fn utf8(&self) -> Option<&str> {
        match self {
            Text::Utf8(s) => Some(s),
            Text::Latin1 { .. } => None,
        }
    }
}
