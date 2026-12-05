//! The URL of an object of a store (spec/zarrify.md §1.4
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>): its key
//! percent-encoded after the store URL. The hosts list and read objects by it (`crate::host::urls`,
//! which holds the rest of the store URL rules), and the projections write it in references.

pub(crate) fn pct(data: &[u8], safe: impl Fn(u8) -> bool) -> String {
    let mut s = String::with_capacity(data.len());
    for &b in data {
        if safe(b) {
            s.push(b as char);
        } else {
            s += &format!("%{b:02X}");
        }
    }
    s
}

pub(crate) fn unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

/// The URL of the object with relative key `key` (spec/zarrify.md §1.4
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>): the store URL, then
/// the key's UTF-8 bytes, each but the unreserved ones and `!$&'()*+,;=:@/` percent-encoded.
pub fn object_url(store_url: &str, key: &str) -> String {
    store_url.to_string() + &pct(key.as_bytes(), |b| unreserved(b) || b"!$&'()*+,;=:@/".contains(&b))
}
