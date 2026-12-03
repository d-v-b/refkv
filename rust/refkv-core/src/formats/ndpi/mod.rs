//! What NDPI adds to TIFF (formats/ndpi/spec.md §7
//! <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>), beyond its
//! IFD layout (which `src/formats/tiff/` reads, as `Refinement` says): a level's strip is one JPEG
//! stream whose restart intervals McuStarts locates, and each chunk is a JPEG stream rebuilt from
//! the strip's header (its parts around SOF0 shared, a literal SOF0 of the chunk's size), `a × b`
//! intervals of the strip, and literal restart markers and EOI.
//!
//! The parser reads the header and checks it (`header`), and chooses each level's chunk size
//! (`Grid::new`); the projection (`src/formats/ndpi/project.rs`) writes the chunks (`Grid::parts`).
//! Both use the code here, so the payload the parser checks is the one the projection writes.
//!
//! As a refinement of TIFF (`tiff::refine`), NDPI describes the file itself (`describe.rs`, of the
//! types of `description.rs`), gives its images' restart intervals and JPEG XR samples to their
//! stored arrays (`stored.rs`), and makes refkv's plan of it (`plan.rs`).

use crate::array::{Chain, Grid as UnitGrid, Row};
use crate::formats::tiff::refine::{self, Claim, Described, HighWords, Ifds, Kept};
use crate::formats::tiff::stored::Image as StoredImage;
use crate::formats::tiff::Tiff;
use crate::infra::fed::Word;
use crate::ir::Ir;
use crate::out::{payload_size, Part};
use crate::parsed::Refined;
use crate::rules::{self, flag, num, text, Res, Rules};
use std::collections::HashMap;

mod describe;
pub mod description;
pub mod plan;
mod stored;

/// The largest chunk width or height a frame header holds, and the target chunk size.
pub const MAX_SIDE: u64 = 65535;
pub const CHUNK: u64 = 1024;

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
pub fn header(h: &[u8], rules: &Rules) -> Res<Header> {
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
/// The first bytes of a JPEG XR level's first stream read for its header, and the most read.
pub const STREAM_READ: u64 = 1024;
pub const MAX_STREAM_READ: u64 = 1 << 16;

/// The data type and samples of a JPEG XR pixel format the NDPI profile reads, by its GUID
/// (formats/ndpi/spec.md §3 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>):
/// Gray8, Gray16, 24bppBGR, 24bppRGB and 48bppRGB.
pub fn pixel_format(guid: &[u8; 16]) -> Option<(&'static str, u64)> {
    if guid[..15] != crate::infra::jpeg::WIC {
        return None;
    }
    Some(match guid[15] {
        0x08 => ("uint8", 1),
        0x0B => ("uint16", 1),
        0x0C | 0x0D => ("uint8", 3),
        0x15 => ("uint16", 3),
        _ => return None,
    })
}

/// A GUID as its bytes in hex, as stored.
pub fn hex(guid: &[u8; 16]) -> String {
    guid.iter().map(|b| format!("{b:02X}")).collect()
}

/// A JPEG XR stream's header: its pixel format's GUID, its width and its height.
pub type Stream = ([u8; 16], u64, u64);

/// What the first bytes `b` of a JPEG XR stream of `n` bytes say of its header (formats/ndpi/spec.md
/// §7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>): its pixel
/// format, width and height; None when there is none to read within `MAX_STREAM_READ` bytes;
/// Err the bytes from the start to read next.
pub fn stream(b: &[u8], n: u64) -> Result<Option<Stream>, u64> {
    let cap = n.min(MAX_STREAM_READ);
    match crate::infra::jpeg::jpegxr_header(&crate::infra::jpeg::Head { have: b, bound: cap }) {
        Ok(h) => Ok(h),
        Err(k) => Err(cap.min(k.max(2 * b.len() as u64))),
    }
}

/// What refkv's plan gives the projection of a McuStarts level's grid (`Grid::planned`): the
/// grid but its starts and ends, which the projection takes from the IR's McuStarts
/// (`Grid::from_planned`).
#[derive(Clone, Debug, serde::Serialize)]
pub struct Planned {
    pub strip: u64,
    pub q: u64,
    pub r: u64,
    pub a: u64,
    pub b: u64,
    /// the strip's bytes before its first restart interval, and where its SOF0 segment is in them
    pub header: Vec<u8>,
    pub sof: [usize; 2],
    pub mw: u64,
    pub mh: u64,
    pub restart: u64,
}

/// A McuStarts level's intervals and chunk grid. `starts` are offsets in the strip
/// (with McuStartsHighBytes); interval `i` is `[starts[i], ends[i])` of the strip.
#[derive(Clone, Debug)]
pub struct Grid {
    pub strip: u64,
    pub starts: Vec<u64>,
    pub ends: Vec<u64>,
    /// intervals per row and rows of intervals
    pub q: u64,
    pub r: u64,
    /// intervals across and down a chunk
    pub a: u64,
    pub b: u64,
    pub header: Vec<u8>,
    pub h: Header,
}

impl Grid {
    /// The chunk shape `[3, b × mh, a × R × mw]`.
    pub fn chunk_shape(&self) -> [u64; 3] {
        [3, self.b * self.h.mh, self.a * self.h.restart * self.h.mw]
    }

    /// Chunks down and across.
    pub fn chunks(&self) -> (u64, u64) {
        (self.r.div_ceil(self.b), self.q.div_ceil(self.a))
    }

    /// The header's SOF0 segment with the chunk's height and width (`b` intervals down).
    pub fn sof(&self, b: u64) -> Vec<u8> {
        let mut s = self.header[self.h.sof.0..self.h.sof.1].to_vec();
        s[5..7].copy_from_slice(&((b * self.h.mh) as u16).to_be_bytes());
        s[7..9].copy_from_slice(&((self.a * self.h.restart * self.h.mw) as u16).to_be_bytes());
        s
    }

    /// The header before and after SOF0, which every chunk shares (data sources).
    pub fn pieces(&self) -> (&[u8], &[u8]) {
        (&self.header[..self.h.sof.0], &self.header[self.h.sof.1..])
    }

    /// Chunk `(u, v)`'s parts at `b` intervals down: the shared header before SOF0, the
    /// chunk's SOF0, the header after it, then the intervals row by row (clamped at the
    /// image's edges), restart markers between them, and EOI.
    pub fn parts(&self, u: u64, v: u64, b: u64, before: &Part, sof: &[u8], after: &Part) -> Vec<Part> {
        let mut out = Vec::with_capacity(3 + 2 * (self.a * b) as usize);
        out.push(before.clone());
        out.push(Part::Lit(sof.to_vec()));
        out.push(after.clone());
        let mut t = 0u64;
        for y in 0..b {
            for x in 0..self.a {
                let i = ((u * b + y).min(self.r - 1) * self.q + (v * self.a + x).min(self.q - 1)) as usize;
                if t > 0 {
                    out.push(Part::Lit(vec![0xFF, 0xD0 + ((t - 1) % 8) as u8]));
                }
                out.push(Part::Src(self.strip + self.starts[i], self.ends[i] - self.starts[i]));
                t += 1;
            }
        }
        out.push(Part::Lit(vec![0xFF, 0xD9]));
        out
    }

    /// The largest `b` from 1 to `most` whose chunks' payloads are within the limit (1 when
    /// none is), with its largest payload, the header's pieces as `before` and `after`.
    fn fit(&self, most: u64, before: &Part, after: &Part) -> (u64, usize) {
        let mut b = most;
        loop {
            let largest = self.largest(b, before, after);
            if b == 1 || largest <= crate::out::MAX_PAYLOAD {
                return (b, largest);
            }
            b -= 1;
        }
    }

    /// The largest payload of a chunk at `b` intervals down.
    fn largest(&self, b: u64, before: &Part, after: &Part) -> usize {
        let sof = self.sof(b);
        let (down, across) = (self.r.div_ceil(b), self.q.div_ceil(self.a));
        let mut m = 0;
        for u in 0..down {
            for v in 0..across {
                m = m.max(payload_size(&self.parts(u, v, b, before, &sof, after)));
            }
        }
        m
    }

    /// The intervals of a strip of `length` bytes at `strip`, of an image `w × h`, its
    /// header `header` and McuStarts `starts` (`intervals` and `chunks` roles); `b` the largest
    /// from 1 to `min(r, 1024 / mh)` whose chunks' payloads are within the limit, with the
    /// header's pieces as `before` and `after`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(strip: u64, length: u64, w: u64, hgt: u64, header: Vec<u8>, h: Header, starts: Vec<u64>,
               before: &Part, after: &Part, rules: &Rules) -> Res<Grid> {
        let q = w.div_ceil(h.restart * h.mw);
        let r = hgt.div_ceil(h.mh);
        let ends = interval_ends(length, q, r, &starts);
        let matches = ends.is_some();
        let ends = ends.unwrap_or_default();
        let nonempty = starts.iter().zip(&ends).all(|(s, e)| e > s);
        rules.check("intervals", &mut rules::env([("matches", flag(matches)), ("nonempty", flag(nonempty))]))?;
        let a = q.min((CHUNK / (h.restart * h.mw)).max(1));
        let chunks = |width: u64, height: u64, payload: usize| {
            rules.check(
                "chunks",
                &mut rules::env([("width", num(width as f64)), ("height", num(height as f64)), ("payload", num(payload as f64))]),
            )
        };
        chunks(a * h.restart * h.mw, 0, 0)?;
        let mut g = Grid { strip, starts, ends, q, r, a, b: 1, header, h };
        let (b, largest) = g.fit(r.min(CHUNK / g.h.mh).max(1), before, after);
        g.b = b;
        chunks(g.a * g.h.restart * g.h.mw, b * g.h.mh, largest)?;
        Ok(g)
    }

    /// Gives the grids of one level's planes one `b`, as one chunk grid needs (formats/ndpi/spec.md §7
    /// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>): the largest,
    /// at most each grid's, for which every chunk of every plane is within the limit (the `chunks`
    /// role). A smaller `b` can make a larger chunk at the bottom edge, where intervals repeat, so
    /// each lowering checks every plane again. `b` falls at each pass, and stops at 1.
    pub fn one_height(planes: &mut [(Grid, Part, Part)], rules: &Rules) -> Res<()> {
        let mut b = planes.iter().map(|p| p.0.b).min().unwrap_or(1);
        let mut largest;
        loop {
            let mut next = b;
            largest = 0;
            for (g, before, after) in planes.iter() {
                let (fits, most) = g.fit(next, before, after);
                next = fits;
                largest = largest.max(most);
            }
            if next == b {
                break;
            }
            b = next;
        }
        for (g, _, _) in planes.iter_mut() {
            g.b = b;
            rules.check(
                "chunks",
                &mut rules::env([
                    ("width", num((g.a * g.h.restart * g.h.mw) as f64)),
                    ("height", num((b * g.h.mh) as f64)),
                    ("payload", num(largest as f64)),
                ]),
            )?;
        }
        Ok(())
    }

    /// What refkv's plan gives the projection of the grid (the starts are the IR's).
    pub fn planned(&self) -> Planned {
        Planned {
            strip: self.strip, q: self.q, r: self.r, a: self.a, b: self.b,
            header: self.header.clone(), sof: [self.h.sof.0, self.h.sof.1],
            mw: self.h.mw, mh: self.h.mh, restart: self.h.restart,
        }
    }

    /// The grid from its plan (`planned`) and the level's McuStarts as the IR holds them (`starts`,
    /// with McuStartsHighBytes), its strip being `length` bytes long.
    pub fn from_planned(p: &Planned, starts: Vec<u64>, length: u64) -> Grid {
        let ends = starts.iter().skip(1).map(|&s| s - 2).chain([length - 2]).collect();
        Grid {
            strip: p.strip,
            starts,
            ends,
            q: p.q,
            r: p.r,
            a: p.a,
            b: p.b,
            header: p.header.clone(),
            h: Header { sof: (p.sof[0], p.sof[1]), mw: p.mw, mh: p.mh, restart: p.restart },
        }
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

/// A shared byte string as a data source, numbered by first use: its range, the whole source.
pub fn piece(pieces: &mut Vec<Vec<u8>>, b: &[u8]) -> Part {
    let i = match pieces.iter().position(|p| p == b) {
        Some(i) => i,
        None => {
            pieces.push(b.to_vec());
            pieces.len() - 1
        }
    };
    Part::Data(i as u32 + 1, 0, b.len() as u64)
}

/// How an image is cut into chunks, but for the chunk height a McuStarts grid chooses: the
/// planes of one level must be cut alike to be one array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    /// by restart intervals, of `restart` MCUs of `mw` × `mh` pixels
    Intervals { restart: u64, mw: u64, mh: u64 },
    /// into chunks of a fixed height and width: tiles, or the whole image
    Fixed(u64, u64),
}

/// What the focal plane rule reads of an image, a main-chain IFD of positive Magnification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Image {
    pub magnification: f64,
    pub width: u64,
    pub height: u64,
    pub cut: Cut,
    /// its strip's frame can be given its size, or it has no frame to give it to
    pub framed: bool,
    /// its focal offset, in nanometers: None when absent, unreadable, or not read
    pub offset: Option<i64>,
}

/// The levels the images make (formats/ndpi/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Levels {
    /// each level's planes, indexes into the images, by ascending focal offset
    pub levels: Vec<Vec<usize>>,
    /// the focal offsets of every level's planes, when a level had more than one plane
    pub offsets: Option<Vec<i64>>,
    /// the images in no level, by index, each with its reason
    pub left_out: Vec<(usize, &'static str)>,
}

/// The planes of a Magnification's images `group`: those that can be one array, by ascending
/// offset. An image that is no plane is added to `left_out`.
fn planes(images: &[Image], group: &[usize], left_out: &mut Vec<(usize, &'static str)>) -> Vec<usize> {
    let first = &images[group[0]];
    let mut cut = None;
    let mut planes = Vec::with_capacity(group.len());
    for &i in group {
        let im = &images[i];
        let why = if !im.framed {
            Some("frame")
        } else if (im.width, im.height) != (first.width, first.height) {
            Some("size")
        } else if *cut.get_or_insert(im.cut) != im.cut {
            Some("chunks")
        } else {
            None
        };
        match why {
            Some(why) => left_out.push((i, why)),
            None => planes.push(i),
        }
    }
    // without any offset there is nothing to order them by: the first is the level
    let keep = if planes.iter().any(|&i| images[i].offset.is_some()) { None } else { planes.first().copied() };
    planes.retain(|&i| {
        let kept = images[i].offset.is_some() || keep == Some(i);
        if !kept {
            left_out.push((i, "no_offset"));
        }
        kept
    });
    planes.sort_by_key(|&i| images[i].offset); // stable: the first in the chain leads its equals
    let mut seen = None;
    planes.retain(|&i| {
        let duplicate = seen == Some(images[i].offset);
        seen = Some(images[i].offset);
        if duplicate {
            left_out.push((i, "duplicate"));
        }
        !duplicate
    });
    planes
}

/// The focal plane rule (formats/ndpi/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>): the images of one
/// Magnification are one level, in order of the Magnification's first image. When a level has
/// more than one plane, every level must have the same offsets for `z` to be one axis: the
/// offsets kept are those whose levels hold the most pixels (of equals, the earliest level's),
/// and the other levels are left out.
pub fn levels(images: &[Image]) -> Levels {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut of: HashMap<u64, usize> = HashMap::new();
    for (i, im) in images.iter().enumerate() {
        let g = *of.entry(im.magnification.to_bits()).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(i);
    }
    let mut left_out = Vec::new();
    let mut levels: Vec<Vec<usize>> = groups.iter().map(|g| planes(images, g, &mut left_out)).filter(|p| !p.is_empty()).collect();
    let mut offsets = None;
    if levels.iter().any(|l| l.len() > 1) {
        let set = |l: &[usize]| l.iter().map(|&i| images[i].offset).collect::<Vec<_>>();
        let mut pixels: HashMap<Vec<Option<i64>>, u128> = HashMap::new();
        for l in &levels {
            let im = &images[l[0]];
            *pixels.entry(set(l)).or_default() += im.width as u128 * im.height as u128 * l.len() as u128;
        }
        let mut best: Option<(Vec<Option<i64>>, u128)> = None;
        for l in &levels {
            let s = set(l);
            let p = pixels[&s];
            if best.as_ref().is_none_or(|b| p > b.1) {
                best = Some((s, p));
            }
        }
        let best = best.map(|b| b.0).unwrap_or_default();
        levels.retain(|l| {
            let same = set(l) == best;
            if !same {
                left_out.extend(l.iter().map(|&i| (i, "offsets")));
            }
            same
        });
        let kept: Vec<i64> = best.into_iter().flatten().collect();
        offsets = (!kept.is_empty()).then_some(kept);
    }
    left_out.sort_unstable();
    Levels { levels, offsets, left_out }
}

/// The step between `offsets` (at least two, ascending) when they are evenly spaced.
pub fn even_step(offsets: &[i64]) -> Option<i64> {
    let step = offsets.get(1)?.checked_sub(*offsets.first()?)?;
    offsets.windows(2).all(|w| w[1].checked_sub(w[0]) == Some(step)).then_some(step)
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

/// The NDPI profile's file run: a TIFF the TIFF parser found to be NDPI (formats/ndpi/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>), so hosts
/// never test for NDPI themselves. Its files are not sniffed: they are TIFFs.
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = crate::formats::tiff::description::Description;
    fn parser(&self, size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::of::<crate::formats::tiff::Tiff>(size)
    }
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = crate::formats::tiff::description::Description;
    type Plan = plan::NdpiPlan;
    fn plan(&self, _: &crate::ir::Ir, description: &crate::formats::tiff::description::Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        plan::plan(description)
    }
    fn write(&self, ir: &crate::ir::Ir, description: &crate::formats::tiff::description::Description, url: &str, _copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        crate::project::ndpi::project(ir, &plan, url)
    }
    /// A file refkv's plan rejects (`plan::plan`), before the run is done.
    fn admit(&self, ir: &crate::ir::Ir, description: &crate::formats::tiff::description::Description, chunking: &crate::out::Chunking) -> crate::error::Res<()> {
        crate::layouts::Convention::plan(self, ir, description, chunking).map(drop)
    }
    fn gives_ome_image(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SOI, SOF0 for a 16 × 32 image with the given sampling factors, DRI `r`, SOS.
    fn jpeg(factors: &[u8], r: u16) -> Vec<u8> {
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
        assert_eq!(header(h, crate::rules::of("ndpi")), Err(crate::error::Error::rejected(msg)));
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
            let got = header(&h, crate::rules::of("ndpi")).unwrap();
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
        for (last, want) in [(0x08, Some(("uint8", 1))), (0x0B, Some(("uint16", 1))), (0x0C, Some(("uint8", 3))),
                             (0x0D, Some(("uint8", 3))), (0x15, Some(("uint16", 3))), (0x11, None)] {
            let b = jxr(last, 896, 448);
            let (guid, w, h) = stream(&b, 1 << 20).unwrap().unwrap();
            assert_eq!((w, h, pixel_format(&guid)), (896, 448, want));
            assert!(hex(&guid).ends_with(&format!("{last:02X}")));
        }
        // the header continues past the bytes read: at least twice as many next, up to the stream
        let b = jxr(0x0B, 8, 8);
        assert_eq!(stream(&b[..16], 1 << 20), Err(32));
        assert_eq!(stream(&b[..16], 30), Err(30));
        // not a JPEG XR container, a size of 0, or a header past the stream's end: none
        assert_eq!(stream(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0, 0], 8), Ok(None));
        assert_eq!(stream(&jxr(0x0B, 0, 8), 1 << 20), Ok(None));
        assert_eq!(stream(&b[..20], 20), Ok(None));
    }

    /// A strip of a 16 × 8 image of MCUs 8 × 8 and restart interval 1: two intervals.
    fn grid(starts: Vec<u64>, length: u64, w: u64) -> Res<Grid> {
        let h = jpeg(&[0x11], 1);
        let hd = header(&h, crate::rules::of("ndpi"))?;
        Grid::new(100, length, w, 8, h, hd, starts, &Part::Data(1, 0, 2), &Part::Data(2, 0, 10), crate::rules::of("ndpi"))
    }

    #[test]
    fn a_grid_cuts_the_intervals_into_chunks() {
        let g = grid(vec![40, 50], 60, 16).unwrap();
        assert_eq!((g.q, g.r, g.a, g.b, g.chunk_shape()), (2, 1, 2, 1, [3, 8, 16]));
        assert_eq!(g.ends, vec![48, 58]);
        let parts = g.parts(0, 0, 1, &Part::Data(1, 0, 2), &g.sof(1), &Part::Data(2, 0, 10));
        assert_eq!(parts[3..], [Part::Src(140, 8), Part::Lit(vec![0xFF, 0xD0]), Part::Src(150, 8), Part::Lit(vec![0xFF, 0xD9])]);
    }

    /// An image of Magnification `m`, `w` × `w`, its chunk the whole image, at focal offset `o`.
    fn image(m: f64, w: u64, o: Option<i64>) -> Image {
        Image { magnification: m, width: w, height: w, cut: Cut::Fixed(w, w), framed: true, offset: o }
    }

    #[test]
    fn images_make_levels() {
        let (a, b, big, same) = (image(20.0, 64, Some(0)), image(5.0, 16, Some(0)), image(5.0, 40, None), image(5.0, 64, None));
        let at = |im: Image, o: i64| Image { offset: Some(o), ..im };
        // (images, levels, offsets, left out)
        type Case = (Vec<Image>, Vec<Vec<usize>>, Option<Vec<i64>>, Vec<(usize, &'static str)>);
        let cases: Vec<Case> = vec![
            // one image per Magnification: no axis, whatever the offsets, read or not
            (vec![a, at(b, 700)], vec![vec![0], vec![1]], None, vec![]),
            (vec![image(20.0, 64, None), image(5.0, 16, None)], vec![vec![0], vec![1]], None, vec![]),
            // planes in the chain's order, each with all its levels, ordered by offset
            (vec![at(a, 100), at(b, 100), at(a, -100), at(b, -100), at(a, 0), at(b, 0)],
             vec![vec![2, 4, 0], vec![3, 5, 1]], Some(vec![-100, 0, 100]), vec![]),
            // a coarse level with fewer planes is left out
            (vec![at(a, -1), at(a, 1), at(b, 0)], vec![vec![0, 1]], Some(vec![-1, 1]), vec![(2, "offsets")]),
            // the offsets with the most pixels win: one plane, so no axis, its levels kept
            (vec![at(a, 0), at(b, -1), at(b, 0), at(b, 1), image(1.0, 4, Some(0))], vec![vec![0], vec![4]], Some(vec![0]),
             vec![(1, "offsets"), (2, "offsets"), (3, "offsets")]),
            // even over the first image's, when a coarser level's planes hold more pixels
            (vec![at(a, 0), at(big, -1), at(big, 0), at(big, 1)], vec![vec![1, 2, 3]], Some(vec![-1, 0, 1]), vec![(0, "offsets")]),
            // of equal pixels, the earliest level's offsets
            (vec![at(a, 0), at(a, 1), at(same, 2), at(same, 3)], vec![vec![0, 1]], Some(vec![0, 1]),
             vec![(2, "offsets"), (3, "offsets")]),
            // a plane of another size, or cut otherwise, is left out, and the level is one plane
            (vec![a, image(20.0, 32, Some(1))], vec![vec![0]], None, vec![(1, "size")]),
            (vec![a, Image { cut: Cut::Intervals { restart: 4, mw: 16, mh: 16 }, offset: Some(1), ..a }], vec![vec![0]], None,
             vec![(1, "chunks")]),
            // a plane whose frame cannot be given its size is left out
            (vec![a, Image { framed: false, offset: Some(1), ..a }], vec![vec![0]], None, vec![(1, "frame")]),
            // and it still gives the level its size, so the levels keep decreasing
            (vec![Image { framed: false, ..a }, image(20.0, 32, Some(1))], vec![], None, vec![(0, "frame"), (1, "size")]),
            // no offset: the ones with one are the planes; of none, the first is the level
            (vec![at(a, 1), image(20.0, 64, None), at(a, 2)], vec![vec![0, 2]], Some(vec![1, 2]), vec![(1, "no_offset")]),
            (vec![image(20.0, 64, None), image(20.0, 64, None)], vec![vec![0]], None, vec![(1, "no_offset")]),
            // an offset used twice: the first in the chain
            (vec![at(a, 1), at(a, 2), at(a, 1)], vec![vec![0, 1]], Some(vec![1, 2]), vec![(2, "duplicate")]),
        ];
        for (images, want_levels, want_offsets, want_left_out) in cases {
            let got = levels(&images);
            assert_eq!(got.levels, want_levels, "{images:?}");
            assert_eq!(got.offsets, want_offsets, "{images:?}");
            assert_eq!(got.left_out, want_left_out, "{images:?}");
        }
    }

    #[test]
    fn even_offsets_have_a_step() {
        for (offsets, want) in [
            (&[-100i64, 0, 100][..], Some(100)),
            (&[5, 7][..], Some(2)),
            (&[-1000, 0, 3000][..], None),
            (&[0][..], None),
            (&[i64::MIN, 0, i64::MAX][..], None),
        ] {
            assert_eq!(even_step(offsets), want, "{offsets:?}");
        }
    }

    /// A grid of 128 × 128 intervals of `len` bytes, a whole chunk's worth, whose payloads
    /// are past the limit at its largest `b`, by more the longer its intervals.
    fn wide(len: u64) -> (Grid, Part, Part) {
        let h = jpeg(&[0x11], 1);
        let hd = header(&h, crate::rules::of("ndpi")).unwrap();
        let (before, after) = (Part::Data(1, 0, 2), Part::Data(2, 0, 10));
        let n = 128 * 128;
        let starts: Vec<u64> = (0..n).map(|i| 40 + i * (len + 2)).collect();
        let g = Grid::new(100, 40 + n * (len + 2), 1024, 1024, h, hd, starts, &before, &after, crate::rules::of("ndpi")).unwrap();
        (g, before, after)
    }

    #[test]
    fn a_levels_planes_get_one_chunk_height() {
        let (short, long) = (wide(1), wide(1 << 40));
        let (b_short, b_long) = (short.0.b, long.0.b);
        assert!(b_long < b_short && b_short < 128, "{b_long} {b_short}");
        // alike, they keep their chunk height
        let mut alike = [wide(1), wide(1)];
        Grid::one_height(&mut alike, crate::rules::of("ndpi")).unwrap();
        assert_eq!((alike[0].0.b, alike[1].0.b), (b_short, b_short));
        // the plane of long intervals needs the smaller chunks, and the other follows it
        let mut unlike = [short, long];
        Grid::one_height(&mut unlike, crate::rules::of("ndpi")).unwrap();
        assert_eq!((unlike[0].0.b, unlike[1].0.b), (b_long, b_long));
    }

    #[test]
    fn planes_whose_chunks_cannot_fit_are_rejected() {
        let h = jpeg(&[0x11], 1);
        let hd = header(&h, crate::rules::of("ndpi")).unwrap();
        let (before, after) = (Part::Data(1, 0, 2), Part::Data(2, 0, 10));
        let mut g = Grid::new(100, 60, 16, 8, h, hd, vec![40, 50], &before, &after, crate::rules::of("ndpi")).unwrap();
        g.a = 8191; // as many intervals across as a frame header holds: too many parts at b = 1
        let mut plane = [(g, before, after)];
        assert_eq!(
            Grid::one_height(&mut plane, crate::rules::of("ndpi")).unwrap_err(),
            crate::error::Error::rejected("an NDPI chunk's reference payload exceeds 65519 bytes")
        );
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

    #[test]
    fn mcu_starts_that_do_not_match_are_rejected() {
        assert_eq!(grid(vec![40], 60, 16).unwrap_err(), crate::error::Error::rejected("McuStarts does not match the strip's intervals"));
        assert_eq!(grid(vec![50, 40], 60, 16).unwrap_err(), crate::error::Error::rejected("McuStarts does not match the strip's intervals"));
    }

    #[test]
    fn an_empty_interval_is_rejected() {
        assert_eq!(grid(vec![40, 42], 60, 16).unwrap_err(), crate::error::Error::rejected("an NDPI restart interval is empty"));
    }

    #[test]
    fn a_chunk_wider_than_a_frame_header_is_rejected() {
        let h = jpeg(&[0x11], 8192);
        let hd = header(&h, crate::rules::of("ndpi")).unwrap();
        let g = Grid::new(0, 60, 65536, 8, h, hd, vec![40], &Part::Data(1, 0, 2), &Part::Data(2, 0, 10), crate::rules::of("ndpi"));
        assert_eq!(g.unwrap_err(), crate::error::Error::rejected("an NDPI chunk would be 65536 pixels wide, more than 65535"));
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
    fn view<'a>(&self, d: &'a Refined) -> crate::error::Res<crate::formats::tiff::plan::View<'a>> {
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
