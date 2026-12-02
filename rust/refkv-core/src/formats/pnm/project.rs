//! The PNM image projection (formats/pnm/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#4-the-image>) from a valid IR and
//! the parser's description of the file (§8.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#85-the-description>): one image at
//! the root, whose array's chunks are ranges of the raster (§8.3
//! <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#83-chunks>). Every decision of the
//! output is made here: the data type, the axes, the channels, the chunks and the source metadata.

use super::{contiguous, Copied};
use crate::error::Error;
use crate::formats::pnm::description::Description;
use crate::ir::refs::Refs;
use crate::ir::Ir;
use crate::out::{array_json, bytes_codec, full_window, grid_chunks, image_ome, omero_channel, omero_json, root_json, transpose_codec, Chunk, Chunking, Out, RGBA};
use crate::rules;
use serde_json::{json, Map, Value as J};

/// The most bytes of a chunk (formats/pnm/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#41-the-array>).
const CHUNK_BYTES: u64 = 1 << 20;

/// refkv's plan of a file: the array's data type and axes, and the raster's cut. The raster is in
/// the order of the axes `y`, `x` and, for a color image, `c`, which the array has first.
pub struct Plan {
    pub data_type: &'static str,
    pub color: bool,
    pub axes: &'static [&'static str],
    /// the chunk shape and the chunks, in the raster's order
    pub grid: Vec<u64>,
    pub chunks: Vec<(Vec<u64>, Chunk)>,
}

/// refkv's plan of the file the description describes.
pub fn plan(d: &Description, chunking: &Chunking) -> crate::error::Res<Plan> {
    let data_type = rules::of("pnm").table("maxvals")[d.maxval.to_string()]["dtype"].as_str().ok_or_else(|| Error::internal("a maxval without a data type"))?;
    let color = d.samples > 1;
    let mut stored = vec![d.height, d.width];
    if color {
        stored.push(d.samples);
    }
    let (grid, chunks) = grid_chunks(d.raster.offset, &stored, d.item, CHUNK_BYTES, chunking.copy_threshold).ok_or_else(|| Error::internal("the raster cannot be cut into chunks"))?;
    Ok(Plan { data_type, color, axes: if color { &["c", "y", "x"] } else { &["y", "x"] }, grid, chunks })
}

/// The source's ranges of the edge chunks the projection copies (§8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#83-chunks>).
pub fn reads(plan: &Plan) -> Vec<(u64, u64)> {
    contiguous::copy_reads(&plan.chunks).collect()
}

/// Values in the raster's order, `y`, `x` and, for a color image, `c`, in the array's, `c` first.
fn ordered(mut v: Vec<u64>, color: bool) -> Vec<u64> {
    if color {
        v.rotate_right(1);
    }
    v
}

/// The image of the file `d` describes, as `plan` cuts it.
pub fn project(ir: &Ir, d: &Description, plan: Plan, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    let Plan { data_type, color, axes, grid, chunks } = plan;
    let mut shape = vec![d.height, d.width];
    if color {
        shape.push(d.samples);
    }
    let (shape, chunk_shape) = (ordered(shape, color), ordered(grid, color));

    let mut ome = image_ome(axes, &Map::new(), &[json!(vec![1; axes.len()])], None, None)?;
    // the display window: black to the maxval (§4.2
    // <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#42-channels>)
    let window = full_window(json!(0), json!(d.maxval));
    let channels = if color { &RGBA[..3] } else { &[("C0", "FFFFFF")][..] };
    ome["omero"] = omero_json(channels.iter().map(|(label, rgb)| omero_channel(label, *rgb, Some(&window))).collect());

    let own = json!({"magic": d.magic, "width": d.width, "height": d.height, "maxval": d.maxval, "comments": d.comments});
    let mut out = Out::new(url);
    out.json("zarr.json", &root_json(ome, "pnm", url, Some(own)));
    let mut codecs = Vec::new();
    if color {
        codecs.push(transpose_codec(axes));
    }
    codecs.push(bytes_codec(d.item, "big"));
    out.json("0/zarr.json", &array_json(&shape, data_type, json!(chunk_shape), J::Array(codecs), axes));

    let count = chunks.len();
    let data = d.elements.data;
    let form = ir.form_id(data).ok_or_else(|| Error::internal("the raster has no form"))?;
    let mut zeros = contiguous::Zeros::of(&chunks);
    let mut refs = Refs::new(ir, out);
    contiguous::emit(&mut refs, chunks, (d.raster.offset, d.raster.bytes, form), copied, &["0/c/"], |c| ordered(c, color), &mut zeros)?;
    let mut out = refs.out;
    let sizes: Map<String, J> = axes.iter().zip(&shape).map(|(a, s)| (a.to_string(), json!(s))).collect();
    out.summary = json!({
        "magic": d.magic, "sizes": sizes, "dataType": data_type, "maxval": d.maxval,
        "chunkShape": chunk_shape, "chunks": count, "comments": d.comments.len(),
    });
    Ok(out)
}
