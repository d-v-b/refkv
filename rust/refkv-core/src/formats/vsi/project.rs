//! The VSI projection (formats/vsi/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#4-the-images>–§6.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#61-the-root>, the profile's
//! §9.4 <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#94-chunks>) from a valid
//! store IR: a bioformats2raw layout of one OME-Zarr image per stack with pixels, each level's
//! chunks the tile file's tiles, and the macro image from the `.vsi` file's own IFD; the root
//! carries the metadata tree as JSON and the IFD images it does not present. It reads the parser's
//! description of the slide (§9.6 <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#96-the-description>),
//! the IR's elements it names, and refkv's plan made from the description (`vsi::plan`), which
//! refuses a slide the image cannot place (`admit`); it checks only the archive's own limits.

/// refkv's plan of a source (`plan.rs`, beside the parser's modules).
pub mod plan;
use crate::error::Error;

use super::{along, image_axes, key, translation};
use crate::formats::vsi::description::Description;
use crate::project::vsi::plan::{Channel, Image, Plan, Source};
use crate::infra::url::object_url;
use crate::ir::Ir;
use crate::out::{array_json, bioformats2raw, bytes_codec, declared_group, image_ome, transpose_codec, Out, Part, BGRA, RGBA};
use crate::project::refs::Refs;
use serde_json::{json, Map, Value as J};

const PROFILE: &str = "vsi";

/// The codecs of a tile file's arrays (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#41-the-pyramid>): `transpose`
/// for samples, then the compression's (`chain`).
fn codecs(codec: &str, bytes: u64, samples: u64, axes: &[&str]) -> J {
    let mut out = if samples > 1 { vec![transpose_codec(axes)] } else { vec![] };
    out.push(chain(codec, bytes));
    J::Array(out)
}

/// The codec of a tile file's tiles after any `transpose` (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#41-the-pyramid>), by the
/// codec's name, for samples of `bytes` bytes: the name's image codec, or `bytes` for raw tiles.
pub fn chain(codec: &str, bytes: u64) -> J {
    match codec {
        "jpeg" => json!({"name": "imagecodecs_jpeg"}),
        "jpeg2000" => json!({"name": "imagecodecs_jpeg2k"}),
        "ljpeg" => json!({"name": "imagecodecs_ljpeg"}),
        "png" => json!({"name": "imagecodecs_png"}),
        "bmp" => json!({"name": "imagecodecs_bmp"}),
        _ => bytes_codec(bytes, "little"),
    }
}

/// The window of a channel (§4.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#42-channels>): 0 to the type's
/// largest value, with the display limits (clamped) as start and end; none for a type without
/// a largest value.
fn window(data_type: &str, display: Option<[f64; 2]>) -> Option<J> {
    let (lo, hi): (f64, f64) = match data_type {
        "uint8" => (0.0, 255.0),
        "int8" => (-128.0, 127.0),
        "uint16" => (0.0, 65535.0),
        "int16" => (-32768.0, 32767.0),
        "uint32" => (0.0, 4294967295.0),
        "int32" => (-2147483648.0, 2147483647.0),
        _ => return None,
    };
    let (start, end) = match display {
        Some([a, z]) if a.is_finite() && z.is_finite() && z > a => (a.clamp(lo, hi), z.clamp(lo, hi)),
        _ => (lo, hi),
    };
    Some(json!({"min": lo, "max": hi, "start": start, "end": end}))
}

/// The `omero` channels of an image: the samples' (R, G, B, or B, G, R for a raw BGR file),
/// else one per channel of the channel dimension, named and colored by the tree; `display` is the
/// stack's display limits, and `channels` its channels.
fn omero(display: Option<[f64; 2]>, channels: &[Channel], samples: u64, bgr: bool, c_size: u64, data_type: &str) -> J {
    let mut out = Vec::new();
    if samples > 1 {
        let letters = if bgr { &BGRA } else { &RGBA };
        for (l, color) in letters.iter().take(samples as usize) {
            let mut ch = json!({"label": l, "color": color, "active": true});
            if let Some(w) = window(data_type, display) {
                ch["window"] = w;
            }
            out.push(ch);
        }
    } else {
        for c in 0..c_size {
            let info = channels.get(c as usize);
            let label = info.and_then(|i| i.name.as_deref()).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| format!("C{c}"));
            let color = info.and_then(|i| i.color.as_deref()).unwrap_or("FFFFFF");
            let mut ch = json!({"label": label, "color": color, "active": true});
            if let Some(w) = window(data_type, info.and_then(|i| i.display).or(display)) {
                ch["window"] = w;
            }
            out.push(ch);
        }
    }
    json!({"channels": out})
}

/// A value of the plan as JSON, as the output's metadata writes it.
fn to_json<T: serde::Serialize>(v: &T) -> crate::error::Res<J> {
    serde_json::to_value(v).map_err(Error::internal)
}

/// One image's group and arrays: a stack's pyramid, or an IFD image; its summary, and its chunks.
fn image(refs: &mut Refs, k: usize, im: &Image, vsi_key: &str) -> crate::error::Res<(J, u64)> {
    let path = k.to_string();
    let name = im.name.as_str();
    let stack = im.stack.as_ref();
    let unit = stack.and_then(|s| s.unit_name.clone());
    let scale = stack.and_then(|s| s.scale).filter(|_| unit.is_some());
    let origin = stack.and_then(|s| s.origin).filter(|[x, y]| x.is_finite() && y.is_finite() && unit.is_some());
    let display = stack.and_then(|s| s.display);
    let channels = stack.map_or(&[][..], |s| &s.channels[..]);
    // a stack's fields, as its source metadata (`StackImage`'s JSON), then its name
    let mut own = match stack.map(to_json).transpose()? {
        Some(J::Object(m)) => m,
        Some(_) => return Err(Error::internal("a stack's fields are not an object")),
        None => Map::new(),
    };
    own.insert("name".into(), json!(name));
    let summary;
    let count;
    match &im.source {
        Source::Pyramid(ets) => {
            let (data_type, bytes, samples) = (ets.data_type.clone(), ets.bytes, ets.samples);
            let bgr = ets.bgr;
            let codec = ets.codec.as_str();
            let key_ets = ets.key.clone();
            let [tw, th] = ets.tile;
            let sizes = ets.sizes;
            let (size_t, size_c, size_z) = (sizes.t.max(1), sizes.c.max(1), sizes.z.max(1));
            let c_axis = size_c > 1 || samples > 1;
            let axes = image_axes(size_t > 1, c_axis, size_z > 1);
            let levels = &ets.levels;
            let (w0, h0) = (levels[0][0] as f64, levels[0][1] as f64);
            let z_unit = stack.and_then(|s| s.z_unit_name.clone());
            let z_step = stack.and_then(|s| s.z_step).filter(|v| v.is_finite() && *v > 0.0 && z_unit.is_some());
            let mut units: Map<String, J> = Map::new();
            if let Some(u) = &unit {
                if scale.is_some() {
                    units.insert("x".into(), json!(u));
                    units.insert("y".into(), json!(u));
                }
            }
            if let (Some(u), Some(_)) = (&z_unit, z_step) {
                units.insert("z".into(), json!(u));
            }
            let mut scales = Vec::with_capacity(levels.len());
            for &[w, h] in levels {
                let (w, h) = (w as f64, h as f64);
                let s: Vec<J> = axes.iter().map(|a| match *a {
                    "x" => json!(scale.map_or(1.0, |[sx, _]| sx * (w0 / w.max(1.0)))),
                    "y" => json!(scale.map_or(1.0, |[_, sy]| sy * (h0 / h.max(1.0)))),
                    "z" => json!(z_step.unwrap_or(1.0)),
                    _ => json!(1),
                }).collect();
                scales.push(J::Array(s));
            }
            let trs = origin.map(|[ox, oy]| vec![translation(&axes, [json!(ox), json!(oy), json!(0)]); levels.len()]);
            let mut ome = image_ome(&axes, &units, &scales, Some(&json!(name)), trs.as_deref())?;
            ome["omero"] = omero(display, channels, samples, bgr, size_c, &data_type);
            let mut a = Map::new();
            a.insert("ome".into(), ome);
            own.insert("tile_file".into(), json!(key_ets));
            own.insert("ets".into(), to_json(&ets.header)?);
            own.insert("levels".into(), json!(levels));
            own.insert("tiles_outside".into(), json!(ets.tiles_outside));
            refs.out.json(&format!("{path}/zarr.json"), &declared_group(a, PROFILE, None, Some(J::Object(own))));
            let codecs = codecs(codec, bytes, samples, &axes);
            let mut grids = Vec::new();
            for (l, &[w, h]) in levels.iter().enumerate() {
                let shape: Vec<u64> = axes.iter().map(|a| along(a, [size_t, size_c.max(samples), size_z, h, w])).collect();
                let chunk: Vec<u64> = axes.iter().map(|a| along(a, [1, if samples > 1 { samples } else { 1 }, 1, th, tw])).collect();
                let mut doc = array_json(&shape, &data_type, json!(chunk), codecs.clone(), &axes);
                doc["fill_value"] = ets.fill.clone();
                refs.out.json(&format!("{path}/{l}/zarr.json"), &doc);
                grids.push(json!([w.div_ceil(tw), h.div_ceil(th)]));
            }
            let ir = refs.ir;
            let mut chunks = 0u64;
            for &[el, x, y, l, ti, ci, zi] in &ets.tiles {
                let (Some(&start), Some(&length)) = (ir.start.get(el as usize), ir.len.get(el as usize)) else {
                    return Err(Error::internal(format!("no element {el}")));
                };
                let coords = axes.iter().map(|a| along(a, [ti, if samples > 1 { 0 } else { ci }, zi, y, x]));
                refs.chunk(key(&format!("{path}/{l}/c/"), coords), vec![Part::Obj(key_ets.clone(), start, length)])?;
                chunks += 1;
            }
            summary = json!({"name": name, "kind": "stack", "source": "tiles", "id": stack.map(|s| s.id), "dataType": data_type, "samples": samples, "codec": codec,
                             "axes": axes, "sizes": {"t": size_t, "c": size_c, "z": size_z}, "levels": levels, "grids": grids,
                             "chunks": chunks, "tilesOutside": ets.tiles_outside});
            count = chunks;
        }
        Source::Ifd(ifd) => {
            // an IFD image (§4.3 <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#43-the-macro-image>)
            let (w, h, samples, bits, compression) = (ifd.width, ifd.height, ifd.samples, ifd.bits, ifd.compression);
            let data_type = if bits == 16 { "uint16" } else { "uint8" };
            let axes: Vec<&str> = if samples > 1 { vec!["c", "y", "x"] } else { vec!["y", "x"] };
            let shape: Vec<u64> = if samples > 1 { vec![samples, h, w] } else { vec![h, w] };
            let mut units: Map<String, J> = Map::new();
            if let (Some(u), Some(_)) = (&unit, scale) {
                units.insert("x".into(), json!(u));
                units.insert("y".into(), json!(u));
            }
            let scales = vec![J::Array(axes.iter().map(|a| match (*a, scale) {
                ("x", Some([sx, _])) => json!(sx),
                ("y", Some([_, sy])) => json!(sy),
                _ => json!(1),
            }).collect())];
            let trs = origin.map(|[ox, oy]| vec![translation(&axes, [json!(ox), json!(oy), json!(0)])]);
            let mut ome = image_ome(&axes, &units, &scales, Some(&json!(name)), trs.as_deref())?;
            ome["omero"] = omero(display, channels, samples, false, 1, data_type);
            let mut a = Map::new();
            a.insert("ome".into(), ome);
            own.insert("ifd".into(), json!({"index": ifd.index, "width": w, "height": h, "samples": samples, "bits": bits, "compression": compression, "photometric": ifd.photometric}));
            refs.out.json(&format!("{path}/zarr.json"), &declared_group(a, PROFILE, None, Some(J::Object(own))));
            let mut codecs = if samples > 1 { vec![transpose_codec(&axes)] } else { vec![] };
            if compression == 7 {
                codecs.push(json!({"name": "imagecodecs_jpeg"}));
            } else {
                codecs.push(bytes_codec(bits / 8, "little"));
            }
            let doc = array_json(&shape, data_type, json!(shape), J::Array(codecs), &axes);
            refs.out.json(&format!("{path}/0/zarr.json"), &doc);
            let strips = &ifd.strips;
            let prefix = &ifd.prefix;
            let mut parts: Vec<Part> = Vec::new();
            if compression == 7 {
                let [_, o, len] = strips[0];
                if prefix.is_empty() || len <= 2 {
                    parts.push(Part::Obj(vsi_key.to_string(), o, len));
                } else {
                    parts.push(Part::Obj(vsi_key.to_string(), o, 2));
                    parts.push(refs.out.shared(prefix));
                    parts.push(Part::Obj(vsi_key.to_string(), o + 2, len - 2));
                }
            } else {
                parts = crate::project::vsi::plan::runs(vsi_key, strips.iter().map(|&[_, o, n]| (o, n)));
            }
            refs.chunk(key(&format!("{path}/0/c/"), vec![0; axes.len()]), parts)?;
            summary = json!({"name": name, "kind": if stack.is_some() { "stack" } else { "macro" }, "source": "ifd", "id": stack.map(|s| s.id), "dataType": data_type, "samples": samples, "codec": if compression == 7 { "jpeg" } else { "raw" },
                             "axes": axes, "levels": [[w, h]], "chunks": 1});
            count = 1;
        }
    }
    Ok((summary, count))
}

/// The VSI hierarchy: the root (the tree), `OME/zarr.json`, and one image per stack with pixels
/// and for the macro image, from the description `description` and refkv's plan of it, `plan`.
pub fn project(ir: &Ir, description: &Description, plan: &Plan, url: &str) -> crate::error::Res<Out> {
    let images = &plan.images;
    let vsi_key = description.key.as_str();
    let mut out = Out::new(url);
    let mut own = json!({
        "file": to_json(&plan.file)?,
        "stacks": to_json(&plan.stacks)?,
        "tree": description.tree,
    });
    if !plan.not_presented.is_empty() {
        own["not_presented"] = to_json(&plan.not_presented)?;
    }
    let vsi_url = object_url(url, vsi_key);
    bioformats2raw(&mut out, PROFILE, &vsi_url, own, images.len(), !images.is_empty());
    let mut refs = Refs::new(ir, out);
    let mut summaries = Vec::with_capacity(images.len());
    let mut chunks = 0u64;
    for (k, im) in images.iter().enumerate() {
        let (summary, count) = image(&mut refs, k, im, vsi_key)?;
        summaries.push(summary);
        chunks += count;
    }
    let mut out = refs.out;
    for k in out.entries.iter().map(|e| &e.0).chain(out.refs.iter().map(|r| &r.0)) {
        super::store::check_key(k)?;
    }
    out.summary = json!({"images": summaries, "notPresented": plan.not_presented.len(), "chunks": chunks, "dataSources": out.data.len()});
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    /// none: a VSI file is never a file run (`Profile::parser` refuses it)
    type Plan = ();
    fn plan(&self, _: &Ir, _: &Description, _: &crate::out::Chunking) -> crate::error::Res<()> {
        Ok(())
    }
    fn write(&self, _: &Ir, _: &Description, _: &str, _: &crate::project::Copied, _chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        Err(Error::rejected("a VSI input is zarrified as a store run"))
    }
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = Description;
    type Plan = crate::project::vsi::plan::Plan;
    fn plan(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<crate::project::vsi::plan::Plan> {
        crate::project::vsi::plan::plan(description, ir.limits())
    }
    fn admit(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<()> {
        crate::project::vsi::plan::admit(description, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, _: &crate::project::Copied,
               chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, description, &plan, url)
    }
}
