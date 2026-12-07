//! The HDF5 projection (formats/hdf5/spec.md §2
//! <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#2-the-hierarchy>) from a valid
//! IR and the parser's description of the file: a group per HDF5 group and an array per presented
//! dataset, at their canonical paths, with the attributes and storage the convention decides
//! (`super::hdf5_nodes`). The chunks are, by the
//! dataset's storage: the IR's chunk elements (chunked), the contiguous data cut as conventions
//! §7 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#7-source-values-as-arrays>
//! cuts contiguous values (contiguous), one range in the object header (compact), a `vlen-utf8`
//! chunk of literal lengths and global heap ranges (strings), or the `vlen-utf8` bytes of
//! canonical paths (references).

use crate::error::Error;

use super::hdf5_nodes::{name_axes, node_name, nodes, Nodes};
use crate::infra::deep::{clone_json, drop_json, object, Values};
use crate::infra::url::object_url;
use super::{arr, contiguous, key, Copied, CopiedChunk};
use crate::formats::hdf5::description::{Description, File, Store};
use crate::parsed::AnyDescription;
use crate::parse::beside::{written_key, Written};
use crate::formats::hdf5;
use crate::ir::Ir;
use crate::out::{declare, declared_group, grid_chunks, Chunk, Chunking, Out, Part};
use crate::project::refs::Refs;
use serde_json::{json, Map, Value as J};
use std::collections::HashMap;

const PROFILE: &str = "hdf5";
/// The chunk limit of contiguous data (formats/hdf5/spec.md §3.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#32-chunks>).
const CHUNK_BYTES: u64 = 1 << 20;
/// A string's share of a chunk's payload, and a chunk's (2048 strings).
const STRING_ITEM: u64 = 32;
const STRING_LIMIT: u64 = 1 << 16;
/// A reference's share of a chunk (its stored pointer pair), and a chunk's.
const REFERENCE_ITEM: u64 = 16;
/// The bytes of an LZF literal run, and the most a chunk's runs hold within a reference payload.
const LZF_RUN: u64 = 32;
const LZF_MOST: u64 = 1 << 16;

fn n(v: &J) -> u64 {
    v.as_u64().unwrap_or(0)
}

fn shape_of(v: &J) -> Vec<u64> {
    arr(v).iter().map(n).collect()
}

/// The chunk key of `coords` of the array at `path`: `c` alone for an array of rank 0.
fn chunk_key(path: &str, coords: &[u64]) -> String {
    let base = if path.is_empty() { "c".to_string() } else { format!("{path}/c") };
    if coords.is_empty() {
        base
    } else {
        key(&format!("{base}/"), coords.iter().copied())
    }
}

/// The contiguous data's chunks of an array (its chunk shape and chunks), or None for another
/// storage.
fn contiguous_chunks(a: &J, threshold: usize) -> crate::error::Res<Option<(Vec<u64>, Vec<(Vec<u64>, Chunk)>)>> {
    let store = &a["store"];
    if store["kind"] != "contiguous" && store["kind"] != "external" {
        return Ok(None);
    }
    let shape = shape_of(&a["shape"]);
    grid_chunks(n(&store["offset"]), &shape, n(&store["item"]), CHUNK_BYTES, threshold)
        .map(Some)
        .ok_or_else(|| Error::internal("the data cannot be cut into chunks"))
}

/// The source's ranges of the contiguous edge chunks the projection copies.
pub fn reads(ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
    let threshold = chunking.copy_threshold;
    let mut out = Vec::new();
    for node in nodes(description.file()?, ir.limits())?.nodes.iter() {
        if let Some((_, chunks)) = contiguous_chunks(&node["array"], threshold)? {
            out.extend(contiguous::copy_reads(&chunks));
        }
    }
    Ok(out)
}

/// A `vlen-utf8` chunk of strings, each (offset, length) in the file or (0, 0) for an empty
/// one, then `pad` empty strings: the count and each length a literal, each string a range.
fn string_parts(spans: &[(u64, u64)], pad: u64) -> Vec<Part> {
    let count = spans.len() as u64 + pad;
    let mut parts: Vec<Part> = vec![Part::Lit((count as u32).to_le_bytes().to_vec())];
    let lit = |parts: &mut Vec<Part>, b: [u8; 4]| match parts.last_mut() {
        Some(Part::Lit(l)) => l.extend_from_slice(&b),
        _ => parts.push(Part::Lit(b.to_vec())),
    };
    for &(o, len) in spans {
        lit(&mut parts, (len as u32).to_le_bytes());
        if len > 0 {
            parts.push(Part::Src(o, len));
        }
    }
    for _ in 0..pad {
        lit(&mut parts, [0; 4]);
    }
    parts
}

/// Whether a chunk of `n` bytes the filter skipped has a literal form within a reference payload
/// (its LZF form takes a part per 32 bytes).
pub fn framed(filter: u64, n: u64) -> bool {
    match filter {
        hdf5::LZF => n <= LZF_MOST,
        hdf5::DEFLATE | hdf5::BLOSC | hdf5::LZ4 | hdf5::ZSTD => true,
        _ => false,
    }
}

/// The `length` bytes of the source at `offset`, of a chunk `filter` skipped, in that filter's literal
/// form: what its codec decodes to those bytes (formats/hdf5/spec.md §3.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#32-chunks>). `adler` is their
/// Adler-32, for deflate; `item` the elements' bytes, for Blosc.
fn framed_parts(filter: u64, offset: u64, length: u64, adler: u32, item: u64) -> Vec<Part> {
    let runs = |most: u64, head: &dyn Fn(u64, bool) -> Vec<u8>, first: Vec<u8>, last: Vec<u8>| {
        let mut lit = first;
        let mut parts = Vec::new();
        let mut at = 0;
        while at < length {
            let n = most.min(length - at);
            lit.extend_from_slice(&head(n, at + n == length));
            parts.push(Part::Lit(std::mem::take(&mut lit)));
            parts.push(Part::Src(offset + at, n));
            at += n;
        }
        if !last.is_empty() {
            parts.push(Part::Lit(last));
        }
        parts
    };
    match filter {
        // RFC 1950's header and Adler-32, around RFC 1951's stored blocks
        hdf5::DEFLATE => runs(
            65535,
            &|n, end| {
                let mut h = vec![end as u8];
                h.extend_from_slice(&(n as u16).to_le_bytes());
                h.extend_from_slice(&(!(n as u16)).to_le_bytes());
                h
            },
            vec![0x78, 0x01],
            adler.to_be_bytes().to_vec(),
        ),
        // LZF's literal runs: a control byte below 32, one less than the bytes that follow
        hdf5::LZF => runs(LZF_RUN, &|n, _| vec![(n - 1) as u8], Vec::new(), Vec::new()),
        // RFC 8878's frame, of one segment with its content size, and raw blocks
        hdf5::ZSTD => {
            let mut first = vec![0x28, 0xB5, 0x2F, 0xFD, 0xE0];
            first.extend_from_slice(&length.to_le_bytes());
            runs(1 << 17, &|n, end| ((n as u32) << 3 | end as u32).to_le_bytes()[..3].to_vec(), first, Vec::new())
        }
        // the filter's framing, a block as long as the chunk, stored because its length is the block's
        hdf5::LZ4 => {
            let mut head = length.to_be_bytes().to_vec();
            head.extend_from_slice(&(length as u32).to_be_bytes());
            head.extend_from_slice(&(length as u32).to_be_bytes());
            vec![Part::Lit(head), Part::Src(offset, length)]
        }
        // c-blosc's header of a chunk it copied (flag 2): format 2, 16 bytes before the data
        _ => {
            let mut head = vec![2, 1, 2, item.min(255) as u8];
            head.extend_from_slice(&(length as u32).to_le_bytes());
            head.extend_from_slice(&(length as u32).to_le_bytes());
            head.extend_from_slice(&((length + 16) as u32).to_le_bytes());
            vec![Part::Lit(head), Part::Src(offset, length)]
        }
    }
}

/// The `vlen-utf8` bytes of `texts`, then `pad` empty strings.
fn vlen_utf8(texts: &[&str], pad: u64) -> Vec<u8> {
    let mut b = ((texts.len() as u64 + pad) as u32).to_le_bytes().to_vec();
    for t in texts {
        b.extend_from_slice(&(t.len() as u32).to_le_bytes());
        b.extend_from_slice(t.as_bytes());
    }
    for _ in 0..pad {
        b.extend_from_slice(&[0; 4]);
    }
    b
}

/// The elements a chunk of a run cut by `grid_chunks` (at offset 0, `item` bytes an element)
/// holds: (first, count, padding).
fn run_of(chunk: &Chunk, item: u64) -> (u64, u64, u64) {
    match chunk {
        Chunk::Ranges(parts) => {
            let (o, len) = match parts.first() {
                Some(Part::Src(o, len)) => (*o, *len),
                _ => (0, 0),
            };
            let pad = match parts.get(1) {
                Some(Part::Lit(z)) => z.len() as u64,
                _ => 0,
            };
            (o / item, len / item, pad / item)
        }
        Chunk::Copy(o, len, pad) => (o / item, len / item, pad / item),
        Chunk::Bytes(_) => (0, 0, 0),
    }
}

pub fn project(ir: &Ir, description: &Description, url: &str, copied: &Copied, chunking: &Chunking) -> crate::error::Res<Out> {
    let Nodes { nodes, summary } = nodes(description.file()?, ir.limits())?;
    build(ir, &nodes, summary, url, url, copied, chunking.copy_threshold, None)
}

/// The HDF5 convention's hierarchy of a file run's description (a description, formats/hdf5/spec.md
/// §8.7 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#87-the-description>), or a
/// store run's (`store`): its nodes, and its documents and chunks as the projection writes them,
/// but for the edge chunks it copies, which it gives apart, as ranges to copy: it reads nothing. The
/// routine a layout calls for the convention's hierarchy (`refkv.build.hdf5_hierarchy`).
pub fn hierarchy(ir: &Ir, description: &dyn AnyDescription, store: bool, chunking: &Chunking) -> crate::error::Res<(Values, Out, Vec<CopiedChunk>)> {
    let mut copies = Vec::new();
    let (nodes, out) = if store {
        let (nodes, summary, named) = store_nodes(description.get()?, ir.limits())?;
        let out = build(ir, &nodes, summary, "", &named, &Copied::new(), usize::MAX, Some(&mut copies))?;
        (nodes, out)
    } else {
        let Nodes { nodes, summary } = nodes(description.get::<Description>()?.file()?, ir.limits())?;
        let out = build(ir, &nodes, summary, "", "", &Copied::new(), chunking.copy_threshold, Some(&mut copies))?;
        (nodes, out)
    };
    Ok((nodes, out, copies))
}

/// The reason a linked object is not presented: its links and references name paths of its own
/// file, which the hierarchy does not hold.
const EXTERNAL_REFERENCE: &str = "external_reference";

/// Whether `v` holds an object reference (formats/hdf5/spec.md §5
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#5-object-references>), a level at
/// a time: a compound attribute's value nests as deep as its datatype.
fn holds_reference(v: &J) -> bool {
    let mut left = vec![v];
    while let Some(v) = left.pop() {
        match v {
            J::Object(m) if m.contains_key("_REFERENCE") => return true,
            J::Object(m) => left.extend(m.values()),
            J::Array(a) => left.extend(a),
            _ => {}
        }
    }
    false
}

/// The nodes of a file at and below `target` (an HDF5 path) moved to the path `at`, without what
/// names paths of their file; and the paths left out (`at` itself, or below it), each with the
/// `axes` it counts among its group's members by.
fn linked_nodes(nodes: &[J], target: &str, at: &str) -> (Values, Vec<(String, Option<J>)>) {
    let target = target.trim_matches('/');
    let (mut moved, mut left_out) = (Values::default(), Vec::new());
    for node in nodes {
        let path = node["path"].as_str().unwrap_or("");
        let suffix = if target.is_empty() {
            path
        } else if path == target {
            ""
        } else if let Some(s) = path.strip_prefix(target).and_then(|s| s.strip_prefix('/')) {
            s
        } else {
            continue;
        };
        let new = if suffix.is_empty() { at.to_string() } else { format!("{at}/{suffix}") };
        let references = node.get("array").is_some_and(|a| a["store"]["kind"] == "references")
            || node["attributes"].get("_REFERENCE_FIELDS").is_some();
        if references {
            left_out.push((new, node.get("axes").cloned()));
            continue;
        }
        let mut node = clone_json(node);
        let names: Vec<String> = node["attributes"].as_object().into_iter().flatten()
            .filter(|(k, v)| *k == "_LINKS" || holds_reference(v))
            .map(|(k, _)| k.clone())
            .collect();
        for k in names {
            if let Some(v) = node["attributes"].as_object_mut().and_then(|m| m.remove(&k)) {
                drop_json(v);
            }
            node["own"]["unpresented_attributes"][k] = json!(EXTERNAL_REFERENCE);
        }
        node["segments"] = json!(new.split('/').count());
        node["path"] = json!(new);
        moved.push(node);
    }
    (moved, left_out)
}

/// The output of a file read as a store (formats/hdf5/spec.md §8.6
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#86-external-files>), its store
/// URL `url`: the named file's hierarchy, with what each of its external links names at the link's
/// path, one level deep, from the description of each file (`description.files`, by key); the root's
/// `source.url` is the named file's object URL. A linked file whose hierarchy rejects it is not
/// followed.
pub fn project_store(ir: &Ir, description: &Store, url: &str) -> crate::error::Res<Out> {
    let (nodes, summary, named_key) = store_nodes(description, ir.limits())?;
    let named = object_url(url, &named_key);
    // no edge chunk is copied: the run's reads have ended, and its padding is the zero data source's
    build(ir, &nodes, summary, url, &named, &Copied::new(), usize::MAX, None)
}

/// The nodes of a store run's hierarchy (`project_store`), its summary, and the named file's key,
/// under the caller's `limits`.
fn store_nodes(description: &Store, limits: &crate::limits::Limits) -> crate::error::Res<(Values, J, String)> {
    let named_key = description.named_key.as_str();
    // a replacing refinement's description (an Imaris file's) has no objects of the hierarchy
    let empty = File { superblock: 0, user_block: 0, objects: Vec::new(), refined: None };
    fn file<'a>(d: Option<&'a Description>, empty: &'a File) -> &'a File {
        match d {
            Some(Description::Hdf5(f)) => f,
            _ => empty,
        }
    }
    let Nodes { nodes: named, mut summary } = nodes(file(description.files.get(named_key), &empty), limits)?;
    let mut named_nodes = named;
    // each file's nodes, copied and dropped a level at a time: a compound's nest as deep as its datatype
    let mut files: HashMap<&str, Values> = HashMap::new();
    files.insert(named_key, Values(named_nodes.iter().map(clone_json).collect()));
    for (key, d) in &description.files {
        if key != named_key {
            // a linked file whose hierarchy rejects it is not followed; one past a limit of the
            // caller's refuses the store, naming it
            match nodes(file(Some(d), &empty), limits) {
                Ok(n) => {
                    files.insert(key, n.nodes);
                }
                Err(e) if e.limit().is_some() => return Err(e),
                Err(_) => {}
            }
        }
    }
    let mut added = Values::default();
    for group in named_nodes.iter_mut() {
        let links: Vec<J> = group["own"]["external_links"].as_array().cloned().unwrap_or_default();
        let path = group["path"].as_str().unwrap_or("").to_string();
        for link in links {
            let (Some(name), Some(file), Some(target)) = (link["name"].as_str(), link["file"].as_str(), link["path"].as_str()) else { continue };
            let Some(key) = written_key(file.as_bytes(), "", Written::default()).filter(|_| node_name(name)) else { continue };
            let Some(source) = files.get(key.as_str()) else { continue };
            let at = if path.is_empty() { name.to_string() } else { format!("{path}/{name}") };
            let (mut moved, left_out) = linked_nodes(source, target, &at);
            for (out, axes) in left_out {
                let (parent, child) = out.rsplit_once('/').unwrap_or(("", &out));
                let holder = if out == at { Some(&mut *group) } else { moved.iter_mut().find(|n| n["path"] == parent) };
                if let Some(n) = holder {
                    n["own"]["unpresented"][child] = json!(EXTERNAL_REFERENCE);
                    // still a member of its group, as an unpresented dataset is
                    if let Some(a) = axes {
                        if !n["axes"].is_array() {
                            n["axes"] = json!([]);
                        }
                        n["axes"].as_array_mut().unwrap().push(json!([child, a]));
                    }
                }
            }
            if let Some(top) = moved.iter_mut().find(|n| n["path"] == at.as_str()) {
                top["own"]["external"] = json!({"file": key, "path": target});
            }
            added.extend(moved.take());
        }
    }
    let (groups, arrays) = added.iter().fold((0u64, 0u64), |(g, a), n: &J| if n.get("array").is_some() { (g, a + 1) } else { (g + 1, a) });
    let siblings = &description.siblings;
    if let Some(root) = named_nodes.first_mut().filter(|_| !siblings.is_empty()) {
        root["own"]["siblings"] = json!(siblings);
    }
    named_nodes.extend(added.take());
    // a linked object is a member of the group that links it
    name_axes(&mut named_nodes);
    summary["groups"] = json!(summary["groups"].as_u64().unwrap_or(0) + groups);
    summary["arrays"] = json!(summary["arrays"].as_u64().unwrap_or(0) + arrays);
    Ok((named_nodes, summary, named_key.to_string()))
}

/// A range of the external data `ranges` (key, offset, length) lay out, as ranges of their files.
fn external_parts(ranges: &[J], mut at: u64, mut left: u64) -> crate::error::Res<Vec<Part>> {
    let mut parts = Vec::new();
    for r in ranges {
        let (offset, length) = (n(&r[1]), n(&r[2]));
        if at >= length {
            at -= length;
            continue;
        }
        let k = left.min(length - at);
        parts.push(Part::Obj(r[0].as_str().unwrap_or("").to_string(), offset + at, k));
        left -= k;
        at = 0;
        if left == 0 {
            return Ok(parts);
        }
    }
    Err(Error::internal("a chunk lies past its external files"))
}

/// The storage element of a chunked array's store: the struct of its chunks.
fn element(store: &J) -> crate::error::Res<u32> {
    store["element"].as_u64().map(|e| e as u32).ok_or_else(|| Error::internal(format!("the storage of the dataset at {} is not described", store["at"])))
}

/// The output of `nodes`: `copied` the bytes of the edge chunks it copies, or, with `defer`, those
/// chunks left out and given there.
#[allow(clippy::too_many_arguments)]
fn build(ir: &Ir, nodes: &[J], mut summary: J, url: &str, source: &str, copied: &Copied, threshold: usize,
         mut defer: Option<&mut Vec<CopiedChunk>>) -> crate::error::Res<Out> {
    let mut out = Out::new(url);
    // every array's chunk shape and contiguous chunks first: one zero data source for every
    // contiguous array's padding
    let mut cut: Vec<Option<(Vec<u64>, Vec<(Vec<u64>, Chunk)>)>> = Vec::with_capacity(nodes.len());
    for node in nodes {
        cut.push(contiguous_chunks(&node["array"], threshold)?);
    }
    let mut zeros = contiguous::Zeros::of(cut.iter().flatten().flat_map(|c| &c.1));
    let mut docs = Vec::with_capacity(nodes.len());
    for (node, cut) in nodes.iter().zip(&cut) {
        let path = node["path"].as_str().unwrap_or("");
        let doc_key = if path.is_empty() { "zarr.json".to_string() } else { format!("{path}/zarr.json") };
        // copied a level at a time: a compound's attributes and datatype nest as deep as its datatype
        let attributes: Map<String, J> = match clone_json(&node["attributes"]) {
            J::Object(m) => m,
            other => {
                drop_json(other);
                Map::new()
            }
        };
        let own = clone_json(&node["own"]);
        let a = &node["array"];
        if a.is_null() {
            docs.push((doc_key, declared_group(attributes, PROFILE, path.is_empty().then_some(source), Some(own))));
            continue;
        }
        let shape = shape_of(&a["shape"]);
        let store = &a["store"];
        let whole: Vec<u64> = shape.iter().map(|&v| v.max(1)).collect();
        let chunk_shape: Vec<u64> = match store["kind"].as_str() {
            Some("chunked") => shape_of(&store["chunk"]),
            Some("contiguous" | "external") => cut.as_ref().map(|c| c.0.clone()).unwrap_or(whole),
            Some("strings") => grid_chunks(0, &shape, STRING_ITEM, STRING_LIMIT, usize::MAX).map_or(whole, |c| c.0),
            Some("references") => grid_chunks(0, &shape, REFERENCE_ITEM, CHUNK_BYTES, usize::MAX).map_or(whole, |c| c.0),
            Some("records") => grid_chunks(0, &shape, n(&store["item"]).max(1), CHUNK_BYTES, usize::MAX).map_or(whole, |c| c.0),
            Some("none") if store.get("chunk").is_some() => shape_of(&store["chunk"]),
            _ => whole,
        };
        let mut doc = object([
            ("zarr_format", json!(3)),
            ("node_type", json!("array")),
            ("shape", json!(shape)),
            ("data_type", clone_json(&a["data_type"])),
            ("chunk_grid", json!({"name": "regular", "configuration": {"chunk_shape": chunk_shape}})),
            ("chunk_key_encoding", json!({"name": "default", "configuration": {"separator": "/"}})),
            ("fill_value", clone_json(&a["fill_value"])),
            ("codecs", clone_json(&a["codecs"])),
            ("attributes", J::Object(declare(attributes, PROFILE, None, Some(own)))),
        ]);
        if !a["dimension_names"].is_null() {
            doc["dimension_names"] = a["dimension_names"].clone();
        }
        docs.push((doc_key, doc));
    }
    for (k, d) in docs {
        out.json_owned(&k, d);
    }
    let mut refs = Refs::new(ir, out);
    let mut count = 0u64;
    for (node, cut) in nodes.iter().zip(cut) {
        let a = &node["array"];
        if a.is_null() {
            continue;
        }
        let path = node["path"].as_str().unwrap_or("");
        let store = &a["store"];
        let shape = shape_of(&a["shape"]);
        if let Some(object) = store["object"].as_u64() {
            refs.in_object_of(object as u32);
        }
        match store["kind"].as_str() {
            Some("external") => {
                let Some((_, chunks)) = cut else { continue };
                let ranges = arr(&store["ranges"]);
                count += chunks.len() as u64;
                for (c, chunk) in chunks {
                    let Chunk::Ranges(parts) = chunk else { return Err(Error::internal("an external chunk is not a range")) };
                    let mut placed = Vec::new();
                    for part in contiguous::padded(parts, &mut zeros, &mut refs.out)? {
                        match part {
                            Part::Src(o, len) => placed.extend(external_parts(ranges, o, len)?),
                            part => placed.push(part),
                        }
                    }
                    refs.chunk(chunk_key(path, &c), placed)?;
                }
            }
            Some("chunked") => {
                let el = element(store)?;
                let grid = shape_of(&store["grid"]);
                let trailing = store["trailing"].as_bool().unwrap_or(false);
                let trim = n(&store["trim"]);
                let masked: std::collections::HashMap<u64, &J> = arr(&store["masked"]).iter().map(|m| (n(&m["index"]), m)).collect();
                let mut members = ir.members(el);
                members.sort_unstable();
                for (idx, start, length, form) in members {
                    let mut coords = crate::formats::hdf5::unravel(idx as u128, &grid);
                    if trailing {
                        coords.push(0);
                    }
                    // a checksum left out, and a chunk a filter skipped given the form its codec reads
                    let parts = match masked.get(&idx) {
                        Some(m) => Some(match m["wrap"].as_u64() {
                            Some(f) => framed_parts(f, start, n(&m["stored"]), n(&m["adler"]) as u32, n(&m["item"])),
                            None => vec![Part::Src(start, n(&m["stored"]))],
                        }),
                        None if trim > 0 => Some(vec![Part::Src(start, length - trim)]),
                        None => None,
                    };
                    match parts {
                        Some(parts) => refs.chunk(chunk_key(path, &coords), parts)?,
                        None => refs.element(chunk_key(path, &coords), start, length, form)?,
                    }
                    count += 1;
                }
            }
            Some("contiguous") => {
                let Some((_, mut chunks)) = cut else { continue };
                if let Some(d) = defer.as_deref_mut() {
                    chunks.retain(|(c, chunk)| match chunk {
                        Chunk::Copy(o, len, pad) => {
                            d.push((chunk_key(path, c), *o, *len, *pad));
                            false
                        }
                        _ => true,
                    });
                }
                count += chunks.len() as u64;
                if shape.is_empty() {
                    for (c, chunk) in chunks {
                        let Chunk::Ranges(parts) = chunk else { return Err(Error::internal("a scalar's chunk is not a range")) };
                        refs.chunk(chunk_key(path, &c), parts)?;
                    }
                } else {
                    let prefix = if path.is_empty() { "c/".to_string() } else { format!("{path}/c/") };
                    contiguous::emit(&mut refs, chunks, copied, &[&prefix], |c| c, &mut zeros)?;
                }
            }
            Some("compact") => {
                let (o, len) = (n(&store["offset"]), n(&store["length"]));
                if shape.contains(&0) || len == 0 {
                    continue;
                }
                let coords = vec![0u64; shape.len()];
                refs.chunk(chunk_key(path, &coords), vec![Part::Src(o, len)])?;
                count += 1;
            }
            Some("strings") => {
                let spans: Vec<(u64, u64)> = arr(&store["spans"]).chunks(2).map(|p| (n(&p[0]), n(&p[1]))).collect();
                let Some((_, chunks)) = grid_chunks(0, &shape, STRING_ITEM, STRING_LIMIT, usize::MAX) else { continue };
                for (c, chunk) in chunks {
                    let (k, m, pad) = run_of(&chunk, STRING_ITEM);
                    let parts = string_parts(&spans[k as usize..(k + m) as usize], pad);
                    refs.chunk(chunk_key(path, &c), parts)?;
                    count += 1;
                }
            }
            Some("references") => {
                let paths: Vec<&str> = arr(&store["paths"]).iter().map(|p| p.as_str().unwrap_or("")).collect();
                let Some((_, chunks)) = grid_chunks(0, &shape, REFERENCE_ITEM, CHUNK_BYTES, usize::MAX) else { continue };
                for (c, chunk) in chunks {
                    let (k, m, pad) = run_of(&chunk, REFERENCE_ITEM);
                    refs.out.chunk(&chunk_key(path, &c), vlen_utf8(&paths[k as usize..(k + m) as usize], pad));
                    count += 1;
                }
            }
            Some("records") => {
                let item = n(&store["item"]).max(1);
                let bytes = crate::formats::hdf5::unhex(store["hex"].as_str().unwrap_or(""));
                let Some((_, chunks)) = grid_chunks(0, &shape, item, CHUNK_BYTES, usize::MAX) else { continue };
                for (c, chunk) in chunks {
                    let (k, m, pad) = run_of(&chunk, item);
                    let mut b = bytes[(k * item) as usize..((k + m) * item) as usize].to_vec();
                    b.resize(b.len() + (pad * item) as usize, 0);
                    refs.out.chunk(&chunk_key(path, &c), b);
                    count += 1;
                }
            }
            _ => {}
        }
    }
    let mut out = refs.out;
    summary["chunk_entries"] = json!(count);
    out.summary = summary;
    Ok(out)
}

/// The projection of the profile's store run (`StoreFormat`; crate::formats).
pub fn store_project(ir: &Ir, description: &Store, url: &str, _copied: &super::Copied, _chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
    project_store(ir, description, url)
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = crate::formats::hdf5::description::Store;
    /// The hierarchy's nodes (`crate::project::hdf5_nodes::Nodes`), the plan of each file, are made
    /// by `write` itself: a layout reads them as JSON (`hierarchy`).
    type Plan = ();
    fn plan(&self, _: &Ir, _: &crate::formats::hdf5::description::Store, _: &Chunking) -> crate::error::Res<()> {
        Ok(())
    }
    fn write(&self, ir: &Ir, description: &crate::formats::hdf5::description::Store, url: &str, copied: &Copied,
               chunking: &Chunking) -> crate::error::Res<Out> {
        store_project(ir, description, url, copied, chunking)
    }
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    /// The hierarchy's nodes (`crate::project::hdf5_nodes::Nodes`) are refkv's plan, made by
    /// `write` itself: a layout reads them as JSON (`project::hdf5::hierarchy`).
    type Plan = ();
    fn plan(&self, _: &Ir, _: &Description, _: &Chunking) -> crate::error::Res<()> {
        Ok(())
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &Copied, chunking: &Chunking) -> crate::error::Res<Out> {
        project(ir, description, url, copied, chunking)
    }
    /// The summary holds the parser's `rounds`.
    fn summary_counts(&self) -> &'static [crate::parsed::Count] {
        &[crate::parsed::Count::Rounds]
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        reads(ir, description, chunking)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chunk of strings: the count and the first length one literal, each string a range,
    /// lengths between them literals, an empty string and the padding only their lengths.
    #[test]
    fn strings_are_literal_lengths_and_ranges() {
        let parts = string_parts(&[(100, 3), (0, 0), (200, 2)], 2);
        assert_eq!(parts, vec![
            Part::Lit([5u32.to_le_bytes(), 3u32.to_le_bytes()].concat()),
            Part::Src(100, 3),
            Part::Lit([0u32.to_le_bytes(), 2u32.to_le_bytes()].concat()),
            Part::Src(200, 2),
            Part::Lit([0u8; 8].to_vec()),
        ]);
        assert_eq!(vlen_utf8(&["ab", ""], 1), [&3u32.to_le_bytes()[..], &2u32.to_le_bytes(), b"ab", &[0; 8]].concat());
        // 2048 strings of every offset and length a chunk can hold fit in a payload
        let worst: Vec<(u64, u64)> = (0..2048).map(|k| ((1u64 << 52) + k, u32::MAX as u64)).collect();
        assert!(crate::out::payload_size(&string_parts(&worst, 0)) <= crate::out::MAX_PAYLOAD);
    }

    /// Stored blocks inflate to the bytes they name: one block, and two past its limit; and the
    /// longest LZF form fits in a payload.
    #[test]
    fn literal_forms_read_as_their_filters_write() {
        for len in [1u64, 65535, 65536, 200_000] {
            let src: Vec<u8> = (0..100 + len).map(|k| (k % 251) as u8).collect();
            let want = &src[100..];
            let adler = {
                let (mut a, mut c) = (1u32, 0u32);
                for &x in want {
                    a = (a + x as u32) % 65521;
                    c = (c + a) % 65521;
                }
                c << 16 | a
            };
            let mut z = Vec::new();
            for p in framed_parts(hdf5::DEFLATE, 100, len, adler, 1) {
                match p {
                    Part::Lit(b) => z.extend_from_slice(&b),
                    Part::Src(o, m) => z.extend_from_slice(&src[o as usize..(o + m) as usize]),
                    _ => panic!("a part neither literal nor source"),
                }
            }
            assert_eq!(miniz_oxide::inflate::decompress_to_vec_zlib(&z).unwrap(), want);
        }
        assert!(framed(hdf5::LZF, LZF_MOST) && !framed(hdf5::LZF, LZF_MOST + 1) && !framed(hdf5::BITSHUFFLE, 8));
        assert!(crate::out::payload_size(&framed_parts(hdf5::LZF, (1 << 52) + 1, LZF_MOST, 0, 1)) <= crate::out::MAX_PAYLOAD);
    }

    #[test]
    fn scalar_chunks_are_keyed_c() {
        assert_eq!(chunk_key("a/b", &[]), "a/b/c");
        assert_eq!(chunk_key("a", &[1, 2]), "a/c/1/2");
    }

    /// A value nested 100,000 levels deep holds a reference when its innermost object is one, and
    /// not otherwise, found a level at a time on a 2 MiB thread.
    #[test]
    fn a_reference_is_found_a_level_at_a_time() {
        std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(|| {
                let nested = |inner: J| {
                    let mut v = inner;
                    for k in 0..100_000 {
                        v = if k % 2 == 0 { J::Array(vec![json!(1), v]) } else { object([("a", v)]) };
                    }
                    v
                };
                for (inner, want) in [(json!({"_REFERENCE": {"path": "/x"}}), true), (json!({"x": 1}), false)] {
                    let v = nested(inner);
                    assert_eq!(holds_reference(&v), want);
                    drop_json(v);
                }
                assert!(!holds_reference(&json!([1, {"a": "b"}])));
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
