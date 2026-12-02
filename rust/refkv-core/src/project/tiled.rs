//! What the TIFF family's projections share (formats/tiff/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#4-the-image>, formats/qptiff/spec.md
//! §4 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#4-the-image>, and NDPI's
//! levels): one array per level whose chunks are the tiles of each plane's IFD, the samples'
//! data type and codecs, the `omero` windows sampled from the coarsest level, and the image's
//! OME-NGFF object with the plan's translation at every level.

use super::contiguous::Zeros;
use super::{key, window, Copied};
use crate::formats::qptiff::plan::QptiffPlan;
use crate::formats::tiff::plan::{Coord, Eer, Format, Geometry, Level, Pad, TiffPlan};
use crate::ir::Ir;
use crate::out::{array_json, image_ome, rectilinear_array_json, tiff_codecs, transpose_codec, Out, Part};
use crate::ir::refs::Refs;
use serde_json::{json, Value as J};
use std::collections::HashMap;

/// The longest channel name taken for a label.
pub const MAX_NAME: usize = 256;

/// What the projections of a TIFF's and a QPTIFF's levels read of refkv's plan of it: the
/// samples' format, the axes, the levels, and an EER image's codec's bits.
pub trait Image {
    fn format(&self) -> &Format;
    fn axes(&self) -> &[&'static str];
    fn levels(&self) -> &[Level];
    fn eer(&self) -> Option<&Eer> {
        None
    }
}

impl Image for TiffPlan {
    fn format(&self) -> &Format {
        &self.format
    }
    fn axes(&self) -> &[&'static str] {
        &self.axes
    }
    fn levels(&self) -> &[Level] {
        &self.levels
    }
    fn eer(&self) -> Option<&Eer> {
        self.eer.as_ref()
    }
}

impl Image for QptiffPlan {
    fn format(&self) -> &Format {
        &self.format
    }
    fn axes(&self) -> &[&'static str] {
        &self.axes
    }
    fn levels(&self) -> &[Level] {
        &self.levels
    }
}

/// The data type of the samples (formats/tiff/spec.md §4.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#43-data-types-and-codecs>).
pub fn data_type(f: &Format) -> crate::error::Res<String> {
    crate::routines::tiff_data_type_of(f.sample_format, f.bits)
}

/// Whether the samples are packed, of 1 or 12 bits, so that their type's range is not theirs, and
/// the core does not sample their windows (formats/tiff/spec.md §4.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#43-data-types-and-codecs>).
pub fn packed(f: &Format) -> bool {
    matches!(f.bits, 1 | 12)
}

/// Whether a pixel's samples are interleaved (more than one, PlanarConfiguration 1): a chunk
/// then holds them all.
pub fn contig(f: &Format) -> bool {
    f.spp > 1 && f.planar == 1
}

/// A tile's coordinate along `c`: 0 for interleaved samples, the sample plane `s` for planar
/// ones, else the channel `c` of its IFD.
pub fn channel(f: &Format, s: u64, c: u64) -> u64 {
    if f.spp > 1 {
        if contig(f) { 0 } else { s }
    } else {
        c
    }
}

/// The levels' arrays and chunks (every level's, or only level `only`'s), and their shapes:
/// each level's zarr.json, of the shape and chunk shape `shape(level)`, then its chunks
/// (`tiles(refs, index, level)`).
pub fn arrays(ir: &Ir, planned: &impl Image, url: &str, only: Option<usize>, shape: impl Fn(&Level) -> (Vec<u64>, Vec<u64>),
              mut tiles: impl FnMut(&mut Refs, usize, &Level) -> crate::error::Res<()>) -> crate::error::Res<(Out, Vec<Vec<u64>>)> {
    let f = planned.format();
    let axes = planned.axes();
    // `x` in stored order: the last axis, or the one before the samples when they are interleaved
    let x = axes.len() - if contig(f) { 2 } else { 1 };
    let samples = if contig(f) { f.spp } else { 1 };
    let data_type = data_type(f)?;
    let mut refs = Refs::new(ir, Out::new(url));
    let levels = planned.levels();
    let mut shapes = Vec::with_capacity(levels.len());
    for (li, lv) in levels.iter().enumerate() {
        if only.is_some_and(|l| l != li) {
            continue;
        }
        let (shape, chunk) = shape(lv);
        // in the array's order, whose axes end `y`, `x` with the samples before them
        let (rows, columns) = (chunk[chunk.len() - 2], chunk[chunk.len() - 1]);
        let mut codecs = if contig(f) { vec![transpose_codec(axes)] } else { vec![] };
        if let Some(e) = planned.eer() {
            codecs.push(json!({"name": "imagecodecs_eer", "configuration": {"shape": [rows, columns], "skipbits": e.skipbits, "horzbits": e.horzbits, "vertbits": e.vertbits}}));
        } else {
            codecs.extend(tiff_codecs(f.compression, f.predictor, f.bits, f.spp, f.little, x, columns * samples));
        }
        let codecs = J::Array(codecs);
        let doc = if lv.rectilinear {
            rectilinear_array_json(&shape, &data_type, &short_last_strip(axes, &chunk, lv.h), codecs.clone(), axes)
        } else {
            array_json(&shape, &data_type, json!(chunk), codecs.clone(), axes)
        };
        refs.out.json(&format!("{li}/zarr.json"), &doc);
        shapes.push(shape);
        tiles(&mut refs, li, lv)?;
    }
    Ok((refs.out, shapes))
}

/// The chunk lengths of a level of `h` rows whose last strip is short, for the `rectilinear` grid
/// (formats/tiff/spec.md §4.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#45-strips>): along `y`, a run of
/// full strips and the short one; along every other axis, the chunk's length.
fn short_last_strip(axes: &[&str], chunk: &[u64], h: u64) -> J {
    let lengths = axes.iter().zip(chunk).map(|(a, &k)| {
        if *a != "y" {
            return json!(k);
        }
        let full = (h - 1) / k;
        let last = h - full * k;
        if full > 1 { json!([[k, full], last]) } else { json!([k, last]) }
    });
    J::Array(lengths.collect())
}

/// The chunks of one IFD's tiles, the members of its element `e` (none without one): member k
/// is tile k % `per` of the sample plane s = k / `per`, at row and column of `across` tiles a
/// row, keyed `prefix` and `coords(s, row, col)`; its ranges are `parts(k, row, start, length)`,
/// or the element's recipe.
#[allow(clippy::too_many_arguments)]
pub fn plane(refs: &mut Refs, prefix: &str, e: Option<u64>, per: u64, across: u64, coords: impl Fn(u64, u64, u64) -> Vec<u64>,
             parts: impl Fn(u64, u64, u64, u64) -> Option<Vec<Part>>) -> crate::error::Res<()> {
    let mut members = e.map(|e| refs.ir.members(e as u32)).unwrap_or_default();
    members.sort_unstable();
    for (k, start, length, form) in members {
        let (s, j) = (k / per, k % per);
        let (row, col) = (j / across, j % across);
        let name = key(prefix, coords(s, row, col));
        match parts(k, row, start, length) {
            Some(parts) => refs.chunk(name, parts)?,
            None => refs.element(name, start, length, form)?,
        }
    }
    Ok(())
}

/// The chunks of one IFD's uncompressed strips joined, `join` strips a chunk
/// (formats/tiff/spec.md §4.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#45-strips>): the members of its element `e` (none
/// without one), with `per` strips a sample plane, keyed `prefix` and `coords(s, row, 0)`, a chunk's
/// last strip `k` followed by `tail(k)`.
pub fn joined(refs: &mut Refs, prefix: &str, e: Option<u64>, per: u64, join: u64, coords: impl Fn(u64, u64, u64) -> Vec<u64>,
              tail: impl Fn(u64) -> Option<Part>) -> crate::error::Res<()> {
    let mut members = e.map(|e| refs.ir.members(e as u32)).unwrap_or_default();
    members.sort_unstable();
    let at = |k: u64| (k / per, k % per / join);
    for group in members.chunk_by(|a, b| at(a.0) == at(b.0)) {
        let (s, row) = at(group[0].0);
        let strips: Vec<_> = group.iter().map(|&(_, start, length, form)| (start, length, form)).collect();
        let last = group[group.len() - 1].0;
        refs.joined(key(prefix, coords(s, row, 0)), &strips, tail(last))?;
    }
    Ok(())
}

/// The output's one zero data source (spec/zarrify.md §1.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>) of a TIFF's or QPTIFF's
/// padded strips: as many zero bytes as the most any strip of the plan's levels is padded with.
pub fn zero_source(levels: &[Level]) -> Zeros {
    let zeros = levels.iter().flat_map(|lv| match &lv.pad {
        Some(Pad::Zeros(pads)) => pads.as_slice(),
        _ => &[],
    });
    Zeros::sized(zeros.map(|p| p.zeros).max().unwrap_or(0))
}

/// How a level's short last strip is padded to the chunk (formats/tiff/spec.md §4.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#45-strips>): the plan's `pad`,
/// zero bytes after plane `p`'s uncompressed strip `k`, or a literal tail spliced into its LZW
/// stream.
pub struct Padding {
    last: Option<u64>,
    zeros: HashMap<(u64, u64), Part>,
    lzw: HashMap<(u64, u64), (u64, Vec<u8>)>,
}

impl Padding {
    /// The padding of level `lv` (none unless it is in strips and has a `pad`): its zero bytes a
    /// prefix of the output's zero data source `zeros` (`zero_source`).
    pub fn of(refs: &mut Refs, lv: &Level, zeros: &mut Zeros) -> crate::error::Res<Self> {
        let mut by_strip = HashMap::new();
        let mut lzw = HashMap::new();
        match &lv.pad {
            Some(Pad::Zeros(pads)) => {
                for p in pads {
                    by_strip.insert((p.c as u64, p.k as u64), zeros.range(&mut refs.out, p.zeros)?);
                }
            }
            // a strip without its tail (which the `strip_tail` role rejects) as strip 0 of plane 0
            // with no tail, as the plan's JSON read
            Some(Pad::Lzw(pads)) => {
                lzw = pads.iter().map(|p| p.as_ref().map_or(((0, 0), (0, Vec::new())), |p| ((p.c as u64, p.k as u64), (p.prefix, p.tail.clone())))).collect();
            }
            None => {}
        }
        Ok(Padding { last: lv.strips.then(|| lv.h.div_ceil(lv.th) - 1), zeros: by_strip, lzw })
    }

    /// The zero bytes after plane `p`'s strip `k`, the last of a joined chunk.
    pub fn zeros_after(&self, p: u64, k: u64) -> Option<Part> {
        self.zeros.get(&(p, k)).cloned()
    }

    /// The ranges of plane `p`'s strip `k` at chunk row `row`, of `length` bytes at `start`, when it
    /// is a padded last strip; else None.
    pub fn parts(&self, p: u64, k: u64, row: u64, start: u64, length: u64) -> Option<Vec<Part>> {
        if self.last != Some(row) {
            return None;
        }
        if let Some(z) = self.zeros.get(&(p, k)) {
            return Some(vec![Part::Src(start, length), z.clone()]);
        }
        self.lzw.get(&(p, k)).map(|(prefix, tail)| vec![Part::Src(start, *prefix), Part::Lit(tail.clone())])
    }
}

/// The source's ranges the windows sample (`samples`, of the coarsest of `levels` levels): their
/// chunks' bytes, from that level's references (`arrays(level)`), which the run reads after the
/// parser.
pub fn reads(levels: usize, samples: &[window::Sample], arrays: impl FnOnce(usize) -> crate::error::Res<(Out, Vec<Vec<u64>>)>)
             -> crate::error::Res<Vec<(u64, u64)>> {
    if samples.is_empty() {
        return Ok(Vec::new());
    }
    Ok(window::reads(&arrays(levels - 1)?.0, samples))
}

/// The windows `samples` give, decoded from the chunks of `out` whose bytes `copied` holds (a
/// chunk the coarsest level's chunk shape, `chunk(level)`); none without samples.
pub fn sampled(out: &Out, planned: &impl Image, samples: &[window::Sample], chunk: impl Fn(&Level) -> Vec<u64>, data_type: &str, copied: &Copied)
               -> Vec<Option<J>> {
    match planned.levels().last() {
        Some(lv) if !samples.is_empty() => {
            let f = planned.format();
            let size = chunk(lv).iter().product::<u64>() * (f.bits / 8);
            window::windows(out, samples, copied, f.compression, f.predictor, data_type, f.little, size)
        }
        _ => Vec::new(),
    }
}

/// A scale's or a translation's numbers, as the output writes them.
fn coords(v: &[Coord]) -> J {
    serde_json::to_value(v).unwrap_or(J::Null)
}

/// The image's OME-NGFF object, of `levels` levels: the axes, the plan's units and scales, with
/// the plan's translation at every level when it has one, and `name`.
pub fn ome(axes: &[&str], g: &Geometry, levels: usize, name: Option<&str>) -> crate::error::Res<J> {
    let trs: Vec<J> = g.translation.as_deref().map(|t| vec![coords(t); levels]).unwrap_or_default();
    let units = g.units.iter().map(|(a, u)| (a.clone(), J::String(u.clone()))).collect();
    let scales: Vec<J> = g.scales.iter().map(|s| coords(s)).collect();
    let name = name.map(|n| J::String(n.to_string()));
    image_ome(axes, &units, &scales, name.as_ref(), (!trs.is_empty()).then_some(trs.as_slice()))
}

/// The root's source metadata: the byte order, whether the file is a BigTIFF, and a Micro-Manager
/// file's summary.
pub fn own(f: &Format, micromanager: Option<&J>) -> J {
    let mut own = json!({"byte_order": if f.little { "little" } else { "big" }, "bigtiff": f.bigtiff});
    if let Some(m) = micromanager.filter(|m| !m.is_null()) {
        own["micromanager"] = m.clone();
    }
    own
}
