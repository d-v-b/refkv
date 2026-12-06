//! The Zarr v3 projection (formats/zarr3/spec.md
//! §2 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#2-nodes>–§5
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#5-other-objects>, the
//! profile's §7.3 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#73-chunks-and-other-objects>):
//! a valid IR and the description of `mod.rs` into the hierarchy, of either form, the
//! convention's decisions made of it by [`super::zarr3_nodes::hierarchy`]. A `zarr.json` per
//! node, the store's own with the convention declared on the root and on every node with source
//! metadata; an entry per present chunk referencing its whole object (a shard whole, for a
//! sharded array); and, in the store form, every other object of a length referenced whole
//! under `refkv_source/objects/`. In the zip form a chunk is its entry's data in the zip file,
//! and the other objects are the mirror's, which rebuilds the zip file. The projection reads
//! no object.

use crate::ir::Ir;
use crate::infra::json::{self, Jv};
use crate::out::{convention, Out, Part, CONVENTION_KEY};
use super::store::{check_key, declare, object_key, v2_chunk};
use super::zarr3_nodes::{Plan, PlannedKind};
use crate::formats::zarr3::description::{Description, Form};
use serde_json::{json, Value as J};
use std::collections::{HashMap, HashSet};

const PROFILE: &str = "zarr3";

/// Is `rest` (a key below an array) one of the array's chunk keys (formats/zarr3/spec.md
/// §3.1 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#31-chunk-grids-and-chunk-keys>)?
/// `v2` for the `v2` chunk key encoding (Zarr v2's keys), else the `default` one (`c`, then
/// the indexes, each after the separator).
pub fn is_chunk(rest: &str, v2: bool, sep: &str, counts: &[u64]) -> bool {
    if v2 {
        return v2_chunk(rest, counts, sep);
    }
    if counts.is_empty() {
        return rest == "c";
    }
    rest.strip_prefix('c').and_then(|r| r.strip_prefix(sep)).is_some_and(|r| v2_chunk(r, counts, sep))
}

/// A node's attributes: those kept in place, then the declaration, when the node is the root
/// (`url`) or has source metadata `s` (conventions
/// §2 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>), whose
/// `zarr_conventions` is the convention's CMO followed by the node's own, if it has them in place.
fn attributes(mut kept: Jv, url: Option<&str>, s: Option<Jv>) -> Jv {
    let declaration = declare(PROFILE, url, s);
    if declaration.is_empty_object() {
        return kept;
    }
    let mut cmos = vec![Jv::from_j(&convention(PROFILE))];
    if let Some(Jv::Arr(own)) = kept.get("zarr_conventions") {
        cmos.extend(own.iter().cloned());
    }
    kept.set("zarr_conventions", Jv::Arr(cmos));
    if let Some(p) = declaration.get(CONVENTION_KEY) {
        kept.set(CONVENTION_KEY, p.clone());
    }
    kept
}

fn doc_key(path: &str) -> String {
    if path.is_empty() { "zarr.json".into() } else { format!("{path}/zarr.json") }
}

/// The hierarchy of a Zarr v3 store, listed (`form` "store") or zipped (`form` "zip").
pub fn project(ir: &Ir, plan: &Plan, url: &str) -> crate::error::Res<Out> {
    build(ir, plan, url, true, &mut Vec::new())
}

/// The convention's hierarchy of the store, of either form, as [`project`] writes it but for
/// refkv's declarations and the objects under `refkv_source/`: each node's `zarr.json` with the
/// attributes it keeps in place, and each chunk; with each node, by path, its kind (`array` or
/// `group`) and its source metadata `S` as JSON text, or null (formats/zarr3/spec.md
/// §4 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#4-source-metadata>). The
/// decisions are [`super::zarr3_nodes::hierarchy`]'s, the function the projection calls; a
/// layout that presents the store otherwise calls this (`refkv.build.zarr_hierarchy`).
pub fn hierarchy(ir: &Ir, description: &Description) -> crate::error::Res<(Vec<J>, Out)> {
    let mut nodes = Vec::new();
    let out = build(ir, &super::zarr3_nodes::hierarchy(ir.limits(), description)?, "", false, &mut nodes)?;
    Ok((nodes, out))
}

/// The hierarchy, with refkv's declarations and the other objects where `declared`; each node
/// (its path, kind and source metadata) added to `nodes`.
fn build(ir: &Ir, planned: &Plan, url: &str, declared: bool, nodes_out: &mut Vec<J>) -> crate::error::Res<Out> {
    let zip = planned.form == Form::Zip;
    let mut out = Out::new(url);
    let documents: HashSet<&str> = planned.documents.iter().map(String::as_str).collect();
    let mut arrays: HashMap<String, &crate::formats::zarr3::nodes::Grid> = HashMap::new();
    let (mut groups, mut narrays, mut sharded) = (0u64, 0u64, 0u64);
    // the documents the plan holds as text, read back as refkv wrote them
    // (`json::Within::or_defaults`: the parser held them to the caller's limits)
    let within = json::Within::of(ir.limits()).or_defaults();
    for n in &planned.nodes {
        let path = n.path.as_str();
        let s = match n.s.as_deref() {
            // S nests a document's attributes one level deeper than the document
            Some(t) => Some(json::parse(t.as_bytes(), &within.deeper())?.value),
            None => None,
        };
        let url = path.is_empty().then_some(url);
        let own = s.as_ref().map(Jv::text);
        nodes_out.push(json!({"path": path, "kind": if matches!(n.kind, PlannedKind::Array { .. }) { "array" } else { "group" }, "s": own}));
        let attrs = |kept: Jv, s: Option<Jv>| if declared { attributes(kept, url, s) } else { kept };
        let doc = match &n.kind {
            PlannedKind::Array { doc, .. } | PlannedKind::Group { doc } => {
                let mut d = json::parse(doc.as_bytes(), &within)?.value;
                let kept = d.get("attributes").cloned().unwrap_or(Jv::obj(vec![]));
                d.set("attributes", attrs(kept, s));
                if let PlannedKind::Array { grid, sharded: is_sharded, .. } = &n.kind {
                    narrays += 1;
                    sharded += u64::from(*is_sharded);
                    arrays.insert(path.to_string(), grid);
                } else {
                    groups += 1;
                }
                d
            }
            // an implicit group
            PlannedKind::Implicit => {
                groups += 1;
                Jv::obj(vec![("zarr_format", Jv::Int("3".into())), ("node_type", Jv::str("group")), ("attributes", attrs(Jv::obj(vec![]), s))])
            }
        };
        let key = doc_key(path);
        check_key(&key)?;
        out.bytes(&key, doc.text().into_bytes());
    }
    // the array a key is below (the nearest), and whether the key is one of its chunk keys
    let chunk = |key: &str| -> bool {
        let mut owner = arrays.get("").map(|k| (key, k));
        for (at, _) in key.match_indices('/') {
            if let Some(k) = arrays.get(&key[..at]) {
                owner = Some((&key[at + 1..], k));
            }
        }
        owner.is_some_and(|(rest, k)| is_chunk(rest, k.v2, &k.sep, &k.counts))
    };
    let (mut chunks, mut empty_chunks, mut others) = (0u64, 0u64, 0u64);
    if zip {
        // the stored objects but the documents held: (key, data start, size)
        for (key, ds, us) in planned.objects.iter().flatten() {
            let (key, ds, us) = (key.as_str(), *ds, *us);
            if !chunk(key) {
                continue;
            }
            if us == 0 {
                empty_chunks += 1;
                continue;
            }
            chunks += 1;
            check_key(key)?;
            out.refs(key, vec![Part::Src(ds, us)]);
        }
    } else {
        // the objects, in id order: chunks at their keys, the other objects of a length under
        // refkv_source/objects/
        for o in ir.sources().objects {
            let key = ir.key(o);
            let n = ir.len[o as usize];
            if documents.contains(key.as_str()) {
                continue;
            }
            if chunk(&key) {
                if n == 0 {
                    empty_chunks += 1;
                    continue;
                }
                chunks += 1;
                check_key(&key)?;
                out.refs(&key, vec![Part::Obj(key.clone(), 0, n)]);
            } else if n > 0 && declared {
                others += 1;
                let k = object_key(&key);
                check_key(&k)?;
                out.refs(&k, vec![Part::Obj(key.clone(), 0, n)]);
            }
        }
    }
    out.summary = json!({"groups": groups, "arrays": narrays, "shardedArrays": sharded, "chunks": chunks, "emptyChunks": empty_chunks});
    if zip {
        out.summary["form"] = json!("zip");
        if let Some(c) = &planned.counts {
            out.summary["entries"] = json!(c.entries);
            out.summary["objects"] = json!(c.objects);
            out.summary["superseded"] = json!(c.superseded);
            out.summary["emptyObjects"] = json!(c.empty_objects);
        }
    } else {
        out.summary["objects"] = json!(ir.objects);
        out.summary["otherObjects"] = json!(others);
    }
    if let Some(n) = planned.not_presented {
        out.summary["notPresented"] = json!(n);
    }
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::zarr3_nodes::Plan;
    fn plan(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        crate::project::zarr3_nodes::hierarchy(ir.limits(), description)
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, _copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, &plan, url)
    }
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = Description;
    type Plan = crate::project::zarr3_nodes::Plan;
    fn plan(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        crate::project::zarr3_nodes::hierarchy(ir.limits(), description)
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, _copied: &crate::project::Copied,
               chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, &plan, url)
    }
}
