//! The NRRD image projection (formats/nrrd/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#4-the-image>, the root's source
//! metadata of §5.1 <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#51-the-root>,
//! and the chunks of the profile's §8.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#85-chunks>) from a valid store
//! IR and the parser's description of the input (§8.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#87-the-description>): one image
//! at the root, whose array's chunks are ranges of the data's object. The projection makes every
//! decision of the output itself: the Zarr data type, the axes, the scales, units, position and
//! orientation, the channels, the chunks and the root's source metadata.

use crate::error::Error;

use super::{contiguous, image_axes, key, translation, Copied};
use crate::infra::url::object_url;
use crate::ir::Ir;
use crate::formats::nrrd::description::Description;
use crate::out::{array_json, bytes_codec, full_window, grid_chunks, gzip_codecs, image_ome, omero_channel, omero_json, root_json, Chunk, Chunking, Out, Part, RGBA};
use crate::project::refs::Refs;
use crate::rules::{self, num, Bound};
use serde_json::{json, Map, Value as J};

/// The most bytes of a chunk of the image (formats/nrrd/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#41-the-array>), as NIfTI's.
const CHUNK_BYTES: u64 = 1 << 17;
/// The most channels given display windows, as NIfTI's (formats/nrrd/spec.md §4.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#44-channels>).
const MAX_CHANNELS: u64 = 64;

/// A length unit's symbol as conventions §5
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#5-units> maps it.
fn length_unit(s: &str) -> Option<&'static str> {
    Some(match s {
        "\u{b5}m" | "\u{3bc}m" | "um" => "micrometer",
        "nm" => "nanometer",
        "mm" => "millimeter",
        "cm" => "centimeter",
        "m" => "meter",
        "\u{c5}" | "\u{212b}" => "angstrom",
        "pm" => "picometer",
        "in" => "inch",
        "ft" => "foot",
        _ => return None,
    })
}

/// A time unit's symbol as conventions §5
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#5-units> maps it.
fn time_unit(s: &str) -> Option<&'static str> {
    Some(match s {
        "s" => "second",
        "ms" => "millisecond",
        "min" => "minute",
        "h" => "hour",
        _ => return None,
    })
}

/// A number that is finite and positive.
fn valid(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite() && *x > 0.0)
}

/// Item `i` of a list of numbers of the description (None: not finite, or absent).
fn num_at(v: &Option<Vec<Option<f64>>>, i: usize) -> Option<f64> {
    v.as_ref().and_then(|v| v.get(i).copied().flatten())
}

/// Item `i` of a list of texts of the description.
fn str_at(v: &Option<Vec<String>>, i: usize) -> Option<&str> {
    v.as_ref().and_then(|v| v.get(i)).map(String::as_str)
}

/// The scales, units and translation of the image's axes (formats/nrrd/spec.md §4.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#43-scales-units-and-position>):
/// (scale by axis, unit by axis, the translation's `x`, `y`, `z` when the orientation is applied,
/// and whether it is, when the header has space directions).
#[allow(clippy::type_complexity)]
fn placement(a: &Description, axes: &[&str]) -> (Map<String, J>, Map<String, J>, Option<[f64; 3]>, Option<bool>) {
    let (dirs, spacings, units, space_units) = (&a.directions, &a.spacings, &a.units, &a.space_units);
    let spatial: Vec<(usize, usize)> = axes.iter().enumerate().filter_map(|(i, x)| ["x", "y", "z"].iter().position(|s| s == x).map(|j| (i, j))).collect();
    let vector = |i: usize| -> Option<&Vec<Option<f64>>> { dirs.as_ref().and_then(|d| d.get(i)).and_then(Option::as_ref) };
    // representable: every spatial axis's vector lies along its own space coordinate, positive
    let representable = dirs.is_some() && spatial.iter().all(|&(i, j)| {
        vector(i).is_some_and(|v| j < v.len() && v.iter().enumerate().all(|(k, c)| if k == j { valid(*c).is_some() } else { *c == Some(0.0) }))
    });
    let same_unit = space_units.iter().flatten().map(String::as_str).collect::<Vec<_>>();
    let shared = same_unit.first().filter(|u| same_unit.iter().all(|x| x == *u)).copied();
    let (mut scale, mut unit) = (Map::new(), Map::new());
    for (i, axis) in axes.iter().enumerate() {
        let (s, u) = match *axis {
            "c" => (None, None),
            "t" => {
                let s = valid(num_at(spacings, i));
                (s, s.and(str_at(units, i)).and_then(time_unit))
            }
            _ => {
                let j = ["x", "y", "z"].iter().position(|s| s == axis).unwrap_or(0);
                match vector(i) {
                    Some(v) if representable => (valid(v[j]), str_at(space_units, j).and_then(length_unit)),
                    Some(v) => {
                        let norm = v.iter().try_fold(0.0, |acc, c| c.map(|c| acc + c * c)).map(f64::sqrt);
                        let s = valid(norm);
                        (s, s.and(shared).and_then(length_unit))
                    }
                    None => {
                        let s = valid(num_at(spacings, i));
                        (s, s.and(str_at(units, i)).and_then(length_unit))
                    }
                }
            }
        };
        scale.insert(axis.to_string(), s.map_or(json!(1), |v| json!(v)));
        if let Some(u) = u {
            unit.insert(axis.to_string(), json!(u));
        }
    }
    let origin: Option<Vec<f64>> = a.origin.as_ref().and_then(|o| o.iter().copied().collect());
    let translation = (representable).then_some(()).and(origin).map(|o| {
        let mut t = [0.0; 3];
        for &(_, j) in &spatial {
            t[j] = o[j];
        }
        t
    });
    (scale, unit, translation, dirs.is_some().then_some(representable))
}

/// Each axis's place in the image (formats/nrrd/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#41-the-array>), in the header's
/// axis order (fastest first): `x`, `y` and `z` for the spatial axes in that order, `t` and `c`. A
/// header whose roles the image cannot hold is refused (the role `axes`), though its parse stands.
fn axes(rules: &Bound, dimension: usize, kinds: Option<&[String]>, none_direction: impl Fn(usize) -> bool) -> crate::error::Res<Vec<&'static str>> {
    let roles: Vec<&str> = (0..dimension)
        .map(|i| match kinds.and_then(|k| rules.entry("kinds", &k[i])).and_then(J::as_str).unwrap_or("unknown") {
            "unknown" if none_direction(i) => "channel",
            "unknown" => "space",
            k => k,
        })
        .collect();
    let count = |r: &str| roles.iter().filter(|x| **x == r).count() as f64;
    rules.check("axes", rules::env([("spatial", num(count("space"))), ("times", num(count("time"))), ("channels", num(count("channel")))]))?;
    let mut spatial = ["x", "y", "z"].into_iter();
    roles.iter().map(|r| match *r {
        "time" => Ok("t"),
        "channel" => Ok("c"),
        "space" => spatial.next().ok_or_else(|| Error::internal("more than 3 spatial axes")),
        other => Err(Error::internal(format!("the role {other:?}"))),
    }).collect()
}

/// Each header axis's image axis (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#41-the-array>), in the header's
/// order: its role from its kind, or, of an unknown kind, from whether its space direction is `none`.
fn header_axes(ir: &Ir, d: &Description) -> crate::error::Res<Vec<&'static str>> {
    let none = |i: usize| d.directions.as_ref().is_some_and(|v| v.get(i).is_some_and(Option::is_none));
    axes(&rules::bound("nrrd", ir.limits()), d.dimension, d.kinds.as_deref(), none)
}

/// The root's source metadata (§5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#51-the-root>), but `orientation`.
fn own(d: &Description, data_type: &str, axes: &[&str]) -> Map<String, J> {
    let mut m = Map::new();
    m.insert("magic".into(), json!(d.magic));
    m.insert("fields".into(), d.fields.clone());
    m.insert("key_values".into(), d.key_values.clone());
    m.insert("comments".into(), json!(d.comments));
    m.insert("data_type".into(), json!(data_type));
    m.insert("encoding".into(), json!(d.encoding));
    if let Some(endian) = d.endian {
        m.insert("byte_order".into(), json!(endian));
    }
    m.insert("axes".into(), json!(axes));
    if d.detached() {
        m.insert("data_file".into(), json!(d.data_key));
    }
    m
}

/// refkv's plan of an input: its header's axes as the image's, the array's axes, shape and Zarr
/// data type, and its cut (§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#41-the-array>,
/// §8.5 <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#85-chunks>).
pub struct Plan {
    /// each header axis's image axis, in the header's order
    pub header_axes: Vec<&'static str>,
    /// the array's axes and shape
    pub axes: Vec<&'static str>,
    pub shape: Vec<u64>,
    /// the axes in storage order, the header's last outermost
    pub stored: Vec<&'static str>,
    /// the Zarr data type of the header's type (§3
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#3-data-types-and-encodings>)
    pub data_type: &'static str,
    /// the chunk shape in storage order, and the chunks, ranges of the data's object
    pub grid: Vec<u64>,
    pub chunks: Vec<(Vec<u64>, Chunk)>,
}

/// refkv's plan of the input the description describes.
pub fn plan(ir: &Ir, a: &Description, chunking: &Chunking) -> crate::error::Res<Plan> {
    let header_axes = header_axes(ir, a)?;
    let sizes = &a.sizes;
    let types = rules::of("nrrd").entry("types", &a.type_name).ok_or_else(|| Error::internal("a type the schema does not name"))?;
    let data_type = types["dtype"].as_str().unwrap_or("uint8");
    let size_of = |x: &str| header_axes.iter().position(|y| *y == x).map(|i| sizes[i]);
    // stored with the header's last axis outermost
    let axes = image_axes(size_of("t").is_some(), size_of("c").is_some(), size_of("z").is_some());
    let stored: Vec<&'static str> = header_axes.iter().rev().copied().collect();
    let stored_shape: Vec<u64> = sizes.iter().rev().copied().collect();
    let shape: Vec<u64> = axes.iter().map(|x| size_of(x).unwrap_or(1)).collect();
    let (start, length) = (a.data.offset, a.data.bytes);
    // a compressed stream is one chunk (§4.2
    // <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#42-compressed-encodings>)
    let (grid, chunks) = if a.encoding != "raw" {
        contiguous::whole_stream(&stored_shape, (start, length))
    } else {
        grid_chunks(start, &stored_shape, a.item, CHUNK_BYTES, chunking.copy_threshold).ok_or_else(|| Error::internal("the data cannot be cut into chunks"))?
    };
    Ok(Plan { header_axes, axes, shape, stored, data_type, grid, chunks })
}

/// The edge chunks the projection copies (§8.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#85-chunks>), by virtual offset, in
/// the data's object.
pub fn reads(ir: &Ir, description: &Description, plan: &Plan) -> crate::error::Res<Vec<(u64, u64)>> {
    contiguous::object_reads(ir, description.elements.data_file, &plan.chunks)
}

/// The output of the input `description` describes, as `plan` cuts it; `copied` holds the edge
/// chunks the store run read for it, by the (virtual offset, length) `reads` gave.
pub fn project(ir: &Ir, description: &Description, plan: Plan, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    let a = description;
    let Plan { header_axes: nrrd_axes, axes, shape, stored, data_type, grid, chunks } = plan;
    let (item, encoding) = (a.item, a.encoding.as_str());
    let endian = a.endian.unwrap_or("little");
    let data_key = a.data_key.clone();
    let size_of = |x: &str| nrrd_axes.iter().position(|y| *y == x).map(|i| a.sizes[i]);
    let pos = |x: &str| stored.iter().position(|s| *s == x).unwrap_or(0);

    let (scale, units, origin, applied) = placement(a, &nrrd_axes);
    let scales = J::Array(axes.iter().map(|x| scale[*x].clone()).collect());
    let tr = origin.map(|o| translation(&axes, o.map(|v| json!(v))));
    let mut ome = image_ome(&axes, &units, &[scales], None, tr.clone().map(|t| vec![t]).as_deref())?;

    // channels (§4.4 <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#44-channels>)
    let c = size_of("c").unwrap_or(1);
    let kind = nrrd_axes.iter().position(|x| *x == "c").and_then(|i| str_at(&a.kinds, i)).unwrap_or("");
    let colors = match kind {
        "rgb-color" if c == 3 => 3,
        "rgba-color" if c == 4 => 4,
        _ => 0,
    };
    if colors > 0 && data_type == "uint8" {
        let window = full_window(json!(0), json!(255));
        ome["omero"] = omero_json(RGBA[..colors].iter().map(|(l, k)| omero_channel(l, *k, Some(&window))).collect());
    } else if let (Some(lo), Some(hi)) = (a.min, a.max)
        && hi > lo
        && c <= MAX_CHANNELS
    {
        let window = full_window(json!(lo), json!(hi));
        ome["omero"] = omero_json((0..c).map(|k| omero_channel(&format!("C{k}"), "FFFFFF", Some(&window))).collect());
    }

    let mut own = own(a, data_type, &nrrd_axes);
    if let Some(applied) = applied {
        own.insert("orientation".into(), json!({"applied": applied}));
    }
    let header_url = object_url(url, &a.header_key);
    let mut out = Out::new(url);
    out.json("zarr.json", &root_json(ome, "nrrd", &header_url, Some(J::Object(own))));

    let mut codecs = Vec::new();
    if stored != axes {
        let order: Vec<usize> = stored.iter().map(|s| axes.iter().position(|x| x == s).unwrap_or(0)).collect();
        codecs.push(json!({"name": "transpose", "configuration": {"order": order}}));
    }
    codecs.push(bytes_codec(item, endian));
    // a byte skip of -1 is the raw encoding's only
    let skip = u64::try_from(a.byte_skip).unwrap_or(0);
    match encoding {
        "gzip" => codecs.extend(gzip_codecs(skip, 1)),
        "bzip2" => {
            if skip > 0 {
                codecs.push(json!({"name": "refkv.skip", "configuration": {"length": skip}}));
            }
            codecs.push(json!({"name": "numcodecs.bz2", "configuration": {"level": 1}}));
        }
        _ => {}
    }
    let chunk_shape: Vec<u64> = axes.iter().map(|x| grid[pos(x)]).collect();
    out.json("0/zarr.json", &array_json(&shape, data_type, json!(chunk_shape), J::Array(codecs), &axes));

    // the chunks (§8.5 <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#85-chunks>):
    // ranges of the data's object, an edge chunk's padding a range of the zero data source, or
    // copied with it
    let count = chunks.len();
    let base = contiguous::object_base(ir, a.elements.data_file)?;
    let mut zeros = contiguous::Zeros::of(&chunks);
    let mut refs = Refs::new(ir, out);
    for (coords, chunk) in chunks {
        let k = key("0/c/", axes.iter().map(|x| coords[pos(x)]));
        match chunk {
            Chunk::Ranges(parts) => {
                // the data's ranges are its file's; an edge chunk's padding, the zero data source's
                let parts = contiguous::padded(parts, &mut zeros, &mut refs.out)?.into_iter().map(|p| match p {
                    Part::Src(o, len) => Part::Obj(data_key.clone(), o, len),
                    other => other,
                }).collect();
                refs.chunk(k, parts)?;
            }
            Chunk::Copy(o, len, pad) => {
                let mut b = copied.get(&(base + o, len)).ok_or_else(|| Error::internal("a copied chunk's bytes were not read"))?.clone();
                b.resize(b.len() + pad as usize, 0);
                refs.out.chunk(&k, b);
            }
            Chunk::Bytes(b) => refs.out.chunk(&k, b),
        }
    }
    let mut out = refs.out;
    for k in out.entries.iter().map(|e| &e.0).chain(out.refs.iter().map(|r| &r.0)) {
        super::store::check_key(k)?;
    }
    let sizes_by: Map<String, J> = axes.iter().zip(&shape).map(|(x, s)| (x.to_string(), json!(s))).collect();
    out.summary = json!({
        "sizes": sizes_by, "dataType": data_type, "encoding": encoding, "detached": a.detached(),
        "dataFile": data_key, "chunkShape": chunk_shape, "chunks": count, "orientation": applied, "translation": tr.is_some(),
    });
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    /// never made: the file run is refused (`Profile::parser`)
    type Description = Description;
    type Plan = ();
    fn plan(&self, _: &Ir, _: &Description, _: &Chunking) -> crate::error::Res<()> {
        Ok(())
    }
    fn write(&self, _: &Ir, _: &Description, _: &str, _: &Copied, _chunking: &Chunking) -> crate::error::Res<Out> {
        Err(Error::rejected("a NRRD input is zarrified as a store run"))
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
        header_axes(ir, description).map(drop)
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &Copied,
               chunking: &Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, description, plan, url, copied)
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        reads(ir, description, &crate::layouts::Convention::plan(self, ir, description, chunking)?)
    }
}
