//! The TIFF image projection (formats/tiff/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#4-the-image>) from a valid IR
//! and the parser's description of the file (§7.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#76-the-description>), through
//! refkv's plan of it (`tiff::plan::TiffPlan`): each level's planes name the IR's tiles or strips (a
//! short last strip padded to the chunk); the plan holds the format, sizes, scales, translation,
//! and the channels' names and colors (its `omero`); the windows of its `omero` are sampled from
//! the coarsest level's chunks, which the run reads (`reads`).

/// refkv's plan of a source (`plan.rs`, beside the parser's modules).
pub mod plan;
use super::tiled::{self, MAX_NAME};
use super::{along, window, Copied};
use crate::ir::Ir;
use crate::out::{full_window, omero_channel, omero_json, root_json, sample_channels, type_window, Out, Part};
use crate::formats::tiff::description::Description;
use crate::project::tiff::plan::{Level, Sizes, TiffPlan};
use crate::formats::tiff::MAX_OMERO;
use serde_json::{json, Value as J};
use std::collections::HashMap;

/// A channel's omero color from its OME-XML `Color` (a signed 32-bit integer, `RRGGBBAA`), else
/// white.
fn color(v: Option<&str>) -> String {
    match v.and_then(|s| s.trim_matches([' ', '\t', '\r', '\n']).parse::<i32>().ok()) {
        Some(c) => format!("{:06X}", (c as u32) >> 8),
        None => "FFFFFF".into(),
    }
}

/// Whether the samples decode to RGB: PhotometricInterpretation 2, or 6 with JPEG tiles.
fn rgb(planned: &TiffPlan) -> bool {
    let (interpretation, compression) = (planned.interpretation.unwrap_or(0), planned.format.compression);
    planned.format.spp > 1 && (interpretation == 2 || (interpretation == 6 && compression == 7))
}

/// The `omero` member (formats/tiff/spec.md §4.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#44-arrays>), when there are
/// at most 64 channels and each has a window: the samples, `R`, `G`, `B` when they decode to
/// RGB; else one per channel, named and colored by the OME-XML's Channels. Channel `c`'s window
/// is `sampled[c]`, sampled from the data, else the type's whole range (an integer type's).
fn omero(planned: &TiffPlan, size_c: u64, data_type: &str, sampled: &[Option<J>]) -> Option<J> {
    if size_c > MAX_OMERO {
        return None;
    }
    let f = &planned.format;
    // packed samples' range is their bits', not their type's
    let typed = if tiled::packed(f) { Some(full_window(json!(0), json!((1u64 << f.bits) - 1))) } else { type_window(data_type) };
    let windows: Vec<Option<J>> = (0..size_c as usize).map(|c| sampled.get(c).cloned().flatten().or_else(|| typed.clone())).collect();
    if windows.iter().any(Option::is_none) {
        return None;
    }
    // channel `c`'s name, when text, and color, of the OME-XML or a Micro-Manager summary
    let channel = |c: u64| planned.ome.as_ref().map_or((None, None), |o| o.channel(c as usize));
    let name = |c: u64| channel(c).0.filter(|s| !s.is_empty() && s.len() <= MAX_NAME);
    let spp = f.spp;
    if spp > 1 {
        let base = name(0).map(|s| format!("{s} ")).unwrap_or_default();
        return Some(omero_json(sample_channels(&base, spp, rgb(planned), &windows)));
    }
    let channels = (0..size_c).map(|c| {
        let label = name(c).map(str::to_string).unwrap_or_else(|| format!("C{c}"));
        omero_channel(&label, color(channel(c).1), windows[c as usize].as_ref())
    });
    Some(omero_json(channels.collect()))
}

/// The axes, and a level's shape and chunk shape along them.
fn level_shape(planned: &TiffPlan, lv: &Level) -> (Vec<&'static str>, Vec<u64>, Vec<u64>) {
    let spp = planned.format.spp;
    let sizes = planned.sizes;
    let (w, h, tw, th) = (lv.w, lv.h, lv.tw, lv.chunk_rows());
    let axes = planned.axes.clone();
    let shape = axes.iter().map(|a| along(a, [sizes.t, sizes.c, sizes.z, h, w])).collect();
    let chunk = axes.iter().map(|a| along(a, [1, if tiled::contig(&planned.format) { spp } else { 1 }, 1, th, tw])).collect();
    (axes, shape, chunk)
}

/// The chunks the `omero` windows sample (formats/tiff/spec.md §4.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#44-arrays>): one per
/// channel of the coarsest level, when the image has at most 64 channels, its samples do not
/// decode to RGB, and the core decodes its compression; else none.
fn samples(planned: &TiffPlan) -> Vec<window::Sample> {
    let size_c = planned.sizes.c;
    let levels = &planned.levels;
    let Some(last) = levels.len().checked_sub(1) else { return Vec::new() };
    if size_c > MAX_OMERO || rgb(planned) || tiled::packed(&planned.format) || !window::decodable(planned.format.compression) {
        return Vec::new();
    }
    let (axes, shape, chunk) = level_shape(planned, &levels[last]);
    window::samples(&format!("{last}/c/"), &axes, &shape, &chunk, size_c, planned.format.bits / 8)
}

/// The source's ranges the windows sample (`samples`): their chunks' bytes, which the run
/// reads after the parser.
pub fn reads(ir: &Ir, planned: &TiffPlan) -> crate::error::Res<Vec<(u64, u64)>> {
    tiled::reads(planned.levels.len(), &samples(planned), |last| arrays(ir, planned, "", Some(last)))
}

/// The levels' arrays and chunks (every level's, or only level `only`'s), and their shapes: a
/// level's chunks are the tiles of each plane (t, c, z), keyed along the axes of more than one.
fn arrays(ir: &Ir, planned: &TiffPlan, url: &str, only: Option<usize>) -> crate::error::Res<(Out, Vec<Vec<u64>>)> {
    let Sizes { t: size_t, c: size_c, z: size_z } = planned.sizes;
    let plane_c = planned.plane_c;
    let shape = |lv: &Level| {
        let (_, shape, chunk) = level_shape(planned, lv);
        (shape, chunk)
    };
    // a short last strip's zero padding: a prefix of the output's zero data source
    let mut zeros = tiled::zero_source(&planned.levels);
    tiled::arrays(ir, planned, url, only, shape, |refs, li, lv| {
        let (w, h, tw, th) = (lv.w, lv.h, lv.tw, lv.th);
        // a level in strips has one chunk a row, of one strip or, uncompressed, of the strips it
        // joins; its short last chunk is padded. Each strip is one chunk here, whatever a shard
        // pass then gathers (`shard::apply_all`)
        // (formats/tiff/spec.md §4.5 <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#45-strips>)
        let across = if lv.strips { 1 } else { w.div_ceil(tw) };
        let per = across * h.div_ceil(th);
        let join = lv.join;
        if lv.shard > 1 {
            // compressed strips are the inner chunks of shards, down the rows of a plane
            let along: Vec<u64> = planned.axes.iter().map(|a| if *a == "y" { lv.shard } else { 1 }).collect();
            refs.out.shard(&li.to_string(), &along);
        }
        let padding = tiled::Padding::of(refs, lv, &mut zeros)?;
        let planes = &lv.planes;
        let prefix = format!("{li}/c/");
        for t in 0..size_t {
            for c in 0..plane_c {
                for z in 0..size_z {
                    let p = (t * plane_c + c) * size_z + z;
                    let tiles = planes.get(p as usize).copied().flatten().map(u64::from);
                    if let Some(e) = tiles {
                        refs.in_object_of(e as u32);
                    }
                    let coords = |s, row, col| {
                        let mut coords = Vec::with_capacity(5);
                        if size_t > 1 {
                            coords.push(t);
                        }
                        if size_c > 1 {
                            coords.push(tiled::channel(&planned.format, s, c));
                        }
                        if size_z > 1 {
                            coords.push(z);
                        }
                        coords.extend([row, col]);
                        coords
                    };
                    if join > 1 {
                        tiled::joined(refs, &prefix, tiles, per, join, coords, |k| padding.zeros_after(p, k))?;
                    } else {
                        tiled::plane(refs, &prefix, tiles, per, across, coords, |k, row, start, length| padding.parts(p, k, row, start, length))?;
                    }
                }
            }
        }
        Ok(())
    })
}

/// `out` with each range of an object a range of the store's virtual offsets (design/IR.md §4
/// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>), for the windows, whose
/// chunks are found by range.
fn virtual_ranges(ir: &Ir, mut out: Out) -> Out {
    let sources = ir.sources();
    let base: HashMap<String, u64> = sources.objects.iter().map(|&o| (ir.key(o), sources.base[o as usize])).collect();
    for (_, parts) in &mut out.refs {
        for p in parts.iter_mut() {
            if let Part::Obj(key, o, n) = p {
                *p = Part::Src(base.get(key.as_str()).copied().unwrap_or(0) + *o, *n);
            }
        }
    }
    out
}

/// The virtual offsets of the ranges the windows of a store run's image sample (`samples`).
pub fn set_reads(ir: &Ir, planned: &TiffPlan) -> crate::error::Res<Vec<(u64, u64)>> {
    tiled::reads(planned.levels.len(), &samples(planned), |last| {
        let (out, shapes) = arrays(ir, planned, "", Some(last))?;
        Ok((virtual_ranges(ir, out), shapes))
    })
}

/// The image of the TIFF store run (formats/tiff/spec.md §7.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#74-several-files>): as `project`,
/// its references ranges of the files that hold the planes, `copied` the bytes its windows sample,
/// which the store run read (by virtual offset and length, as `set_reads` gives them).
pub fn project_set(ir: &Ir, planned: &TiffPlan, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    let axes = &planned.axes;
    let data_type = tiled::data_type(&planned.format)?;
    let (mut out, shapes) = arrays(ir, planned, url, None)?;
    let sample = samples(planned);
    let (last, _) = if sample.is_empty() { (Out::new(url), Vec::new()) } else { arrays(ir, planned, url, Some(planned.levels.len() - 1))? };
    let sampled = tiled::sampled(&virtual_ranges(ir, last), planned, &sample, |lv| level_shape(planned, lv).2, &data_type, copied);
    let mut ome = tiled::ome(axes, &planned.geometry, planned.levels.len(), planned.name.as_deref())?;
    if let Some(omero) = omero(planned, planned.sizes.c, &data_type, &sampled) {
        ome["omero"] = omero;
    }
    let mut own = tiled::own(&planned.format, planned.micromanager.as_deref());
    own["files"] = json!(planned.set.as_ref().map(|s| &s.files));
    let named = crate::infra::url::object_url(url, planned.set.as_ref().map_or("", |s| s.named_key.as_str()));
    out.json_owned("zarr.json", root_json(ome, "tiff", &named, Some(own)));
    out.summary = json!({"axes": axes, "levels": shapes, "references": out.refs.len()});
    Ok(out)
}

/// The TIFF image: one array per level, its chunks the tiles of each plane. `copied` holds the
/// bytes of the chunks the windows sample (`reads`).
pub fn project(ir: &Ir, planned: &TiffPlan, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    let axes = &planned.axes;
    let data_type = tiled::data_type(&planned.format)?;
    let (mut out, shapes) = arrays(ir, planned, url, None)?;
    let sampled = tiled::sampled(&out, planned, &samples(planned), |lv| level_shape(planned, lv).2, &data_type, copied);
    let mut ome = tiled::ome(axes, &planned.geometry, planned.levels.len(), planned.name.as_deref())?;
    if let Some(omero) = omero(planned, planned.sizes.c, &data_type, &sampled) {
        ome["omero"] = omero;
    }
    out.json_owned("zarr.json", root_json(ome, "tiff", url, Some(tiled::own(&planned.format, planned.micromanager.as_deref()))));
    out.summary = json!({"axes": axes, "levels": shapes, "references": out.refs.len()});
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::tiff::plan::TiffPlan;
    fn plan(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<crate::project::tiff::plan::TiffPlan> {
        crate::project::tiff::plan::plan_tiff(description, ir.limits())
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

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = crate::formats::tiff::description::FileSet;
    type Plan = crate::project::tiff::plan::TiffPlan;
    fn plan(&self, ir: &Ir, description: &crate::formats::tiff::description::FileSet, _: &crate::out::Chunking) -> crate::error::Res<crate::project::tiff::plan::TiffPlan> {
        crate::project::tiff::plan::plan_set(description, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &crate::formats::tiff::description::FileSet, url: &str, copied: &Copied,
               chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project_set(ir, &plan, url, copied)
    }
    /// The bytes the image's windows sample (formats/tiff/spec.md §7.4
    /// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#74-several-files>).
    fn reads(&self, ir: &Ir, description: &crate::formats::tiff::description::FileSet, chunking: &crate::out::Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        set_reads(ir, &crate::layouts::Convention::plan(self, ir, description, chunking)?)
    }
    fn gives_ome_image(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::project::tiff::plan::Format;

    /// A plan of one sample a pixel and nothing else.
    fn one_sample() -> TiffPlan {
        TiffPlan { format: Format { spp: 1, ..Default::default() }, ..Default::default() }
    }

    #[test]
    fn omero_lists_at_most_64_channels() {
        let planned = one_sample();
        assert_eq!(omero(&planned, 64, "uint8", &[]).unwrap()["channels"].as_array().map_or(0, Vec::len), 64);
        assert_eq!(omero(&planned, 65, "uint8", &[]), None);
    }

    #[test]
    fn omero_of_a_float_type_needs_every_window_sampled() {
        let w = Some(json!({"min": -1.0, "max": 2.0, "start": 0.5, "end": 1.5}));
        assert_eq!(omero(&one_sample(), 1, "float32", &[]), None);
        assert_eq!(omero(&one_sample(), 2, "float32", &[w.clone(), None]), None);
        assert_eq!(omero(&one_sample(), 1, "float32", &[w.clone()]).unwrap()["channels"][0]["window"], w.unwrap());
    }
}
