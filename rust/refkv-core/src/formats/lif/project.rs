//! The LIF image projection (spec/zarrify/lif.md §4
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#4-output>, and the source
//! metadata of §5 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#5-source-metadata>)
//! from a valid IR, the parser's description and refkv's plan of it (`lif::plan`), which holds
//! each image's checks and layout: one image per field of each image element, whose
//! chunks are bands of a plane of its memory block. A LAS X project (spec/zarrify/lif.md §8
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#8-las-x-documents>) has the same
//! images, whose memory blocks are in the LOFs of a store IR.

use crate::error::Error;

use super::store::object_key;
use super::vsi::object_url;
use super::{arr, key, n, obj, strs};
use crate::ir::Ir;
use crate::out::{array_json, bioformats2raw, bytes_codec, declare, full_window, group_doc, image_ome, omero_channel, omero_json, transpose_codec, Out, Part};
use crate::ir::refs::Refs;
use serde_json::{json, Map, Value as J};
use std::collections::HashMap;

/// The longest image name, in UTF-8 bytes, an image's `name` takes, and the most channels its
/// `omero` lists (spec/zarrify/lif.md §4.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#42-images>).
const MAX_NAME: usize = 256;
const MAX_OMERO: usize = 64;
/// The DimID of a mosaic's tiles.
const MOSAIC: u64 = 10;

/// The data element of each memory block of the file at element `file` (the root of a file IR, a
/// LOF's object in a store IR), by the block's index: (start, length, form).
fn block_data(ir: &Ir, file: u32) -> HashMap<u64, (u64, u64, u32)> {
    let mut out = HashMap::new();
    for &b in ir.children(file) {
        if ir.names.get(ir.name[b as usize]) != "blocks/" {
            continue;
        }
        for &c in ir.children(b) {
            if let Some(f) = ir.form_id(c).filter(|_| ir.name_of(c) == "data") {
                out.insert(ir.nidx[b as usize], (ir.start[c as usize], ir.len[c as usize], f));
            }
        }
    }
    out
}

/// A series image's name: its element's Name, and its field when the element has several.
fn image_name(name: &J, field: Option<(&str, usize)>) -> J {
    let base = name.as_str().filter(|s| !s.is_empty() && s.len() <= MAX_NAME);
    match (base, field) {
        (Some(b), None) => json!(b),
        (Some(b), Some((word, f))) => json!(format!("{b} ({word} {f})")),
        (None, Some((word, f))) => json!(format!("{word} {f}")),
        (None, None) => J::Null,
    }
}

/// A LIF, LOF or LIFEXT file's output, from its IR, the parser's description and refkv's plan of
/// it (`lif::plan::plan`).
pub fn project(ir: &Ir, description: &J, url: &str) -> crate::error::Res<Out> {
    let plan = crate::formats::lif::plan::plan(description)?;
    let series = n(&plan["series"]);
    let mut out = Out::new(url);
    let mut own = json!({"version": plan["version"]});
    if let Some(file) = description["file"].as_str().filter(|&f| f != "lif") {
        own["file"] = json!(file);
    }
    bioformats2raw(&mut out, "lif", url, own, series as usize, series > 0);
    let mut refs = Refs::new(ir, out);
    let chunks = images(ir, &plan, &mut refs)?;
    let mut out = refs.out;
    out.summary = json!({"version": plan["version"], "images": arr(&plan["images"]).len(), "series": series,
                         "blocks": arr(&description["blocks"]).len(), "chunks": chunks});
    Ok(out)
}

/// A LAS X project's output, from its store IR, the store run's description and refkv's plan of
/// it (`lif::plan::plan_set`): the root names the named document and records every sibling and
/// every image it leaves out (spec/zarrify/lif.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#51-the-root>).
pub fn project_set(ir: &Ir, description: &J, url: &str) -> crate::error::Res<Out> {
    let plan = crate::formats::lif::plan::plan_set(description)?;
    let series = n(&plan["series"]);
    let mut out = Out::new(url);
    let mut own = json!({"version": description["version"], "file": "set", "files": description["files"]});
    if !arr(&plan["not_presented"]).is_empty() {
        own["not_presented"] = plan["not_presented"].clone();
    }
    let named = object_url(url, description["named_key"].as_str().unwrap_or(""));
    bioformats2raw(&mut out, "lif", &named, own, series as usize, series > 0);
    let mut refs = Refs::new(ir, out);
    let chunks = images(ir, &plan, &mut refs)?;
    let mut out = refs.out;
    // a LOF no image uses: still a source, as an object nothing else uses (spec/zarrify/lif.md §8.2
    // <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#82-the-siblings>)
    for lof in arr(&plan["unused"]) {
        let key = lof[0].as_str().unwrap_or("");
        out.refs(&object_key(key), vec![Part::Obj(key.to_string(), 0, n(&lof[1]))]);
    }
    out.summary = json!({"version": description["version"], "images": arr(&plan["images"]).len(), "series": series,
                         "documents": arr(&description["documents"]).len(), "lofs": arr(&description["lofs"]).len(),
                         "blocks": plan["blocks"], "notPresented": arr(&plan["not_presented"]).len(), "chunks": chunks});
    Ok(out)
}

/// Each image of the plan: its groups and arrays, and its chunks' references; the chunks.
fn images(ir: &Ir, plan: &J, refs: &mut Refs) -> crate::error::Res<u64> {
    let file_blocks = if ir.store { HashMap::new() } else { block_data(ir, 0) };
    let mut s = 0u64;
    let mut chunks = 0u64;
    for im in arr(&plan["images"]) {
        // in a store IR, the LOF that holds its block
        let object = im["object"].as_u64().map(|e| e as u32);
        let lof_blocks = object.map(|e| block_data(ir, e));
        let blocks = lof_blocks.as_ref().unwrap_or(&file_blocks);
        if let Some(e) = object {
            refs.in_object_of(e);
        }
        let axes = strs(&im["axes"]);
        let shape: Vec<u64> = arr(&im["shape"]).iter().map(n).collect();
        let chunk_shape: Vec<u64> = arr(&im["chunk_shape"]).iter().map(n).collect();
        let data_type = im["data_type"].as_str().unwrap_or("uint8");
        let item = n(&im["item"]);
        let interleaved = im["interleaved"].as_bool().unwrap_or(false);
        let mut codecs = Vec::new();
        if interleaved {
            codecs.push(transpose_codec(&axes));
        }
        codecs.push(bytes_codec(item, "little"));
        let array = array_json(&shape, data_type, json!(chunk_shape), J::Array(codecs), &axes);
        // omero (spec/zarrify/lif.md §4.3 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#43-image-arrays>)
        let colors = strs(&im["colors"]);
        let resolution: Vec<u64> = arr(&im["resolution"]).iter().map(n).collect();
        let omero = (colors.len() <= MAX_OMERO).then(|| {
            let channels = colors
                .iter()
                .zip(&resolution)
                .enumerate()
                .map(|(c, (color, &bits))| {
                    let window = data_type.starts_with("uint").then(|| full_window(json!(0), json!(u64::MAX >> (64 - bits))));
                    omero_channel(&format!("C{c}"), *color, window.as_ref())
                })
                .collect();
            omero_json(channels)
        });
        let units = obj(&im["units"]);
        let scale = im["scale"].clone();
        let field_dims: Vec<u64> = arr(&im["field_dims"]).iter().map(n).collect();
        let fields = arr(&im["fields"]);
        let word = if field_dims == [MOSAIC] { "tile" } else { "field" };
        let tiles = arr(&im["tiles"]);
        let (start, length, form) = *blocks.get(&n(&im["block"])).ok_or_else(|| Error::internal("an image's block has no data"))?;
        let base = n(&im["base"]);
        let offsets: Vec<u64> = arr(&im["offsets"]).iter().map(n).collect();
        let (nt, st) = (n(&im["t"][0]), n(&im["t"][1]));
        let (nz, sz) = (n(&im["z"][0]), n(&im["z"][1]));
        let (rows, row, y_stride, band) = (n(&im["rows"]), n(&im["row"]), n(&im["y_stride"]), n(&im["band"]));
        // the planes, (coordinates, offset) of times, channels and depths, made as they are used:
        // the references' budget stops them (ir/refs.rs)
        let channel_chunks = if interleaved { 1 } else { offsets.len() };
        let planes = || {
            (0..nt).flat_map(move |t| {
                (0..channel_chunks).flat_map(move |c| (0..nz).map(move |z| (t, c, z)))
            })
        };
        for (f, field) in fields.iter().enumerate() {
            let mut meta = obj(&im["meta"]);
            if !field_dims.is_empty() {
                let index = arr(&field[0]);
                let mut m = Map::new();
                for (d, i) in field_dims.iter().zip(index) {
                    m.insert(d.to_string(), i.clone());
                }
                meta.insert("field".into(), J::Object(m));
            }
            if let Some(tile) = tiles.get(f) {
                meta.insert("tile".into(), tile.clone());
            }
            let name = image_name(&im["name"], (!field_dims.is_empty()).then_some((word, f)));
            let mut ome = image_ome(&axes, &units, std::slice::from_ref(&scale), Some(&name), None)?;
            if let Some(o) = &omero {
                ome["omero"] = o.clone();
            }
            let mut attributes = Map::new();
            attributes.insert("ome".into(), ome);
            refs.out.json(&format!("{s}/zarr.json"), &group_doc(declare(attributes, "lif", None, Some(J::Object(meta)))));
            refs.out.json(&format!("{s}/0/zarr.json"), &array);
            let at = base + n(&field[1]);
            let prefix = format!("{s}/0/c/");
            for (t, c, z) in planes() {
                let o = offsets[c] + t * st + z * sz;
                let coords: Vec<u64> = axes
                    .iter()
                    .filter_map(|a| match *a {
                        "t" => Some(t),
                        "c" => Some(c as u64),
                        "z" => Some(z),
                        _ => None,
                    })
                    .collect();
                for j in 0..rows / band {
                    let first = at + o + j * band * y_stride;
                    let parts: Vec<Part> = if y_stride == row {
                        vec![Part::Src(first, band * row)]
                    } else {
                        (0..band).map(|r| Part::Src(first + r * y_stride, row)).collect()
                    };
                    let k = key(&prefix, coords.iter().copied().chain([j, 0]));
                    refs.chunk(k, start, length, form, Some(parts))?;
                    chunks += 1;
                }
            }
            s += 1;
        }
    }
    Ok(chunks)
}

/// The projection of the profile's store run (`StoreFormat`; crate::run::store).
pub fn store_project(ir: &Ir, description: &J, url: &str, _copied: &super::Copied, _chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
    project_set(ir, description, url)
}
