//! The safetensors projection (formats/safetensors/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#4-the-hierarchy>) from a
//! valid IR and the parser's description of the file (§8.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#85-the-description>),
//! through refkv's plan of it (`safetensors::plan`): a root group with the source metadata, a group
//! for each prefix of a tensor's path, and an array per presented tensor, its chunks cut from its `data` element
//! as conventions §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#7-source-values-as-arrays> cuts
//! contiguous values; a packed tensor's (4 or 6 bits an element) cut by elements and mapped to
//! its bytes (formats/safetensors/spec.md §8.3
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#83-chunks>).

/// refkv's plan of a source (`plan.rs`, beside the parser's modules).
pub mod plan;
use crate::error::Error;

use super::{contiguous, Copied};
use crate::ir::Ir;
use crate::out::{array_json, declared_group, grid_chunks, metadata_group, Chunk, Chunking, Out, Part};
use crate::formats::safetensors::description::Description;
use crate::project::safetensors::plan::{Plan, PlannedArray, StorePlan};
use crate::project::refs::Refs;
use serde_json::{json, Map, Value as J};
use std::collections::BTreeMap;

/// The most bytes of a chunk (formats/safetensors/spec.md §8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#83-chunks>).
const CHUNK_BYTES: u64 = 1 << 20;

/// A tensor's chunk shape and chunks (their coordinates and references).
type Cut = (Vec<u64>, Vec<(Vec<u64>, Chunk)>);

fn cut(a: &PlannedArray, threshold: usize) -> crate::error::Res<Cut> {
    let shape = &a.shape;
    let (offset, bits) = (a.offset, a.bits);
    if bits >= 8 {
        return grid_chunks(offset, shape, bits / 8, CHUNK_BYTES, threshold).ok_or_else(|| Error::internal("the data cannot be cut into chunks"));
    }
    match contiguous::packed_chunks(offset, shape, bits, CHUNK_BYTES, threshold) {
        Some(cut) => Ok(cut),
        // one chunk, the whole data
        None => {
            let length = a.length;
            let one = if length > 0 { vec![(vec![0; shape.len()], Chunk::Ranges(vec![Part::Src(offset, length)]))] } else { Vec::new() };
            Ok((shape.iter().map(|&s| s.max(1)).collect(), one))
        }
    }
}

/// The source's ranges of the edge chunks the projection copies (§8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#83-chunks>).
pub fn reads(planned: &Plan, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
    let threshold = chunking.copy_threshold;
    let mut out = Vec::new();
    for a in &planned.arrays {
        out.extend(contiguous::copy_reads(&cut(a, threshold)?.1));
    }
    Ok(out)
}

/// A tensor's `zarr.json` (§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#42-the-arrays>).
fn array_doc(a: &PlannedArray, chunk_shape: &[u64]) -> J {
    let shape = &a.shape;
    let codec = match a.bits {
        b if b < 8 => json!({"name": "packbits", "configuration": {"padding_encoding": "none"}}),
        8 => json!({"name": "bytes"}),
        _ => json!({"name": "bytes", "configuration": {"endian": "little"}}),
    };
    let dims: Vec<String> = (0..shape.len()).map(|k| format!("dim_{k}")).collect();
    let dims: Vec<&str> = dims.iter().map(String::as_str).collect();
    let mut doc = array_json(shape, "", json!(chunk_shape), json!([codec]), &dims);
    doc["data_type"] = a.data_type.clone();
    doc["fill_value"] = a.fill.clone();
    doc
}

/// The hierarchy of a file laid out as refkv's plan of it says (`safetensors::plan::plan`).
pub fn project(ir: &Ir, planned: &Plan, url: &str, copied: &Copied, chunking: &Chunking) -> crate::error::Res<Out> {
    let threshold = chunking.copy_threshold;
    let arrays = &planned.arrays;
    let cuts = arrays.iter().map(|a| cut(a, threshold)).collect::<crate::error::Res<Vec<Cut>>>()?;
    let mut out = Out::new(url);
    // the file's own metadata copied and dropped a level at a time: a tensor's other members are as
    // deep as the header nests them (`crate::infra::deep`)
    let own = planned.own.iter().map(|(k, v)| (k.clone(), crate::infra::deep::clone_json(v))).collect();
    out.json_owned("zarr.json", declared_group(Map::new(), "safetensors", Some(url), Some(J::Object(own))));
    for g in &planned.groups {
        metadata_group(&mut out, g, None);
    }
    let mut summary = Vec::new();
    for (a, (grid, chunks)) in arrays.iter().zip(&cuts) {
        let path = a.path.as_str();
        out.json(&format!("{path}/zarr.json"), &array_doc(a, grid));
        summary.push(json!({
            "path": path, "dtype": a.dtype, "dataType": a.data_type, "shape": a.shape,
            "chunkShape": grid, "chunks": chunks.len(),
        }));
    }
    let mut zeros = contiguous::Zeros::of(cuts.iter().flat_map(|c| c.1.iter()));
    let mut refs = Refs::new(ir, out);
    for (a, (_, chunks)) in arrays.iter().zip(cuts) {
        let path = a.path.as_str();
        // a chunk of rank 0 is `<path>/c` (§8.3
        // <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#83-chunks>)
        let prefix = if a.shape.is_empty() { format!("{path}/c") } else { format!("{path}/c/") };
        contiguous::emit(&mut refs, chunks, copied, &[&prefix], |k| k, &mut zeros)?;
    }
    let mut out = refs.out;
    let mut unpresented: BTreeMap<String, u64> = BTreeMap::new();
    for r in &planned.unpresented {
        *unpresented.entry(r.to_string()).or_default() += 1;
    }
    out.summary = json!({"tensors": summary, "unpresented": unpresented});
    Ok(out)
}

/// The store form's projection (formats/safetensors/spec.md §9
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#9-the-store-form>): the
/// root group, declaring the convention with the store's source metadata; a group per directory
/// above a shard; a group per presented shard at its key, declaring the convention with the
/// shard's own source metadata, holding its tensors as the file form lays them out, each chunk a
/// range of the shard's object (padded from the zero data source); and every other object,
/// referenced whole under `refkv_source/objects/`; laid out as refkv's plan of the store says
/// (`safetensors::plan::plan_store`).
pub fn project_store(ir: &Ir, planned: &StorePlan, url: &str) -> crate::error::Res<Out> {
    use super::store::{check_key, object_key};
    let shards = &planned.shards;
    let mut out = Out::new(url);
    // the store's own metadata copied and dropped a level at a time: its configurations are as deep
    // as they nest (`crate::infra::deep`)
    let own = planned.own.iter().map(|(k, v)| (k.clone(), crate::infra::deep::clone_json(v))).collect();
    out.json_owned("zarr.json", declared_group(Map::new(), "safetensors", Some(url), Some(J::Object(own))));
    for d in &planned.dirs {
        metadata_group(&mut out, d, None);
    }
    // every shard's tensors, cut as the file form cuts them (no chunk is copied: a padding is a
    // range of the zero data source)
    let mut cuts = Vec::new();
    for s in shards {
        cuts.push(s.planned.arrays.iter().map(|a| cut(a, usize::MAX)).collect::<crate::error::Res<Vec<Cut>>>()?);
    }
    let mut summary = Vec::new();
    for (s, shard_cuts) in shards.iter().zip(&cuts) {
        let (path, f) = (s.path.as_str(), &s.planned);
        let own = f.own.iter().map(|(k, v)| (k.clone(), crate::infra::deep::clone_json(v))).collect();
        out.json_owned(&format!("{path}/zarr.json"), declared_group(Map::new(), "safetensors", None, Some(J::Object(own))));
        for g in &f.groups {
            metadata_group(&mut out, &format!("{path}/{g}"), None);
        }
        let mut tensors = 0;
        for (a, (grid, _)) in f.arrays.iter().zip(shard_cuts) {
            let k = format!("{path}/{}/zarr.json", a.path);
            check_key(&k)?;
            out.json(&k, &array_doc(a, grid));
            tensors += 1;
        }
        summary.push(json!({"key": s.key, "tensors": tensors}));
    }
    let mut zeros = contiguous::Zeros::of(cuts.iter().flatten().flat_map(|c| c.1.iter()));
    let mut refs = Refs::new(ir, out);
    let mut chunks_total = 0u64;
    for (s, shard_cuts) in shards.iter().zip(cuts) {
        let (path, key, f) = (s.path.as_str(), s.key.as_str(), &s.planned);
        for (a, (_, chunks)) in f.arrays.iter().zip(shard_cuts) {
            let tensor = a.path.as_str();
            let prefix = if a.shape.is_empty() { format!("{path}/{tensor}/c") } else { format!("{path}/{tensor}/c/") };
            for (c, chunk) in chunks {
                let Chunk::Ranges(parts) = chunk else { return Err(Error::internal("a store chunk to copy")) };
                let parts = contiguous::padded(parts, &mut zeros, &mut refs.out)?;
                let parts: Vec<Part> = parts.into_iter().map(|p| match p {
                    Part::Src(o, n) => Part::Obj(key.to_string(), o, n),
                    p => p,
                }).collect();
                let k = super::key(&prefix, c.into_iter());
                check_key(&k)?;
                refs.chunk(k, parts)?;
                chunks_total += 1;
            }
        }
    }
    let mut out = refs.out;
    for (key, size) in &planned.others {
        let k = object_key(key);
        check_key(&k)?;
        out.refs(&k, vec![Part::Obj(key.to_string(), 0, *size)]);
    }
    out.summary = json!({"shards": summary, "unpresented": planned.unpresented, "chunks": chunks_total, "others": planned.others.len()});
    Ok(out)
}

/// The listing of a store run's IR: each object's key and size, which refkv's plan of the store
/// reads.
pub fn listing(ir: &Ir) -> Vec<(String, u64)> {
    let src = ir.sources();
    src.objects.iter().map(|&o| (ir.key(o), ir.len[o as usize])).collect()
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::safetensors::plan::Plan;
    fn plan(&self, _: &Ir, description: &Description, _: &Chunking) -> crate::error::Res<crate::project::safetensors::plan::Plan> {
        crate::project::safetensors::plan::plan(description)
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &Copied, chunking: &Chunking) -> crate::error::Res<Out> {
        let planned = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, &planned, url, copied, chunking)
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        let planned = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        reads(&planned, chunking)
    }
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = crate::formats::safetensors::description::StoreDescription;
    type Plan = crate::project::safetensors::plan::StorePlan;
    fn plan(&self, ir: &Ir, description: &crate::formats::safetensors::description::StoreDescription, _: &Chunking) -> crate::error::Res<crate::project::safetensors::plan::StorePlan> {
        crate::project::safetensors::plan::plan_store(description, &listing(ir))
    }
    fn write(&self, ir: &Ir, description: &crate::formats::safetensors::description::StoreDescription, url: &str, _: &Copied,
               chunking: &Chunking) -> crate::error::Res<Out> {
        let planned = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project_store(ir, &planned, url)
    }
}
