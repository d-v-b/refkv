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

use super::{contiguous, header_json, json_text, n, Copied};
use crate::ir::Ir;
use crate::formats::mrc::description::Description;
use crate::formats::mrc::{data_type, header};
use crate::infra::record::Header;
use crate::out::{array_json, bytes_codec, declared_group, full_window, grid_chunks, gzip_array, gzip_codecs, image_ome, omero_channel, omero_json, root_json, Chunk, Chunking, Out, Part, GZIP_LEVEL};
use crate::ir::refs::Refs;
use serde_json::{json, Map, Value as J};

/// The most bytes of a chunk of the image (formats/mrc/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#41-the-array>).
const CHUNK_BYTES: u64 = 1 << 20;
/// The space group from which a file is a volume stack (MRC2014).
const VOLUME_STACK: i64 = 401;
/// The dataset layout's node (formats/mrc-dataset/spec.md §1
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc-dataset/spec.md#1-declaration>), and
/// the most values of a chunk of its coordinate variables (conventions §9
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>).
const DATASET: &str = "dataset";
const COORD_CHUNK: u64 = 1 << 17;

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
/// made once for `reads` and once for `project`.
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

/// refkv's plan of the file the description describes.
pub fn plan(ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Plan> {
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

/// The output of the file `description` describes, as `plan` cuts it, with the layouts `layouts`
/// names beside the image (None: every one).
pub fn project(ir: &Ir, description: &Description, plan: Plan, url: &str, copied: &Copied, layouts: Option<&[String]>) -> crate::error::Res<Out> {
    let (raw, data) = parts(ir, description)?;
    let h = header(raw);
    let (offset, form) = (ir.start[data as usize], ir.form_id(data).ok_or_else(|| Error::internal("the data has no form"))?);
    let length = ir.len[data as usize];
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
    let index = |a: &str| match a {
        "x" => 0,
        "y" => 1,
        _ => 2,
    };

    // the array (§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#41-the-array>)
    let Plan { kind, axes, names, mapped, shape, item, bits, grid, chunks } = plan;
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
    let translation = placed.then(|| super::translation(&axes, [json!(origin[0]), json!(origin[1]), json!(origin[2])]));
    let trs = translation.clone().map(|t| vec![t]);
    let mut ome = image_ome(&axes, &units, &[J::Array(scales)], None, trs.as_deref())?;

    // the display window (§4.3 <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#43-channels>)
    let (lo, hi) = (f("dmin"), f("dmax"));
    let window = mode != 3 && mode != 4 && lo.is_finite() && hi.is_finite() && hi > lo;
    if window {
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
    // the dataset layout, unless the run's layouts leave it out (formats/mrc/spec.md §8
    // <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#8-mrc-profile>)
    let dataset = layouts.is_none_or(|l| l.iter().any(|v| v == DATASET));
    let mut out = Out::new(url);
    let mut root = root_json(ome, "mrc", url, Some(J::Object(own.clone())));
    if dataset {
        // the root names the dataset layout (conventions §2
        // <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>), after `source`
        root["attributes"]["refkv_zarrified"] = insert_after(&root["attributes"]["refkv_zarrified"], "source", "layouts", json!({DATASET: DATASET}));
    }
    out.json("zarr.json", &root);
    let mut codecs = match bits {
        // zarr-extensions' `packbits`, bit packing (not TIFF's PackBits), of each value's low bits
        Some(k) => vec![json!({"name": "packbits", "configuration": {"padding_encoding": "none", "last_bit": k - 1}})],
        None => vec![bytes_codec(item, endian)],
    };
    if let Some(g) = gzip {
        codecs.extend(gzip_codecs(g.skip, GZIP_LEVEL));
    }
    let mut array = array_json(&shape, data_type, json!(grid), J::Array(codecs), &axes);
    if data_type == "complex64" {
        // a complex fill value is its real and imaginary parts (Zarr v3)
        array["fill_value"] = json!([0, 0]);
    } else if data_type == "struct" {
        array["data_type"] = complex_int16();
        array["fill_value"] = json!({"real": 0, "imag": 0});
    }
    out.json("0/zarr.json", &array);
    // the dataset layout's data variable: the same array under the dataset's dimension names
    // (formats/mrc-dataset/spec.md §2
    // <https://github.com/d-v-b/refkv/blob/main/formats/mrc-dataset/spec.md#2-the-data-variable>)
    let dims: Vec<&str> = match kind {
        "image" => names[1..].to_vec(),
        "image_stack" => std::iter::once("section").chain(names[1..].iter().copied()).collect(),
        "volume_stack" => std::iter::once("volume").chain(names.iter().copied()).collect(),
        _ => names.clone(),
    };
    let mut data = array.clone();
    data["dimension_names"] = json!(dims);
    if window {
        data["attributes"]["actual_range"] = json!([lo, hi]);
    }
    if dataset {
        out.json(&format!("{DATASET}/zarr.json"), &declared_group(Map::new(), "mrc-dataset", Some(url), Some(J::Object(own))));
        out.json(&format!("{DATASET}/data/zarr.json"), &data);
    }
    let count = chunks.len();
    let mut refs = Refs::new(ir, out);
    // the data variable's chunks are the image's, not charged again
    let data_chunks = format!("{DATASET}/data/c/");
    let prefixes: Vec<&str> = if dataset { vec!["0/c/", &data_chunks] } else { vec!["0/c/"] };
    let mut zeros = contiguous::Zeros::of(&chunks);
    contiguous::emit(&mut refs, chunks, (offset, length, form), copied, &prefixes, |c| c, &mut zeros)?;
    let mut out = refs.out;
    // the coordinates (formats/mrc-dataset/spec.md §3
    // <https://github.com/d-v-b/refkv/blob/main/formats/mrc-dataset/spec.md#3-coordinates>): the
    // index along each spatial dimension with a voxel size, which CF's scale_factor and
    // add_offset make o + i * s; delta-coded and deflated (conventions §9
    // <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>)
    for (k, a) in dims.iter().enumerate().filter(|_| dataset) {
        let Some(s) = ["x", "y", "z"].contains(a).then(|| voxel[index(a)]).flatten() else { continue };
        let o = if placed { origin[index(a)] } else { 0.0 };
        let filters = vec![json!({"name": "numcodecs.delta", "configuration": {"dtype": "<u4"}})];
        let attributes = json!({"units": "angstrom", "scale_factor": s, "add_offset": o});
        gzip_array(&mut out, &format!("{DATASET}/{a}"), "uint32", shape[k], COORD_CHUNK, a, filters, attributes, |q, c| index_chunk(q * c, c));
    }
    let sizes: Map<String, J> = axes.iter().zip(&shape).map(|(a, s)| (a.to_string(), json!(s))).collect();
    let mut summary = json!({
        "kind": kind, "byteOrder": endian, "mode": mode, "dataType": data_type, "sizes": sizes,
        "chunkShape": grid, "chunks": count,
        "voxelSize": if voxel.iter().all(|v| v.is_some()) { json!(voxel) } else { J::Null },
        "translation": placed, "axisMap": mapped, "extendedHeader": nsymbt,
        "extendedType": json_text(h.bytes("exttyp")), "layouts": if dataset { json!([DATASET]) } else { json!([]) },
    });
    if gzip.is_some() {
        summary["gzip"] = json!(true);
    }
    out.summary = summary;
    Ok(out)
}

/// The values of a chunk of an index coordinate (conventions §9
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>): the indexes
/// `first .. first + count` (the ramp goes on past the array's end, into the padding), as
/// numcodecs' delta codes them (the first as it is, then each less the one before), as
/// little-endian u32.
fn index_chunk(first: u64, count: u64) -> Vec<u8> {
    let mut raw = Vec::with_capacity((count * 4) as usize);
    raw.extend_from_slice(&(first as u32).to_le_bytes());
    for _ in 1..count {
        raw.extend_from_slice(&1u32.to_le_bytes());
    }
    raw
}

/// `object` with the member `key: value` inserted after the member `after` (at the end when
/// there is none), in order: the hosts write documents' members in insertion order.
fn insert_after(object: &J, after: &str, key: &str, value: J) -> J {
    let mut out = Map::new();
    let mut done = false;
    for (k, v) in object.as_object().into_iter().flatten() {
        out.insert(k.clone(), v.clone());
        if k == after {
            out.insert(key.into(), value.clone());
            done = true;
        }
    }
    if !done {
        out.insert(key.into(), value);
    }
    J::Object(out)
}
