//! The DICOM image projection (formats/dicom/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#4-output>) from a valid IR and
//! the parser's description of the file (§7.8
//! <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#78-the-description>), through
//! refkv's plan of it (`dicom::plan::plan`): each frame's chunk names the IR's data elements under
//! the top-level Pixel Data (its fragments by the plan's `bounds`, or one per frame), made explicit
//! about its color transform for a JPEG with three samples; the plan holds the array, its scales
//! and the window. The root's source metadata is made from the description's file in the DICOM
//! JSON Model (`root`).

/// refkv's plan of a source (`plan.rs`, beside the parser's modules).
pub mod plan;
use crate::error::Error;

use super::key;
use crate::formats::dicom::description::{Description, Palette, Structure};
use crate::project::dicom::plan::{data_type_of, parts_of, Plan};
use crate::ir::Ir;
use crate::formats::dicom::json::{bulk_data_uri, PER_FRAME};
use crate::infra::deep::{clone_json, drop_json, grow};
use crate::infra::json::{js_string_size, json_size};
use crate::out::{array_json, bytes_codec, image_ome, item_size, omero_channel, omero_json, root_json, transpose_codec, Out, Part, RGBA};
use crate::project::refs::Refs;
use crate::project::source::FILE;
use serde_json::{json, Map, Value as J};

/// The channels of an image of YCbCr samples as stored, its labels and colors.
const YBR: [(&str, &str); 3] = [("Y", "FFFFFF"), ("Cb", "0000FF"), ("Cr", "FF0000")];

/// A data type as `imagecodecs_dicomrle`'s `dtype` names it, as NumPy writes it.
fn numpy_dtype(data_type: &str) -> String {
    let size = item_size(data_type);
    let order = if size == 1 { '|' } else { '<' };
    let kind = if data_type.starts_with('u') { 'u' } else { 'i' };
    format!("{order}{kind}{size}")
}

/// The array `palette` (formats/dicom/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#41-the-palette>): each chunk one
/// lookup table's entries, in the file.
fn palette(refs: &mut Refs, p: &Palette, endian: &str) -> crate::error::Res<()> {
    let (entries, cell) = (p.entries, p.cell);
    let data_type = data_type_of(8 * cell, false);
    refs.out.json("palette/zarr.json", &array_json(&[3, entries], &data_type, json!([1, entries]), json!([bytes_codec(cell, endian)]), &["c", "i"]));
    for (k, &table) in p.tables.iter().enumerate() {
        let (start, length) = (table, entries * cell);
        refs.chunk(format!("palette/c/{k}/0"), vec![Part::Src(start, length)])?;
    }
    Ok(())
}

/// Whether a frame's samples are stored interleaved, so that `transpose` comes first: 3 samples
/// of Planar Configuration 0, but for RLE, whose frames decode to planar samples (formats/dicom/spec.md
/// §2.1 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#21-transfer-syntax>).
pub fn transposed(codec: &str, spp: u64, planar: bool) -> bool {
    spp == 3 && !planar && codec != "dicomrle"
}

/// The codec of a frame after any `transpose` (formats/dicom/spec.md §2.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#21-transfer-syntax>), by the
/// transfer syntax's codec (`native` for none), for samples of `data_type`, `spp` a pixel, in the
/// byte order `endian` of native ones.
pub fn chain(codec: &str, data_type: &str, spp: u64, endian: &str) -> J {
    match codec {
        // zarr-extensions' `packbits`, bit packing (not TIFF's PackBits)
        "native" if data_type == "bool" => json!({"name": "packbits", "configuration": {"padding_encoding": "none"}}),
        "native" => bytes_codec(item_size(data_type), endian),
        "dicomrle" => json!({"name": "imagecodecs_dicomrle", "configuration": {"dtype": numpy_dtype(data_type)}}),
        "htj2k" if spp == 3 => json!({"name": "imagecodecs_htj2k", "configuration": {"planar": false}}),
        c => json!({"name": format!("imagecodecs_{c}")}),
    }
}

/// the most bytes of one member of the root's `meta` or `dataset`, and of the two together
const MAX_MEMBER: usize = 1 << 14;
const MAX_ROOT: usize = 1 << 16;

/// A URI relative to the file (`bulk_data_uri`), relative to the file's hierarchy: to the entry that
/// references the file whole (§5.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#52-the-datasets-as-json>).
fn placed(uri: &str) -> String {
    format!("{FILE}{uri}")
}

/// Each `BulkDataURI` of `v`, an attribute of the DICOM JSON Model, as the hierarchy has it.
fn place_uris(v: &mut J) {
    match v {
        J::Object(m) => grow(|| {
            for (k, v) in m.iter_mut() {
                match v {
                    J::String(uri) if k == "BulkDataURI" => *uri = placed(uri),
                    v => place_uris(v),
                }
            }
        }),
        J::Array(a) => grow(|| a.iter_mut().for_each(place_uris)),
        _ => {}
    }
}

/// The root's source metadata (§5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#51-the-root>), from the
/// description's file in the DICOM JSON Model (`dicom_json`): the preamble where it is not all
/// zeros; `meta` and `dataset` without the Per-Frame Functional Groups Sequence and the members
/// that would make the root large (`move_large`), each value kept out of the JSON naming its bytes
/// under the source node (`place_uris`); and the paths of the pixel data's extra bytes, unreferenced bytes,
/// fragments and the trailing bytes, where the file has them.
pub fn root(d: &Description) -> J {
    let model = &d.dicom_json;
    let mut root = Map::new();
    if !model["preamble"].is_null() {
        root.insert("preamble".into(), model["preamble"].clone());
    }
    let members = |k: &str| match &model[k] {
        J::Object(m) => m.iter().map(|(k, v)| (k.clone(), clone_json(v))).collect(),
        _ => Map::new(),
    };
    let (mut meta, mut dataset) = (members("meta"), members("dataset"));
    if let Some(v) = dataset.swap_remove(PER_FRAME) {
        drop_json(v);
    }
    // in the hierarchy before their sizes are counted
    meta.values_mut().chain(dataset.values_mut()).for_each(place_uris);
    move_large(&mut meta, &mut dataset);
    for (k, mut m) in [("meta", meta), ("dataset", dataset)] {
        m.sort_keys();
        root.insert(k.into(), J::Object(m));
    }
    let pixel = &d.pixel_data;
    match &pixel.structure {
        Structure::Native { extra, .. } => {
            if let (Some(extra), false) = (extra, pixel.encapsulated) {
                root.insert("pixel_extra".into(), json!(placed(&bulk_data_uri(extra.offset, extra.bytes))));
            }
        }
        Structure::Encapsulated { offset_table, bounds, extended_offset_table, .. } => {
            if let Some(eot) = extended_offset_table.as_ref().filter(|e| e.skips) {
                root.insert("pixel_unreferenced".into(), json!(true));
                if !eot.headers {
                    root.insert("pixel_unreferenced_headers".into(), json!(true));
                }
            }
            if bounds.windows(2).any(|w| w[1] - w[0] > 1) {
                root.insert("pixel_fragments".into(), json!(true));
            }
            if *offset_table {
                root.insert("pixel_offset_table".into(), json!(true));
            }
        }
    }
    if let Some(trailing) = &d.trailing {
        root.insert("trailing".into(), json!(placed(&bulk_data_uri(trailing.offset, trailing.bytes))));
    }
    J::Object(root)
}

fn object_size(sizes: &[(String, usize)]) -> usize {
    2 + sizes.len().saturating_sub(1) + sizes.iter().map(|(k, n)| js_string_size(k) + 1 + n).sum::<usize>()
}

/// Leaves out of the root's `meta` and `dataset` the members that would make it large:
/// each over 16384 bytes, then, while the two are over 65536 together, the largest left
/// (of equal sizes, the first by name, `meta`'s before `dataset`'s).
fn move_large(meta: &mut Map<String, J>, dataset: &mut Map<String, J>) {
    let mut sizes: [Vec<(String, usize)>; 2] = [Vec::new(), Vec::new()];
    for (i, members) in [&mut *meta, &mut *dataset].into_iter().enumerate() {
        let keys: Vec<String> = members.keys().cloned().collect();
        for k in keys {
            let n = json_size(&members[&k]);
            if n > MAX_MEMBER {
                if let Some(v) = members.swap_remove(&k) {
                    drop_json(v);
                }
            } else {
                sizes[i].push((k, n));
            }
        }
    }
    let mut total: usize = sizes.iter().map(|s| object_size(s)).sum();
    let mut largest: Vec<(usize, String, usize)> = sizes.iter().enumerate().flat_map(|(i, s)| s.iter().map(move |(k, n)| (*n, k.clone(), i))).collect();
    largest.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
    for (n, k, i) in largest {
        if total <= MAX_ROOT {
            break;
        }
        let members = if i == 0 { &mut *meta } else { &mut *dataset };
        total -= js_string_size(&k) + 1 + n + usize::from(members.len() > 1);
        if let Some(v) = members.swap_remove(&k) {
            drop_json(v);
        }
    }
}

/// The output of the file `description` describes.
pub fn project(ir: &Ir, d: &Description, plan: &Plan, url: &str) -> crate::error::Res<Out> {
    let attributes = &d.attributes;
    let axes = &plan.axes;
    let (shape, chunk) = (&plan.shape, &plan.chunk_shape);
    let data_type = plan.data_type.as_str();
    let codec = d.compression;
    let spp = attributes.samples_per_pixel.unwrap_or(0);
    let (planar, count, across) = (plan.planar, plan.count, plan.across);
    let whole_slide = plan.whole_slide;
    let fa = plan.frame_axis;
    let little = d.little;
    let endian = if little { "little" } else { "big" };
    // an RLE frame decodes to planar samples, all others to interleaved ones
    let mut codecs = if transposed(codec, spp, planar) { vec![transpose_codec(&axes)] } else { vec![] };
    codecs.push(chain(codec, data_type, spp, endian));
    let units: Map<String, J> = plan.units.iter().map(|&(x, u)| (x.to_string(), json!(u))).collect();
    let mut ome = image_ome(axes, &units, &[json!(plan.scale)], None, None)?;
    let window = serde_json::to_value(plan.window).map_err(Error::internal)?;
    let photometric = attributes.photometric_interpretation.as_deref().unwrap_or("");
    let channels: Vec<J> = if spp == 1 {
        let mut c = omero_channel(if photometric == "PALETTE COLOR" { "index" } else { "gray" }, "FFFFFF", Some(&window));
        if photometric == "MONOCHROME1" {
            c["inverted"] = json!(true);
        }
        vec![c]
    } else if photometric == "YBR_FULL" && codec != "jpeg" {
        // as stored: only a JPEG decoder, whose frames are made explicit about it, converts them
        YBR.iter().map(|(l, c)| omero_channel(l, *c, Some(&window))).collect()
    } else {
        RGBA[..3].iter().map(|(l, c)| omero_channel(l, *c, Some(&window))).collect()
    };
    ome["omero"] = omero_json(channels);

    let mut refs = Refs::new(ir, Out::new(url));
    let mut own = root(d);
    if let Some(p) = &d.palette {
        own["palette"] = json!({"path": "palette", "first_mapped": p.first_mapped, "bits": p.bits});
    }
    refs.out.json_owned("zarr.json", root_json(ome, "dicom", url, Some(own)));
    let mut array = array_json(shape, data_type, json!(chunk), J::Array(codecs), axes);
    if data_type == "bool" {
        array["fill_value"] = json!(false);
    }
    refs.out.json("0/zarr.json", &array);
    // the data elements under Pixel Data, by name index: frames, or fragments
    let mut members = ir.members(d.elements.pixel_data);
    members.sort_unstable();
    let bounds = &plan.bounds;
    let adobe = plan.adobe;
    let mut at = 0usize;
    for f in 0..count {
        // this frame's data elements: (name index, start, length, form)
        let (lo, hi) = if bounds.is_empty() { (f, f + 1) } else { (bounds[f as usize], bounds[f as usize + 1]) };
        while at < members.len() && members[at].0 < lo {
            at += 1;
        }
        let mut mine = Vec::new();
        while at < members.len() && members[at].0 < hi {
            mine.push(members[at]);
            at += 1;
        }
        let (_, start, length, _) = *mine.first().ok_or_else(|| Error::internal(format!("frame {f} has no data element")))?;
        let mut ranges: Vec<(u64, u64)> = mine.iter().map(|m| (m.1, m.2)).collect();
        let (row, col) = if whole_slide { (f / across, f % across) } else { (0, 0) };
        let samples = if planar { 3 } else { 1 };
        for s in 0..samples {
            let parts: Vec<Part> = if planar {
                let third = length / 3;
                ranges = vec![(start + s * third, third)];
                vec![Part::Src(start + s * third, third)]
            } else {
                parts_of(&ranges, adobe)
            };
            let coords = axes.iter().map(|a| match *a {
                "c" => s,
                "y" => row,
                "x" => col,
                a if a == fa => f,
                _ => 0,
            });
            refs.chunk(key("0/c/", coords), parts)?;
        }
    }
    if let Some(p) = &d.palette {
        palette(&mut refs, p, endian)?;
    }
    let mut out = refs.out;
    let references = out.refs.len();
    out.summary = json!({
        "axes": axes,
        "shape": shape,
        "dataType": data_type,
        "transferSyntax": d.transfer_syntax,
        "photometric": photometric,
        "frames": attributes.frames().map_or(1, |f| f as u64),
        "wholeSlide": whole_slide,
        "references": references,
    });
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::dicom::plan::Plan;
    fn plan(&self, _: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<crate::project::dicom::plan::Plan> {
        Ok(crate::project::dicom::plan::plan(description))
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, _copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, description, &plan, url)
    }
    /// A file whose window or whose frames' references refkv's output cannot hold (`crate::project::dicom::plan::admit`).
    fn admit(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<()> {
        crate::project::dicom::plan::admit(description, ir.limits())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value's bytes are named relative to the file in the description, and in the hierarchy
    /// relative to it: at any depth, and nothing else of an attribute changes.
    #[test]
    fn bulk_data_uris_are_placed_in_the_hierarchy() {
        let uri = bulk_data_uri(8, 2);
        assert_eq!(uri, "?offset=8&length=2");
        let of = |u: &str| json!({"vr": "SQ", "Value": [
            {"00091001": {"vr": "OB", "BulkDataURI": u}, "duplicates": [{"00091001": {"vr": "UN", "BulkDataURI": u}}]},
            {"00091002": {"vr": "LO", "Value": ["BulkDataURI", "?offset=8&length=2"]}},
        ]});
        let mut v = of(&uri);
        place_uris(&mut v);
        assert_eq!(v, of("refkv_source/file?offset=8&length=2"));
        assert_eq!(crate::formats::dicom::json::URI_PATH, FILE.len());
    }
}
