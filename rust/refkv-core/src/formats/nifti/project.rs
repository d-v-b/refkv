//! The NIfTI image projection (formats/nifti/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#4-the-image>, and the root's
//! source metadata of §5
//! <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#5-source-metadata>) from a valid
//! IR and the parser's description of the file or pair (§7.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#76-the-description>): the header
//! is the IR's `header` value (a gzipped file's, the description's `gzip.head`), and the array's
//! chunks are cut from its `voxels` element. The projection makes every decision of the output
//! itself: the data type, the axes, the scaling, the scales, units, affine and position, and the
//! chunks.

use crate::error::Error;

use crate::infra::url::object_url;
use super::{along, contiguous, image_axes, n, Copied};
use crate::infra::record::header_json;
use crate::ir::Ir;
use crate::formats::nifti::description::Description;
use crate::formats::nifti::header;
use crate::infra::record::Header;
use crate::out::{array_json, bytes_codec, full_window, grid_chunks, gzip_codecs, image_ome, omero_channel, omero_json, root_json, Chunk, Chunking, Out, GZIP_LEVEL, RGBA};
use crate::project::refs::Refs;
use crate::rules::{self, num, Bound};
use serde_json::{json, Map, Value as J};

/// The most bytes of a chunk of the image (formats/nifti/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#41-the-array>).
const CHUNK_BYTES: u64 = 1 << 17;
/// The most channels given display windows (formats/nifti/spec.md §4.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#44-channels>).
const MAX_CHANNELS: i64 = 64;

fn valid(v: f64) -> bool {
    v.is_finite() && v > 0.0
}

/// A scale or window value: an integer where today's profile writes one.
fn int_or(v: Option<f64>, default: i64) -> J {
    v.map(|x| json!(x)).unwrap_or(json!(default))
}

/// The array's axes, the voxels' axes in file order (dimension 5 outermost, a color
/// type's samples innermost) and their sizes, the bytes of an element of the stored
/// array, and its cut (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#41-the-array>).
struct Cut {
    axes: Vec<&'static str>,
    stored: Vec<&'static str>,
    shape: Vec<u64>,
    item: u64,
    grid: Vec<u64>,
    chunks: Vec<(Vec<u64>, Chunk)>,
}

/// refkv's plan of a file or a pair: the cut of the voxel data, made once for `reads` and once for `project`.
pub struct Plan {
    /// the array's axes
    pub axes: Vec<&'static str>,
    /// the voxels' axes in file order, and their sizes
    pub stored: Vec<&'static str>,
    pub shape: Vec<u64>,
    /// the bytes of an element of the stored array
    pub item: u64,
    pub grid: Vec<u64>,
    pub chunks: Vec<(Vec<u64>, Chunk)>,
}

/// refkv's plan of the input the description describes.
pub fn plan(ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Plan> {
    let (raw, voxels) = parts(ir, description)?;
    let h = header(raw, description.version);
    // a store IR's offsets are virtual: a pair's voxels are given in the image file's
    let (vox, length) = match description.data_key {
        Some(_) => (description.voxels.offset, description.voxels.bytes),
        None => (ir.start[voxels as usize], ir.len[voxels as usize]),
    };
    let Cut { axes, stored, shape, item, grid, chunks } = cut(&rules::bound("nifti", ir.limits()), &h, (vox, length), description.gzip.is_some(), chunking)?;
    Ok(Plan { axes, stored, shape, item, grid, chunks })
}

/// Refuses a header refkv's output cannot hold, whose parse the IR describes (formats/nifti/spec.md
/// §7.1 <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#71-header>): a sixth or
/// seventh dimension of more than one, or colour data with a fifth dimension, which OME-NGFF's five
/// axes do not hold. `rules` are bound to the limits the parse kept.
fn refuse(rules: &Bound, h: &Header) -> crate::error::Res<()> {
    let dim: Vec<i64> = h.values("dim").iter().map(|x| x.i()).collect();
    let size = |i: usize| if (i as i64) <= dim[0] { dim[i] } else { 1 };
    rules.check("unused_dimensions", rules::env([("d6", num(size(6) as f64)), ("d7", num(size(7) as f64))]))?;
    rules.check("color", rules::env([("code", num(h.get("datatype").i() as f64)), ("n", num(dim[0] as f64))]))
}

/// Refuses an input refkv's output cannot hold (`refuse`), from its header alone.
fn admit(ir: &Ir, description: &Description) -> crate::error::Res<()> {
    let (raw, _) = parts(ir, description)?;
    refuse(&rules::bound("nifti", ir.limits()), &header(raw, description.version))
}

fn cut(rules: &Bound, h: &Header, (vox, length): (u64, u64), gzipped: bool, chunking: &Chunking) -> crate::error::Res<Cut> {
    refuse(rules, h)?;
    let dim: Vec<i64> = h.values("dim").iter().map(|x| x.i()).collect();
    let nd = dim[0];
    let size = |i: usize| if (i as i64) <= nd { dim[i] as u64 } else { 1 };
    let spec = &crate::rules::of("nifti").table("datatypes")[h.get("datatype").i().to_string()];
    let (bits, samples) = (n(&spec["bits"]), n(&spec["samples"]));
    let color = samples > 1;
    let axes = image_axes(nd >= 4, nd >= 5 || color, nd >= 3);
    let mut stored: Vec<&'static str> = if nd >= 5 { vec!["c"] } else { vec![] };
    stored.extend(axes.iter().filter(|a| **a != "c"));
    if color {
        stored.push("c");
    }
    let shape: Vec<u64> = stored
        .iter()
        .map(|a| along(a, [size(4), if color { samples } else { size(5) }, size(3), size(2), size(1)]))
        .collect();
    let item = bits / 8 / samples;
    let (grid, chunks) = if gzipped {
        contiguous::whole_stream(&shape, (vox, length))
    } else {
        grid_chunks(vox, &shape, item, CHUNK_BYTES, chunking.copy_threshold).ok_or_else(|| Error::internal("the voxel data cannot be cut into chunks"))?
    };
    Ok(Cut { axes, stored, shape, item, grid, chunks })
}

/// The header's bytes (in the description, of a gzipped file) and the voxel data's element.
fn parts<'a>(ir: &'a Ir, description: &'a Description) -> crate::error::Res<(&'a [u8], u32)> {
    let elements = &description.elements;
    let raw = match &description.gzip {
        Some(g) => g.head.as_slice(),
        None => {
            let header = elements.header().ok_or_else(|| Error::internal("the header is not held"))?;
            ir.value_bytes(header).ok_or_else(|| Error::internal("the header is not held"))?
        }
    };
    Ok((raw, elements.voxels()))
}

/// The source's ranges of the edge chunks the projection copies (§7.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#72-chunks>).
pub fn reads(plan: &Plan) -> Vec<(u64, u64)> {
    contiguous::copy_reads(&plan.chunks).collect()
}

/// `reads` of a pair, by virtual offset, in the image file (§7.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#75-header-and-image-pairs>).
pub fn store_reads(ir: &Ir, description: &Description, plan: &Plan) -> crate::error::Res<Vec<(u64, u64)>> {
    contiguous::object_reads(ir, description.elements.voxels(), &plan.chunks)
}

/// The output of the input `description` describes, as `plan` cuts it.
pub fn project(ir: &Ir, description: &Description, plan: Plan, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    let (raw, voxels) = parts(ir, description)?;
    let version = description.version;
    let h = header(raw, version);
    let data_key = description.data_key.as_deref();
    let dim: Vec<i64> = h.values("dim").iter().map(|x| x.i()).collect();
    let c = if dim[0] >= 5 { dim[5] as u64 } else { 1 };
    let spec = &crate::rules::of("nifti").table("datatypes")[h.get("datatype").i().to_string()];
    let (data_type, samples) = (spec["dtype"].as_str().unwrap_or("uint8"), n(&spec["samples"]));
    let color = samples > 1;
    let complex = data_type.starts_with("complex");
    let f = |name: &str| h.get(name).f();

    // value scaling (§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#42-value-scaling>)
    let mut scaling = None;
    if !color {
        let (slope, inter) = (f("scl_slope"), f("scl_inter"));
        if slope.is_finite() && slope != 0.0 {
            scaling = Some((slope, if inter.is_finite() { inter } else { 0.0 }));
        }
    }
    let nontrivial = scaling.is_some_and(|(s, i)| s != 1.0 || i != 0.0);

    // scales, units and position (§4.3
    // <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#43-scales-units-and-position>)
    let units_code = h.get("xyzt_units").i();
    let space = match units_code & 7 {
        1 => Some("meter"),
        2 => Some("millimeter"),
        3 => Some("micrometer"),
        _ => None,
    };
    let time = match units_code & 56 {
        8 => Some("second"),
        16 => Some("millisecond"),
        24 => Some("microsecond"),
        _ => None,
    };
    let pixdim: Vec<f64> = h.values("pixdim").iter().map(|v| v.f()).collect();
    let (mut affine, mut placed): (Option<&str>, Option<([f64; 3], [f64; 3])>) = (None, None);
    if h.get("sform_code").i() > 0 {
        affine = Some("sform");
        let s: Vec<f64> = ["srow_x", "srow_y", "srow_z"].iter().flat_map(|r| h.values(r)).map(|v| v.f()).collect();
        if s.iter().all(|v| v.is_finite()) && [1, 2, 4, 6, 8, 9].iter().all(|&k| s[k] == 0.0) && s[0] > 0.0 && s[5] > 0.0 && s[10] > 0.0 {
            placed = Some(([s[0], s[5], s[10]], [s[3], s[7], s[11]]));
        }
    } else if h.get("qform_code").i() > 0 {
        affine = Some("qform");
        let q = [f("quatern_b"), f("quatern_c"), f("quatern_d")];
        let o = [f("qoffset_x"), f("qoffset_y"), f("qoffset_z")];
        if q.iter().all(|&v| v == 0.0) && !(pixdim[0] < 0.0) && pixdim[1..4].iter().all(|&v| valid(v)) && o.iter().all(|v| v.is_finite()) {
            placed = Some(([pixdim[1], pixdim[2], pixdim[3]], o));
        }
    }
    let mut scale: Map<String, J> = Map::new();
    let mut units: Map<String, J> = Map::new();
    scale.insert("t".into(), int_or(valid(pixdim[4]).then_some(pixdim[4]), 1));
    scale.insert("c".into(), json!(1));
    if let (true, Some(u)) = (valid(pixdim[4]), time) {
        units.insert("t".into(), json!(u));
    }
    for (k, a) in ["x", "y", "z"].iter().enumerate() {
        let v = placed.map(|p| p.0[k]).unwrap_or(pixdim[k + 1]);
        scale.insert(a.to_string(), int_or(valid(v).then_some(v), 1));
        if let (true, Some(u)) = (valid(v), space) {
            units.insert(a.to_string(), json!(u));
        }
    }

    // channels (§4.4 <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#44-channels>)
    let mut channels = None;
    if color {
        let window = full_window(json!(0), json!(255));
        channels = Some(RGBA[..samples as usize].iter().map(|(l, k)| omero_channel(l, *k, Some(&window))).collect::<Vec<J>>());
    } else if !complex {
        let (mut lo, mut hi) = (f("cal_min"), f("cal_max"));
        if lo.is_finite() && hi.is_finite() && hi > lo && (c as i64) <= MAX_CHANNELS {
            if let Some((s, i)) = scaling {
                let (a, b) = ((lo - i) / s, (hi - i) / s);
                (lo, hi) = if b < a { (b, a) } else { (a, b) };
            }
            if lo.is_finite() && hi.is_finite() {
                let window = full_window(json!(lo), json!(hi));
                channels = Some((0..c).map(|k| omero_channel(&format!("C{k}"), "FFFFFF", Some(&window))).collect());
            }
        }
    }

    // the array (§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#41-the-array>)
    let Plan { axes, stored, shape: stored_shape, item, grid, chunks, .. } = plan;
    let shape_of = |a: &str| stored_shape[stored.iter().position(|s| *s == a).unwrap()];
    let pos = |a: &str| stored.iter().position(|s| *s == a).unwrap();
    let chunk_shape: Vec<u64> = axes.iter().map(|a| grid[pos(a)]).collect();
    let shape: Vec<u64> = axes.iter().map(|a| shape_of(a)).collect();
    let translation = placed.map(|p| super::translation(&axes, p.1.map(|v| json!(v))));
    let scales = J::Array(axes.iter().map(|a| scale[*a].clone()).collect());
    let trs = translation.clone().map(|t| vec![t]);
    let mut ome = image_ome(&axes, &units, &[scales], None, trs.as_deref())?;
    if let Some(ch) = channels {
        ome["omero"] = omero_json(ch);
    }
    let endian = if h.little { "little" } else { "big" };
    let mut own = Map::new();
    own.insert("nifti_version".into(), json!(version));
    own.insert("byte_order".into(), json!(endian));
    own.insert("header".into(), header_json(&h));
    if nontrivial {
        let (s, i) = scaling.unwrap();
        own.insert("scaling".into(), json!({"slope": s, "inter": i}));
    }
    if let Some(a) = affine {
        own.insert("affine".into(), json!({"form": a, "applied": placed.is_some()}));
    }
    let gzip = description.gzip.as_ref();
    if let Some(g) = gzip {
        own.insert("gzip".into(), json!({"skip": g.skip, "extender": description.extender, "extensions": g.extensions}));
    }
    if let Some(key) = data_key {
        own.insert("data_file".into(), json!(key));
    }
    let source_url = description.header_key.as_deref().map_or(url.to_string(), |k| object_url(url, k));
    let mut out = Out::new(url);
    out.json("zarr.json", &root_json(ome, "nifti", &source_url, Some(J::Object(own))));
    let mut codecs = Vec::new();
    if stored != axes {
        let order: Vec<usize> = stored.iter().map(|a| axes.iter().position(|b| b == a).unwrap()).collect();
        codecs.push(json!({"name": "transpose", "configuration": {"order": order}}));
    }
    codecs.push(bytes_codec(item, endian));
    if let Some(g) = gzip {
        codecs.extend(gzip_codecs(g.skip, GZIP_LEVEL));
    }
    let mut array = array_json(&shape, data_type, json!(chunk_shape), J::Array(codecs), &axes);
    if complex {
        // a complex fill value is its real and imaginary parts (Zarr v3)
        array["fill_value"] = json!([0, 0]);
    }
    out.json("0/zarr.json", &array);
    let count = chunks.len();
    let mut refs = Refs::new(ir, out);
    refs.in_object_of(voxels);
    let mut zeros = contiguous::Zeros::of(&chunks);
    // the chunks' coordinates in the array's axis order
    contiguous::emit(&mut refs, chunks, copied, &["0/c/"], |c| axes.iter().map(|a| c[pos(a)]).collect(), &mut zeros)?;
    let mut out = refs.out;
    let sizes: Map<String, J> = axes.iter().map(|a| (a.to_string(), json!(shape_of(a)))).collect();
    // whether the extender says extensions follow; a pair's header file may have none
    let extended = description.extender.as_ref().and_then(|e| e.first()).is_some_and(|&b| b != 0);
    let mut summary = json!({
        "version": version, "byteOrder": endian, "sizes": sizes, "dataType": data_type, "color": color,
        "chunkShape": chunk_shape, "chunks": count,
        "scaling": if nontrivial { let (s, i) = scaling.unwrap(); json!({"slope": s, "inter": i}) } else { J::Null },
        "affine": affine, "translation": translation.is_some(), "extensions": extended,
    });
    if let Some(key) = data_key {
        summary["dataFile"] = json!(key);
    }
    if gzip.is_some() {
        summary["gzip"] = json!(true);
    }
    out.summary = summary;
    Ok(out)
}

/// The projection of the profile's store run (`StoreFormat`; crate::formats): the output of a
/// header-and-image pair (§7.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#75-header-and-image-pairs>), its
/// store URL `url`: the single file's, of the image file's voxels, with the header file's URL as its
/// source's. `copied` holds the edge chunks the store run read, by the (virtual offset, length)
/// `store_reads` gave.
pub fn store_project(ir: &Ir, description: &Description, plan: Plan, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    project(ir, description, plan, url, copied)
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
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &Copied, chunking: &Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, description, plan, url, copied)
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        Ok(reads(&crate::layouts::Convention::plan(self, ir, description, chunking)?))
    }
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = Description;
    type Plan = Plan;
    fn plan(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Self::Plan> {
        plan(ir, description, chunking)
    }
    fn admit(&self, ir: &Ir, description: &Description, _: &Chunking) -> crate::error::Res<()> {
        admit(ir, description)
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &Copied,
               chunking: &Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        store_project(ir, description, plan, url, copied)
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        store_reads(ir, description, &crate::layouts::Convention::plan(self, ir, description, chunking)?)
    }
}
