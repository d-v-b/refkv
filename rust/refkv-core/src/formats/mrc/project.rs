//! The MRC image projection (formats/mrc/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#4-the-image>, and the root's
//! source metadata of §5
//! <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#5-source-metadata>) from a valid
//! IR and the parser's description of the file (§8.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#85-the-description>): the header
//! is the IR's `header` value (a gzipped file's, the description's `gzip.head`), and the array's
//! chunks are cut from its `data` element. The projection makes every decision of the output
//! itself: the data type, the kind of file, the axes, the voxel size and position, and the chunks.

use crate::error::Error;

use super::{contiguous, n, Copied};
use crate::infra::record::header_json;
use crate::infra::text::json_text;
use crate::ir::Ir;
use crate::formats::mrc::description::Description;
use crate::formats::mrc::{data_type, header};
use crate::infra::record::Header;
use crate::out::{array_json, bytes_codec, full_window, grid_chunks, gzip_codecs, image_ome, omero_channel, omero_json, root_json, Chunk, Chunking, Out, Part, GZIP_LEVEL};
use crate::project::refs::Refs;
use crate::rules::{self, num};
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
/// shape and its cut (§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#41-the-array>),
/// made for each of `reads`, the image and the dataset beside it.
pub struct Plan {
    pub kind: &'static str,
    pub axes: Vec<&'static str>,
    /// the sections', the rows' and the columns' axis names
    pub names: Vec<&'static str>,
    pub mapped: bool,
    pub shape: Vec<u64>,
    pub item: u64,
    /// a packed mode's bits per value
    pub bits: Option<u64>,
    pub grid: Vec<u64>,
    pub chunks: Vec<(Vec<u64>, Chunk)>,
}

/// refkv's check that it can write the file (formats/mrc/spec.md §8.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#84-gzipped-files>): a gzipped file
/// is one chunk, which a packed mode's rows cannot be when each starts on a byte and `nx` values
/// are not whole bytes (the role `gzip_packed`).
fn admit(ir: &Ir, description: &Description) -> crate::error::Res<()> {
    if description.gzip.is_none() {
        return Ok(());
    }
    let (raw, _) = parts(ir, description)?;
    let h = header(raw);
    let rules = crate::rules::of("mrc").without_budgets();
    match rules.table("modes")[h.get("mode").i().to_string()]["bits"].as_u64() {
        Some(k) => rules.check("gzip_packed", rules::env([("nx", num(h.get("nx").i() as f64)), ("bits", num(k as f64))])),
        None => Ok(()),
    }
}

/// refkv's plan of the file the description describes, of a file it admits (`admit`).
pub fn plan(ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Plan> {
    admit(ir, description)?;
    let (raw, data) = parts(ir, description)?;
    cut(&header(&raw), (ir.start[data as usize], ir.len[data as usize]), description.gzip.is_some(), chunking)
}

fn cut(h: &Header, (offset, length): (u64, u64), gzipped: bool, chunking: &Chunking) -> crate::error::Res<Plan> {
    let (nx, ny, nz) = (h.get("nx").i() as u64, h.get("ny").i() as u64, h.get("nz").i() as u64);
    let (ispg, mz) = (h.get("ispg").i(), h.get("mz").i());
    let spec = &crate::rules::of("mrc").table("modes")[h.get("mode").i().to_string()];
    let item = n(&spec["bytes"]);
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
    let bits = spec["bits"].as_u64();
    let threshold = chunking.copy_threshold;
    let cut = match bits {
        _ if gzipped => Some(contiguous::whole_stream(&shape, (offset, length))),
        Some(k) => contiguous::packed_chunks(offset, &shape, k, CHUNK_BYTES, threshold).filter(|_| (nx * k).is_multiple_of(8)).or_else(|| Some(row_chunks(offset, &shape, k))),
        None => grid_chunks(offset, &shape, item, CHUNK_BYTES, threshold),
    };
    let (grid, chunks) = cut.ok_or_else(|| Error::internal("the data cannot be cut into chunks"))?;
    Ok(Plan { kind, axes, names: named, mapped, shape, item, bits, grid, chunks })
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

/// The header's bytes (in the description, of a gzipped file) and the data's element.
fn parts<'a>(ir: &'a Ir, description: &'a Description) -> crate::error::Res<(&'a [u8], u32)> {
    let elements = &description.elements;
    let raw = match &description.gzip {
        Some(g) => g.head.as_slice(),
        None => {
            let header = elements.header.ok_or_else(|| Error::internal("the header is not held"))?;
            ir.value_bytes(header).ok_or_else(|| Error::internal("the header is not held"))?
        }
    };
    Ok((raw, elements.data))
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
/// beside it reads too (`crate::layouts::mrc_dataset`).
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
    let (raw, _) = parts(ir, description)?;
    let h = header(raw);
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
    let Plan { kind, axes, mapped, shape, item, bits, grid, chunks, .. } = plan;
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
    let gzip = description.gzip.as_ref();
    if let Some(g) = gzip {
        own.insert("gzip".into(), json!({"skip": g.skip}));
    }
    let mut codecs = match bits {
        // zarr-extensions' `packbits`, bit packing (not TIFF's PackBits), of each value's low bits
        Some(k) => vec![json!({"name": "packbits", "configuration": {"padding_encoding": "none", "last_bit": k - 1}})],
        None => vec![bytes_codec(*item, endian)],
    };
    if let Some(g) = gzip {
        codecs.extend(gzip_codecs(g.skip, GZIP_LEVEL));
    }
    let mut array = array_json(shape, data_type, json!(grid), J::Array(codecs), axes);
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
    if gzip.is_some() {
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
    contiguous::emit(&mut refs, plan.chunks, copied, &["0/c/"], |c| c, &mut zeros)?;
    let mut out = refs.out;
    out.summary = summary;
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = Plan;
    fn plan(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Self::Plan> {
        plan(ir, description, chunking)
    }
    fn admit(&self, ir: &Ir, description: &Description, _: &Chunking) -> crate::error::Res<()> {
        admit(ir, description)
    }
    /// The image; the dataset beside it is a layout of its own (`crate::layouts::mrc_dataset`).
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &Copied, chunking: &Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, description, plan, url, copied)
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        Ok(reads(&crate::layouts::Convention::plan(self, ir, description, chunking)?))
    }
}
