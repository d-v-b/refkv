//! refkv's plan of an NDPI image (formats/ndpi/spec.md §3
//! <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>, §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image>): the decisions of
//! refkv's convention, made from NDPI's description of the file (`description.rs`) and nothing
//! else: the levels and their focal planes, each plane's chunks (its tiles, its strip, or its
//! restart intervals), the pixels' data type and codec, the scales and the position. The plan is
//! public data (`NdpiPlan`), which the projection (`src/formats/ndpi/project.rs`) reads by field.
//! It is made over TIFF's plan's `Src` (`tiff::plan`), with NDPI's tables and source model, its
//! every IFD the main chain, and reads what TIFF's description does not hold of NDPI's from NDPI's
//! own.

pub mod grid;

use crate::formats::ndpi::description::{EntryElements, McuStarts, NdpiFile, Stream, TileTables};
use crate::formats::ndpi::describe::NVals;
use grid::{piece, Grid, Planned};
use crate::error::Error;
use crate::expr::V;
use crate::formats::tiff::description::Description;
use crate::project::tiff::plan::{done, Coord, Geometry, Src};
use crate::formats::tiff::{Got, Stop, Typed, MAX_SAFE};
use crate::rules::{self, flag, int, num, text};
use serde::Serialize;
use serde_json::{json, Value as J};
use std::collections::{BTreeMap, HashMap, HashSet};

// ---- the choice of levels and focal planes (formats/ndpi/spec.md §3
// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>)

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
        // the pixels of each set of offsets, a total of any size counted as at most u128::MAX
        let mut pixels: HashMap<Vec<Option<i64>>, u128> = HashMap::new();
        for l in &levels {
            let im = &images[l[0]];
            let held = (im.width as u128).saturating_mul(im.height as u128).saturating_mul(l.len() as u128);
            let total = pixels.entry(set(l)).or_default();
            *total = total.saturating_add(held);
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

/// refkv's plan of an NDPI image (formats/ndpi/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>, §4
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image>).
#[derive(Clone, Debug, Serialize)]
pub struct NdpiPlan {
    pub ifds: usize,
    pub axes: Vec<&'static str>,
    /// the samples' data type, their count and the codec: of the JPEG XR streams' pixel format,
    /// else 8-bit RGB JPEG's
    pub data_type: &'static str,
    pub samples: u64,
    pub codec: &'static str,
    /// the Fluorescence a single channel is labeled with
    pub label: Option<String>,
    /// the root's source metadata: level 0's acquisition tags and what is kept of the focal planes
    pub own: serde_json::Map<String, J>,
    #[serde(flatten)]
    pub geometry: Geometry,
    pub levels: Vec<NdpiLevel>,
}

/// An NDPI level: its size, its planes (one, or one per focal plane), and each plane's IFD
/// element, the key of its stored array's description.
#[derive(Clone, Debug, Serialize)]
pub struct NdpiLevel {
    pub w: u64,
    pub h: u64,
    pub planes: Vec<NdpiPlane>,
    pub declared_by: Vec<u32>,
}

/// An NDPI plane's chunks: a JPEG XR level's tiles, or its strip, each a chunk of `tw` × `th`;
/// or a JPEG level's strip, whole (with the level's size spliced into its frame header at
/// `frame`, when the frame's differs) or cut into chunks of its restart intervals (`grid`, with
/// the IR's elements of McuStarts and McuStartsHighBytes).
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum NdpiPlane {
    Jpegxr {
        tw: u64,
        th: u64,
        strip: u64,
        length: u64,
        /// the IFD of a tiled level, by index in the description
        tiles_ifd: Option<usize>,
        /// of a tiled level, the element of its IFD's tiles (None: it has none)
        #[serde(skip_serializing_if = "Option::is_none")]
        tiles: Option<Option<u32>>,
    },
    Jpeg {
        strip: u64,
        length: u64,
        starts: Option<EntryElements>,
        high: Option<EntryElements>,
        grid: Option<Planned>,
        frame: Option<u64>,
    },
}

/// refkv's plan of the NDPI image a description describes (NDPI's own, `describe.rs`): its
/// levels, each with its planes' chunks and the IFDs that declare them, its axes, its pixels' data
/// type and codec, its scales, units and translation, and its root's source metadata. An error
/// for an input the convention rejects, with the profile's message, or past a budget of the
/// caller's `limits` (those the parse kept, `crate::ir::Ir::limits`).
pub fn plan(description: &Description, limits: &crate::limits::Limits) -> crate::error::Res<NdpiPlan> {
    let Description::Refined(r) = description else { return Err(Error::internal("an NDPI's plan of a description that is not NDPI's")) };
    let file = r.description.get::<NdpiFile>()?;
    let mut s = Src::of(description, Some(&crate::formats::ndpi::Refinement), rules::bound("ndpi", limits))?;
    // an NDPI's tree is its main chain, every IFD of its description
    s.chain = (0..s.ifds.len()).collect();
    done(Planner { s, file }.derive())
}

/// The file an NDPI's description describes, as its plan reads it: TIFF's plan's view of it
/// (`s`), and NDPI's own description (`file`), whose images TIFF's view does not hold.
struct Planner<'a> {
    s: Src<'a>,
    file: &'a NdpiFile,
}

impl Planner<'_> {
    /// IFD `k`'s tags of NDPI's table (those of `only`, or all), as the description holds them:
    /// a scalar's first value, an array's every value; with `check`, an integer tag's values are
    /// checked (the `values` role).
    fn nload(&self, k: usize, only: Option<&[u16]>, _need: &mut Vec<(u64, u64)>, check: bool) -> crate::error::Res<NVals> {
        let mut out = NVals::new();
        for (tag, e) in &self.s.ifds[k].tags {
            let tag = *tag;
            if !crate::formats::ndpi::TABLE.contains(&tag) || only.is_some_and(|o| !o.contains(&tag)) {
                continue;
            }
            let v = match e.typ {
                1 | 3 | 4 | 13 | 16 | 18 => {
                    let v = e.value.unsigned();
                    if check {
                        let safe = v.iter().all(|&x| x <= MAX_SAFE);
                        self.s.rules.check("values", rules::env([("tag", int(tag as i128)), ("safe", flag(safe))]))?;
                    }
                    Typed::Ints(v)
                }
                8 | 9 => Typed::Signed(e.value.signed()),
                11 | 12 => Typed::Floats(e.value.floats()),
                5 => Typed::Rats(e.value.pairs()),
                _ => return Err(Error::internal("an NDPI tag of an unexpected type")),
            };
            out.insert(tag, v);
        }
        Ok(out)
    }

    /// A tag's first value, or the `required` role's rejection naming it.
    fn nreq(&self, m: &NVals, tag: u16, what: &str) -> crate::error::Res<f64> {
        match m.get(&tag).and_then(|v| v.first()) {
            Some(x) => Ok(x),
            None => {
                self.s.rules.check("required", rules::env([("what", text(what)), ("present", flag(false))]))?;
                Ok(0.0)
            }
        }
    }

    fn nint(m: &NVals, tag: u16) -> Option<u64> {
        m.get(&tag).and_then(|v| v.ints()).and_then(|v| v.first().copied())
    }

    /// What the description holds of IFD `k`'s image.
    fn image(&self, k: usize) -> Option<&crate::formats::ndpi::description::NdpiImage> {
        self.file.ifds[k].image.as_ref()
    }

    /// An image's stream header, as the description holds it.
    fn stream(&self, k: usize) -> Option<&Stream> {
        self.image(k)?.stream.as_ref()
    }

    /// An image's tiles with their high bytes, as the description holds them.
    fn ndpi_tiles(&self, k: usize) -> Option<&TileTables> {
        self.image(k)?.tile_tables.as_ref()
    }

    /// A JPEG XR image's first stream, `[offset, length]`.
    fn ndpi_first(&self, k: usize) -> Option<(u64, u64)> {
        match self.stream(k)? {
            Stream::Jpegxr { first: Some([o, c]), .. } => Some((*o, *c)),
            _ => None,
        }
    }

    /// A JPEG XR image's first stream's header: its pixel format, width and height.
    fn ndpi_stream(&self, k: usize) -> Option<crate::formats::ndpi::Stream> {
        match self.stream(k)? {
            Stream::Jpegxr { header: Some(h), .. } => Some((h.pixel_format, h.width, h.height)),
            _ => None,
        }
    }

    /// A JPEG strip's bytes before its first restart interval.
    fn jpeg_header(&self, k: usize) -> Option<Vec<u8>> {
        match self.stream(k)? {
            Stream::JpegHeader(Some(b)) => Some(b.clone()),
            _ => None,
        }
    }

    /// A JPEG strip's frame header, without McuStarts.
    fn ndpi_frame(&self, k: usize) -> Option<crate::formats::ndpi::Frame> {
        match self.stream(k)? {
            Stream::JpegFrame(Some(f)) => Some(f.0),
            _ => None,
        }
    }

    /// An image's focal offset in nanometers.
    fn ndpi_focal(&self, k: usize) -> Option<i64> {
        self.image(k)?.focal_offset
    }

    /// An image's acquisition tags as the root's source metadata, and the Fluorescence a single
    /// channel is labeled with (formats/ndpi/spec.md §4
    /// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image>): its text,
    /// when UTF-8, not empty and at most `MAX_NAME` bytes.
    fn ndpi_acquisition(&self, k: usize) -> (serde_json::Map<String, J>, Option<String>) {
        let own = self.image(k).map(|i| i.acquisition.clone()).unwrap_or_default();
        let text = own.get("Fluorescence").and_then(|v| v.as_str());
        let label = text.filter(|s| !s.is_empty() && s.len() <= crate::project::MAX_NAME).map(str::to_string);
        (own, label)
    }

    /// An image's McuStarts with McuStartsHighBytes, as the description holds them.
    fn mcu_starts(&self, k: usize) -> Option<McuStarts> {
        self.image(k)?.mcu_starts.clone()
    }

    /// An entry's elements for the projection (`describe::ent_facts`), as the description holds
    /// them.
    fn ent_facts(&self, k: usize, tag: u16) -> Option<EntryElements> {
        self.image(k).and_then(|i| if tag == 65426 { i.elements.mcu_starts } else { i.elements.mcu_starts_high })
    }

    /// The NDPI layout: levels, chunk grids, scales and translation, as facts for
    /// `src/formats/ndpi/project.rs`. Asks for the values and strip headers not read yet.
    fn derive(&self) -> Got<NdpiPlan> {
        let mut need = Vec::new();
        let mut mags = Vec::new();
        for &k in &self.s.chain {
            mags.push(self.nload(k, Some(&[65421]), &mut need, false)?);
        }
        let positive = |j: usize| mags[j].get(&65421).and_then(|v| v.first()).is_some_and(|m| m > 0.0);
        let starts_of = |k: usize, _: &NVals| self.mcu_starts(k);
        let tiled_of = |k: usize, m: &NVals| {
            let f = &self.s.ifds[k];
            [322u16, 323].iter().all(|&t| Self::nint(m, t).is_some_and(|v| v >= 1)) && f.has(324) && f.has(325)
        };
        // focal offsets are read only when a Magnification has more than one image
        // (formats/ndpi/spec.md §3 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>)
        let mut seen = HashSet::new();
        let repeated = (0..self.s.chain.len())
            .filter(|&j| positive(j))
            .filter_map(|j| mags[j].get(&65421).and_then(|v| v.first()))
            .any(|m| !seen.insert(m.to_bits()));
        // the levels (formats/ndpi/spec.md §3
        // <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>)
        let mut tags: Vec<(usize, NVals)> = Vec::new();
        let mut levels: Vec<(usize, f64, u64, u64, u64, bool)> = Vec::new(); // the images: (IFD, magnification, w, h, compression, tiled)
        let mut last_size: Option<(u64, u64)> = None; // of the last new Magnification's first image
        let mut magnifications = HashSet::new();
        for (j, &k) in self.s.chain.iter().enumerate() {
            self.nload(k, Some(&[65421]), &mut need, true)?; // the profile reads Magnification first
            let mag = self.nreq(&mags[j], 65421, "Magnification")?;
            if !(mag > 0.0) {
                continue;
            }
            let m = self.nload(k, None, &mut need, true)?;
            let w = self.nreq(&m, 256, "ImageWidth")? as u64;
            let h = self.nreq(&m, 257, "ImageLength")? as u64;
            let w = Self::nint(&m, 256).unwrap_or(w);
            let h = Self::nint(&m, 257).unwrap_or(h);
            let compression = Self::nint(&m, 259).unwrap_or(1);
            let photometric = if compression == 7 { Some(self.nreq(&m, 262, "PhotometricInterpretation")? as u64) } else { Self::nint(&m, 262) };
            let bits = m.get(&258).and_then(|v| v.ints()).map(|v| v.to_vec()).unwrap_or_default();
            let f = &self.s.ifds[k];
            let one_strip = [273u16, 279].iter().all(|&t| f.field(t).is_some_and(|e| e.count == 1));
            let tiled = tiled_of(k, &m);
            // an image of an earlier Magnification is a plane of that level, not a new level
            let new_magnification = magnifications.insert(mag.to_bits());
            let smaller = !new_magnification || last_size.is_none_or(|l| w < l.0 && h < l.1);
            self.s.rules.check(
                "level",
                rules::env([
                    ("compression", num(compression as f64)),
                    ("first_compression", num(levels.first().map_or(compression, |l| l.4) as f64)),
                    ("photometric", photometric.map(|p| num(p as f64)).unwrap_or(V::Absent)),
                    ("spp", num(Self::nint(&m, 277).unwrap_or(1) as f64)),
                    ("bits", V::List(bits.iter().map(|&b| V::Num(b as f64)).collect())),
                    ("one_strip", flag(one_strip)),
                    ("tiled", flag(tiled)),
                    ("smaller", flag(smaller)),
                    ("width", num(w as f64)),
                    ("height", num(h as f64)),
                ]),
            )?;
            if new_magnification {
                last_size = Some((w, h));
            }
            levels.push((k, mag, w, h, compression, tiled));
            tags.push((k, m));
        }
        self.s.rules.check("images", rules::env([("levels", num(levels.len() as f64))]))?;
        let vals = |k: usize| &tags.iter().find(|t| t.0 == k).unwrap().1;
        // scale and position (formats/ndpi/spec.md §4
        // <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image>)
        let (k0, _, bw, bh, _, _) = levels[0];
        let m0 = vals(k0);
        let per_unit = self
            .s
            .rules
            .table("resolution_units")
            .get(Self::nint(m0, 296).unwrap_or(0).to_string())
            .and_then(|x| x.as_f64());
        let physical = |tag: u16| -> Option<f64> {
            let pu = per_unit?;
            let Some(Typed::Rats(r)) = m0.get(&tag) else { return None };
            let (n, d) = *r.first()?;
            if n == 0 || d == 0 {
                return None;
            }
            let pixel = pu / (n as f64 / d as f64);
            (pixel < 25.4).then_some(pixel)
        };
        let (px, py) = (physical(282), physical(283));
        let mut units = BTreeMap::new();
        for (a, p) in [("x", px), ("y", py)] {
            if p.is_some() {
                units.insert(a.to_string(), "micrometer".to_string());
            }
        }
        // the chunks of each level; the header's pieces are data sources, numbered by first use
        let mut pieces: Vec<Vec<u8>> = Vec::new();
        // by image: its plane (None: an image whose frame cannot be given its size, in no level),
        // its grid, and what the focal plane rule reads of it
        let mut out: Vec<Option<NdpiPlane>> = Vec::new();
        let mut grids: Vec<Option<Grid>> = Vec::new();
        let mut images: Vec<Image> = Vec::new();
        // the pixel format of level 0's first JPEG XR stream (formats/ndpi/spec.md §3
        // <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>)
        let mut format0: Option<[u8; 16]> = None;
        for (li, &(k, mag, w, h, compression, tiled)) in levels.iter().enumerate() {
            let m = vals(k);
            let offset = if repeated { self.ndpi_focal(k) } else { None };
            let image = |cut: Cut, framed: bool| Image { magnification: mag, width: w, height: h, cut, framed, offset };
            let (s0, n) = (Self::nint(m, 273).unwrap_or(0), Self::nint(m, 279).unwrap_or(0));
            if compression == crate::formats::ndpi::JPEGXR {
                // a JPEG XR level: its tiles, or its strip, each a chunk
                let (cw, ch) = if tiled {
                    let (tw, th) = (Self::nint(m, 322).unwrap_or(1), Self::nint(m, 323).unwrap_or(1));
                    let t = self.ndpi_tiles(k).ok_or_else(|| Stop::Reject(Error::internal("an NDPI level's tile tables were not read")))?;
                    let within = t.offsets.iter().zip(&t.byte_counts).all(|(&o, &c)| c == 0 || self.s.within(o, c));
                    self.s.rules.check(
                        "tiles",
                        rules::env([
                            ("tiles", num(h.div_ceil(th).saturating_mul(w.div_ceil(tw)) as f64)),
                            ("offsets", num(t.offsets.len() as f64)),
                            ("counts", num(t.byte_counts.len() as f64)),
                            ("high", flag(t.high_tables_fit)),
                            ("within", flag(within)),
                        ]),
                    )?;
                    (tw, th)
                } else {
                    let within = (s0 as u128 + n as u128) <= self.s.size as u128;
                    self.s.rules.check("strip", rules::env([("within", flag(within)), ("length", num(n as f64))]))?;
                    (w, h)
                };
                let first = self.ndpi_first(k).filter(|x| x.1 > 0);
                let header = if first.is_some() { self.ndpi_stream(k) } else { None };
                let past = matches!(self.stream(k), Some(Stream::Jpegxr { past_limit: true, .. }));
                let format = header.map(|x| x.0);
                if li == 0 {
                    format0 = format;
                }
                let (fw, fh) = header.map_or((0, 0), |x| (x.1, x.2));
                self.s.rules.check(
                    "jpegxr",
                    rules::env([
                        ("stream", flag(first.is_some())),
                        ("past", flag(first.is_some() && past)),
                        ("header", flag(header.is_some())),
                        ("format", text(&format.as_ref().map(crate::formats::ndpi::hex).unwrap_or_default())),
                        ("supported", flag(format.as_ref().and_then(crate::formats::ndpi::pixel_format).is_some())),
                        ("same", flag(format.is_some() && format == format0)),
                        ("width", num(fw as f64)),
                        ("height", num(fh as f64)),
                        ("chunk_width", num(cw as f64)),
                        ("chunk_height", num(ch as f64)),
                    ]),
                )?;
                // a tiled JPEG XR level's chunks are its IFD's tiles
                let tiles_ifd = tiled.then_some(k);
                out.push(Some(NdpiPlane::Jpegxr { tw: cw, th: ch, strip: s0, length: n, tiles_ifd, tiles: tiles_ifd.map(|k| self.s.ifds[k].tiles) }));
                grids.push(None);
                images.push(image(Cut::Fixed(ch, cw), true));
                continue;
            }
            let within = (s0 as u128 + n as u128) <= self.s.size as u128;
            self.s.rules.check("strip", rules::env([("within", flag(within)), ("length", num(n as f64))]))?;
            let head = starts_of(k, m);
            // the projection adds McuStartsHighBytes as the layout does
            let added = head.as_ref().is_some_and(|x| x.added);
            if let Some(x) = &head {
                self.s.rules.check(
                    "mcu_starts",
                    rules::env([
                        ("same_length", flag(x.same_length)),
                        ("high_word", flag(x.high_word)),
                        ("first", x.starts.first().map(|&f| num(f as f64)).unwrap_or(V::Absent)),
                        ("length", num(n as f64)),
                    ]),
                )?;
            }
            // a strip without McuStarts whose frame is not the level's size, but has its MCU rows
            // and columns, is spliced the level's (formats/ndpi/spec.md §7
            // <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>); with
            // others, the level is not a level
            let mut frame = None;
            if head.is_none() {
                let f = self.ndpi_frame(k);
                if let Some(f) = f.filter(|f| (f.height, f.width) != (h, w)) {
                    let covers = f.covers(h, w);
                    self.s.rules.check(
                        "frame",
                        rules::env([
                            ("level", num(li as f64)),
                            ("covers", flag(covers)),
                            ("frame_height", num(f.height as f64)),
                            ("frame_width", num(f.width as f64)),
                            ("height", num(h as f64)),
                            ("width", num(w as f64)),
                        ]),
                    )?;
                    if !covers {
                        out.push(None);
                        grids.push(None);
                        images.push(image(Cut::Fixed(h, w), false));
                        continue;
                    }
                    frame = Some(f.at);
                }
            }
            let grid = match head {
                None => None,
                Some(McuStarts { starts, .. }) => {
                    let Some(hb) = self.jpeg_header(k) else {
                        return Err(Stop::Reject(Error::internal("a strip header the description does not hold passed the checks")));
                    };
                    let hd = crate::formats::ndpi::header(&hb, &self.s.rules)?;
                    let (before, after) = (piece(&mut pieces, &hb[..hd.sof.0]), piece(&mut pieces, &hb[hd.sof.1..]));
                    Some(Grid::new(s0, n, w, h, hb, hd, starts, &before, &after, &self.s.rules)?)
                }
            };
            let high = if added { self.ent_facts(k, 65432) } else { None };
            let cut = grid.as_ref().map_or(Cut::Fixed(h, w), |g| Cut::Intervals { restart: g.h.restart, mw: g.h.mw, mh: g.h.mh });
            out.push(Some(NdpiPlane::Jpeg { strip: s0, length: n, starts: self.ent_facts(k, 65426), high, grid: None, frame }));
            grids.push(grid);
            images.push(image(cut, true));
        }
        // the levels and their planes (formats/ndpi/spec.md §3
        // <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>); with images to
        // choose from, the data sources are numbered again by the first use of those kept, and a
        // level's planes get one chunk height (§7
        // <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>)
        let chosen = self::levels(&images);
        if repeated {
            let mut pieces: Vec<Vec<u8>> = Vec::new();
            for level in &chosen.levels {
                let (mut at, mut planes) = (Vec::new(), Vec::new());
                for &i in level {
                    if let Some(g) = grids[i].take() {
                        let (a, b) = g.pieces();
                        let (before, after) = (piece(&mut pieces, a), piece(&mut pieces, b));
                        at.push(i);
                        planes.push((g, before, after));
                    }
                }
                Grid::one_height(&mut planes, &self.s.rules)?;
                for (i, (g, _, _)) in at.into_iter().zip(planes) {
                    grids[i] = Some(g);
                }
            }
        }
        let offsets = chosen.offsets.as_deref().unwrap_or(&[]);
        let stacked = offsets.len() > 1;
        // `z`'s scale and position, when its planes are evenly spaced (§4
        // <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image>)
        let step = if stacked { even_step(offsets) } else { None };
        if step.is_some() {
            units.insert("z".to_string(), "micrometer".to_string());
        }
        let (scale_z, start_z) = step.map_or((1.0, 0.0), |s| (s as f64 / 1000.0, offsets[0] as f64 / 1000.0));
        let mut facts_of_levels = Vec::with_capacity(chosen.levels.len());
        let mut scales = Vec::with_capacity(chosen.levels.len());
        for level in &chosen.levels {
            let (w, h) = (images[level[0]].width, images[level[0]].height);
            let planes: Vec<NdpiPlane> = level
                .iter()
                .map(|&i| {
                    // an image of a level has a plane: `levels` leaves out those that have none
                    let mut p = out[i].take().ok_or_else(|| Stop::Reject(Error::internal("an NDPI level's image has no plane")))?;
                    if let (Some(g), NdpiPlane::Jpeg { grid, .. }) = (&grids[i], &mut p) {
                        *grid = Some(g.planned());
                    }
                    Ok(p)
                })
                .collect::<Got<_>>()?;
            // `declared_by`: each plane's IFD, the key of its stored array's description
            let declared_by: Vec<u32> = level.iter().map(|&i| self.s.ifds[levels[i].0].el).collect();
            facts_of_levels.push(NdpiLevel { w, h, planes, declared_by });
            let (sy, sx) = (Coord::Float(py.unwrap_or(1.0) * (bh as f64 / h as f64)), Coord::Float(px.unwrap_or(1.0) * (bw as f64 / w as f64)));
            scales.push(if stacked { vec![Coord::Int(1), Coord::Float(scale_z), sy, sx] } else { vec![Coord::Int(1), sy, sx] });
        }
        let mut position = None;
        if let (Some(sx), Some(sy), Some(ox), Some(oy)) =
            (px, py, m0.get(&65422).and_then(|v| v.first()), m0.get(&65423).and_then(|v| v.first()))
        {
            let (x, y) = (ox / 1000.0 - bw as f64 * sx / 2.0, oy / 1000.0 - bh as f64 * sy / 2.0);
            self.s.rules.check("translation", rules::env([("x", num(x)), ("y", num(y))]))?;
            position = Some((y, x));
        }
        let (zero, float) = (Coord::Int(0), Coord::Float);
        let translation = match (stacked, position) {
            (false, Some((y, x))) => Some(vec![zero, float(y), float(x)]),
            (true, Some((y, x))) => Some(vec![zero, float(start_z), float(y), float(x)]),
            (true, None) if step.is_some() => Some(vec![zero, float(start_z), zero, zero]),
            _ => None,
        };
        // the pixels (formats/ndpi/spec.md §3
        // <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>), and level 0's
        // acquisition tags (§5 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#5-source-metadata>)
        let (data_type, samples, codec) = match format0.as_ref().and_then(crate::formats::ndpi::pixel_format) {
            // `pixel_format`'s samples are unsigned integers of 8 or 16 bits
            Some((bits, s)) => (if bits == 16 { "uint16" } else { "uint8" }, s, "imagecodecs_jpegxr"),
            None => ("uint8", 3, "imagecodecs_jpeg"),
        };
        let (mut own, label) = self.ndpi_acquisition(k0);
        if !need.is_empty() {
            return Err(Stop::Need(need));
        }
        // what the source metadata keeps of the focal planes (§5
        // <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#5-source-metadata>)
        if let Some(o) = &chosen.offsets {
            own.insert("FocalOffsets".into(), json!(o));
        }
        if !chosen.left_out.is_empty() {
            let entries: Vec<J> = chosen
                .left_out
                .iter()
                .map(|&(i, reason)| {
                    let im = &images[i];
                    let mut e = json!({
                        "ifd": self.s.chain.iter().position(|&k| k == levels[i].0),
                        "magnification": crate::infra::number::tagged_float_json(im.magnification.to_bits(), 8, im.magnification),
                        "width": im.width,
                        "height": im.height,
                        "reason": reason,
                    });
                    if let Some(o) = im.offset {
                        e["offset"] = json!(o);
                    }
                    e
                })
                .collect();
            own.insert("LeftOut".into(), J::Array(entries));
        }
        let axes: &[&'static str] = if stacked { &["c", "z", "y", "x"] } else { &["c", "y", "x"] };
        Ok(NdpiPlan {
            ifds: self.s.chain.len(),
            axes: axes.to_vec(),
            data_type,
            samples,
            codec,
            label,
            own,
            geometry: Geometry { units, scales, translation },
            levels: facts_of_levels,
        })
    }

}

#[cfg(test)]
mod tests {
    use super::*;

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
            // the pixels of a level of any size count
            (vec![at(image(20.0, u64::MAX, None), 0), at(image(20.0, u64::MAX, None), 1), at(b, 5)], vec![vec![0, 1]],
             Some(vec![0, 1]), vec![(2, "offsets")]),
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
}
