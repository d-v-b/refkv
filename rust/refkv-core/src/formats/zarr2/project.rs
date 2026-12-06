//! The Zarr v2 projection (formats/zarr2/spec.md
//! §2 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#2-nodes>,
//! §3 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#3-arrays>,
//! §5 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#5-other-objects>,
//! §7.2 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#72-chunks-and-other-objects>):
//! a valid store IR and the description of `mod.rs` into the hierarchy, the convention's
//! decisions made of it by [`super::zarr2_nodes::hierarchy`]. A `zarr.json` per node (the
//! convention declared on the root and on every node with source metadata), an entry per
//! present chunk referencing its whole object, and every other object of a length referenced
//! whole under `refkv_source/objects/`; after it, the run references every object no entry
//! references whole, and records the empty objects' keys and the ignored keys the host recorded
//! on `refkv_source`'s source metadata ([`crate::project::source::write`]).
//! The IR's objects are the listing; the projection reads no object.

/// What a refinement adds to refkv's convention (`layer.rs`, beside the parser's modules).
pub mod layer;

use crate::ir::Ir;
use crate::infra::json::{self, Jv};
use crate::out::{Out, Part};
use super::store::{check_key, declare, object_key, v2_chunk};
use super::zarr2_nodes::{Plan, PlannedKind};
use crate::formats::zarr2::description::Description;
use serde_json::{json, Value as J};
use std::collections::{HashMap, HashSet};

fn group(attributes: Jv) -> Jv {
    Jv::obj(vec![("zarr_format", Jv::Int("3".into())), ("node_type", Jv::str("group")), ("attributes", attributes)])
}

fn doc_key(path: &str) -> String {
    if path.is_empty() { "zarr.json".into() } else { format!("{path}/zarr.json") }
}

/// The hierarchy of a Zarr v2 store, or, when a refinement claimed it (the plan's `profile`), of
/// the refinement's: with what its layer writes ([`layer::Layer`]), and its
/// convention declared in place of the Zarr v2 one.
pub fn project(ir: &Ir, plan: &Plan, url: &str) -> crate::error::Res<Out> {
    build(ir, plan, url, true, &mut Vec::new())
}

/// The convention's hierarchy of the store as [`project`] writes it but for refkv's declarations
/// and the objects under `refkv_source/`: each node's `zarr.json` with only its own attributes (those a
/// refinement's layer writes), and each chunk; with each node, by path, its kind (`array` or `group`)
/// and its source metadata `S` as JSON text, or null (formats/zarr2/spec.md
/// §4 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#4-source-metadata>). The
/// decisions are [`super::zarr2_nodes::hierarchy`]'s, the function the projection calls; a
/// layout that presents the store otherwise calls this (`refkv.build.zarr_hierarchy`).
pub fn hierarchy(ir: &Ir, description: &Description) -> crate::error::Res<(Vec<J>, Out)> {
    let mut nodes = Vec::new();
    let out = build(ir, &super::zarr2_nodes::hierarchy(ir, description)?, "", false, &mut nodes)?;
    Ok((nodes, out))
}

/// The hierarchy, with refkv's declarations and the other objects where `declared`; each node
/// (its path, kind and source metadata) added to `nodes`.
fn build(ir: &Ir, planned: &Plan, url: &str, declared: bool, nodes_out: &mut Vec<J>) -> crate::error::Res<Out> {
    let profile = planned.profile;
    let mut out = Out::new(url);
    let placed: HashSet<&str> = planned.objects.iter().map(String::as_str).collect();
    let documents: HashSet<&str> = planned.documents.iter().map(String::as_str).collect();
    let mut arrays: HashMap<String, (Vec<u64>, String, bool)> = HashMap::new();
    let (mut groups, mut narrays) = (0u64, 0u64);
    // the documents the plan holds as text, read back as refkv wrote them
    // (`json::Within::or_defaults`: the parser held them to the caller's limits)
    let within = json::Within::of(ir.limits()).or_defaults();
    for n in &planned.nodes {
        let path = n.path.as_str();
        let s = match n.s.as_deref() {
            // S nests a document one level deeper than the document
            Some(t) => Some(json::parse(t.as_bytes(), &within.deeper())?.value),
            None => None,
        };
        let own = s.as_ref().map(Jv::text);
        nodes_out.push(json!({"path": path, "kind": if matches!(n.kind, PlannedKind::Array { .. }) { "array" } else { "group" }, "s": own}));
        let mut attributes = if declared { declare(profile, path.is_empty().then_some(url), s) } else { Jv::obj(vec![]) };
        if !n.written.is_empty() {
            // the refinement's attributes come first, then the convention
            let mut a = Jv::obj(vec![]);
            for (name, value) in &n.written {
                a.set(name, json::parse(value.as_bytes(), &within.deeper())?.value);
            }
            for (k, v) in attributes.members() {
                a.set(&k.text, v.clone());
            }
            attributes = a;
        }
        let doc = match &n.kind {
            PlannedKind::Array { zarr, sep, grid, trailing } => {
                narrays += 1;
                arrays.insert(path.to_string(), (grid.clone(), sep.clone(), *trailing));
                let mut d = json::parse(zarr.as_bytes(), &within)?.value;
                if let Some(names) = n.dims.as_deref() {
                    d.set("dimension_names", json::parse(names.as_bytes(), &within)?.value);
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
        let chunk = owner.is_some_and(|(rest, g, sep, _)| v2_chunk(rest, g, sep));
        if placed.contains(key.as_str()) && !chunk {
            // an object the refinement's layer references at its own key
            if n > 0 {
                check_key(&key)?;
                out.refs(&key, vec![Part::Obj(key.clone(), 0, n)]);
            }
        } else if chunk {
            if n > 0 {
                chunks += 1;
                // a trailing axis has one chunk, and one index more in the entry's key
                // (formats/zarr2/spec.md §3.2
                // <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#32-chunks>)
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
    if let Some(n) = planned.not_presented {
        out.summary["notPresented"] = json!(n);
    }
    for (k, v) in &planned.summary {
        out.summary[k] = v.clone();
    }
    Ok(out)
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = Description;
    type Plan = crate::project::zarr2_nodes::Plan;
    fn plan(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        crate::project::zarr2_nodes::hierarchy(ir, description)
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, _copied: &crate::project::Copied,
               chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, &plan, url)
    }
}
