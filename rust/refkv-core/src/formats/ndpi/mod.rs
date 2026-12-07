//! What NDPI adds to TIFF (formats/ndpi/spec.md §7
//! <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>), beyond its
//! IFD layout (which `src/formats/tiff/` reads, as `Refinement` says): a level's strip is one JPEG
//! stream whose restart intervals McuStarts locates, and each chunk is a JPEG stream rebuilt from
//! the strip's header (its parts around SOF0 shared, a literal SOF0 of the chunk's size), `a × b`
//! intervals of the strip, and literal restart markers and EOI.
//!
//! refkv's plan reads the header and checks it (`header`), and chooses each level's chunk size
//! (`plan::grid`), which the projection (`src/formats/ndpi/project.rs`) writes the chunks with.
//!
//! As a refinement of TIFF (`tiff::refine`), NDPI describes the file itself (`describe.rs`, of the
//! types of `description.rs`), gives its images' restart intervals and JPEG XR samples to their
//! stored arrays (`stored.rs`); refkv's plan of it is its projection's (`plan.rs`,
//! `crate::project::ndpi::plan`).

use crate::array::{Chain, Grid as UnitGrid, Row};
use crate::formats::tiff::refine::{self, Claim, Described, HighWords, Ifds, Kept};
use crate::formats::tiff::stored::Image as StoredImage;
use crate::formats::tiff::{Refine as _, Tiff};
use crate::infra::fed::Word;
use crate::ir::Ir;
use crate::parsed::Refined;
use crate::rules::{self, flag, num, text, Bound, Res};

pub(crate) mod describe;
pub mod description;
mod stored;

/// The largest chunk width or height a frame header holds.
pub const MAX_SIDE: u64 = 65535;

/// A strip's JPEG header, its first `M[0]` bytes: where its SOF0 segment is, the MCU's size
/// and the restart interval.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub sof: (usize, usize),
    pub mw: u64,
    pub mh: u64,
    pub restart: u64,
}

/// Reads and checks a strip's header (the `jpeg_segment` and `jpeg_header` roles): SOI, then
/// marker segments to SOS, which ends the header; one SOF0, baseline only, a DRI of 4 bytes.
pub fn header(h: &[u8], rules: &Bound) -> Res<Header> {
    let soi = h.len() >= 2 && h[..2] == [0xFF, 0xD8];
    let start = |done: bool, has_sof0: bool, restart: u64, sof0_ok: bool, sampling: bool| {
        rules.check(
            "jpeg_header",
            &mut rules::env([
                ("soi", flag(soi)),
                ("done", flag(done)),
                ("has_sof0", flag(has_sof0)),
                ("restart", num(restart as f64)),
                ("sof0_ok", flag(sof0_ok)),
                ("sampling", flag(sampling)),
            ]),
        )
    };
    start(false, false, 0, false, false)?;
    let (mut pos, mut sof, mut dri, mut sofs) = (2usize, None, 0u64, 0u64);
    loop {
        let whole0 = pos + 4 <= h.len() && h[pos] == 0xFF;
        let marker = if whole0 { h[pos + 1] } else { 0 };
        let length = if whole0 { u16::be_at(h, pos + 2) as usize } else { 0 };
        let end = pos + 2 + length;
        let whole = whole0 && length >= 2 && end <= h.len();
        rules.check(
            "jpeg_segment",
            &mut rules::env([
                ("whole", flag(whole)),
                ("marker", num(marker as f64)),
                ("hex", text(&format!("{marker:02X}"))),
                ("sofs", num(sofs as f64)),
                ("length", num(length as f64)),
                ("ends_header", flag(end == h.len())),
            ]),
        )?;
        match marker {
            0xC0 => {
                sofs += 1;
                sof = Some((pos, end));
            }
            0xDD => dri = u16::be_at(h, pos + 4) as u64,
            0xDA => break,
            _ => {}
        }
        pos = end;
    }
    let Some((a, b)) = sof else {
        start(true, false, dri, false, false)?;
        unreachable!("the schema rejects a header without SOF0");
    };
    let seg = &h[a..b];
    let nf = seg.get(9).copied().unwrap_or(0) as usize;
    let sof0_ok = nf > 0 && seg.len() == 10 + 3 * nf;
    let (mut hs, mut vs) = (0u64, 0u64);
    if sof0_ok {
        for k in 0..nf {
            hs = hs.max((seg[11 + 3 * k] >> 4) as u64);
            vs = vs.max((seg[11 + 3 * k] & 15) as u64);
        }
    }
    start(true, true, dri, sof0_ok, hs > 0 && vs > 0)?;
    Ok(Header { sof: (a, b), mw: 8 * hs, mh: 8 * vs, restart: dri })
}

/// The first bytes of a strip without McuStarts read for its frame header, and the most read.
pub const FRAME_READ: u64 = 1024;
pub const MAX_FRAME_READ: u64 = 1 << 20;

/// The frame header (SOF0) of a strip without McuStarts: where its height field is in the
/// strip (the width's follows it), the frame's height and width, and the MCU's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub at: u64,
    pub height: u64,
    pub width: u64,
    pub mw: u64,
    pub mh: u64,
}

impl Frame {
    /// Whether a `height` × `width` image needs as many MCU rows and columns as the frame, and
    /// a frame header holds its size.
    pub fn covers(&self, height: u64, width: u64) -> bool {
        height <= MAX_SIDE
            && width <= MAX_SIDE
            && height.div_ceil(self.mh) == self.height.div_ceil(self.mh)
            && width.div_ceil(self.mw) == self.width.div_ceil(self.mw)
    }
}

/// What the first bytes of a strip without McuStarts say of its frame header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scan {
    /// its SOF0 segment, well formed
    Frame(Frame),
    /// the header continues past them: its first `n` bytes are needed
    Need(u64),
    /// none: no SOI, a malformed segment, a marker that is not a segment's, or SOS or another
    /// SOFn before an SOF0, or a malformed SOF0
    None,
}

/// Scans the first bytes `b` of a strip without McuStarts (formats/ndpi/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>): SOI, then
/// marker segments (each an `FF`, the marker and a length of at least 2, after any `FF` fill
/// bytes) up to the first SOF0 segment. Unlike a McuStarts header (`header`), it never rejects.
pub fn frame(b: &[u8]) -> Scan {
    if b.len() < 2 {
        return Scan::Need(2);
    }
    if b[..2] != [0xFF, 0xD8] {
        return Scan::None;
    }
    let mut pos = 2usize;
    loop {
        while pos + 1 < b.len() && b[pos] == 0xFF && b[pos + 1] == 0xFF {
            pos += 1;
        }
        if pos + 4 > b.len() {
            return Scan::Need(pos as u64 + 4);
        }
        let (marker, length) = (b[pos + 1], u16::be_at(b, pos + 2) as usize);
        if b[pos] != 0xFF || length < 2 {
            return Scan::None;
        }
        let end = pos + 2 + length;
        match marker {
            0xC0 => {
                let Some(seg) = b.get(pos..end) else { return Scan::Need(end as u64) };
                let nf = seg.get(9).copied().unwrap_or(0) as usize;
                if nf == 0 || seg.len() != 10 + 3 * nf {
                    return Scan::None;
                }
                let factors = (0..nf).map(|k| seg[11 + 3 * k]);
                let (hs, vs) = factors.fold((0, 0), |(h, v), f| (h.max((f >> 4) as u64), v.max((f & 15) as u64)));
                if hs == 0 || vs == 0 {
                    return Scan::None;
                }
                let be = |i: usize| u16::be_at(seg, i) as u64;
                return Scan::Frame(Frame { at: pos as u64 + 5, height: be(5), width: be(7), mw: 8 * hs, mh: 8 * vs });
            }
            // a segment of the header: tables, application data, comments, DRI
            0xC4 | 0xC8 | 0xCC | 0xDB..=0xDF | 0xE0..=0xEF | 0xF0..=0xFD | 0xFE => pos = end,
            _ => return Scan::None,
        }
    }
}

/// Hamamatsu's Compression for JPEG XR (tifffile's `JPEGXR_NDPI`).
pub use crate::formats::tiff::stored::JPEGXR;
/// The first bytes of a JPEG XR level's first stream read for its header, and the most read (a
/// caller's lower budget `max_stream_read` refuses a header past it).
pub const STREAM_READ: u64 = 1024;
pub const MAX_STREAM_READ: u64 = 1 << 16;

/// The bits of each sample, all unsigned integers, and the samples of a JPEG XR pixel format the
/// NDPI profile reads, by its GUID
/// (formats/ndpi/spec.md §3 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>):
/// Gray8, Gray16, 24bppBGR, 24bppRGB and 48bppRGB.
pub fn pixel_format(guid: &[u8; 16]) -> Option<(u64, u64)> {
    if guid[..15] != crate::infra::jpeg::WIC {
        return None;
    }
    Some(match guid[15] {
        0x08 => (8, 1),
        0x0B => (16, 1),
        0x0C | 0x0D => (8, 3),
        0x15 => (16, 3),
        _ => return None,
    })
}

/// A GUID as its bytes in hex, as stored.
pub fn hex(guid: &[u8; 16]) -> String {
    guid.iter().map(|b| format!("{b:02X}")).collect()
}

/// A JPEG XR stream's header: its pixel format's GUID, its width and its height.
pub type Stream = ([u8; 16], u64, u64);

/// What the first bytes of a JPEG XR stream say of its header (`stream`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XrScan {
    /// its pixel format, width and height; None when there is none to read (another start, a
    /// missing or malformed entry, or bytes past the stream's end)
    Read(Option<Stream>),
    /// the header continues past them: its first `n` bytes are needed
    Need(u64),
    /// the header continues past the most bytes read for it
    Past,
}

/// What the first bytes `b` of a JPEG XR stream of `n` bytes say of its header (formats/ndpi/spec.md
/// §7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>), of which at
/// most `most` are read: `Need` the bytes from the start to read
/// next, at least twice as many as `b` up to `most` and the stream's end.
pub fn stream(b: &[u8], n: u64, most: u64) -> XrScan {
    let cap = n.min(most);
    let have = &b[..b.len().min(usize::try_from(cap).unwrap_or(usize::MAX))];
    match crate::infra::jpeg::jpegxr_header(&crate::infra::jpeg::Head { have, bound: n }) {
        Ok(h) => XrScan::Read(h),
        Err(k) if k > cap => XrScan::Past,
        Err(k) => XrScan::Need(cap.min(k.max(2 * b.len() as u64))),
    }
}

/// The ends of the intervals of a strip of `length` bytes that McuStarts `starts` locates, `q` a
/// row and `r` rows (formats/ndpi/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>): interval `i` is
/// `[starts[i], ends[i])` of the strip, without the 2-byte restart marker or EOI after it. None
/// where the starts are not `q × r` increasing offsets within the strip.
pub fn interval_ends(length: u64, q: u64, r: u64, starts: &[u64]) -> Option<Vec<u64>> {
    let matches = q.checked_mul(r).is_some_and(|n| n == starts.len() as u64)
        && starts.last().is_some_and(|&l| l < length)
        && starts.windows(2).all(|p| p[1] > p[0]);
    if !matches {
        return None;
    }
    starts[1..].iter().map(|&s| s.checked_sub(2)).chain([length.checked_sub(2)]).collect()
}

/// Unsigned integers of field type `typ`, little-endian.
pub fn uints(b: &[u8], typ: u16) -> Vec<u64> {
    let z = crate::formats::tiff::type_size(typ).unwrap_or(1) as usize;
    b.chunks_exact(z)
        .map(|c| match z {
            1 => c[0] as u64,
            2 => u16::le_at(c, 0) as u64,
            4 => u32::le_at(c, 0) as u64,
            _ => u64::le_at(c, 0),
        })
        .collect()
}

/// A tag's integer values as the IR holds them: its `value` element's, or, for an in-line
/// LONG or IFD of count 1, the value plus its `high` element's word times 2^32.
pub fn tag_values(ir: &Ir, value: u32, typ: u16, high: Option<u32>) -> Vec<u64> {
    let mut v = ir.value_bytes(value).map(|b| uints(b, typ)).unwrap_or_default();
    if let (Some(h), 1, true) = (high, v.len(), matches!(typ, 4 | 13)) {
        if let Some(hb) = ir.value_bytes(h) {
            v[0] += (u32::le_at(hb, 0) as u64) << 32;
        }
    }
    v
}

/// The NDPI profile's file run (formats/ndpi/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>): its
/// detector, which the chooser asks before TIFF's (the registry's `sniff` order), is the NDPI
/// test, and its parser the TIFF parser fixed to NDPI, which rejects a file the test does not
/// claim.
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = crate::formats::tiff::description::Description;
    /// The NDPI test ([`Refinement::claims_header`]) over the file's first 16 bytes and what the
    /// chooser read.
    fn probe(&self, p: &crate::formats::Probe<'_>) -> Claim {
        let head = &p.head[..p.head.len().min(16)];
        Refinement.claims_header(&refine::Header { head, size: p.size, fed: p.fed })
    }
    fn parser(&self, size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::of::<crate::formats::tiff::refine::Named<Refinement>>(size)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// SOI, SOF0 for a 16 × 32 image with the given sampling factors, DRI `r`, SOS.
    pub(crate) fn jpeg(factors: &[u8], r: u16) -> Vec<u8> {
        let mut sof = vec![8, 0, 16, 0, 32, factors.len() as u8];
        for (k, &f) in factors.iter().enumerate() {
            sof.extend([k as u8, f, 0]);
        }
        let mut sos = vec![factors.len() as u8];
        for k in 0..factors.len() {
            sos.extend([k as u8, 0]);
        }
        sos.extend([0, 0x3f, 0]);
        let mut h = vec![0xFF, 0xD8, 0xFF, 0xC0];
        h.extend(((2 + sof.len()) as u16).to_be_bytes());
        h.extend(sof);
        h.extend([0xFF, 0xDD, 0, 4]);
        h.extend(r.to_be_bytes());
        h.extend([0xFF, 0xDA]);
        h.extend(((2 + sos.len()) as u16).to_be_bytes());
        h.extend(sos);
        h
    }

    fn rejects(h: &[u8], msg: &str) {
        assert_eq!(header(h, &crate::rules::defaults("ndpi")), Err(crate::error::Error::rejected(msg)));
    }

    #[test]
    fn the_header_gives_the_mcu_size_and_restart_interval() {
        for (factors, mw, mh) in [
            (&[0x11u8, 0x11, 0x11][..], 8, 8),
            (&[0x21, 0x11, 0x11][..], 16, 8),
            (&[0x22, 0x11, 0x11][..], 16, 16),
            (&[0x12, 0x11, 0x11][..], 8, 16),
            (&[0x11][..], 8, 8),
        ] {
            let h = jpeg(factors, 4);
            let got = header(&h, &crate::rules::defaults("ndpi")).unwrap();
            assert_eq!((got.sof.0, got.mw, got.mh, got.restart), (2, mw, mh, 4));
            assert_eq!(&h[got.sof.0..got.sof.0 + 2], &[0xFF, 0xC0]);
        }
    }

    #[test]
    fn a_header_without_soi_is_rejected() {
        let mut h = jpeg(&[0x11], 4);
        h[1] = 0xD9;
        rejects(&h, "an NDPI strip does not start with a JPEG SOI marker");
    }

    #[test]
    fn a_truncated_header_is_rejected() {
        let h = jpeg(&[0x11], 4);
        rejects(&h[..h.len() - 3], "malformed JPEG header in an NDPI strip");
    }

    #[test]
    fn the_frame_is_the_first_sof0() {
        let h = jpeg(&[0x22, 0x11, 0x11], 4);
        // a fill byte and a comment before the SOF0 move it by 1 + 6 bytes
        let mut b = h[..2].to_vec();
        b.extend([0xFF, 0xFF, 0xFE, 0, 4, b'h', b'i']);
        b.extend(&h[2..]);
        let want = Frame { at: 2 + 7 + 5, height: 16, width: 32, mw: 16, mh: 16 };
        assert_eq!(frame(&b), Scan::Frame(want));
        assert_eq!(frame(&b[..12]), Scan::Need(13));
        assert_eq!(frame(&b[..5]), Scan::Need(7));
        assert!(want.covers(15, 17) && !want.covers(17, 32) && !want.covers(16, 33));
        let big = Frame { height: 65535, width: 16, ..want };
        assert!(!big.covers(65536, 16)); // as many MCU rows, but more than a frame header holds
    }

    #[test]
    fn a_strip_without_a_frame_has_none() {
        let h = jpeg(&[0x11], 4);
        assert_eq!(frame(&h[1..]), Scan::None); // no SOI
        let sos = [0xFF, 0xD8, 0xFF, 0xDA, 0, 2];
        assert_eq!(frame(&sos), Scan::None);
        let mut progressive = h.clone();
        progressive[3] = 0xC2;
        assert_eq!(frame(&progressive), Scan::None);
        let mut zero = h.clone();
        zero[2 + 4 + 7] = 0x01; // the component's sampling factors 0 × 1
        assert_eq!(frame(&zero), Scan::None);
    }

    #[test]
    fn a_second_sof0_is_rejected() {
        let h = jpeg(&[0x11], 4);
        let sof = h[2..2 + 2 + 11].to_vec();
        let mut two = h[..2].to_vec();
        two.extend(&sof);
        two.extend(&h[2..]);
        rejects(&two, "an NDPI strip has two SOF0 segments");
    }

    #[test]
    fn a_progressive_header_is_rejected() {
        let mut h = jpeg(&[0x11], 4);
        h[3] = 0xC2;
        rejects(&h, "an NDPI strip is not baseline JPEG (marker FFC2)");
    }

    #[test]
    fn a_dri_of_the_wrong_length_is_rejected() {
        let mut h = jpeg(&[0x11], 4);
        let at = h.windows(2).position(|w| w == [0xFF, 0xDD]).unwrap();
        h.splice(at + 2..at + 6, [0, 2]);
        rejects(&h, "malformed DRI segment in an NDPI strip");
    }

    #[test]
    fn an_sos_before_the_end_is_rejected() {
        let mut h = jpeg(&[0x11], 4);
        h.push(0);
        rejects(&h, "an NDPI strip's SOS does not end at McuStarts[0]");
    }

    #[test]
    fn a_header_without_restart_interval_is_rejected() {
        rejects(&jpeg(&[0x11], 0), "an NDPI strip has no SOF0 or no restart interval");
    }

    #[test]
    fn a_malformed_sof0_is_rejected() {
        let mut h = jpeg(&[0x11], 4);
        h[2 + 2 + 7] = 2; // two components, the bytes of one
        rejects(&h, "malformed SOF0 segment in an NDPI strip");
    }

    #[test]
    fn a_sampling_factor_of_0_is_rejected() {
        rejects(&jpeg(&[0x10], 4), "an NDPI strip has a sampling factor of 0");
    }

    /// A JPEG XR container of a `w` × `h` image of pixel format GUID `last` (after the common
    /// prefix): the header, an image directory of 3 entries, then the GUID.
    fn jxr(last: u8, w: u32, h: u16) -> Vec<u8> {
        let mut b = vec![0x49, 0x49, 0xBC, 0x01, 8, 0, 0, 0, 3, 0];
        let guid_at = 10 + 3 * 12 + 4;
        for (tag, typ, value) in [(0xBC01u16, 1u16, guid_at as u32), (0xBC80, 4, w), (0xBC81, 3, h as u32)] {
            b.extend(tag.to_le_bytes());
            b.extend(typ.to_le_bytes());
            b.extend((if typ == 1 { 16u32 } else { 1 }).to_le_bytes());
            b.extend(value.to_le_bytes());
        }
        b.extend([0; 4]); // the next directory's offset
        b.extend(crate::infra::jpeg::WIC);
        b.push(last);
        b
    }

    #[test]
    fn a_jpegxr_stream_header_gives_the_pixels() {
        for (last, want) in [(0x08, Some((8, 1))), (0x0B, Some((16, 1))), (0x0C, Some((8, 3))),
                             (0x0D, Some((8, 3))), (0x15, Some((16, 3))), (0x11, None)] {
            let b = jxr(last, 896, 448);
            let XrScan::Read(Some((guid, w, h))) = stream(&b, 1 << 20, 1 << 16) else { panic!("{last}") };
            assert_eq!((w, h, pixel_format(&guid)), (896, 448, want));
            assert!(hex(&guid).ends_with(&format!("{last:02X}")));
        }
        // the header continues past the bytes read: at least twice as many next, up to the stream
        let b = jxr(0x0B, 8, 8);
        assert_eq!(stream(&b[..16], 1 << 20, 1 << 16), XrScan::Need(32));
        assert_eq!(stream(&b[..16], 30, 1 << 16), XrScan::Need(30));
        // not a JPEG XR container, a size of 0, or a header past the stream's end: none
        assert_eq!(stream(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0, 0], 8, 1 << 16), XrScan::Read(None));
        assert_eq!(stream(&jxr(0x0B, 0, 8), 1 << 20, 1 << 16), XrScan::Read(None));
        assert_eq!(stream(&b[..20], 20, 1 << 16), XrScan::Read(None));
        // a header past the most bytes read for it, within the stream: past the budget, whatever
        // more of the stream is here; raised, the header is read
        assert_eq!(stream(&b, 1 << 20, 16), XrScan::Past);
        assert_eq!(stream(&b[..16], 1 << 20, 16), XrScan::Past);
        assert!(matches!(stream(&b, 1 << 20, 1 << 62), XrScan::Read(Some(_))));
    }

    #[test]
    fn an_interval_ends_two_bytes_before_the_next_starts() {
        assert_eq!(interval_ends(60, 2, 1, &[40, 50]), Some(vec![48, 58]));
        assert_eq!(interval_ends(60, 1, 2, &[2, 4]), Some(vec![2, 58]));
    }

    #[test]
    fn starts_of_another_count_have_no_ends() {
        assert_eq!(interval_ends(60, 3, 1, &[40, 50]), None);
        assert_eq!(interval_ends(60, u64::MAX, 2, &[40, 50]), None);
    }

    #[test]
    fn starts_that_do_not_increase_have_no_ends() {
        assert_eq!(interval_ends(60, 2, 1, &[40, 40]), None);
    }

    #[test]
    fn a_start_past_the_strip_has_no_ends() {
        assert_eq!(interval_ends(50, 2, 1, &[40, 50]), None);
    }

    #[test]
    fn a_start_with_no_room_for_a_marker_before_it_has_no_ends() {
        assert_eq!(interval_ends(60, 2, 1, &[0, 1]), None);
    }
}

// ---- the refinement of TIFF (formats/ndpi/spec.md §7
// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>)

/// The tags of NDPI's table (formats/ndpi/spec.md §2
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#2-the-source>), and the tags
/// NDPI adds to TIFF's layout tags (the tile tables' high bytes, McuStarts and
/// McuStartsHighBytes).
pub(crate) const TABLE: [u16; 23] = [
    256, 257, 258, 259, 262, 273, 277, 279, 282, 283, 296, 322, 323, 324, 325, 65324, 65325, 65420, 65421, 65422, 65423,
    65426, 65432,
];
/// The scalar tags of NDPI's table, whose first value its description holds (`describe.rs`).
pub(crate) const SCALARS: [u16; 16] = [256, 257, 259, 262, 273, 277, 279, 282, 283, 296, 322, 323, 65420, 65421, 65422, 65423];
const LAYOUT: [u16; 4] = [65324, 65325, 65426, 65432];
/// NDPI's IFD layout: TileOffsets' and TileByteCounts' high tables (OffsetHighBytes and
/// ByteCountHighBytes), and the tags whose values are the 32-bit values they store (those two,
/// and McuStartsHighBytes).
static HIGH_WORDS: HighWords = HighWords { tile_tables: [65324, 65325], stored: &[65324, 65325, 65432] };

/// The NDPI refinement of TIFF (its registry `chosen_by` is `tiff`): a little-endian magic-42
/// TIFF whose IFD at the u64 at bytes 4–11 has tag 65420, read in the layout with high words.
pub struct Refinement;

impl crate::formats::tiff::refine::Name for Refinement {
    const NAME: &'static str = "ndpi";
}

impl crate::formats::tiff::Refine for Refinement {
    /// The NDPI test (§7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>):
    /// the IFD at V, the u64 at bytes 4–11, of a little-endian classic TIFF, has tag 65420. Asks
    /// for a window at V, then for the IFD's entries the window did not hold.
    fn claims_header(&self, h: &refine::Header<'_>) -> Claim {
        if h.head.len() < 12 || h.head[..4] != *b"II*\0" {
            return Claim::No;
        }
        let v = u64::at(h.head, 4, true);
        if v < 16 || v.checked_add(2).is_none_or(|e| e > h.size) {
            return Claim::No;
        }
        let Some(c) = h.fed.get(v, 2) else { return Claim::Need(vec![h.window(v)]) };
        let n = u16::at(c, 0, true) as u64;
        if v + 2 + 12 * n > h.size {
            return Claim::No;
        }
        let Some(e) = h.fed.get(v + 2, 12 * n) else { return Claim::Need(vec![(v + 2, 12 * n)]) };
        if (0..n as usize).any(|i| u16::at(e, 12 * i, true) == 65420) { Claim::Yes } else { Claim::No }
    }
    fn ifds(&self) -> Ifds {
        Ifds::HighWords(&HIGH_WORDS)
    }
    fn table(&self, tag: u16) -> bool {
        TABLE.contains(&tag)
    }
    fn layout_tags(&self) -> &'static [u16] {
        &LAYOUT
    }
    fn codecs(&self) -> Option<&'static str> {
        Some("ndpi")
    }
    /// NDPI's own description (formats/ndpi/spec.md §7.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#71-the-description>).
    fn describe_file(&self, t: &Tiff) -> crate::error::Res<Described> {
        describe::describe(t)
    }
    /// Each IFD's `tiles`.
    fn finish_description(&self, d: &Refined, tiles: &[(Option<u32>, Option<u32>)]) -> crate::error::Res<Refined> {
        describe::finish(d, tiles)
    }
    fn remap_description(&self, d: &Refined, at: &dyn Fn(u32) -> u32) -> crate::error::Res<Refined> {
        describe::remap(d, at)
    }
    fn view<'a>(&self, d: &'a Refined) -> crate::error::Res<refine::View<'a>> {
        describe::view(d)
    }
    /// What the layout read of each image's stream.
    fn keep(&self, t: &Tiff) -> Option<Kept> {
        Some(stored::keep(t))
    }
    /// A JPEG XR image's samples, its first stream's.
    fn stream_samples(&self, t: &Tiff, k: usize) -> Option<(u64, u64)> {
        stored::stream_samples(t, k)
    }
    /// A JPEG strip's restart intervals, as McuStarts locates them.
    fn units_of_image(&self, t: &Tiff, k: usize, im: &StoredImage) -> Option<(Chain, (UnitGrid, Vec<Row>))> {
        stored::intervals_of_image(t, k, im)
    }
}
