//! The CZI image projection (formats/czi/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#4-output>) from a valid IR and the
//! parser's description, through refkv's plan (`czi::plan`): each image level's cells and each tile
//! array's members name the IR's data elements. Row bands come from the plan: `rows` a band holds
//! and `per` bands a tile row
//! (formats/czi/spec.md §4.3
//! <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#43-image-arrays>, with the
//! parser's band floor).

/// refkv's plan of a source (`plan.rs`, beside the parser's modules).
pub mod plan;
use crate::error::Error;

use super::{along, key};
use crate::formats::czi::coding::{pixel_type, JPEG, JPEGXR, LJPEG, LZW, UNCOMPRESSED, ZSTD0, ZSTD1};
use crate::formats::czi::cxml;
use crate::formats::czi::description::{Description, SetDescription};
use crate::project::czi::plan::{Band, Cell, Plan};
use crate::ir::Ir;
use crate::out::{bioformats2raw, bytes_codec, declare_array, declared_group, image_ome, item_size, metadata_group, omero_channel, omero_json, omero_window, rectilinear_array_json, transpose_codec, Out, Part, RGBA};
use crate::project::refs::Refs;
use serde_json::{json, Map, Value as J};

/// The node of the tile arrays (formats/czi/spec.md §4.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#44-tiles>).
const TILES: &str = "tiles";
/// The most channel indexes of an image that get `omero` metadata.
const MAX_OMERO: u64 = 64;
/// The most bytes of a channel name, in UTF-8.
const MAX_NAME: usize = 256;

pub use crate::project::czi::plan::Form;

/// A form's samples a pixel and bytes a sample.
fn form_of(f: Form) -> crate::error::Res<(Form, u64, u64)> {
    let (_, p, q) = pixel_type(f.0).ok_or_else(|| Error::internal(format!("pixel type {}", f.0)))?;
    Ok((f, p, q))
}

/// A count of the plan as an extent: none below 0.
fn whole(v: i64) -> u64 {
    v.max(0) as u64
}

/// A series' dimensions as the source metadata writes them: each letter's start.
fn dims_json(dims: &[(char, i64)]) -> Map<String, J> {
    dims.iter().map(|(l, v)| (l.to_string(), json!(v))).collect()
}

/// The codecs of a form (formats/czi/spec.md §3.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#31-pixel-types-and-codecs>):
/// `transpose` for samples, then the compression's (`chain`).
fn codecs(form: Form, data_type: &str, p: u64, axes: &[&str]) -> J {
    let mut out = if p > 1 { vec![transpose_codec(axes)] } else { vec![] };
    out.extend(chain(form, data_type));
    J::Array(out)
}

/// The codecs of a form after any `transpose` (formats/czi/spec.md §3.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#31-pixel-types-and-codecs>):
/// the compression's, for samples of `data_type`.
pub fn chain(form: Form, data_type: &str) -> Vec<J> {
    let mut out = Vec::new();
    match form.1 {
        JPEG if !form.2 => out.push(json!({"name": "imagecodecs_jpeg"})),
        JPEG | LJPEG => out.push(json!({"name": "imagecodecs_ljpeg"})),
        LZW => {
            out.push(bytes_codec(item_size(data_type), "little"));
            out.push(json!({"name": "imagecodecs_lzw"}));
        }
        JPEGXR => out.push(json!({"name": "imagecodecs_jpegxr"})),
        ZSTD0 | ZSTD1 => {
            out.push(bytes_codec(item_size(data_type), "little"));
            if form.2 {
                out.push(json!({"name": "numcodecs.shuffle", "configuration": {"elementsize": 2}}));
            }
            out.push(json!({"name": "zstd", "configuration": {"level": 0, "checksum": false}}));
        }
        _ => out.push(bytes_codec(item_size(data_type), "little")),
    }
    out
}

/// The sample letters of a pixel's `p` samples (JPEG and JPEG XR decode to RGB order).
fn sample_letters(p: u64, compression: i32) -> &'static [&'static str] {
    let rgb = compression == JPEG || compression == JPEGXR;
    match (p, rgb) {
        (3, false) => &["B", "G", "R"],
        (4, false) => &["B", "G", "R", "A"],
        (3, true) => &["R", "G", "B"],
        (4, true) => &["R", "G", "B", "A"],
        _ => &[""],
    }
}

/// An array's zarr.json, with the rectilinear chunk grid when a length is not one integer
/// (`rectilinear_array_json`).
fn array_doc(shape: &[i64], data_type: &str, lengths: &[J], codecs: J, axes: &[&str]) -> J {
    let shape: Vec<u64> = shape.iter().map(|&v| whole(v)).collect();
    rectilinear_array_json(&shape, data_type, &J::Array(lengths.to_vec()), codecs, axes)
}

/// A channel's name when it is a nonempty string of at most 256 bytes.
fn name(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.is_empty() && s.len() <= MAX_NAME)
}

/// `v` × `full`: a number (the XML's values are decimals).
fn times(v: f64, full: i64) -> J {
    json!(v * full as f64)
}

/// The `omero` channels of an image (formats/czi/spec.md §4.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#42-images>), or None past 64
/// channel indexes.
fn omero(values: &cxml::Values, form: Form, data_type: &str, p: u64, lo_c: i64, channels: u64) -> Option<J> {
    if channels * p > MAX_OMERO {
        return None;
    }
    let letters = sample_letters(p, form.1);
    let type_bits: Option<i64> = match data_type {
        "uint8" => Some(8),
        "uint16" => Some(16),
        _ => None,
    };
    let (info, display) = (&values.info, &values.display);
    fn at(l: &[cxml::Channel], c: i64) -> Option<&cxml::Channel> {
        usize::try_from(c).ok().and_then(|c| l.get(c))
    }
    let mut out = Vec::new();
    for c in lo_c..lo_c + channels as i64 {
        let (i, d) = (at(info, c), at(display, c));
        let label = i
            .and_then(|i| name(&i.name))
            .or_else(|| d.and_then(|d| name(&d.name)))
            .map(str::to_string)
            .unwrap_or_else(|| format!("C{c}"));
        let color = d
            .and_then(|d| d.color.as_deref())
            .filter(|v| !v.is_empty())
            .or_else(|| i.and_then(|i| i.color.as_deref()).filter(|v| !v.is_empty()))
            .map_or_else(|| json!("FFFFFF"), |c| json!(c));
        let window = type_bits.map(|tb| {
            let bits = [i.and_then(|i| i.bits), values.bits]
                .into_iter()
                .flatten()
                .filter_map(|b| i64::try_from(b).ok())
                .find(|&b| 1 <= b && b <= tb)
                .unwrap_or(tb);
            let (top, full) = ((1i64 << bits) - 1, (1i64 << tb) - 1);
            let low = d.and_then(|d| d.low);
            let high = d.and_then(|d| d.high);
            omero_window(json!(0), json!(top), low.map_or(json!(0), |v| times(v, full)), high.map_or(json!(top), |v| times(v, full)))
        });
        for letter in letters {
            let rgb = RGBA.iter().find(|(l, _)| l == letter).map(|(_, c)| *c);
            let name = if letter.is_empty() { label.clone() } else { format!("{label} {letter}") };
            out.push(omero_channel(&name, rgb.map_or_else(|| color.clone(), |x| json!(x)), window.as_ref()));
        }
    }
    Some(omero_json(out))
}

/// Each cell's chunks: one per band of `rows` rows, at row × per + k.
fn cell_refs(refs: &mut Refs, path: &str, axes: &[&str], compression: i32, q: u64, band: Band, cells: &[Cell]) -> crate::error::Res<()> {
    let ir = refs.ir;
    let (rows, per) = (band.rows, band.per);
    if rows == 0 {
        return Err(Error::internal("a band of no rows"));
    }
    let prefix = format!("{path}/c/");
    for cell in cells {
        let el = cell.el as u64;
        let [t, c, z, col, row, w, h] = [cell.t, cell.c, cell.z, cell.col, cell.row, cell.w, cell.h].map(whole);
        let (Some(&start), Some(&length)) = (ir.start.get(el as usize), ir.len.get(el as usize)) else {
            return Err(Error::internal(format!("no element {el}")));
        };
        let pieces: Vec<(u64, u64)> = if compression != UNCOMPRESSED {
            vec![(start, length)]
        } else {
            (0..h.div_ceil(rows)).map(|k| (start + k * rows * w * q, rows.min(h - k * rows) * w * q)).collect()
        };
        refs.in_object_of(el as u32);
        for (k, (o, len)) in pieces.into_iter().enumerate() {
            let y = row * per + k as u64;
            let coords = axes.iter().map(|a| along(a, [t, c, z, y, col]));
            refs.chunk(key(&prefix, coords), vec![Part::Src(o, len)])?;
        }
    }
    Ok(())
}

/// The CZI hierarchy of the file the description `description` describes: the root, an image group
/// per series with an array per level, and the tile arrays under `tiles`.
pub fn project(ir: &Ir, plan: &Plan, url: &str) -> crate::error::Res<Out> {
    project_named(ir, plan, url, url)
}

/// The image of the CZI store run (formats/czi/spec.md §7.9
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#79-several-files>): as `project`,
/// its references ranges of the files that hold the subblocks, its root naming the named file.
pub fn project_set(ir: &Ir, plan: &Plan, url: &str) -> crate::error::Res<Out> {
    let named = crate::infra::url::object_url(url, plan.named_key.as_deref().unwrap_or(""));
    project_named(ir, plan, url, &named)
}

/// The hierarchy of the plan `planned` at the store or file URL `url`, whose root names the input
/// `named`.
fn project_named(ir: &Ir, planned: &Plan, url: &str, named: &str) -> crate::error::Res<Out> {
    let values = &planned.values;
    let (images, tiles) = (&planned.images, &planned.tiles);
    let mut out = Out::new(url);
    out.lazy.push(format!("{TILES}/"));
    let root = serde_json::to_value(&planned.root).map_err(Error::internal)?;
    bioformats2raw(&mut out, "czi", named, root, images.len(), !images.is_empty());
    let mut refs = Refs::new(ir, out);
    for (k, im) in images.iter().enumerate() {
        let axes = &im.axes;
        let (form, p, q) = form_of(im.form)?;
        let dtype = im.dtype;
        let units: Map<String, J> = im.units.iter().map(|&(a, u)| (a.to_string(), json!(u))).collect();
        let scales: Vec<J> = im.scales.iter().map(|s| json!(s)).collect();
        let translations: Vec<J> = im.translations.iter().map(|t| json!(t)).collect();
        let translations = (!translations.is_empty()).then_some(translations.as_slice());
        let mut ome = image_ome(axes, &units, &scales, Some(&json!(im.name)), translations)?;
        if let Some(o) = omero(values, form, dtype, p, im.lo[1], whole(im.extent[1])) {
            ome["omero"] = o;
        }
        let mut a = Map::new();
        a.insert("ome".into(), ome);
        let own = (!im.dims.is_empty()).then(|| json!({"dimensions": dims_json(&im.dims)}));
        refs.out.json(&format!("{k}/zarr.json"), &declared_group(a, "czi", None, own));
        for (di, lv) in im.levels.iter().enumerate() {
            let path = format!("{k}/{di}");
            refs.out.json(&format!("{path}/zarr.json"), &array_doc(&lv.shape, dtype, &lv.chunks, codecs(form, dtype, p, axes), axes));
            cell_refs(&mut refs, &path, axes, form.1, q, lv.band, &lv.cells)?;
        }
    }
    if !tiles.is_empty() {
        metadata_group(&mut refs.out, TILES, None);
    }
    for (k, t) in tiles.iter().enumerate() {
        let axes = &t.axes;
        let (form, p, q) = form_of(t.form)?;
        let dtype = t.dtype;
        let mut own = Map::new();
        if !t.dims.is_empty() {
            own.insert("dimensions".into(), J::Object(dims_json(&t.dims)));
        }
        own.insert("x".into(), json!(t.x));
        own.insert("y".into(), json!(t.y));
        own.insert("size".into(), json!(t.size));
        own.insert("stored_size".into(), json!(t.stored_size));
        own.insert("planes".into(), json!({"t": t.planes[0], "c": t.planes[1], "z": t.planes[2]}));
        own.insert("copy".into(), json!(t.copy));
        let mut doc = array_doc(&t.shape, dtype, &t.chunks, codecs(form, dtype, p, axes), axes);
        declare_array(&mut doc, "czi", J::Object(own));
        let path = format!("{TILES}/{k}");
        refs.out.json(&format!("{path}/zarr.json"), &doc);
        cell_refs(&mut refs, &path, axes, form.1, q, t.band, &t.members)?;
    }
    let mut out = refs.out;
    let summary_images: Vec<J> = images
        .iter()
        .map(|im| J::Array(im.levels.iter().map(|lv| json!([lv.factor, lv.grid[0], lv.grid[1]])).collect()))
        .collect();
    out.summary = json!({"subblocks": planned.subblocks, "images": summary_images, "tiles": tiles.len()});
    Ok(out)
}

/// The projection of the profile's store run (`StoreFormat`; crate::formats).
pub fn store_project(ir: &Ir, description: &SetDescription, url: &str, _copied: &super::Copied, _chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
    project_set(ir, &crate::project::czi::plan::plan_set(description, ir.limits())?, url)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::czi::plan::Plan;
    fn plan(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<crate::project::czi::plan::Plan> {
        crate::project::czi::plan::plan(description, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, _copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, &plan, url)
    }
    /// An image refkv's plan's checks reject (`czi::plan`), before the run is done.
    fn admit(&self, ir: &Ir, description: &Description, chunking: &crate::out::Chunking) -> crate::error::Res<()> {
        crate::layouts::Convention::plan(self, ir, description, chunking).map(drop)
    }
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = crate::formats::czi::description::SetDescription;
    type Plan = crate::project::czi::plan::Plan;
    fn plan(&self, ir: &Ir, description: &crate::formats::czi::description::SetDescription, _: &crate::out::Chunking) -> crate::error::Res<crate::project::czi::plan::Plan> {
        crate::project::czi::plan::plan_set(description, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &crate::formats::czi::description::SetDescription, url: &str, _copied: &crate::project::Copied,
               chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project_set(ir, &plan, url)
    }
    /// An image refkv's plan's checks reject (`czi::plan`), before the run is done.
    fn admit(&self, ir: &Ir, description: &crate::formats::czi::description::SetDescription, chunking: &crate::out::Chunking) -> crate::error::Res<()> {
        crate::layouts::Convention::plan(self, ir, description, chunking).map(drop)
    }
}
