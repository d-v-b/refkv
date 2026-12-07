//! What a chunk's size and filter mask say of the bytes it stores (formats/hdf5/spec.md §3.2
//! <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#32-chunks>): the chunks a filter
//! of the dataset's pipeline skipped. The parser reads those deflate skipped, and refkv's
//! convention frames the references of those it presents (`crate::project::hdf5_nodes`).

use super::{CHECKSUM, DEFLATE, FLETCHER32};

/// The bytes of a dataset's chunks that deflate skipped which the parser reads (for their
/// Adler-32s), past which their dataset is not presented (`filter_mask`), whatever the caller's
/// limits: a fixed bound, which no caller's value moves (formats/hdf5/spec.md §8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#83-checks>).
pub const SKIPPED_READ: u64 = 1 << 26;

/// A chunk as it is stored: its bytes before any checksum, and the filter that skipped it, if one
/// did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StoredChunk {
    pub stored: u64,
    pub skipped: Option<u64>,
}

/// Each chunk (its size and filter mask) of a dataset of `filters` whose chunks hold `bytes` bytes:
/// None for one no longer than its checksum, one that more than one filter but Fletcher32 skipped,
/// or one a filter skipped that does not store the chunk's bytes whole. None for all when the
/// chunks deflate skipped, which the parser reads, pass `budget` bytes.
pub fn stored_chunks(filters: &[u64], bytes: u128, chunks: impl Iterator<Item = (u64, u32)>, budget: u64) -> Option<Vec<Option<StoredChunk>>> {
    let bit = |id: u64| filters.iter().position(|&f| f == id).map_or(0u32, |k| 1 << k);
    let checksum = bit(FLETCHER32);
    let every = 1u32.checked_shl(filters.len() as u32).map_or(u32::MAX, |b| b - 1);
    let mut read = 0u64;
    let mut out = Vec::new();
    for (size, mask) in chunks {
        let trim = if checksum != 0 && mask & checksum == 0 { CHECKSUM } else { 0 };
        let rest = mask & every & !checksum;
        let chunk = if size <= trim {
            None
        } else if rest == 0 {
            Some(StoredChunk { stored: size - trim, skipped: None })
        } else {
            // one filter skipped, and all the chunk's bytes are there
            match filters.iter().copied().find(|&f| bit(f) == rest) {
                Some(f) if (size - trim) as u128 == bytes => {
                    if f == DEFLATE {
                        read = read.saturating_add(size - trim);
                    }
                    Some(StoredChunk { stored: size - trim, skipped: Some(f) })
                }
                _ => None,
            }
        };
        out.push(chunk);
    }
    (read <= budget).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::hdf5::{LZF, SHUFFLE};

    /// Chunks of 100 bytes of a pipeline of shuffle, deflate and Fletcher32.
    #[test]
    fn a_chunk_s_mask_names_the_filter_that_skipped_it() {
        let filters = [SHUFFLE, DEFLATE, FLETCHER32];
        let of = |stored, skipped| Some(StoredChunk { stored, skipped });
        let cases = [
            ((40, 0), of(36, None)),
            ((104, 0b010), of(100, Some(DEFLATE))),
            ((100, 0b110), of(100, Some(DEFLATE))),
            ((104, 0b001), of(100, Some(SHUFFLE))),
            // not whole; two filters; the checksum alone
            ((90, 0b010), None),
            ((104, 0b011), None),
            ((4, 0), None),
        ];
        let got = stored_chunks(&filters, 100, cases.iter().map(|c| c.0), 200).unwrap();
        assert_eq!(got, cases.iter().map(|c| c.1).collect::<Vec<_>>());
        assert_eq!(stored_chunks(&filters, 100, cases.iter().map(|c| c.0), 199), None);
        assert_eq!(stored_chunks(&[LZF], 100, [(100, 1)].into_iter(), 0), Some(vec![of(100, Some(LZF))]));
    }
}
