//! How refkv's plan cuts a McuStarts level's strip into chunks (formats/ndpi/spec.md §7
//! <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>): the plan chooses
//! each level's chunk size (`Grid::new`), and the projection (`src/formats/ndpi/project.rs`) writes
//! the chunks (`Grid::parts`). Both use the code here, so the payload the plan checks is the one the
//! projection writes.

use crate::formats::ndpi::{interval_ends, Header};
use crate::out::{payload_size, Part};
use crate::rules::{self, flag, num, Bound, Res};

/// The target chunk size.
const CHUNK: u64 = 1024;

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
               before: &Part, after: &Part, rules: &Bound) -> Res<Grid> {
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
    pub fn one_height(planes: &mut [(Grid, Part, Part)], rules: &Bound) -> Res<()> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::ndpi::{header, tests::jpeg};

    /// A strip of a 16 × 8 image of MCUs 8 × 8 and restart interval 1: two intervals.
    fn grid(starts: Vec<u64>, length: u64, w: u64) -> Res<Grid> {
        let h = jpeg(&[0x11], 1);
        let hd = header(&h, &crate::rules::defaults("ndpi"))?;
        Grid::new(100, length, w, 8, h, hd, starts, &Part::Data(1, 0, 2), &Part::Data(2, 0, 10), &crate::rules::defaults("ndpi"))
    }

    #[test]
    fn a_grid_cuts_the_intervals_into_chunks() {
        let g = grid(vec![40, 50], 60, 16).unwrap();
        assert_eq!((g.q, g.r, g.a, g.b, g.chunk_shape()), (2, 1, 2, 1, [3, 8, 16]));
        assert_eq!(g.ends, vec![48, 58]);
        let parts = g.parts(0, 0, 1, &Part::Data(1, 0, 2), &g.sof(1), &Part::Data(2, 0, 10));
        assert_eq!(parts[3..], [Part::Src(140, 8), Part::Lit(vec![0xFF, 0xD0]), Part::Src(150, 8), Part::Lit(vec![0xFF, 0xD9])]);
    }

    /// A grid of 128 × 128 intervals of `len` bytes, a whole chunk's worth, whose payloads
    /// are past the limit at its largest `b`, by more the longer its intervals.
    fn wide(len: u64) -> (Grid, Part, Part) {
        let h = jpeg(&[0x11], 1);
        let hd = header(&h, &crate::rules::defaults("ndpi")).unwrap();
        let (before, after) = (Part::Data(1, 0, 2), Part::Data(2, 0, 10));
        let n = 128 * 128;
        let starts: Vec<u64> = (0..n).map(|i| 40 + i * (len + 2)).collect();
        let g = Grid::new(100, 40 + n * (len + 2), 1024, 1024, h, hd, starts, &before, &after, &crate::rules::defaults("ndpi")).unwrap();
        (g, before, after)
    }

    #[test]
    fn a_levels_planes_get_one_chunk_height() {
        let (short, long) = (wide(1), wide(1 << 40));
        let (b_short, b_long) = (short.0.b, long.0.b);
        assert!(b_long < b_short && b_short < 128, "{b_long} {b_short}");
        // alike, they keep their chunk height
        let mut alike = [wide(1), wide(1)];
        Grid::one_height(&mut alike, &crate::rules::defaults("ndpi")).unwrap();
        assert_eq!((alike[0].0.b, alike[1].0.b), (b_short, b_short));
        // the plane of long intervals needs the smaller chunks, and the other follows it
        let mut unlike = [short, long];
        Grid::one_height(&mut unlike, &crate::rules::defaults("ndpi")).unwrap();
        assert_eq!((unlike[0].0.b, unlike[1].0.b), (b_long, b_long));
    }

    #[test]
    fn planes_whose_chunks_cannot_fit_are_rejected() {
        let h = jpeg(&[0x11], 1);
        let hd = header(&h, &crate::rules::defaults("ndpi")).unwrap();
        let (before, after) = (Part::Data(1, 0, 2), Part::Data(2, 0, 10));
        let mut g = Grid::new(100, 60, 16, 8, h, hd, vec![40, 50], &before, &after, &crate::rules::defaults("ndpi")).unwrap();
        g.a = 8191; // as many intervals across as a frame header holds: too many parts at b = 1
        let mut plane = [(g, before, after)];
        assert_eq!(
            Grid::one_height(&mut plane, &crate::rules::defaults("ndpi")).unwrap_err(),
            crate::error::Error::rejected("an NDPI chunk's reference payload exceeds 65519 bytes")
        );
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
        let hd = header(&h, &crate::rules::defaults("ndpi")).unwrap();
        let g = Grid::new(0, 60, 65536, 8, h, hd, vec![40], &Part::Data(1, 0, 2), &Part::Data(2, 0, 10), &crate::rules::defaults("ndpi"));
        assert_eq!(g.unwrap_err(), crate::error::Error::rejected("an NDPI chunk would be 65536 pixels wide, more than 65535"));
    }
}
