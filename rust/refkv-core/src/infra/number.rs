//! The numbers of binary files: an integer or a float of a number of bytes in a byte order, and a
//! float as JSON.

use serde_json::{json, Value as J};

/// An integer of `b` (1 to 8 bytes) in its byte order, signed or not.
pub fn int_of(b: &[u8], big: bool, signed: bool) -> i128 {
    let mut v: u64 = 0;
    for k in 0..b.len() {
        let byte = if big { b[k] } else { b[b.len() - 1 - k] };
        v = (v << 8) | byte as u64;
    }
    if signed && !b.is_empty() && b.len() < 16 {
        let bits = 8 * b.len() as u32;
        if bits < 64 && v >> (bits - 1) & 1 == 1 {
            return v as i128 - (1i128 << bits);
        }
        if bits == 64 {
            return v as i64 as i128;
        }
    }
    v as i128
}

/// A float of `b` (2, 4 or 8 bytes) as binary64.
pub fn float_of(b: &[u8], big: bool) -> f64 {
    let v = int_of(b, big, false) as u64;
    match b.len() {
        2 => half(v as u16),
        4 => f32::from_bits(v as u32) as f64,
        _ => f64::from_bits(v),
    }
}

/// An IEEE binary16 value as binary64.
fn half(h: u16) -> f64 {
    let (s, e, m) = ((h >> 15) as i32, ((h >> 10) & 0x1F) as i32, (h & 0x3FF) as f64);
    let v = match e {
        0 => m * 2f64.powi(-24),
        31 => {
            if m == 0.0 {
                f64::INFINITY
            } else {
                f64::NAN
            }
        }
        _ => (1.0 + m / 1024.0) * 2f64.powi(e - 15),
    };
    if s == 1 { -v } else { v }
}

/// A float of `b` (2, 4 or 8 bytes) as JSON: the Zarr v3 fill value encoding of the value
/// in its own width (formats/hdf5/spec.md §6
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>): a number,
/// "Infinity" or "-Infinity", "NaN" for the canonical NaN, and for −0 or any other NaN the
/// hex string of its bits, "0x" and 2 × width lowercase digits, most significant first.
pub fn float_json(b: &[u8], big: bool) -> J {
    let (bits, x) = (int_of(b, big, false) as u64, float_of(b, big));
    let canonical = match b.len() {
        2 => 0x7e00,
        4 => 0x7fc0_0000,
        _ => 0x7ff8_0000_0000_0000,
    };
    if (x == 0.0 && x.is_sign_negative()) || (x.is_nan() && bits != canonical) {
        json!(format!("0x{bits:0w$x}", w = 2 * b.len()))
    } else if x.is_nan() {
        json!("NaN")
    } else if x.is_infinite() {
        json!(if x > 0.0 { "Infinity" } else { "-Infinity" })
    } else {
        json!(x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Integers of each width and order, a binary16, and floats as Zarr fill values.
    #[test]
    fn numbers_decode() {
        assert_eq!(int_of(&[0xff, 0xfe], false, true), -257);
        assert_eq!(int_of(&[0xff, 0xfe], true, false), 0xfffe);
        assert_eq!(int_of(&[0xff; 8], false, true), -1);
        assert_eq!(half(0x3c00), 1.0);
        assert_eq!(half(0xc000), -2.0);
        assert_eq!(float_json(&f64::NAN.to_le_bytes(), false), json!("NaN"));
        assert_eq!(float_json(&[0x7f, 0xc0, 0, 1], true), json!("0x7fc00001"));
        assert_eq!(float_json(&[0, 0x7e], false), json!("NaN"));
        assert_eq!(float_json(&[0, 0xfe], false), json!("0xfe00"));
        assert_eq!(float_json(&(-0.0f64).to_le_bytes(), false), json!("0x8000000000000000"));
        assert_eq!(float_json(&f32::NEG_INFINITY.to_be_bytes(), true), json!("-Infinity"));
        assert_eq!(float_json(&0.5f32.to_le_bytes(), false), json!(0.5));
    }
}
