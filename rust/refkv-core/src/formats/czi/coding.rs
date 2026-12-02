//! CZI codec headers (formats/czi/spec.md §3.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#31-pixel-types-and-codecs>–§3.2
//! <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#32-conforming-and-unplaced-subblocks>,
//! formats/czi/spec.md §7.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#74-codec-headers>): a
//! subblock's coded size from the first 2^16 bytes of its data at most. The
//! readers are given the bytes read so far; one that needs more says how many
//! (`Err(n)`), and is run again with them.

use crate::infra::jpeg::{jpeg_frame_header, jpegxr_header, Head, Need, WIC};

pub const UNCOMPRESSED: i32 = 0;
pub const JPEG: i32 = 1;
pub const LZW: i32 = 2;
pub const LJPEG: i32 = 3;
pub const JPEGXR: i32 = 4;
pub const ZSTD0: i32 = 5;
pub const ZSTD1: i32 = 6;

/// (data type, samples p, bytes per pixel q)
pub fn pixel_type(pt: i32) -> Option<(&'static str, u64, u64)> {
    Some(match pt {
        0 => ("uint8", 1, 1),
        1 => ("uint16", 1, 2),
        2 => ("float32", 1, 4),
        3 => ("uint8", 3, 3),
        4 => ("uint16", 3, 6),
        8 => ("float32", 3, 12),
        9 => ("uint8", 4, 4),
        10 => ("complex64", 1, 8),
        11 => ("complex64", 3, 24),
        12 => ("int32", 1, 4),
        13 => ("float64", 1, 8),
        _ => return None,
    })
}

const BGR96: [u8; 16] = [0x8F, 0xD7, 0xFE, 0xE3, 0xDB, 0xE8, 0xCF, 0x4A, 0x84, 0xC1, 0xE9, 0x7F, 0x61, 0x36, 0xB3, 0x27];

fn jxr_format(pt: i32, guid: &[u8]) -> bool {
    let last = |b: u8| guid[..15] == WIC && guid[15] == b;
    match pt {
        0 => last(0x08),
        1 => last(0x0b),
        2 => last(0x11),
        3 => last(0x0c) || last(0x0d),
        4 => last(0x15),
        9 => last(0x0f),
        8 => guid == BGR96,
        _ => false,
    }
}

/// (header length, hi-lo flag) of a Zstd1 subblock's data.
fn zstd1_header(h: &Head) -> Result<Option<(u64, bool)>, Need> {
    let Some(b) = h.get(0, 1)? else { return Ok(None) };
    if b[0] == 1 {
        return Ok(Some((1, false)));
    }
    let Some(b) = h.get(0, 3)? else { return Ok(None) };
    if b[0] != 3 || b[1] != 1 {
        return Ok(None);
    }
    Ok(Some((3, b[2] & 1 != 0)))
}

/// The content size a zstd frame header at `at` declares.
fn zstd_content_size(h: &Head, at: u64) -> Result<Option<u64>, Need> {
    let Some(b) = h.get(at, 5)? else { return Ok(None) };
    if b[..4] != [0x28, 0xb5, 0x2f, 0xfd] {
        return Ok(None);
    }
    let d = b[4];
    if d & 0x08 != 0 || d & 0x03 != 0 {
        return Ok(None);
    }
    let single = d & 0x20 != 0;
    let n = match d >> 6 {
        0 => {
            if single {
                1
            } else {
                0
            }
        }
        1 => 2,
        2 => 4,
        _ => 8,
    };
    if n == 0 {
        return Ok(None);
    }
    let pos = at + 5 + if single { 0 } else { 1 };
    let Some(f) = h.get(pos, n)? else { return Ok(None) };
    let v = f.iter().rev().fold(0u64, |a, &x| (a << 8) | x as u64);
    Ok(Some(if n == 2 { v + 256 } else { v }))
}

/// Whether a zstd frame header at `at` declares no content size, and no dictionary: a frame whose
/// size only decoding it gives.
fn zstd_unsized(h: &Head, at: u64) -> Result<bool, Need> {
    let Some(b) = h.get(at, 5)? else { return Ok(false) };
    let d = b[4];
    Ok(b[..4] == [0x28, 0xb5, 0x2f, 0xfd] && d & 0x08 == 0 && d & 0x03 == 0 && d >> 6 == 0 && d & 0x20 == 0)
}

/// Whether a Zstd0 or Zstd1 subblock's data of `n` bytes is a frame (after a Zstd1 header, whose
/// hi-lo packing is only on Gray16 and Bgr48) that declares no content size and no dictionary:
/// it has no coded size, since only decoding it says how many bytes it holds, and is a
/// Zstandard frame all the same.
pub fn zstd_frame_unsized(pt: i32, comp: i32, n: u64, head: &Head) -> Result<bool, Need> {
    match comp {
        ZSTD0 => zstd_unsized(head, 0),
        ZSTD1 => match zstd1_header(head)? {
            Some((len, hilo)) if n > len && !(hilo && !(pt == 1 || pt == 4)) => zstd_unsized(head, len),
            _ => Ok(false),
        },
        _ => Ok(false),
    }
}

/// (width, height) of a JPEG stream's frame header, when `admits` its marker and precision and
/// it has `p` components.
fn jpeg_frame(h: &Head, p: u64, admits: impl Fn(u8, u8) -> bool) -> Result<Option<(u64, u64)>, Need> {
    let Some(f) = jpeg_frame_header(h)? else { return Ok(None) };
    let fits = admits(f.marker, f.precision) && f.height >= 1 && f.width >= 1 && f.components as u64 == p;
    Ok(fits.then_some((f.width, f.height)))
}

/// (width, height) of a lossless JPEG stream of one component whose samples decode to values of
/// `q` bytes.
fn lossless_frame(h: &Head, q: u64) -> Result<Option<(u64, u64)>, Need> {
    let bits = if q == 1 { 2..=8 } else { 9..=16 };
    jpeg_frame(h, 1, |m, precision| m == 0xC3 && bits.contains(&precision))
}

/// (ImageWidth, ImageHeight) of a JPEG XR file whose pixel format the pixel type admits.
fn jpegxr_size(h: &Head, pt: i32) -> Result<Option<(u64, u64)>, Need> {
    Ok(jpegxr_header(h)?.filter(|(guid, _, _)| jxr_format(pt, guid)).map(|(_, w, h)| (w, h)))
}

/// (coded width, coded height, form flag, header length) of a subblock whose
/// stored size is w × h and whose data is n bytes, or None when it has no coded
/// size. The form flag is Zstd1's hi-lo packing, or a JpgFile stream's being lossless; Err when its codec header needs more of the data than `head` holds.
pub fn coded_size(pt: i32, comp: i32, w: u64, h: u64, n: u64, head: &Head) -> Result<Option<(u64, u64, bool, u64)>, Need> {
    let Some((_, p, q)) = pixel_type(pt) else { return Ok(None) };
    let pixels = (w as u128) * (h as u128) * (q as u128);
    match comp {
        UNCOMPRESSED => Ok((n as u128 >= pixels).then_some((w, h, false, 0))),
        ZSTD0 => Ok((zstd_content_size(head, 0)?.map(|x| x as u128) == Some(pixels)).then_some((w, h, false, 0))),
        ZSTD1 => {
            let Some((len, hilo)) = zstd1_header(head)? else { return Ok(None) };
            if n <= len || (hilo && !(pt == 1 || pt == 4)) {
                return Ok(None);
            }
            Ok((zstd_content_size(head, len)?.map(|x| x as u128) == Some(pixels)).then_some((w, h, hilo, len)))
        }
        JPEG => {
            // a gray stream may be lossless, which Bio-Formats and czifile read under this value
            if p == 1 {
                if let Some((a, b)) = lossless_frame(head, q)? {
                    return Ok(Some((a, b, true, 0)));
                }
            }
            // Gray16 holds 12-bit samples, or nothing that decodes to its values
            let bits = if pt == 1 { 12 } else { 8 };
            Ok(jpeg_frame(head, p, |m, precision| matches!(m, 0xC0..=0xC2) && precision == bits)?.map(|(a, b)| (a, b, false, 0)))
        }
        LJPEG => Ok(lossless_frame(head, q)?.map(|(a, b)| (a, b, false, 0))),
        // nothing but the stream's first code says it is one: its size is known only by decoding it
        LZW => {
            let Some(b) = head.get(0, 2)? else { return Ok(None) };
            Ok((b[0] == 0x80 && b[1] & 0x80 == 0).then_some((w, h, false, 0)))
        }
        JPEGXR => Ok(jpegxr_size(head, pt)?.map(|(a, b)| (a, b, false, 0))),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame header with no content size field: the magic, a descriptor of no flags, and a
    /// window descriptor.
    const UNSIZED: [u8; 6] = [0x28, 0xb5, 0x2f, 0xfd, 0x00, 0x00];

    fn unsized_frame(pt: i32, comp: i32, data: &[u8]) -> bool {
        zstd_frame_unsized(pt, comp, data.len() as u64, &Head { have: data, bound: data.len() as u64 }).unwrap()
    }

    /// A frame that declares no content size and no dictionary is found under Zstd0, and under
    /// Zstd1 after a header of either form, with hi-lo packing on samples of 16 bits.
    #[test]
    fn a_frame_of_no_declared_size_is_found() {
        let after = |header: &[u8]| [header, &UNSIZED[..]].concat();
        assert!(unsized_frame(0, ZSTD0, &UNSIZED));
        assert!(unsized_frame(0, ZSTD1, &after(&[1])));
        assert!(unsized_frame(0, ZSTD1, &after(&[3, 1, 0])));
        assert!(unsized_frame(1, ZSTD1, &after(&[3, 1, 1])));
        assert!(unsized_frame(4, ZSTD1, &after(&[3, 1, 1])));
    }

    /// A frame that declares a content size is not one of no declared size; nor is one that
    /// names a dictionary or sets the reserved bit, bytes of another magic, a frame under
    /// another compression, a frame after a Zstd1 header of another form, a Zstd1 header with
    /// nothing after it, or hi-lo packing on samples of other than 16 bits.
    #[test]
    fn a_frame_that_declares_its_size_or_is_none_is_not_found() {
        let with = |descriptor: u8| [0x28, 0xb5, 0x2f, 0xfd, descriptor, 0x18, 0x00];
        for descriptor in [0x20, 0x40, 0x80, 0xc0, 0x01, 0x08] {
            assert!(!unsized_frame(0, ZSTD0, &with(descriptor)), "{descriptor:#x}");
        }
        assert!(!unsized_frame(0, ZSTD0, &[0x28, 0xb5, 0x2f, 0xfe, 0x00, 0x00]));
        assert!(!unsized_frame(0, UNCOMPRESSED, &UNSIZED));
        assert!(!unsized_frame(0, ZSTD1, &[&[2][..], &UNSIZED[..]].concat()));
        assert!(!unsized_frame(0, ZSTD1, &[1]));
        assert!(!unsized_frame(0, ZSTD1, &[&[3, 1, 1][..], &UNSIZED[..]].concat()));
    }
}
