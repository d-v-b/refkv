//! The LIF image projection (formats/lif/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#4-output>, and the source
//! metadata of §5 <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#5-source-metadata>)
//! from a valid IR, the parser's description and refkv's plan of it (`lif::plan`), which holds
//! each image's checks and layout: one image per field of each image element, whose
//! chunks are bands of a plane of its memory block. A LAS X project (formats/lif/spec.md §8
//! <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#8-las-x-documents>) has the same
//! images, whose memory blocks are in the LOFs of a store IR.

/// refkv's plan of a source (`plan.rs`, beside the parser's modules).
pub mod plan;
use super::store::object_key;
use crate::infra::url::object_url;
use super::key;
use crate::formats::lif::description::{Description, File, SetDescription};
use crate::project::lif::plan::{ImagePlan, Plan, SetPlan};
use crate::ir::Ir;
use crate::out::{array_json, bioformats2raw, bytes_codec, declare, full_window, group_doc, image_ome, omero_channel, omero_json, transpose_codec, Out, Part};
use crate::project::refs::Refs;
use serde_json::{json, Map, Value as J};

/// The longest image name, in UTF-8 bytes, an image's `name` takes, and the most channels its
/// `omero` lists (formats/lif/spec.md §4.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#42-images>).
const MAX_NAME: usize = 256;
const MAX_OMERO: usize = 64;
/// The DimID of a mosaic's tiles.
const MOSAIC: u64 = 10;

/// A series image's name: its element's Name, and its field when the element has several.
fn image_name(name: Option<&str>, field: Option<(&str, usize)>) -> J {
    let base = name.filter(|s| !s.is_empty() && s.len() <= MAX_NAME);
    match (base, field) {
        (Some(b), None) => json!(b),
        (Some(b), Some((word, f))) => json!(format!("{b} ({word} {f})")),
        (None, Some((word, f))) => json!(format!("{word} {f}")),
        (None, None) => J::Null,
    }
}

/// A LIF, LOF or LIFEXT file's output, from its IR, the parser's description and refkv's plan of
/// it (`lif::plan::plan`).
pub fn project(ir: &Ir, description: &Description, plan: &Plan, url: &str) -> crate::error::Res<Out> {
    let series = plan.series;
    let mut out = Out::new(url);
    let mut own = json!({"version": plan.version});
    if description.file != File::Lif {
        own["file"] = json!(description.file.name());
    }
    bioformats2raw(&mut out, "lif", url, own, series as usize, series > 0);
    let mut refs = Refs::new(ir, out);
    let chunks = images(&plan.images, &mut refs)?;
    let mut out = refs.out;
    out.summary = json!({"version": plan.version, "images": plan.images.len(), "series": series,
                         "blocks": description.blocks.len(), "chunks": chunks});
    Ok(out)
}

/// A LAS X project's output, from its store IR, the store run's description and refkv's plan of
/// it (`lif::plan::plan_set`): the root names the named document and records every sibling and
/// every image it leaves out (formats/lif/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#51-the-root>).
pub fn project_set(ir: &Ir, description: &SetDescription, plan: &SetPlan, url: &str) -> crate::error::Res<Out> {
    let series = plan.series;
    let mut out = Out::new(url);
    let mut own = json!({"version": description.version, "file": "set", "files": description.files});
    if !plan.not_presented.is_empty() {
        own["not_presented"] = json!(plan.not_presented);
    }
    let named = object_url(url, &description.named_key);
    bioformats2raw(&mut out, "lif", &named, own, series as usize, series > 0);
    let mut refs = Refs::new(ir, out);
    let chunks = images(&plan.images, &mut refs)?;
    let mut out = refs.out;
    // a LOF no image uses: still a source, as an object nothing else uses (formats/lif/spec.md §8.2
    // <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#82-the-siblings>)
    for (key, size) in &plan.unused {
        out.refs(&object_key(key), vec![Part::Obj(key.clone(), 0, *size)]);
    }
    out.summary = json!({"version": description.version, "images": plan.images.len(), "series": series,
                         "documents": description.documents.len(), "lofs": description.lofs.len(),
                         "blocks": plan.blocks, "notPresented": plan.not_presented.len(), "chunks": chunks});
    Ok(out)
}

/// Each image of the plan: its groups and arrays, and its chunks' references; the chunks.
fn images(images: &[ImagePlan], refs: &mut Refs) -> crate::error::Res<u64> {
    let mut s = 0u64;
    let mut chunks = 0u64;
    for im in images {
        // in a store IR, the LOF that holds its block
        if let Some(e) = im.object {
            refs.in_object_of(e);
        }
        let axes = im.axes.as_slice();
        let shape = &im.shape;
        let data_type = im.data_type;
        let interleaved = im.interleaved;
        let mut codecs = Vec::new();
        if interleaved {
            codecs.push(transpose_codec(axes));
        }
        codecs.push(bytes_codec(im.item, "little"));
        let array = array_json(shape, data_type, json!(im.chunk_shape), J::Array(codecs), axes);
        // omero (formats/lif/spec.md §4.3 <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#43-image-arrays>)
        let colors = &im.colors;
        let resolution = &im.resolution;
        let omero = (colors.len() <= MAX_OMERO).then(|| {
            let channels = colors
                .iter()
                .zip(resolution)
                .enumerate()
                .map(|(c, (color, &bits))| {
                    let window = data_type.starts_with("uint").then(|| full_window(json!(0), json!(u64::MAX >> (64 - bits))));
                    omero_channel(&format!("C{c}"), *color, window.as_ref())
                })
                .collect();
            omero_json(channels)
        });
        let units = &im.units;
        let field_dims = &im.field_dims;
        let word = if *field_dims == [MOSAIC] { "tile" } else { "field" };
        let offsets = &im.offsets;
        let ((nt, st), (nz, sz)) = (im.t, im.z);
        let (rows, row, y_stride, band) = (im.rows, im.row, im.y_stride, im.band);
        // the planes, (coordinates, offset) of times, channels and depths, made as they are used:
        // the references' budget stops them (project/refs.rs)
        let channel_chunks = if interleaved { 1 } else { offsets.len() };
        let planes = || {
            (0..nt).flat_map(move |t| {
                (0..channel_chunks).flat_map(move |c| (0..nz).map(move |z| (t, c, z)))
            })
        };
        for (f, (index, offset)) in im.fields.iter().enumerate() {
            let mut meta = im.meta.clone();
            if !field_dims.is_empty() {
                let mut m = Map::new();
                for (d, i) in field_dims.iter().zip(index) {
                    m.insert(d.to_string(), json!(i));
                }
                meta.insert("field".into(), J::Object(m));
            }
            if let Some(tile) = im.tiles.get(f) {
                meta.insert("tile".into(), J::Object(tile.clone()));
            }
            let name = image_name(im.name.as_deref(), (!field_dims.is_empty()).then_some((word, f)));
            let mut ome = image_ome(axes, units, std::slice::from_ref(&im.scale), Some(&name), None)?;
            if let Some(o) = &omero {
                ome["omero"] = o.clone();
            }
            let mut attributes = Map::new();
            attributes.insert("ome".into(), ome);
            refs.out.json(&format!("{s}/zarr.json"), &group_doc(declare(attributes, "lif", None, Some(J::Object(meta)))));
            refs.out.json(&format!("{s}/0/zarr.json"), &array);
            let at = im.base + offset;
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
                    refs.chunk(k, parts)?;
                    chunks += 1;
                }
            }
            s += 1;
        }
    }
    Ok(chunks)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::lif::plan::Plan;
    fn plan(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<crate::project::lif::plan::Plan> {
        crate::project::lif::plan::plan(description, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, _copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, description, &plan, url)
    }
    /// An input refkv's plan rejects (`crate::project::lif::plan::plan`), before the run is done.
    fn admit(&self, ir: &Ir, description: &Description, chunking: &crate::out::Chunking) -> crate::error::Res<()> {
        crate::layouts::Convention::plan(self, ir, description, chunking).map(drop)
    }
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = crate::formats::lif::description::SetDescription;
    type Plan = crate::project::lif::plan::SetPlan;
    fn plan(&self, ir: &Ir, description: &crate::formats::lif::description::SetDescription, _: &crate::out::Chunking) -> crate::error::Res<crate::project::lif::plan::SetPlan> {
        crate::project::lif::plan::plan_set(description, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &crate::formats::lif::description::SetDescription, url: &str, _copied: &crate::project::Copied,
               chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project_set(ir, description, &plan, url)
    }
}
