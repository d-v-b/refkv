//! The Zarr v2 projection (spec/zarrify/zarr2.md
//! §2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#2-nodes>,
//! §3 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#3-arrays>,
//! §5 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#5-other-objects>,
//! §7.2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#72-chunks-and-other-objects>):
//! a valid store IR and the description of `zarr2.rs` into the hierarchy, the convention's
//! decisions made of it by [`super::zarr2_nodes::hierarchy`]. A `zarr.json` per node (the
//! convention declared on the root and on every node with source metadata), an entry per
//! present chunk referencing its whole object, and every other object of a length referenced
//! whole under `refkv_source/objects/`; after it, the run references every object no entry
//! references whole, and records the empty objects' keys and the ignored keys the host recorded
//! on `refkv_source`'s source metadata ([`crate::run::source::write`]).
//! The IR's objects are the listing; the projection reads no object.

use crate::ir::Ir;
use crate::infra::json::{self, Jv};
use crate::out::{Out, Part};
use super::store::{canonical_index, check_key, declare, object_key};
use serde_json::{json, Value as J};
use std::collections::{HashMap, HashSet};

fn group(attributes: Jv) -> Jv {
    Jv::obj(vec![("zarr_format", Jv::Int("3".into())), ("node_type", Jv::str("group")), ("attributes", attributes)])
}

fn doc_key(path: &str) -> String {
    if path.is_empty() { "zarr.json".into() } else { format!("{path}/zarr.json") }
}

/// Is `rest` (a key below an array) one of the array's chunk keys (spec/zarrify/zarr2.md
/// §3.2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#32-chunks>)?
pub fn is_chunk(rest: &str, grid: &[u64], sep: &str) -> bool {
    if grid.is_empty() {
        return rest == "0";
    }
    if sep == "." && rest.contains('/') {
        return false;
    }
    let parts: Vec<&str> = rest.split(sep).collect();
    parts.len() == grid.len() && parts.iter().zip(grid).all(|(s, &n)| canonical_index(s, n))
}

/// The hierarchy of a Zarr v2 store, or, when the plan says the root declares OME-NGFF 0.4
/// (`profile` "ome-zarr"), of an OME-Zarr one (spec/zarrify/ome-zarr.md
/// §5 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/ome-zarr.md#5-group-attributes>–§8
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/ome-zarr.md#8-source-metadata>): its
/// groups' `ome`, its levels' `dimension_names` and its OME-XML at its own key, and the
/// OME-Zarr convention declared in place of the Zarr v2 one.
pub fn project(ir: &Ir, description: &J, url: &str) -> crate::error::Res<Out> {
    build(ir, description, url, true, &mut Vec::new())
}

/// The convention's hierarchy of the store as [`project`] writes it but for refkv's declarations
/// and the objects under `refkv_source/`: each node's `zarr.json` with only its own attributes (an
/// OME group's `ome`), and each chunk; with each node, by path, its kind (`array` or `group`)
/// and its source metadata `S` as JSON text, or null (spec/zarrify/zarr2.md
/// §4 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#4-source-metadata>). The
/// decisions are [`super::zarr2_nodes::hierarchy`]'s, the function the projection calls; a
/// layout that presents the store otherwise calls this (`refkv.build.zarr_hierarchy`).
pub fn hierarchy(ir: &Ir, description: &J) -> crate::error::Res<(Vec<J>, Out)> {
    let mut nodes = Vec::new();
    let out = build(ir, description, "", false, &mut nodes)?;
    Ok((nodes, out))
}

/// The hierarchy, with refkv's declarations and the other objects where `declared`; each node
/// (its path, kind and source metadata) added to `nodes`.
fn build(ir: &Ir, description: &J, url: &str, declared: bool, nodes_out: &mut Vec<J>) -> crate::error::Res<Out> {
    // the convention's decisions, of the parser's description (`zarr2_nodes.rs`)
    let planned = &super::zarr2_nodes::hierarchy(ir, description)?;
    let profile = planned["profile"].as_str().unwrap_or("zarr2");
    let mut out = Out::new(url);
    let xml: HashSet<&str> = planned["xml"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
    let nodes = planned["nodes"].as_array().cloned().unwrap_or_default();
    let documents: HashSet<&str> = planned["documents"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
    let mut arrays: HashMap<String, (Vec<u64>, String, bool)> = HashMap::new();
    let (mut groups, mut narrays) = (0u64, 0u64);
    for n in &nodes {
        let path = n["path"].as_str().unwrap_or("");
        let s = match n["s"].as_str() {
            // S nests a document one level deeper than the document
            Some(t) => Some(json::parse_within(t.as_bytes(), json::MAX_DEPTH + 1)?.value),
            None => None,
        };
        let own = s.as_ref().map(Jv::text);
        nodes_out.push(json!({"path": path, "kind": if n["kind"] == "array" { "array" } else { "group" }, "s": own}));
        let mut attributes = if declared { declare(profile, path.is_empty().then_some(url), s) } else { Jv::obj(vec![]) };
        if let Some(o) = n["ome"].as_str() {
            // an OME group's `ome` comes first, then the convention
            let mut a = Jv::obj(vec![("ome", json::parse_within(o.as_bytes(), json::MAX_DEPTH + 1)?.value)]);
            for (k, v) in attributes.members() {
                a.set(&k.text, v.clone());
            }
            attributes = a;
        }
        let doc = match n["kind"].as_str() {
            Some("array") => {
                narrays += 1;
                let grid = n["grid"].as_array().into_iter().flatten().filter_map(|x| x.as_u64()).collect();
                arrays.insert(path.to_string(), (grid, n["sep"].as_str().unwrap_or(".").to_string(), n["trailing"].as_bool().unwrap_or(false)));
                let mut d = json::parse(n["zarr"].as_str().unwrap_or("").as_bytes())?.value;
                if let Some(names) = n["dims"].as_str() {
                    d.set("dimension_names", json::parse(names.as_bytes())?.value);
                }
                d.set("attributes", attributes);
                d
            }
            _ => {
                groups += 1;
                group(attributes)
            }
        };
        let key = doc_key(path);
        check_key(&key)?;
        out.bytes(&key, doc.text().into_bytes());
    }
    // the objects, in id order: chunks at their keys, the other objects of a length under
    // refkv_source/objects/
    let (mut chunks, mut empty_chunks, mut others) = (0u64, 0u64, 0u64);
    for o in ir.sources().objects {
        let ou = o as usize;
        let key = ir.key(o);
        let n = ir.len[ou];
        if documents.contains(key.as_str()) {
            continue;
        }
        // the array that is the key's nearest proper ancestor, if any
        let mut owner = None;
        if let Some((g, sep, t)) = arrays.get("") {
            owner = Some((key.as_str(), g, sep, *t));
        }
        for (at, _) in key.match_indices('/') {
            if let Some((g, sep, t)) = arrays.get(&key[..at]) {
                owner = Some((&key[at + 1..], g, sep, *t));
            }
        }
        let chunk = owner.is_some_and(|(rest, g, sep, _)| is_chunk(rest, g, sep));
        if xml.contains(key.as_str()) && !chunk {
            // an OME-XML object of a collection, at its own key (spec/zarrify/ome-zarr.md
            // §7 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/ome-zarr.md#7-chunks-and-ome-xml>)
            if n > 0 {
                check_key(&key)?;
                out.refs(&key, vec![Part::Obj(key.clone(), 0, n)]);
            }
        } else if chunk {
            if n > 0 {
                chunks += 1;
                // a trailing axis has one chunk, and one index more in the entry's key
                // (spec/zarrify/zarr2.md §3.2
                // <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#32-chunks>)
                let entry = match owner {
                    Some((_, g, sep, true)) if !g.is_empty() => format!("{key}{sep}0"),
                    _ => key.clone(),
                };
                check_key(&entry)?;
                out.refs(&entry, vec![Part::Obj(key.clone(), 0, n)]);
            } else {
                empty_chunks += 1;
            }
        } else if n > 0 && declared {
            others += 1;
            let k = object_key(&key);
            check_key(&k)?;
            out.refs(&k, vec![Part::Obj(key.clone(), 0, n)]);
        }
    }
    out.summary = json!({"groups": groups, "arrays": narrays, "chunks": chunks, "emptyChunks": empty_chunks,
                         "objects": ir.objects, "otherObjects": others});
    for k in ["notPresented", "notOme"] {
        if !planned[k].is_null() {
            out.summary[k] = planned[k].clone();
        }
    }
    for (k, v) in planned["ome"].as_object().into_iter().flatten() {
        out.summary[k] = v.clone();
    }
    Ok(out)
}

/// The projection of the profile's store run (`StoreFormat`; crate::run::store).
pub fn store_project(ir: &Ir, description: &J, url: &str, _copied: &super::Copied, _chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
    project(ir, description, url)
}
