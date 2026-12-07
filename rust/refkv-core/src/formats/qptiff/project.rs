//! The QPTIFF image projection (formats/qptiff/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#4-the-image>) from a valid IR:
//! one array per level, whose chunks are the tiles, or the strips, of each channel's IFD (a
//! short last strip padded to the chunk by the plan's `pad`: a zero data source, or a literal
//! tail spliced into its LZW stream); the plan holds the format, the channels' names and
//! colors (its `omero`), sizes, scales and translation; the windows of its `omero` are sampled
//! from the coarsest level's chunks, which the run reads (`reads`).

/// refkv's plan of a source (`plan.rs`, beside the parser's modules).
pub mod plan;
use super::tiled::{self, MAX_NAME};
use super::{window, Copied};
use crate::ir::Ir;
use crate::formats::tiff::description::Description;
use crate::project::qptiff::plan::{QptiffChannel, QptiffPlan};
use crate::project::tiff::plan::{Format, Level};
use crate::out::{omero_channel, omero_json, root_json, sample_channels, type_window, Out};
use serde_json::{json, Value as J};

/// A channel's omero color from its QPI `Color` (three decimal bytes, `r,g,b`), else white.
fn color(v: Option<&str>) -> String {
    let parts: Option<Vec<u8>> = v
        .map(|s| s.split(',').map(|p| p.trim_matches([' ', '\t', '\r', '\n']).parse::<u8>().ok()).collect::<Option<Vec<u8>>>())
        .unwrap_or(None);
    match parts {
        Some(p) if p.len() == 3 => format!("{:02X}{:02X}{:02X}", p[0], p[1], p[2]),
        _ => "FFFFFF".into(),
    }
}

/// A channel's QPI `Name` when it is present, not empty and at most 256 bytes.
fn label(v: Option<&str>) -> Option<&str> {
    v.filter(|s| !s.is_empty() && s.len() <= MAX_NAME)
}

impl tiled::Image for QptiffPlan {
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

/// The `omero` member (formats/qptiff/spec.md §4.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#43-arrays>): one channel per
/// channel image, or, for an RGB image, one per sample; channel `c`'s window `windows[c]` (sampled
/// from the data, else an integer type's whole range), and none when it has neither.
fn omero(channels: &[QptiffChannel], spp: u64, windows: &[Option<J>]) -> J {
    if spp > 1 {
        let base = channels.first().and_then(|c| label(c.name.as_deref())).map(|s| format!("{s} ")).unwrap_or_default();
        return omero_json(sample_channels(&base, spp, spp == 3, windows));
    }
    let mut out = Vec::new();
    for (i, c) in channels.iter().enumerate() {
        let l = label(c.name.as_deref()).map(str::to_string).unwrap_or_else(|| format!("C{i}"));
        out.push(omero_channel(&l, color(c.color.as_deref()), windows.get(i).and_then(Option::as_ref)));
    }
    omero_json(out)
}

/// The channel count: the samples of an image with more than one, else the channel images.
fn channel_count(planned: &QptiffPlan) -> u64 {
    let spp = planned.format.spp;
    if spp > 1 { spp } else { planned.channels.len() as u64 }
}

/// Whether the plan's axes start with `c`.
fn has_c(planned: &QptiffPlan) -> bool {
    planned.axes.first() == Some(&"c")
}

/// A level's shape and chunk shape (along the plan's axes).
fn level_shape(planned: &QptiffPlan, lv: &Level) -> (Vec<u64>, Vec<u64>) {
    let spp = planned.format.spp;
    let c_chunk = if spp > 1 && planned.format.planar == 1 { spp } else { 1 };
    let (mut shape, mut chunk) = (Vec::with_capacity(3), Vec::with_capacity(3));
    if has_c(planned) {
        shape.push(channel_count(planned));
        chunk.push(c_chunk);
    }
    shape.extend([lv.h, lv.w]);
    chunk.extend([lv.th, lv.tw]);
    (shape, chunk)
}

/// The chunks the `omero` windows sample (formats/qptiff/spec.md §4.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#43-arrays>): one per
/// channel of the coarsest level, unless the image is RGB (three samples) or the core does not
/// decode its compression.
fn samples(planned: &QptiffPlan) -> Vec<window::Sample> {
    let levels = &planned.levels;
    let Some(last) = levels.len().checked_sub(1) else { return Vec::new() };
    if planned.format.spp == 3 || !window::decodable(planned.format.compression) {
        return Vec::new();
    }
    let (shape, chunk) = level_shape(planned, &levels[last]);
    let count = if has_c(planned) { channel_count(planned) } else { 1 };
    window::samples(&format!("{last}/c/"), &planned.axes, &shape, &chunk, count, planned.format.bits / 8)
}

/// The source's ranges the windows sample (`samples`): their chunks' bytes, which the run
/// reads after the parser.
pub fn reads(ir: &Ir, planned: &QptiffPlan) -> crate::error::Res<Vec<(u64, u64)>> {
    tiled::reads(planned.levels.len(), &samples(planned), |last| arrays(ir, planned, "", Some(last)))
}

/// The levels' arrays and chunks (every level's, or only level `only`'s), and their shapes: a
/// level's chunks are the tiles, or the strips, of each channel's IFD.
fn arrays(ir: &Ir, planned: &QptiffPlan, url: &str, only: Option<usize>) -> crate::error::Res<(Out, Vec<Vec<u64>>)> {
    let has_c = has_c(planned);
    // a short last strip's zero padding: a prefix of the output's zero data source
    let mut zeros = tiled::zero_source(&planned.levels);
    tiled::arrays(ir, planned, url, only, |lv| level_shape(planned, lv), |refs, li, lv| {
        let (w, h, tw, th) = (lv.w, lv.h, lv.tw, lv.th);
        let strips = lv.strips;
        let down = h.div_ceil(th);
        let across = if strips { 1 } else { w.div_ceil(tw) };
        // a short last strip, padded to the chunk (formats/qptiff/spec.md §4.2
        // <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#42-tiles-and-strips>)
        let padding = tiled::Padding::of(refs, lv, &mut zeros)?;
        let prefix = format!("{li}/c/");
        for (c, p) in lv.planes.iter().enumerate() {
            let Some(e) = p.map(u64::from) else { continue };
            let c = c as u64;
            let coords = |s, row, col| {
                let mut coords = Vec::with_capacity(3);
                if has_c {
                    coords.push(tiled::channel(&planned.format, s, c));
                }
                coords.extend([row, col]);
                coords
            };
            let parts = |k, row, start, length| padding.parts(c, k, row, start, length);
            tiled::plane(refs, &prefix, Some(e), across * down, across, coords, parts)?;
        }
        Ok(())
    })
}

/// The QPTIFF image: one array per level, its chunks the tiles or strips of each channel.
/// `copied` holds the bytes of the chunks the windows sample (`reads`).
pub fn project(ir: &Ir, planned: &QptiffPlan, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    let channels = &planned.channels;
    let axes = &planned.axes;
    let data_type = tiled::data_type(&planned.format)?;
    let (mut out, shapes) = arrays(ir, planned, url, None)?;
    let sampled = tiled::sampled(&out, planned, &samples(planned), |lv| level_shape(planned, lv).1, &data_type, copied);
    let typed = type_window(&data_type);
    let windows: Vec<Option<J>> = (0..channel_count(planned) as usize).map(|c| sampled.get(c).cloned().flatten().or_else(|| typed.clone())).collect();
    let mut ome = tiled::ome(axes, &planned.geometry, planned.levels.len(), planned.name.as_deref())?;
    ome["omero"] = omero(channels, planned.format.spp, &windows);
    out.json("zarr.json", &root_json(ome, "qptiff", url, Some(tiled::own(&planned.format, None))));
    out.summary = json!({"axes": axes, "levels": shapes, "channels": channels.len(), "references": out.refs.len()});
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::qptiff::plan::QptiffPlan;
    fn plan(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        crate::project::qptiff::plan::plan(description, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &Copied, chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, &plan, url, copied)
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &crate::out::Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        reads(ir, &crate::layouts::Convention::plan(self, ir, description, chunking)?)
    }
    fn gives_ome_image(&self) -> bool {
        true
    }
}
