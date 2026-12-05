//! The Zarr v3 convention's decisions (formats/zarr3/spec.md §2
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#2-nodes>–§4
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#4-source-metadata>), made from
//! the parser's description of the store (§7.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#76-the-description>): its
//! nodes, as the source model finds them of its candidates (`crate::formats::zarr3::nodes`); a
//! zipped array with a chunk the zip file compresses left out; and what the projection writes of
//! each node, its own `zarr.json` with its attributes in place but those the convention moves into
//! the source metadata `S`, and `consolidated_metadata` dropped. [`hierarchy`] gives them as the
//! projection (`src/formats/zarr3/project.rs`) writes them.

use crate::error::Error;

use crate::ir::Res;
use crate::infra::json::Jv;
use crate::project::zarr3::is_chunk;
use crate::formats::zarr3::nodes::{walk, ArrayInfo, Grid};
use crate::formats::zarr3::{ancestors, PROFILE};
use crate::formats::zarr3::description::{Counts, Description, Form, Read};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The group the source's other objects go in (formats/zarr3/spec.md
/// §5 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#5-other-objects>).
const SOURCE_GROUP: &str = "refkv_source";

/// refkv's plan of a Zarr v3 store, of either form, which the hierarchy is written from
/// (`src/formats/zarr3/project.rs`): each node presented, with what it writes of it and its chunk
/// keys, the nodes left out, the documents the IR holds, and, of the zip form, its stored
/// objects and its entries' counts. A document the hierarchy writes is held as its JSON text,
/// which the projection reads back within the bounds of a document (spec/zarrify.md §1.6
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>).
pub struct Plan {
    pub form: Form,
    /// each node presented, in path order, then each implicit group
    pub nodes: Vec<PlannedNode>,
    /// the documents the IR holds, which are no other objects
    pub documents: Vec<String>,
    /// the zip form's stored objects but the documents held: (key, data start, size)
    pub objects: Option<Vec<(String, u64, u64)>>,
    /// the zip form's counts of its entries, which the summary holds
    pub counts: Option<Counts>,
    /// the number of nodes left out, if any
    pub not_presented: Option<usize>,
}

/// A node the plan presents: its path, what it writes of it, and its source metadata `S` as
/// JSON text, if it has any.
pub struct PlannedNode {
    pub path: String,
    pub kind: PlannedKind,
    pub s: Option<String>,
}

/// What the plan writes of a node.
pub enum PlannedKind {
    /// an array: its `zarr.json` before the declaration, as JSON text, its chunk keys, and
    /// whether it is sharded
    Array { doc: String, grid: Grid, sharded: bool },
    /// an explicit group: its `zarr.json` before the declaration, as JSON text
    Group { doc: String },
    /// an implicit group
    Implicit,
}

/// The plan the hierarchy is written from (`src/formats/zarr3/project.rs`), of the store's
/// description: each node presented, with what it writes of it and its chunk keys, and the nodes
/// left out and why, its documents read within the caller's `limits`. A root that fails rejects
/// the store (a budget's refusal naming its limit, where its reason is one).
pub fn hierarchy(limits: &crate::limits::Limits, description: &Description) -> Res<Plan> {
    let form = description.form;
    let mut cands = Vec::new();
    let mut docs: HashMap<String, crate::error::Res<Vec<u8>>> = HashMap::new();
    for c in &description.candidates {
        let path = c.path.clone();
        let doc = match &c.read {
            Read::Json(text) => Ok(text.as_bytes().to_vec()),
            Read::Unread(why) | Read::Error(why) => Err(match c.limit {
                Some(limit) => Error::over(limit, why),
                None => Error::rejected(why),
            }),
        };
        docs.insert(path.clone(), doc);
        cands.push(path);
    }
    let mut c = classify(&cands, &docs, &crate::rules::bound(PROFILE, limits))?;
    if form == Form::Zip {
        // an array with a chunk that is not stored is left out: its chunks cannot be referenced
        let mut compressed: BTreeMap<String, String> = BTreeMap::new();
        for (key, method) in description.compressed.iter().flatten() {
            let (key, method) = (key.as_str(), *method);
            if let Some(path) = c.chunk_of(key) {
                compressed.entry(path.clone()).or_insert_with(|| {
                    let shown = if path.is_empty() { "/" } else { path.as_str() };
                    format!("{shown}: chunk {key} is compressed in the zip file (method {method})")
                });
            }
        }
        for (path, reason) in compressed {
            if path.is_empty() {
                return Err(Error::Rejected(reason));
            }
            c.presented.remove(&path);
            c.left_out.insert(path, reason);
        }
    }
    Ok(c.planned(description))
}

/// The convention's CMO's UUID.
fn uuid() -> String {
    crate::out::convention(PROFILE)["uuid"].as_str().unwrap_or("").to_string()
}

/// A node's `zarr.json` as the hierarchy writes it before the declaration, and the attributes
/// moved into its source metadata (formats/zarr3/spec.md
/// §4 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#4-source-metadata>): its
/// members in order but `consolidated_metadata`, with `attributes` the attributes kept in
/// place (appended when it has none). `refkv_zarrified` moves, and so does `zarr_conventions`
/// unless it is a nonempty array of which no element is an object whose `uuid` is the
/// convention's or whose `name` is `refkv_zarrified` (another refkv convention's CMO, whose
/// member moves).
fn rewrite(d: &Jv) -> (Jv, Jv) {
    let id = uuid();
    let refkv = |c: &Jv| c.get("uuid").and_then(Jv::as_str) == Some(id.as_str()) || c.get("name").and_then(Jv::as_str) == Some(crate::out::CONVENTION_KEY);
    let follows = |v: &Jv| v.items().is_some_and(|a| !a.is_empty() && !a.iter().any(refkv));
    let (mut kept, mut moved) = (Vec::new(), Vec::new());
    for (k, v) in d.get("attributes").map(Jv::members).unwrap_or(&[]) {
        let plain = k.lone.is_empty();
        if plain && (k.text == crate::out::CONVENTION_KEY || (k.text == "zarr_conventions" && !follows(v))) {
            moved.push((k.clone(), v.clone()));
        } else {
            kept.push((k.clone(), v.clone()));
        }
    }
    let mut doc = Jv::Obj(d.without(&["consolidated_metadata"]));
    doc.set("attributes", Jv::Obj(kept));
    (doc, Jv::Obj(moved))
}

/// A store's nodes, classified: what the projection writes of each.
struct Classified {
    /// path -> (its `zarr.json` before the declaration, its moved attributes, its array)
    presented: BTreeMap<String, (Jv, Jv, Option<ArrayInfo>)>,
    left_out: BTreeMap<String, String>,
    implicit: BTreeSet<String>,
}

/// Classifies the candidates `cands` (from the root down), each with its document's bytes or why
/// they were not read, as the source model does (`crate::formats::zarr3::nodes::walk`), and what the
/// hierarchy writes of each node. A node where the hierarchy keeps the source metadata rejects the
/// store.
fn classify(cands: &[String], docs: &HashMap<String, crate::error::Res<Vec<u8>>>, rules: &crate::rules::Bound) -> Res<Classified> {
    let mut presented = BTreeMap::new();
    // the documents the parser read within the caller's limits, read again within them, or the
    // defaults where those are lower
    let within = crate::infra::json::Within::of(rules.limits()).or_defaults();
    let left_out = walk(cands, docs, rules, &within, |p, document, array| {
        let (doc, moved) = rewrite(&document);
        presented.insert(p.to_string(), (doc, moved, array));
    })?.left_out;
    let mut c = Classified { presented, left_out, implicit: BTreeSet::new() };
    for p in c.presented.keys().chain(c.left_out.keys()) {
        for a in ancestors(p) {
            if !c.presented.contains_key(a) {
                c.implicit.insert(a.to_string());
            }
        }
    }
    // the source metadata (the listing's, and the objects kept whole) is the group refkv_source
    let all: BTreeSet<&String> = c.presented.keys().chain(c.left_out.keys()).chain(c.implicit.iter()).collect();
    for p in all {
        if p == SOURCE_GROUP || p.starts_with("refkv_source/") {
            return Err(Error::rejected(format!("the node {p} is where the store's source metadata goes ({SOURCE_GROUP}/)")));
        }
    }
    Ok(c)
}

impl Classified {
    /// The presented array a key is below (the nearest), and the rest of the key after it.
    fn owner<'k>(&self, key: &'k str) -> Option<(&'k str, &str, &ArrayInfo)> {
        let mut found = None;
        if let Some((_, _, Some(a))) = self.presented.get("") {
            found = Some((key, "", a));
        }
        for (at, _) in key.match_indices('/') {
            if let Some((p, (_, _, Some(a)))) = self.presented.get_key_value(&key[..at]) {
                found = Some((&key[at + 1..], p.as_str(), a));
            }
        }
        found
    }

    /// Whether a key is a chunk key of a presented array (formats/zarr3/spec.md
    /// §3.1 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#31-chunk-grids-and-chunk-keys>),
    /// and of which.
    fn chunk_of(&self, key: &str) -> Option<String> {
        let (rest, path, a) = self.owner(key)?;
        is_chunk(rest, a.grid.v2, &a.grid.sep, &a.grid.counts).then(|| path.to_string())
    }

    /// The plan the projection reads: each node, and what `description` says of the store.
    fn planned(&self, description: &Description) -> Plan {
        let form = description.form;
        let mut nodes = Vec::new();
        for (path, (doc, moved, array)) in &self.presented {
            let mut own = Jv::obj(vec![]);
            if !moved.is_empty_object() {
                own.set("attributes", moved.clone());
            }
            if path.is_empty() && !self.left_out.is_empty() {
                // only a group has nodes below it, and a root that fails rejects the store
                own.set("not_presented", Jv::Arr(self.left_out.iter().map(|(p, r)| Jv::obj(vec![("path", Jv::str(p)), ("reason", Jv::str(r))])).collect()));
            }
            let kind = match array {
                Some(a) => PlannedKind::Array { doc: doc.text(), grid: a.grid.clone(), sharded: a.sharded },
                None => PlannedKind::Group { doc: doc.text() },
            };
            let s = (!own.is_empty_object()).then(|| own.text());
            nodes.push(PlannedNode { path: path.clone(), kind, s });
        }
        for p in &self.implicit {
            nodes.push(PlannedNode { path: p.clone(), kind: PlannedKind::Implicit, s: None });
        }
        let not_presented = (!self.left_out.is_empty()).then_some(self.left_out.len());
        Plan { form, nodes, documents: description.documents.clone(), objects: description.objects.clone(), counts: description.counts, not_presented }
    }
}

