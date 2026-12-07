//! The SAFE projection (formats/safe/spec.md §3
//! <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#3-the-hierarchy>–§6.2
//! <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#62-band-arrays>, the profile's
//! §8.6 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#86-chunks>–§8.8
//! <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#88-the-source-table>) of
//! either form: the GeoZarr root and resolution groups, one array per band file whose chunks
//! are its tiles as standalone codestreams, and, in the directory form, the other objects at
//! `refkv_source/objects/<k>`. refkv's **plan** ([`plan`]) makes the convention's decisions from
//! the parser's description of the product (formats/safe/spec.md §8.11
//! <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#811-the-description>): the root's
//! and each band's source metadata, the objects kept whole, and the counts. It refuses a product
//! whose band names cannot name its arrays, or whose chunks' empty tiles are too long ([`admit`]);
//! the projection checks the archive's own limits (reference payloads, output keys).

/// The attributes this convention writes from the product's metadata (`attributes.rs`, beside
/// the parser's modules).
pub mod attributes;

use crate::error::Error;

use crate::formats::safe::description::{Description, Form};
use crate::out::{array_json, convention, declare_array, group_doc, payload_size, root_property, transpose_codec, Out, Part, CONVENTION_KEY, MAX_PAYLOAD};
use crate::formats::safe::jp2;
use self::attributes::{band_metadata, multiscales_cmo, root_metadata, wkt2};
use crate::project::geo::{proj_cmo, spatial_cmo};
use crate::rules::{self, flag, num, text};
use std::collections::HashSet;
use serde_json::{json, Map, Value as J};

const PROFILE: &str = "safe";

/// A chunk's range before the data sources are numbered.
enum Pre {
    Part(Part),
    Shared(Vec<u8>),
}

struct Grid {
    transform: J,
    shape: J,
    bbox: J,
}

fn grid(d: &Description, r: u64) -> Grid {
    let g = &d.geocoding;
    let (rows, cols) = g.sizes.iter().find(|s| s.0 == r).map_or((0, 0), |s| (s.1, s.2));
    let v = g.positions.iter().find(|p| p.0 == r).map_or([f64::NAN; 4], |p| p.1);
    let (ulx, uly, xdim, ydim) = (v[0], v[1], v[2], v[3]);
    let (x1, y1) = (ulx + xdim * cols as f64, uly + ydim * rows as f64);
    Grid {
        transform: json!([xdim, 0.0, ulx, 0.0, ydim, uly]),
        shape: json!([rows, cols]),
        bbox: json!([ulx.min(x1), uly.min(y1), ulx.max(x1), uly.max(y1)]),
    }
}

fn crs(d: &Description, m: &mut Map<String, J>) {
    let code = d.geocoding.code.as_str();
    m.insert("proj:code".into(), json!(code));
    if let Some(w) = wkt2(code) {
        m.insert("proj:wkt2".into(), json!(w));
    }
}

/// refkv's plan of the product the description `d` describes: `root`, the root's source metadata
/// (§6.3 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#63-the-source-metadata-node>);
/// `meta`, each band's (§6.2 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#62-band-arrays>),
/// in the bands' order; `objects`, the other objects a directory's mirror keeps whole, each `[key,
/// size]` (§8.7 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#87-other-objects>);
/// and `counts`, the summary's (§8.9 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#89-summary>).
#[derive(Clone, Debug)]
pub struct Plan {
    pub root: J,
    pub meta: Vec<J>,
    pub objects: Vec<(String, u64)>,
    pub counts: Map<String, J>,
}

/// Refuses a product refkv's output cannot hold, whose parse the IR describes: a band name that is
/// not ASCII letters and digits, or that an earlier band file of its resolution has, which cannot
/// name its array `r<r>m/<band>` (formats/safe/spec.md §4
/// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#4-arrays>); or a band file
/// whose chunks' empty tiles take more than 4096 bytes in a chunk or more than the band file's size
/// in all, or reach beyond 2^32 − 1 (§8.6
/// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#86-chunks>), checked before any
/// chunk is made. Its rules are bound to the caller's `limits` (those the parse kept,
/// `crate::ir::Ir::limits`): a chunk's tail is at most the budget `safe.max_tail`.
pub fn admit(d: &Description, limits: &crate::limits::Limits) -> crate::error::Res<()> {
    let rules = rules::bound(PROFILE, limits);
    let max_tail = rules.limit_u64("max_tail");
    let mut names: HashSet<(u64, &str)> = HashSet::new();
    for b in &d.bands {
        let ascii = !b.name.is_empty() && b.name.bytes().all(|c| c.is_ascii_alphanumeric());
        let twice = ascii && !names.insert((b.resolution, b.name.as_str()));
        let short_name: String = b.name.chars().take(40).collect();
        let short_base: String = b.basename.chars().take(100).collect();
        rules.check("band_name", &mut rules::env([("name", text(&format!("{short_name:?}"))), ("plain", text(&short_name)),
            ("basename", text(&format!("{short_base:?}"))), ("ascii", flag(ascii)), ("twice", flag(twice)), ("r", num(b.resolution as f64))]))?;
    }
    for b in &d.bands {
        let cs = &b.codestream;
        let mut total = 0u64;
        for t in 0..cs.tiles.len() as u64 {
            total = total.saturating_add(jp2::tail_length(cs, t, max_tail)?);
        }
        let short: String = b.key.chars().take(200).collect();
        rules.check("tails", &mut rules::env([("key", text(&short)), ("total", num(total as f64)), ("n", num(cs.n as f64))]))?;
    }
    Ok(())
}

/// refkv's plan of the product the description `d` describes.
pub fn plan(d: &Description) -> Plan {
    let metadata = &d.product_metadata.document;
    let tile = &d.tile_metadata.document;
    let l2a = d.level == "L2A";
    let store = d.form == Form::Store;
    let bands = &d.bands;
    let meta: Vec<J> = bands.iter().map(|b| {
        band_metadata(metadata, l2a, &b.image_file, &b.name, &crate::infra::text::base64(&b.codestream.siz))
    }).collect();
    let band_keys: HashSet<&str> = bands.iter().map(|b| b.key.as_str()).collect();
    let objects = &d.objects;
    let (mut referenced, mut empty) = (Vec::new(), 0u64);
    for o in objects {
        let key = o.key.as_str();
        if o.marker || o.held || band_keys.contains(key) {
            continue;
        }
        if o.size == 0 {
            empty += 1;
        } else {
            referenced.push((key.to_string(), o.size));
        }
    }
    let mut counts = Map::new();
    counts.insert("objects".into(), json!(objects.len()));
    counts.insert("folderMarkers".into(), json!(objects.iter().filter(|o| o.marker).count()));
    counts.insert("emptyDirs".into(), json!(d.empty_dirs.len()));
    counts.insert("heldXml".into(), json!(objects.iter().filter(|o| o.held).count()));
    counts.insert("otherObjects".into(), json!(referenced.len()));
    counts.insert("emptyObjects".into(), json!(empty));
    counts.insert("tileParts".into(), json!(bands.iter().map(|b| b.codestream.tiles.len()).sum::<usize>()));
    counts.insert("bandReads".into(), json!(d.reads.band_reads));
    counts.insert("batches".into(), json!(d.reads.batches));
    Plan {
        root: root_metadata(metadata, tile, &d.geocoding),
        meta,
        objects: if store { referenced } else { Vec::new() },
        counts,
    }
}

/// The projection of the product the description `d` describes, through refkv's plan of it
/// ([`plan`]), each chunk's tail at most the budget `safe.max_tail` of the caller's `limits`
/// (the parse's).
pub fn project(d: &Description, planned: &Plan, url: &str, limits: &crate::limits::Limits) -> crate::error::Res<Out> {
    let max_tail = crate::rules::bound(PROFILE, limits).limit_u64("max_tail");
    let mut out = Out::new(url);
    let store = d.form == Form::Store;
    let l2a = d.level == "L2A";
    let bands = &d.bands;
    let mut resolutions: Vec<u64> = bands.iter().map(|b| b.resolution).collect();
    resolutions.sort_unstable();
    resolutions.dedup();
    // the root (§5.3 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#53-the-root>)
    let mut geo = Map::new();
    crs(d, &mut geo);
    geo.insert("spatial:bbox".into(), grid(d, resolutions[0]).bbox);
    let mut cmos = vec![convention(PROFILE)];
    if l2a {
        cmos.push(multiscales_cmo());
        geo.insert("spatial:dimensions".into(), json!(["y", "x"]));
        geo.insert("spatial:registration".into(), json!("pixel"));
        let layout: Vec<J> = resolutions.iter().map(|&r| {
            let g = grid(d, r);
            json!({"asset": format!("r{r}m"), "spatial:shape": g.shape, "spatial:transform": g.transform})
        }).collect();
        geo.insert("multiscales".into(), json!({"layout": layout}));
    }
    cmos.extend([proj_cmo(), spatial_cmo()]);
    let mut prop = root_property(PROFILE, url);
    prop.insert(PROFILE.into(), planned.root.clone());
    let mut root = Map::new();
    root.insert("zarr_conventions".into(), J::Array(cmos));
    root.insert(CONVENTION_KEY.into(), J::Object(prop));
    root.extend(geo);
    out.json("zarr.json", &group_doc(root));
    // the resolution groups (§5.2 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#52-resolution-groups>)
    for &r in &resolutions {
        let g = grid(d, r);
        let mut a = Map::new();
        a.insert("zarr_conventions".into(), json!([proj_cmo(), spatial_cmo()]));
        crs(d, &mut a);
        a.insert("spatial:dimensions".into(), json!(["y", "x"]));
        a.insert("spatial:transform".into(), g.transform);
        a.insert("spatial:shape".into(), g.shape);
        a.insert("spatial:bbox".into(), g.bbox);
        a.insert("spatial:registration".into(), json!("pixel"));
        out.json(&format!("r{r}m/zarr.json"), &group_doc(a));
    }
    // the band arrays and their chunks (§4 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#4-arrays>)
    let mut refs: Vec<(String, Vec<Pre>)> = Vec::new();
    let (mut chunks, mut edges) = (0u64, 0u64);
    for (b, meta) in bands.iter().zip(&planned.meta) {
        let cs = &b.codestream;
        let path = format!("r{}m/{}", b.resolution, b.name);
        let three = cs.components == 3;
        let (mut shape, mut chunk) = (vec![cs.height, cs.width], vec![cs.tile_h, cs.tile_w]);
        let dims: &[&str] = if three { &["c", "y", "x"] } else { &["y", "x"] };
        let mut codecs = vec![json!({"name": "imagecodecs_jpeg2k"})];
        if three {
            shape.insert(0, 3);
            chunk.insert(0, 3);
            codecs.insert(0, transpose_codec(dims));
        }
        let mut doc = array_json(&shape, if cs.precision <= 8 { "uint8" } else { "uint16" }, json!(chunk), J::Array(codecs), dims);
        declare_array(&mut doc, PROFILE, meta.clone());
        out.json(&format!("{path}/zarr.json"), &doc);
        let key = b.key.clone();
        let base = b.base;
        let (nx, _) = cs.grid();
        for t in 0..cs.tiles.len() as u64 {
            let (head, sot, (o, len), tail, padded) = jp2::chunk_parts(cs, t, max_tail)?;
            let body = if store { Part::Obj(key.clone(), o, len) } else { Part::Src(base + o, len) };
            let tail = if padded { Pre::Shared(tail) } else { Pre::Part(Part::Lit(tail)) };
            let parts = vec![Pre::Part(Part::Lit(head)), Pre::Shared(cs.rest.clone()), Pre::Part(Part::Lit(sot)), Pre::Part(body), tail];
            refs.push((super::key(&format!("{path}/c/"), three.then_some(0).into_iter().chain([t / nx, t % nx])), parts));
            chunks += 1;
            edges += padded as u64;
        }
    }
    // the other objects, whole (§6.3 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#63-the-source-metadata-node>)
    for (k, size) in &planned.objects {
        refs.push((super::store::object_key(k), vec![Pre::Part(Part::Obj(k.clone(), 0, *size))]));
    }
    // the data sources, numbered by first use in the order of the entries' keys (§8.8
    // <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#88-the-source-table>)
    refs.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    for (key, pre) in refs {
        let parts: Vec<Part> = pre.into_iter().map(|p| match p {
            Pre::Part(p) => p,
            Pre::Shared(b) => out.shared(&b),
        }).collect();
        if payload_size(&parts) > MAX_PAYLOAD {
            let short: String = key.chars().take(200).collect();
            return Err(Error::rejected(format!("the reference payload of {short} is over {MAX_PAYLOAD} bytes")));
        }
        out.refs(&key, parts);
    }
    for k in out.entries.iter().map(|e| &e.0).chain(out.refs.iter().map(|r| &r.0)) {
        if k.len() > 65535 {
            return Err(Error::rejected("an output key is longer than 65535 bytes"));
        }
        if k.starts_with("__vz__/") {
            let short: String = k.chars().take(200).collect();
            return Err(Error::rejected(format!("output key {short:?} is in the reserved __vz__/ space")));
        }
    }
    let mut summary = json!({"level": d.level, "form": d.form, "groups": resolutions.len(), "bands": bands.len(),
                             "chunks": chunks, "edgeChunks": edges, "dataSources": out.data.len()});
    if let Some(m) = summary.as_object_mut() {
        m.extend(planned.counts.clone());
    }
    out.summary = summary;
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = Plan;
    fn plan(&self, ir: &crate::ir::Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        admit(description, ir.limits())?;
        Ok(plan(description))
    }
    fn admit(&self, ir: &crate::ir::Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<()> {
        admit(description, ir.limits())
    }
    fn write(&self, ir: &crate::ir::Ir, description: &Description, url: &str, _copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(description, &plan, url, ir.limits())
    }
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = Description;
    type Plan = Plan;
    fn plan(&self, ir: &crate::ir::Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        admit(description, ir.limits())?;
        Ok(plan(description))
    }
    fn admit(&self, ir: &crate::ir::Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<()> {
        admit(description, ir.limits())
    }
    fn write(&self, ir: &crate::ir::Ir, description: &Description, url: &str, _copied: &crate::project::Copied,
               chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(description, &plan, url, ir.limits())
    }
}
