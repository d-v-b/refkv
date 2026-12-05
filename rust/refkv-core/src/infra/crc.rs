//! The CRC-32C of a few bytes: a Zarr shard index's checksum, which a Zarr v3 store's parser checks
//! and refkv's virtual shards (`crate::project::shard`) write.

/// The CRC-32C (Castagnoli, reflected; RFC 3720 §B.4) of `b`, as the `crc32c` codec appends it:
/// bitwise, over an index of at most a few KiB a shard, so that the core keeps to its two
/// dependencies (the CLI's `crc32c` crate checksums the sources' ranges, which are large).
pub fn crc32c(b: &[u8]) -> u32 {
    !b.iter().fold(!0u32, |mut c, &x| {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
        }
        c
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32c_is_castagnolis() {
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
        assert_eq!(crc32c(b""), 0);
    }
}
