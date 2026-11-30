//! The TIFF image projection (spec/zarrify/tiff.md §4
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/tiff.md#4-the-image>) from a valid IR
//! and the parser's description of the file (§7.6
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/tiff.md#76-the-description>), through
//! refkv's plan of it (`tiff::plan::plan`): each level's planes name the IR's tiles or strips (a
//! short last strip padded to the chunk); the plan holds the format, sizes, scales, translation,
//! and the channels' names and colors (its `omero`); the windows of its `omero` are sampled from
//! the coarsest level's chunks, which the run reads (`reads`).

use super::tiled::{self, MAX_NAME};
use super::{along, arr, n, strs, window, Copied};
use crate::ir::Ir;
use crate::out::{full_window, omero_channel, omero_json, root_json, sample_channels, type_window, Out, Part};
use crate::formats::tiff::description::{Description, FileSet};
use crate::formats::tiff::plan::{plan, plan_set};
use crate::parsed::AnyDescription;
use crate::formats::tiff::MAX_OMERO;
use serde_json::{json, Value as J};
use std::collections::HashMap;

/// A channel's omero color from its OME-XML `Color` (a signed 32-bit integer, `RRGGBBAA`), else
/// white.
fn color(v: &J) -> String {
    match v.as_str().and_then(|s| s.trim_matches([' ', '\t', '\r', '\n']).parse::<i32>().ok()) {
        Some(c) => format!("{:06X}", (c as u32) >> 8),
        None => "FFFFFF".into(),
    }
}

/// Whether the samples decode to RGB: PhotometricInterpretation 2, or 6 with JPEG tiles.
fn rgb(planned: &J) -> bool {
    let (interpretation, compression) = (n(&planned["interpretation"]), n(&planned["compression"]));
    n(&planned["spp"]) > 1 && (interpretation == 2 || (interpretation == 6 && compression == 7))
}

/// The `omero` member (spec/zarrify/tiff.md §4.4
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/tiff.md#44-arrays>), when there are
/// at most 64 channels and each has a window: the samples, `R`, `G`, `B` when they decode to
/// RGB; else one per channel, named and colored by the OME-XML's Channels. Channel `c`'s window
/// is `sampled[c]`, sampled from the data, else the type's whole range (an integer type's).
fn omero(planned: &J, size_c: u64, data_type: &str, sampled: &[Option<J>]) -> Option<J> {
    if size_c > MAX_OMERO {
        return None;
    }
    // packed samples' range is their bits', not their type's
    let typed = if tiled::packed(planned) { Some(full_window(json!(0), json!((1u64 << n(&planned["bits"])) - 1))) } else { type_window(data_type) };
    let windows: Vec<Option<J>> = (0..size_c as usize).map(|c| sampled.get(c).cloned().flatten().or_else(|| typed.clone())).collect();
    if windows.iter().any(Option::is_none) {
        return None;
    }
    let ome = arr(&planned["ome"]["channels"]);
    let name = |c: u64| ome.get(c as usize).and_then(|o| o["name"].as_str()).filter(|s| !s.is_empty() && s.len() <= MAX_NAME);
    let spp = n(&planned["spp"]);
    if spp > 1 {
        let base = name(0).map(|s| format!("{s} ")).unwrap_or_default();
        return Some(omero_json(sample_channels(&base, spp, rgb(planned), &windows)));
    }
    let channels = (0..size_c).map(|c| {
        let label = name(c).map(str::to_string).unwrap_or_else(|| format!("C{c}"));
        omero_channel(&label, color(ome.get(c as usize).map_or(&J::Null, |o| &o["color"])), windows[c as usize].as_ref())
    });
    Some(omero_json(channels.collect()))
}

/// The axes, and a level's shape and chunk shape along them.
fn level_shape<'a>(planned: &'a J, lv: &J) -> (Vec<&'a str>, Vec<u64>, Vec<u64>) {
    let spp = n(&planned["spp"]);
    let sizes = &planned["sizes"];
    let (w, h, tw, th) = (n(&lv["w"]), n(&lv["h"]), n(&lv["tw"]), tiled::chunk_rows(lv));
    let axes = strs(&planned["axes"]);
    let shape = axes.iter().map(|a| along(a, [n(&sizes["t"]), n(&sizes["c"]), n(&sizes["z"]), h, w])).collect();
    let chunk = axes.iter().map(|a| along(a, [1, if tiled::contig(planned) { spp } else { 1 }, 1, th, tw])).collect();
    (axes, shape, chunk)
}

/// The chunks the `omero` windows sample (spec/zarrify/tiff.md §4.4
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/tiff.md#44-arrays>): one per
/// channel of the coarsest level, when the image has at most 64 channels, its samples do not
/// decode to RGB, and the core decodes its compression; else none.
fn samples(planned: &J) -> Vec<window::Sample> {
    let size_c = n(&planned["sizes"]["c"]);
    let levels = arr(&planned["levels"]);
    let Some(last) = levels.len().checked_sub(1) else { return Vec::new() };
    if size_c > MAX_OMERO || rgb(planned) || tiled::packed(planned) || !window::decodable(n(&planned["compression"])) {
        return Vec::new();
    }
    let (axes, shape, chunk) = level_shape(planned, &levels[last]);
    window::samples(&format!("{last}/c/"), &axes, &shape, &chunk, size_c, n(&planned["bits"]) / 8)
}

/// The source's ranges the windows sample (`samples`): their chunks' bytes, which the run
/// reads after the parser.
pub fn reads(ir: &Ir, description: &Description) -> crate::error::Res<Vec<(u64, u64)>> {
    let planned = &plan("tiff", description)?;
    tiled::reads(ir, planned, &samples(planned), arrays)
}

/// The levels' arrays and chunks (every level's, or only level `only`'s), and their shapes: a
/// level's chunks are the tiles of each plane (t, c, z), keyed along the axes of more than one.
fn arrays(ir: &Ir, planned: &J, url: &str, only: Option<usize>) -> crate::error::Res<(Out, Vec<Vec<u64>>)> {
    let sizes = &planned["sizes"];
    let (size_t, size_c, size_z) = (n(&sizes["t"]), n(&sizes["c"]), n(&sizes["z"]));
    let plane_c = n(&planned["plane_c"]);
    let shape = |lv: &J| {
        let (_, shape, chunk) = level_shape(planned, lv);
        (shape, chunk)
    };
    // a short last strip's zero padding: a prefix of the output's zero data source
    let mut zeros = tiled::zero_source(planned);
    tiled::arrays(ir, planned, url, only, shape, |refs, li, lv| {
        let (w, h, tw, th) = (n(&lv["w"]), n(&lv["h"]), n(&lv["tw"]), n(&lv["th"]));
        // a level in strips has one chunk a row, of one strip or, uncompressed, of the strips it
        // joins; its short last chunk is padded. Each strip is one chunk here, whatever a shard
        // pass then gathers (`shard::apply_all`)
        // (spec/zarrify/tiff.md §4.5 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/tiff.md#45-strips>)
        let across = if lv["strips"].as_bool().unwrap_or(false) { 1 } else { w.div_ceil(tw) };
        let per = across * h.div_ceil(th);
        let join = n(&lv["join"]);
        if n(&lv["shard"]) > 1 {
            // compressed strips are the inner chunks of shards, down the rows of a plane
            let along: Vec<u64> = strs(&planned["axes"]).iter().map(|a| if *a == "y" { n(&lv["shard"]) } else { 1 }).collect();
            refs.out.shard(&li.to_string(), &along);
        }
        let padding = tiled::Padding::of(refs, lv, &mut zeros)?;
        let planes = arr(&lv["planes"]);
        let prefix = format!("{li}/c/");
        for t in 0..size_t {
            for c in 0..plane_c {
                for z in 0..size_z {
                    let p = (t * plane_c + c) * size_z + z;
                    let tiles = planes.get(p as usize).and_then(|v| v.as_u64());
                    if let Some(e) = tiles {
                        refs.in_object_of(e as u32);
                    }
                    let coords = |s, row, col| {
                        let mut coords = Vec::with_capacity(5);
                        if size_t > 1 {
                            coords.push(t);
                        }
                        if size_c > 1 {
                            coords.push(tiled::channel(planned, s, c));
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
pub fn set_reads(ir: &Ir, description: &FileSet) -> crate::error::Res<Vec<(u64, u64)>> {
    let planned = &plan_set(description)?;
    tiled::reads(ir, planned, &samples(planned), |ir, planned, url, only| {
        let (out, shapes) = arrays(ir, planned, url, only)?;
        Ok((virtual_ranges(ir, out), shapes))
    })
}

/// The image of the TIFF store run (spec/zarrify/tiff.md §7.4
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/tiff.md#74-several-files>): as `project`,
/// its references ranges of the files that hold the planes, `copied` the bytes its windows sample,
/// which the store run read (by virtual offset and length).
pub fn project_set(ir: &Ir, description: &FileSet, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    let planned = &plan_set(description)?;
    let axes = strs(&planned["axes"]);
    let data_type = tiled::data_type(planned)?;
    let (mut out, shapes) = arrays(ir, planned, url, None)?;
    let sample = samples(planned);
    let (last, _) = if sample.is_empty() { (Out::new(url), Vec::new()) } else { arrays(ir, planned, url, Some(arr(&planned["levels"]).len() - 1))? };
    let sampled = tiled::sampled(&virtual_ranges(ir, last), planned, &sample, |lv| level_shape(planned, lv).2, &data_type, copied);
    let mut ome = tiled::ome(planned, &axes, Some(&planned["name"]))?;
    if let Some(omero) = omero(planned, n(&planned["sizes"]["c"]), &data_type, &sampled) {
        ome["omero"] = omero;
    }
    let mut own = tiled::own(planned);
    own["files"] = planned["files"].clone();
    let named = super::vsi::object_url(url, planned["named_key"].as_str().unwrap_or(""));
    out.json("zarr.json", &root_json(ome, "tiff", &named, Some(own)));
    out.summary = json!({"axes": axes, "levels": shapes, "references": out.refs.len()});
    Ok(out)
}

/// The TIFF image: one array per level, its chunks the tiles of each plane. `copied` holds the
/// bytes of the chunks the windows sample (`reads`).
pub fn project(ir: &Ir, description: &Description, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    let planned = &plan("tiff", description)?;
    let axes = strs(&planned["axes"]);
    let data_type = tiled::data_type(planned)?;
    let (mut out, shapes) = arrays(ir, planned, url, None)?;
    let sampled = tiled::sampled(&out, planned, &samples(planned), |lv| level_shape(planned, lv).2, &data_type, copied);
    let mut ome = tiled::ome(planned, &axes, Some(&planned["name"]))?;
    if let Some(omero) = omero(planned, n(&planned["sizes"]["c"]), &data_type, &sampled) {
        ome["omero"] = omero;
    }
    out.json("zarr.json", &root_json(ome, "tiff", url, Some(tiled::own(planned))));
    out.summary = json!({"axes": axes, "levels": shapes, "references": out.refs.len()});
    Ok(out)
}

/// The projection of the profile's store run (`StoreFormat`; crate::run::store).
pub fn store_project(ir: &Ir, description: &FileSet, url: &str, copied: &Copied, _chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
    project_set(ir, description, url, copied)
}

/// The OME image of a TIFF input (`project::ome_image`): of a file run's description, its
/// image (`project`); of a store run's, its image across files (`project_set`).
pub fn ome_project(ir: &Ir, description: &dyn AnyDescription, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    match description.get::<FileSet>() {
        Ok(set) => project_set(ir, set, url, copied),
        Err(_) => project(ir, description.get()?, url, copied),
    }
}

/// The ranges the OME image of a TIFF input samples (`project::ome_image_reads`): of a file run's
/// description, those `reads` gives; none of a store run's, which the run read.
pub fn ome_reads(ir: &Ir, description: &dyn AnyDescription) -> crate::error::Res<Vec<(u64, u64)>> {
    match description.get::<FileSet>() {
        Ok(_) => Ok(Vec::new()),
        Err(_) => reads(ir, description.get()?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omero_lists_at_most_64_channels() {
        let planned = json!({"spp": 1});
        assert_eq!(arr(&omero(&planned, 64, "uint8", &[]).unwrap()["channels"]).len(), 64);
        assert_eq!(omero(&planned, 65, "uint8", &[]), None);
    }

    #[test]
    fn omero_of_a_float_type_needs_every_window_sampled() {
        let w = Some(json!({"min": -1.0, "max": 2.0, "start": 0.5, "end": 1.5}));
        assert_eq!(omero(&json!({"spp": 1}), 1, "float32", &[]), None);
        assert_eq!(omero(&json!({"spp": 1}), 2, "float32", &[w.clone(), None]), None);
        assert_eq!(omero(&json!({"spp": 1}), 1, "float32", &[w.clone()]).unwrap()["channels"][0]["window"], w.unwrap());
    }
}
