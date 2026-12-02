//! The MRC image projection (formats/mrc/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#4-the-image>, and the root's
//! source metadata of §5
//! <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#5-source-metadata>) from a valid
//! IR and the parser's description of the file (§8.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#85-the-description>): the header
//! is the IR's `header` value (a gzipped file's, the description's `gzip.head`). What the array is
//! (its shape, the bits of an element, its codecs and where its one unit is) is its stored array's
//! (`stored.rs`), which the chunks are cut from. The projection makes every decision of the output
//! itself: the data type, the kind of file, the axes, the voxel size and position, and the chunks.

use crate::error::Error;

use super::{contiguous, header_json, json_text, Copied};
use crate::array::{Arrays, Chain, Span};
use crate::codecs::{self, Context, Stream};
use crate::ir::Ir;
use crate::formats::mrc::description::{Description, Elements};
use crate::formats::mrc::{data_type, header};
use crate::infra::record::Header;
use crate::out::{array_json, full_window, grid_chunks, image_ome, omero_channel, omero_json, root_json, Chunk, Chunking, Out, Part};
use crate::ir::refs::Refs;
use serde_json::{json, Map, Value as J};

/// The most bytes of a chunk of the image (formats/mrc/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#41-the-array>).
const CHUNK_BYTES: u64 = 1 << 20;
/// The space group from which a file is a volume stack (MRC2014).
const VOLUME_STACK: i64 = 401;
/// The kind of file the space group and the section count make it (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#41-the-array>).
fn kind(ispg: i64, nz: i64) -> &'static str {
    if ispg >= VOLUME_STACK {
        "volume_stack"
    } else if ispg == 0 && nz == 1 {
        "image"
    } else if ispg == 0 {
        "image_stack"
    } else {
        "volume"
    }
}

/// refkv's plan of a file: the kind of file, the array's axes, the name of each of the file's
/// dimensions (sections, rows, columns) in the stored order, whether the axis map gave them, its
/// shape, its codecs and its cut (§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#41-the-array>),
/// made for each of `reads`, the image and the dataset beside it.
pub struct Plan {
    pub kind: &'static str,
    pub axes: Vec<&'static str>,
    /// the sections', the rows' and the columns' axis names
    pub names: Vec<&'static str>,
    pub mapped: bool,
    pub shape: Vec<u64>,
    pub codecs: Vec<J>,
    /// of a gzipped file, the bytes its stream holds before the values
    pub skip: Option<u64>,
    /// the data's bytes
    pub data: Span,
    pub grid: Vec<u64>,
    pub chunks: Vec<(Vec<u64>, Chunk)>,
}

/// refkv's plan of the file the description describes.
pub fn plan(ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Plan> {
    cut(&header(raw(ir, description)?), &stored(ir, description)?, chunking)
}

/// The file's array as the source stores it: its sections, rows and columns, the bits of an
/// element, the chain of its one unit, and where that is.
struct Stored<'a> {
    shape: [u64; 3],
    item_bits: u64,
    chain: &'a Chain,
    data: Span,
}

/// The file's stored array (formats/mrc/stored-arrays.md
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc/stored-arrays.md>), keyed by its header, or
/// a gzipped file's stream. It always has a grid: one array's one unit passes no limit.
fn stored<'a>(ir: &'a Ir, description: &Description) -> crate::error::Res<Stored<'a>> {
    let odd = || Error::internal("the file's array is not described");
    let Elements { header, stream, .. } = description.elements;
    let arrays = Arrays::of(ir);
    let found = arrays.get(header.or(stream).ok_or_else(odd)?, None).ok_or_else(odd)?;
    let shape = found.array.shape.as_deref().and_then(|s| s.try_into().ok()).ok_or_else(odd)?;
    let (item_bits, chain) = (found.array.item_bits.ok_or_else(odd)?, found.chain().ok_or_else(odd)?);
    Ok(Stored { shape, item_bits, chain, data: found.one_unit()?.ok_or_else(odd)? })
}

fn cut(h: &Header, stored: &Stored, chunking: &Chunking) -> crate::error::Res<Plan> {
    let &Stored { shape: [nz, ny, nx], item_bits, chain, data } = stored;
    let (ispg, mz) = (h.get("ispg").i(), h.get("mz").i());
    let kind = kind(ispg, nz as i64);
    // the axis map: which of x, y and z the sections, rows and columns run along
    let map = [h.get("maps").i(), h.get("mapr").i(), h.get("mapc").i()];
    let mapped = map.iter().all(|&m| (1..=3).contains(&m)) && map[0] != map[1] && map[1] != map[2] && map[0] != map[2];
    let name = |m: i64| match m {
        1 => "x",
        2 => "y",
        _ => "z",
    };
    let named: Vec<&'static str> = if mapped { map.iter().map(|&m| name(m)).collect() } else { vec!["z", "y", "x"] };
    let (axes, shape): (Vec<&'static str>, Vec<u64>) = match kind {
        "image" => (named[1..].to_vec(), vec![ny, nx]),
        "volume_stack" => (
            std::iter::once("t").chain(named.iter().copied()).collect(),
            vec![nz / mz as u64, mz as u64, ny, nx],
        ),
        _ => (named.clone(), vec![nz, ny, nx]),
    };
    // a packed mode's bits per value, and the bytes a gzipped file's stream holds before the values
    let bits = codecs::count(chain, "lsb_first", "bits")?;
    let skip = codecs::count(chain, "skip", "length")?;
    let item = item_bits.div_ceil(8);
    let endian = if h.little { "little" } else { "big" };
    let codecs = codecs::zarr(chain, &Context { item, endian, stream: Stream::default() })?;
    let (offset, threshold) = (data.offset, chunking.copy_threshold);
    let cut = match bits {
        _ if skip.is_some() => Some(contiguous::whole_stream(&shape, (offset, data.length))),
        Some(k) => contiguous::packed_chunks(offset, &shape, k, CHUNK_BYTES, threshold).filter(|_| (nx * k).is_multiple_of(8)).or_else(|| Some(row_chunks(offset, &shape, k))),
        None => grid_chunks(offset, &shape, item, CHUNK_BYTES, threshold),
    };
    let (grid, chunks) = cut.ok_or_else(|| Error::internal("the data cannot be cut into chunks"))?;
    Ok(Plan { kind, axes, names: named, mapped, shape, codecs, skip, data, grid, chunks })
}

/// One chunk per row of packed values, each its whole bytes (formats/mrc/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#82-chunks>): a row starts on a
/// byte, so a chunk of several rows of an odd width would not be one run of bits.
fn row_chunks(offset: u64, shape: &[u64], bits: u64) -> (Vec<u64>, Vec<(Vec<u64>, Chunk)>) {
    let (columns, outer) = shape.split_last().expect("an MRC array has at least 2 axes");
    let row = (columns * bits).div_ceil(8);
    let count: u64 = outer.iter().product();
    let chunks = (0..count).map(|r| {
        let mut left = r;
        let mut coords = vec![0; shape.len()];
        for k in (0..outer.len()).rev() {
            coords[k] = left % outer[k];
            left /= outer[k];
        }
        (coords, Chunk::Ranges(vec![Part::Src(offset + r * row, row)]))
    }).collect();
    let grid = outer.iter().map(|_| 1).chain([*columns]).collect();
    (grid, chunks)
}

/// The data type of mode 3 (formats/mrc/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#3-data-types>): zarr-extensions'
/// `struct` of a real and an imaginary `int16`.
fn complex_int16() -> J {
    json!({"name": "struct", "configuration": {"fields": [
        {"name": "real", "data_type": "int16"},
        {"name": "imag", "data_type": "int16"},
    ]}})
}

/// The header's bytes (in the description, of a gzipped file).
fn raw<'a>(ir: &'a Ir, description: &'a Description) -> crate::error::Res<&'a [u8]> {
    match &description.gzip {
        Some(g) => Ok(g.head.as_slice()),
        None => {
            let header = description.elements.header.ok_or_else(|| Error::internal("the header is not held"))?;
            ir.value_bytes(header).ok_or_else(|| Error::internal("the header is not held"))
        }
    }
}

/// The source's ranges of the edge chunks the projection copies (§8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#82-chunks>).
pub fn reads(plan: &Plan) -> Vec<(u64, u64)> {
    contiguous::copy_reads(&plan.chunks).collect()
}

fn valid(v: f64) -> bool {
    v.is_finite() && v > 0.0
}

/// What the image makes of the file `description` describes, as `plan` cuts it, which the dataset
/// beside it reads too (`crate::formats::mrc_dataset`).
pub(crate) struct Image {
    /// the root's OME-Zarr metadata
    ome: J,
    /// the root's source metadata (§5 <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#5-source-metadata>)
    pub own: Map<String, J>,
    /// the image's array
    pub array: J,
    /// the voxel size along x, y and z, where the header gives one
    pub voxel: Vec<Option<f64>>,
    /// the origin along x, y and z, and whether it places the volume
    pub origin: Vec<f64>,
    pub placed: bool,
    /// the display window, the header's dmin and dmax, where it has one
    pub range: Option<(f64, f64)>,
    summary: J,
}

/// Where `a`, one of `x`, `y` and `z`, is among them.
pub(crate) fn index(a: &str) -> usize {
    match a {
        "x" => 0,
        "y" => 1,
        _ => 2,
    }
}

/// What the image makes of the file `description` describes, as `plan` cuts it.
pub(crate) fn image(ir: &Ir, description: &Description, plan: &Plan) -> crate::error::Res<Image> {
    let h = header(raw(ir, description)?);
    let mode = h.get("mode").i();
    let data_type = data_type(&h);
    let f = |name: &str| h.get(name).f();

    // voxel size and origin (§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#42-scales-units-and-position>)
    let cella: Vec<f64> = h.values("cella").iter().map(|v| v.f()).collect();
    let m = [h.get("mx").i(), h.get("my").i(), h.get("mz").i()];
    let voxel: Vec<Option<f64>> = (0..3)
        .map(|k| {
            if m[k] >= 1 && valid(cella[k]) {
                Some(cella[k] / m[k] as f64).filter(|v| valid(*v))
            } else {
                None
            }
        })
        .collect();
    // the origin places a volume, in angstroms; an image's is a phase origin in pixels
    let origin = crate::formats::mrc::position(&h);
    let placed = h.get("ispg").i() != 0 && origin.iter().all(|v| v.is_finite()) && origin.iter().any(|&v| v != 0.0);

    // the array (§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#41-the-array>)
    let Plan { kind, axes, mapped, shape, codecs, skip, grid, chunks, .. } = plan;
    let mut units: Map<String, J> = Map::new();
    let scales: Vec<J> = axes
        .iter()
        .map(|a| match *a {
            "t" => json!(1),
            a => match voxel[index(a)] {
                Some(v) => {
                    units.insert(a.to_string(), json!("angstrom"));
                    json!(v)
                }
                None => json!(1),
            },
        })
        .collect();
    let translation = placed.then(|| super::translation(axes, [json!(origin[0]), json!(origin[1]), json!(origin[2])]));
    let trs = translation.clone().map(|t| vec![t]);
    let mut ome = image_ome(axes, &units, &[J::Array(scales)], None, trs.as_deref())?;

    // the display window (§4.3 <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#43-channels>)
    let (lo, hi) = (f("dmin"), f("dmax"));
    let range = (mode != 3 && mode != 4 && lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi));
    if let Some((lo, hi)) = range {
        let window = full_window(json!(lo), json!(hi));
        ome["omero"] = omero_json(vec![omero_channel("C0", "FFFFFF", Some(&window))]);
    }

    let endian = if h.little { "little" } else { "big" };
    let nsymbt = h.get("nsymbt").i();
    let mut own = Map::new();
    own.insert("byte_order".into(), json!(endian));
    own.insert("kind".into(), json!(kind));
    own.insert("data_type".into(), json!(data_type));
    own.insert("header".into(), header_json(&h));
    own.insert("axis_map".into(), json!({"applied": mapped}));
    if voxel.iter().all(|v| v.is_some()) {
        own.insert("voxel_size".into(), json!({"x": voxel[0], "y": voxel[1], "z": voxel[2]}));
    }
    if let Some(skip) = skip {
        own.insert("gzip".into(), json!({"skip": skip}));
    }
    let mut array = array_json(shape, data_type, json!(grid), json!(codecs), axes);
    if data_type == "complex64" {
        // a complex fill value is its real and imaginary parts (Zarr v3)
        array["fill_value"] = json!([0, 0]);
    } else if data_type == "struct" {
        array["data_type"] = complex_int16();
        array["fill_value"] = json!({"real": 0, "imag": 0});
    }
    let sizes: Map<String, J> = axes.iter().zip(shape).map(|(a, s)| (a.to_string(), json!(s))).collect();
    // `layouts`: the layouts written beside the image, empty here: writing them lists them
    // (`layouts::write`), in this member's place, which the summary's order keeps
    let mut summary = json!({
        "kind": kind, "byteOrder": endian, "mode": mode, "dataType": data_type, "sizes": sizes,
        "chunkShape": grid, "chunks": chunks.len(),
        "voxelSize": if voxel.iter().all(|v| v.is_some()) { json!(voxel) } else { J::Null },
        "translation": placed, "axisMap": mapped, "extendedHeader": nsymbt,
        "extendedType": json_text(h.bytes("exttyp")), "layouts": [],
    });
    if skip.is_some() {
        summary["gzip"] = json!(true);
    }
    Ok(Image { ome, own, array, voxel, origin, placed, range, summary })
}

/// The image of the file `description` describes, as `plan` cuts it (§4
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#4-the-image>).
pub fn project(ir: &Ir, description: &Description, plan: Plan, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    let Image { ome, own, array, summary, .. } = image(ir, description, &plan)?;
    let mut out = Out::new(url);
    out.json("zarr.json", &root_json(ome, "mrc", url, Some(J::Object(own))));
    out.json("0/zarr.json", &array);
    let mut refs = Refs::new(ir, out);
    let mut zeros = contiguous::Zeros::of(&plan.chunks);
    contiguous::emit(&mut refs, plan.chunks, (plan.data.offset, plan.data.length, 0), copied, &["0/c/"], |c| c, &mut zeros)?;
    let mut out = refs.out;
    out.summary = summary;
    Ok(out)
}

