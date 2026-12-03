//! The netCDF3 projection (formats/netcdf3/spec.md §2
//! <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#2-the-hierarchy>) from a
//! valid IR and the parser's description of the file (§7.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#77-the-description>): the
//! convention's decisions, which variables are nodes, the attributes presented, each array's data
//! type, fill value, codecs and dimension names, are made here. A fixed-size variable's values are
//! cut as conventions §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#7-source-values-as-arrays> cuts
//! contiguous values; a record variable is one chunk per record (§3.2
//! <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#32-chunks>).

use crate::error::Error;

use super::{contiguous, key, Copied, CopiedChunk};
use crate::ir::Ir;
use crate::formats::netcdf3::description::{Attribute, Description, Text};
use crate::formats::netcdf3::{named, Ty};
use crate::out::{bytes_codec, declare, declared_group, grid_chunks, Chunk, Chunking, Out, Part};
use crate::project::refs::Refs;
use serde::Serialize;
use serde_json::{json, Map, Value as J};
use std::collections::{BTreeMap, HashSet};

const PROFILE: &str = "netcdf3";
/// The chunk limit of a fixed-size variable (formats/netcdf3/spec.md §3.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#32-chunks>).
const CHUNK_BYTES: u64 = 1 << 20;

/// The names a variable may not take, and the attribute names the hierarchy writes itself.
const RESERVED: &[&str] = &["refkv_source"];
const RESERVED_ATTRIBUTES: &[&str] = &["zarr_conventions", "refkv_zarrified"];

/// The type named `name` (`"NC_FLOAT"` and so on).
fn type_of(name: &str) -> Option<Ty> {
    named(name)
}

/// The bytes of an attribute's hexadecimal (`infra::text::hex`, which the parser writes it with).
fn unhex(a: &Attribute) -> Vec<u8> {
    crate::infra::text::unhex(a.data.as_deref().unwrap_or(""))
}

/// A type's Zarr data type (formats/netcdf3/spec.md §3.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#31-data-types>).
fn data_type(t: &Ty) -> J {
    let name = match t.name {
        "NC_BYTE" => "int8",
        "NC_SHORT" => "int16",
        "NC_INT" => "int32",
        "NC_FLOAT" => "float32",
        "NC_DOUBLE" => "float64",
        "NC_UBYTE" => "uint8",
        "NC_USHORT" => "uint16",
        "NC_UINT" => "uint32",
        "NC_INT64" => "int64",
        "NC_UINT64" => "uint64",
        _ => return json!({"name": "null_terminated_bytes", "configuration": {"length_bytes": 1}}),
    };
    json!(name)
}

/// A type's default fill value, netCDF-C's `NC_FILL_*`, as Zarr writes it (formats/netcdf3/spec.md
/// §3.1 <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#31-data-types>).
fn default_fill(t: &Ty) -> J {
    // its bits as the type's big-endian bytes
    let bits: u64 = match t.name {
        "NC_BYTE" => 0x81,
        "NC_SHORT" => 0x8001,
        "NC_INT" => 0x8000_0001,
        // 15 × 2^119, 9.9692099683868690e36, exact in both
        "NC_FLOAT" => 0x7CF0_0000,
        "NC_DOUBLE" => 0x479E_0000_0000_0000,
        "NC_UBYTE" => 0xFF,
        "NC_USHORT" => 0xFFFF,
        "NC_UINT" => 0xFFFF_FFFF,
        "NC_INT64" => 0x8000_0000_0000_0002,
        "NC_UINT64" => 0xFFFF_FFFF_FFFF_FFFE,
        _ => return json!(""),
    };
    t.value(&bits.to_be_bytes()[8 - t.bytes as usize..])
}

/// Why a name is not a node's (formats/netcdf3/spec.md §2
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#2-the-hierarchy>), or the
/// name; `name` a text value of the description.
fn node_name(name: &Text) -> Result<String, &'static str> {
    let s = name.utf8().ok_or("name")?;
    if s.is_empty() || s == "." || s == ".." || s == "zarr.json" || s.starts_with("__") || s.contains('/') {
        return Err("name");
    }
    if RESERVED.contains(&s) {
        return Err("reserved");
    }
    Ok(s.to_string())
}

/// A variable's `_FillValue` in the form xarray's Zarr backend decodes for the variable's data type
/// (formats/netcdf3/spec.md §5
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#5-attributes>): of a float
/// variable, the base64 of the value as a little-endian binary64; of an integer variable, the
/// integer; None for any other, which xarray's backend refuses.
fn fill_attribute(a: &Attribute, var: &Ty) -> Option<J> {
    let t = type_of(a.ty).filter(|t| a.count == 1 && t.name != "NC_CHAR" && var.name != "NC_CHAR")?;
    let raw = unhex(a);
    let int = |signed| crate::infra::number::int_of(&raw, true, signed);
    let x = if t.float {
        if t.bytes == 4 { f32::from_bits(int(false) as u32) as f64 } else { f64::from_bits(int(false) as u64) }
    } else if var.float {
        int(t.signed) as f64
    } else {
        return Some(crate::infra::number::int_json(int(t.signed)));
    };
    if var.float {
        return Some(json!(crate::infra::text::base64(&x.to_le_bytes())));
    }
    // a float `_FillValue` of an integer variable: the integer it is, where it is one
    (x.is_finite() && x.fract() == 0.0 && x.abs() < 2f64.powi(63)).then(|| crate::infra::number::int_json(x as i128))
}

/// A node's attributes as presented, each one's type, and the reasons for those not presented
/// (formats/netcdf3/spec.md §5
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#5-attributes>). `var`: of a
/// variable, its type, for `_FillValue`'s form.
fn presented_attributes(attrs: &[Attribute], var: Option<&Ty>) -> (Map<String, J>, Map<String, J>, Map<String, J>) {
    let (mut presented, mut types, mut not) = (Map::new(), Map::new(), Map::new());
    for a in attrs {
        let name = a.name.as_str().to_string();
        if types.contains_key(&name) {
            continue;
        }
        types.insert(name.clone(), json!({"type": a.ty, "count": a.count}));
        if RESERVED_ATTRIBUTES.contains(&name.as_str()) {
            not.insert(name, json!("reserved"));
            continue;
        }
        let v = match var {
            Some(t) if name == "_FillValue" => match fill_attribute(a, t) {
                Some(v) => v,
                None => {
                    not.insert(name, json!("fill_value"));
                    continue;
                }
            },
            _ => a.value.clone(),
        };
        presented.insert(name, v);
    }
    (presented, types, not)
}

/// The fill value of a variable of type `t` with attributes `attrs` (formats/netcdf3/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#3-variables>): its first
/// `_FillValue`, when that is one value of its type, else the type's default.
fn fill_of(t: &Ty, attrs: &[Attribute]) -> J {
    let Some(a) = attrs.iter().find(|a| a.name.utf8() == Some("_FillValue")) else { return default_fill(t) };
    if a.ty != t.name || a.count != 1 {
        return default_fill(t);
    }
    let raw = unhex(a);
    if t.name == "NC_CHAR" {
        if raw.first() == Some(&0) { json!("") } else { json!(crate::infra::text::base64(&raw)) }
    } else {
        t.value(&raw)
    }
}

/// refkv's plan of a file (formats/netcdf3/spec.md §2
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#2-the-hierarchy>): the
/// hierarchy's nodes, the root's first, then a variable's array each, in the header's order, and
/// the summary, but for the chunks and the rounds. Its nodes' JSON is what a layout reads
/// (`hierarchy`).
#[derive(Clone, Debug)]
pub struct Plan {
    pub nodes: Vec<Node>,
    pub summary: J,
}

/// A node of the hierarchy: its `path`, `attributes` as presented and `own`, its source metadata,
/// and an array's `array`.
#[derive(Clone, Debug, Serialize)]
pub struct Node {
    pub path: String,
    pub attributes: Map<String, J>,
    pub own: Map<String, J>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub array: Option<NodeArray>,
}

/// A variable's array: its `shape`, `data_type`, `fill_value`, `codecs`, `dimension_names`, and
/// `store`, where its chunks are.
#[derive(Clone, Debug, Serialize)]
pub struct NodeArray {
    pub shape: Vec<u64>,
    pub data_type: J,
    pub fill_value: J,
    pub codecs: Vec<J>,
    pub dimension_names: Vec<String>,
    pub store: Store,
}

/// Where an array's chunks are: a fixed-size variable's values at `offset`, of `item` bytes each,
/// or a record variable's `records` slices of `length` bytes, `stride` apart from `offset`.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Store {
    Records { offset: u64, stride: u64, length: u64, records: u64 },
    Fixed { offset: u64, item: u64 },
}

/// refkv's plan of the file the description describes.
pub fn plan(description: &Description) -> crate::error::Res<Plan> {
    let dims = &description.dimensions;
    let (records, recsize) = (description.records, description.recsize);
    let mut arrays = Vec::new();
    let mut unpresented = Vec::new();
    let mut reasons: BTreeMap<&str, u64> = BTreeMap::new();
    let mut names = HashSet::new();
    for (k, v) in description.variables.iter().enumerate() {
        let t = type_of(v.ty).ok_or_else(|| Error::internal(format!("variable {k} has no type")))?;
        let name = node_name(&v.name).and_then(|n| if names.insert(n.clone()) { Ok(n) } else { Err("duplicate") });
        let name = match name {
            Ok(n) => n,
            Err(why) => {
                unpresented.push(json!({"name": v.name, "index": k, "reason": why}));
                *reasons.entry(why).or_default() += 1;
                continue;
            }
        };
        let attrs = &v.attributes;
        let (attributes, types, not) = presented_attributes(attrs, Some(&t));
        let record = v.record;
        let shape = v.shape.clone();
        let mut own = Map::new();
        own.insert("index".into(), json!(k));
        own.insert("type".into(), json!(t.name));
        own.insert("record".into(), json!(record));
        own.insert("begin".into(), json!(v.begin));
        own.insert("vsize".into(), json!(v.vsize));
        if !types.is_empty() {
            own.insert("attributes".into(), J::Object(types));
        }
        if !not.is_empty() {
            own.insert("unpresented_attributes".into(), J::Object(not));
        }
        let begin = v.begin;
        let store = if record {
            // a record's values of it, its slice (formats/netcdf3/spec.md §7.2
            // <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#72-reading>)
            let slice = shape.iter().skip(1).try_fold(t.bytes, |a, &d| a.checked_mul(d)).ok_or_else(|| Error::internal("a slice past 2^64 bytes"))?;
            Store::Records { offset: begin, stride: recsize, length: slice, records }
        } else {
            Store::Fixed { offset: begin, item: t.bytes }
        };
        let dimension_names: Vec<String> = v.dimensions.iter().map(|&d| dims.get(d).map_or(String::new(), |d| d.name.as_str().to_string())).collect();
        arrays.push(Node {
            path: name, attributes, own,
            array: Some(NodeArray {
                shape, data_type: data_type(&t), fill_value: fill_of(&t, attrs),
                codecs: vec![bytes_codec(t.bytes, "big")], dimension_names, store,
            }),
        });
    }
    let format = match description.version {
        1 => "classic",
        2 => "64-bit offset",
        _ => "64-bit data",
    };
    let (attributes, types, not) = presented_attributes(&description.attributes, None);
    let dimensions: Vec<J> = dims.iter().map(|d| {
        let mut o = json!({"name": d.name, "length": d.length});
        if d.length == 0 {
            o["unlimited"] = json!(true);
        }
        o
    }).collect();
    let mut own = Map::new();
    own.insert("format".into(), json!(format));
    own.insert("version".into(), json!(description.version));
    own.insert("numrecs".into(), match description.numrecs {
        Some(n) => json!(n),
        None => json!("streaming"),
    });
    own.insert("records".into(), json!(records));
    own.insert("recsize".into(), json!(recsize));
    own.insert("header".into(), json!(description.header));
    own.insert("dimensions".into(), J::Array(dimensions));
    if !types.is_empty() {
        own.insert("attributes".into(), J::Object(types));
    }
    if !not.is_empty() {
        own.insert("unpresented_attributes".into(), J::Object(not));
    }
    if !unpresented.is_empty() {
        own.insert("unpresented".into(), J::Array(unpresented));
    }
    let summary = json!({
        "format": format, "dimensions": dims.len(), "variables": arrays.len(), "unpresented": reasons,
        "records": records, "header": description.header,
    });
    let mut nodes = vec![Node { path: String::new(), attributes, own, array: None }];
    nodes.extend(arrays);
    Ok(Plan { nodes, summary })
}

/// A chunk shape, and each chunk with its grid coordinates.
type Cut = (Vec<u64>, Vec<(Vec<u64>, Chunk)>);

/// The contiguous cut of a fixed-size variable's array; None for a record variable's, or the root.
fn cut(node: &Node, threshold: usize) -> crate::error::Res<Option<Cut>> {
    let Some(a) = &node.array else { return Ok(None) };
    let Store::Fixed { offset, item } = a.store else { return Ok(None) };
    grid_chunks(offset, &a.shape, item, CHUNK_BYTES, threshold)
        .map(Some)
        .ok_or_else(|| Error::internal("the data cannot be cut into chunks"))
}

/// The prefix of the chunk keys of the array at `path` of rank `rank`: `<path>/c` alone for a
/// scalar.
fn prefix(path: &str, rank: usize) -> String {
    if rank == 0 { format!("{path}/c") } else { format!("{path}/c/") }
}

/// The source's ranges of the edge chunks the projection copies.
pub fn reads(plan: &Plan, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
    let threshold = chunking.copy_threshold;
    let mut out = Vec::new();
    for node in &plan.nodes {
        if let Some((_, chunks)) = cut(node, threshold)? {
            out.extend(contiguous::copy_reads(&chunks));
        }
    }
    Ok(out)
}

pub fn project(ir: &Ir, plan: &Plan, url: &str, copied: &Copied, chunking: &Chunking) -> crate::error::Res<Out> {
    build(ir, plan, url, copied, chunking.copy_threshold, None)
}

/// The netCDF3 convention's hierarchy of a file's description (formats/netcdf3/spec.md §7.7
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#77-the-description>): its
/// nodes (`plan`), and its documents and chunks as the projection writes them, but for the edge
/// chunks it copies, which it gives apart, as ranges to copy: it reads nothing. The routine a
/// layout calls for the convention's hierarchy (`refkv.build.netcdf3_hierarchy`).
pub fn hierarchy(ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<(Vec<Node>, Out, Vec<CopiedChunk>)> {
    let plan = plan(description)?;
    let mut copies = Vec::new();
    let out = build(ir, &plan, "", &Copied::new(), chunking.copy_threshold, Some(&mut copies))?;
    Ok((plan.nodes, out, copies))
}

/// The output of a plan; `defer`: the edge chunks to copy are given there, not written.
fn build(ir: &Ir, plan: &Plan, url: &str, copied: &Copied, threshold: usize,
         mut defer: Option<&mut Vec<CopiedChunk>>) -> crate::error::Res<Out> {
    let nodes = &plan.nodes;
    let mut summary = plan.summary.clone();
    let mut out = Out::new(url);
    let mut cuts = Vec::with_capacity(nodes.len());
    for node in nodes {
        cuts.push(cut(node, threshold)?);
    }
    for (node, c) in nodes.iter().zip(&cuts) {
        let path = node.path.as_str();
        let attributes = node.attributes.clone();
        let Some(a) = &node.array else {
            out.json("zarr.json", &declared_group(attributes, PROFILE, Some(url), Some(J::Object(node.own.clone()))));
            continue;
        };
        let shape = &a.shape;
        let chunk_shape: Vec<u64> = match c {
            Some((grid, _)) => grid.clone(),
            // one record a chunk, every other axis whole
            None => shape.iter().enumerate().map(|(k, &v)| if k == 0 { 1 } else { v.max(1) }).collect(),
        };
        let doc = json!({
            "zarr_format": 3,
            "node_type": "array",
            "shape": shape,
            "data_type": a.data_type,
            "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": chunk_shape}},
            "chunk_key_encoding": {"name": "default", "configuration": {"separator": "/"}},
            "fill_value": a.fill_value,
            "codecs": a.codecs,
            "attributes": declare(attributes, PROFILE, None, Some(J::Object(node.own.clone()))),
            "dimension_names": a.dimension_names,
        });
        out.json(&format!("{path}/zarr.json"), &doc);
    }
    let mut zeros = contiguous::Zeros::of(cuts.iter().flatten().flat_map(|c| &c.1));
    let mut refs = Refs::new(ir, out);
    let mut count = 0u64;
    for (node, c) in nodes.iter().zip(cuts) {
        let Some(a) = &node.array else { continue };
        let path = node.path.as_str();
        let shape = &a.shape;
        let p = prefix(path, shape.len());
        match c {
            Some((_, mut chunks)) => {
                if let Some(d) = defer.as_deref_mut() {
                    chunks.retain(|(c, chunk)| match chunk {
                        Chunk::Copy(o, len, pad) => {
                            d.push((key(&p, c.iter().copied()), *o, *len, *pad));
                            false
                        }
                        _ => true,
                    });
                }
                count += chunks.len() as u64;
                contiguous::emit(&mut refs, chunks, copied, &[&p], |c| c, &mut zeros)?;
            }
            None => {
                let (offset, stride, length, records) = match a.store {
                    Store::Records { offset, stride, length, records } => (offset, stride, length, records),
                    // a fixed-size variable's array is always cut
                    Store::Fixed { .. } => (0, 0, 0, 0),
                };
                for r in 0..records {
                    let at = r.checked_mul(stride).and_then(|o| o.checked_add(offset)).ok_or_else(|| Error::internal("a record past 2^64 bytes"))?;
                    let coords = std::iter::once(r).chain(shape.iter().skip(1).map(|_| 0));
                    refs.chunk(key(&p, coords), vec![Part::Src(at, length)])?;
                    count += 1;
                }
            }
        }
    }
    let mut out = refs.out;
    summary["chunk_entries"] = json!(count);
    out.summary = summary;
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = Plan;
    fn plan(&self, _: &Ir, description: &Description, _: &Chunking) -> crate::error::Res<Self::Plan> {
        plan(description)
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &Copied, chunking: &Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, &plan, url, copied, chunking)
    }
    /// The summary holds the parser's `rounds`.
    fn summary_counts(&self) -> &'static [crate::parsed::Count] {
        &[crate::parsed::Count::Rounds]
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        reads(&plan, chunking)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The default fill values are netCDF-C's `NC_FILL_*`, as Zarr writes them.
    #[test]
    fn default_fills_are_netcdfs() {
        let names = ["NC_BYTE", "NC_CHAR", "NC_SHORT", "NC_INT", "NC_FLOAT", "NC_DOUBLE", "NC_UBYTE", "NC_USHORT", "NC_UINT", "NC_INT64", "NC_UINT64"];
        let fills: Vec<J> = names.iter().map(|t| default_fill(&named(t).unwrap())).collect();
        assert_eq!(
            fills,
            vec![
                json!(-127), json!(""), json!(-32767), json!(-2147483647), json!(9.969209968386869e36), json!(9.969209968386869e36),
                json!(255), json!(65535), json!(4294967295u64), json!(-9223372036854775806i64), json!(18446744073709551614u64),
            ]
        );
    }

    /// A name is a node's name when Zarr and the hierarchy allow it.
    #[test]
    fn node_names() {
        let utf8 = |s: &str| Text::Utf8(s.into());
        assert_eq!(node_name(&utf8("temp")), Ok("temp".into()));
        assert_eq!(node_name(&utf8("zarr.json.x")), Ok("zarr.json.x".into()));
        let names = [utf8(""), utf8("."), utf8(".."), utf8("__x"), utf8("a/b"), utf8("zarr.json"), Text::Latin1 { latin1: "ÿ".into() }];
        for name in names {
            assert_eq!(node_name(&name), Err("name"), "{name:?}");
        }
        assert_eq!(node_name(&utf8("refkv_source")), Err("reserved"));
    }
}
