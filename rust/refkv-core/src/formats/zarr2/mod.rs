//! The Zarr v2 store format on the IR (formats/zarr2/spec.md §2
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#2-nodes>–§4 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#4-source-metadata>,
//! the store IR of conventions
//! design/IR.md §4 <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>), sans-IO.
//!
//! From the listing it finds the nodes (the candidates, classified from the root down), then
//! reads every node's documents (its `.zarray` or `.zgroup`, and its `.zattrs` if listed) in
//! one batch, checks each by the source model schema (`src/formats/zarr2/schema.json`, in path order) and
//! derives what the projection writes: each array's `zarr.json` (without its attributes), its
//! separator and chunk grid, and each node's source metadata `S`. Each document read is a held
//! object: a value per top-level member (its value's text, `ascii[n]`, named by its key as
//! [`crate::ir::source_names`] names texts), the rest gaps; a document of more than 4096
//! members is one value, `json`. Every other object (chunks among
//! them) stays referenced. A store this format refuses is rejected with the reason. An array it
//! cannot present, below a root group, is left out and recorded instead (§3.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#34-arrays-that-are-not-presented>).
//!
//! After the batch it asks its refinements (`refine.rs`: the profiles whose registry `chosen_by`
//! is `zarr2`, such as OME-Zarr, whose root declares OME-NGFF 0.4, spec/zarrify.md §1.4
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>) in turn whether the
//! store is theirs, reading the documents each test names and the batch did not (one batch
//! each). A store one claims is that profile's ([`StoreParser::chosen`]), and the description's
//! `profile` names it: the OME-Zarr projection's OME layer (`formats/ome_zarr/`) checks it and
//! gives what the projection writes in place of the Zarr v2 convention's.

use crate::error::Error;

use crate::ir::{Ir, Res};
use crate::infra::json::{self, Jv};
use crate::rules::Rules;
use crate::run::store::{StoreParser, StoreStep};
use crate::formats::refinements::ZARR2 as REFINEMENTS;
use description::{Description, Document, Kind, Node, Profile, Read};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

pub mod description;
pub mod refine;

pub use refine::Refine;

pub static ZARR2_SCHEMA: &str = include_str!("schema.json");

pub fn schema() -> &'static Rules {
    static S: OnceLock<Rules> = OnceLock::new();
    S.get_or_init(|| Rules::new(ZARR2_SCHEMA).expect("the Zarr v2 schema is valid"))
}

/// The group the references to the store's objects go in (spec/conventions.md §8
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes>).
pub const SOURCE_GROUP: &str = "refkv_source";
pub use crate::infra::json::MAX_MEMBERS;

/// A document's top-level members: key, and the extent (start, end) of the value's text.
type Members = Vec<(String, u64, u64)>;

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") }
}

/// The proper ancestors of `path` (the root `""` first), nearest last.
fn ancestors(path: &str) -> Vec<&str> {
    if path.is_empty() {
        return Vec::new();
    }
    let mut v = vec![""];
    v.extend(path.match_indices('/').map(|(at, _)| &path[..at]));
    v
}

pub struct Zarr2 {
    ir: Ir,
    objects: Vec<u32>,
    keys: Vec<(String, u64)>,
    index: HashMap<String, usize>,
    /// path -> true for an array, false for an explicit group
    nodes: BTreeMap<String, bool>,
    implicit: BTreeSet<String>,
    /// the documents to read (listing indexes), in the order the profile reads them
    docs: Vec<usize>,
    asked: bool,
    got: HashMap<usize, Vec<u8>>,
    /// the refinement whose test runs next (its index in `REFINEMENTS`), until one claims the store
    testing: usize,
    /// the refinement that claimed the store (its index in `REFINEMENTS`), once decided: None
    /// within for a store none claims, Zarr v2's own
    refined: Option<Option<usize>>,
    /// the documents the refinements' tests read, parsed
    tested: HashMap<usize, Res<Jv>>,
    /// the recorded ignored keys (`StoreParser::ignored`)
    ignored: Vec<String>,
}

impl Zarr2 {
    /// The nodes of the listing (formats/zarr2/spec.md
    /// §2 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#2-nodes>), and the
    /// documents to read; a store with no root node, a candidate with both `.zarray` and
    /// `.zgroup`, a node where the source metadata goes, or a document that cannot be read as
    /// JSON for its size is rejected.
    pub fn new(ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> Res<Zarr2> {
        let index: HashMap<String, usize> = keys.iter().enumerate().map(|(i, (k, _))| (k.clone(), i)).collect();
        let mut candidates: BTreeMap<&str, bool> = BTreeMap::new();
        for (k, _) in keys {
            let (head, name) = match k.rfind('/') {
                Some(at) => (&k[..at], &k[at + 1..]),
                None => ("", k.as_str()),
            };
            let array = match name {
                ".zarray" => true,
                ".zgroup" => false,
                _ => continue,
            };
            if candidates.insert(head, array).is_some_and(|was| was != array) {
                return Err(Error::rejected(format!("{} has both .zarray and .zgroup", if head.is_empty() { "/" } else { head })));
            }
        }
        if !candidates.contains_key("") {
            return Err(Error::rejected("not a Zarr v2 store: the root has no .zarray or .zgroup"));
        }
        // classified from the root down: a candidate inside an array is not a node
        let mut order: Vec<&str> = candidates.keys().copied().collect();
        order.sort_by_key(|p| (if p.is_empty() { 0 } else { p.matches('/').count() + 1 }, *p));
        let mut nodes: BTreeMap<String, bool> = BTreeMap::new();
        let mut arrays: HashSet<&str> = HashSet::new();
        for p in order {
            if ancestors(p).iter().any(|a| arrays.contains(a)) {
                continue;
            }
            let array = candidates[p];
            nodes.insert(p.to_string(), array);
            if array {
                arrays.insert(p);
            }
        }
        let mut implicit = BTreeSet::new();
        for p in nodes.keys() {
            for a in ancestors(p) {
                if !nodes.contains_key(a) {
                    implicit.insert(a.to_string());
                }
            }
        }
        // the source metadata (the IR's mirror, the other objects) is the group refkv_source
        for p in nodes.keys().chain(implicit.iter()) {
            if p == SOURCE_GROUP || p.starts_with("refkv_source/") {
                return Err(Error::rejected(format!("the node {p} is where the store's source metadata goes ({SOURCE_GROUP}/)")));
            }
        }
        // an array's document that is not read (empty or too large) is described as such; a
        // group's, or the root's, rejects the store
        let mut docs = Vec::new();
        for (p, &array) in &nodes {
            let own = index[&join(p, if array { ".zarray" } else { ".zgroup" })];
            for k in std::iter::once(own).chain(index.get(&join(p, ".zattrs")).copied()) {
                let (key, n) = &keys[k];
                let problem = if *n == 0 {
                    format!("{key}: invalid JSON: an empty document")
                } else if *n > json::MAX_DOCUMENT {
                    format!("{key}: JSON document of {n} bytes exceeds {}", json::MAX_DOCUMENT)
                } else {
                    docs.push(k);
                    continue;
                };
                if !array || p.is_empty() {
                    return Err(Error::Rejected(problem));
                }
            }
        }
        Ok(Zarr2 { ir, objects, keys: keys.to_vec(), index, nodes, implicit, docs, asked: false, got: HashMap::new(),
                   testing: 0, refined: None, tested: HashMap::new(), ignored: Vec::new() })
    }

    /// Whether the store is the refinement `r`'s (`Refine::claims`), or the document to read
    /// first. A document the test reads and cannot parse rejects the store.
    fn claims(&mut self, r: &dyn Refine) -> Res<refine::Claim> {
        let (keys, index, got, tested) = (&self.keys, &self.index, &self.got, &mut self.tested);
        r.claims(&|key| index.contains_key(key), &mut |key| {
            let k = index[key];
            if let Some(r) = tested.get(&k) {
                return Some(r.clone());
            }
            let n = keys[k].1;
            let r = if n == 0 {
                Err(Error::rejected(format!("{key}: invalid JSON: an empty document")))
            } else if n > json::MAX_DOCUMENT {
                Err(Error::rejected(format!("{key}: JSON document of {n} bytes exceeds {}", json::MAX_DOCUMENT)))
            } else {
                json::parse(got.get(&k)?).map(|d| d.value).map_err(|e| e.context(|m| format!("{key}: {m}")))
            };
            tested.insert(k, r.clone());
            Some(r)
        })
    }

    /// The description of the document `key`, if the listing has it (formats/zarr2/spec.md
    /// §7.3 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#73-the-description>):
    /// its key and its JSON as parsed, or why it does not parse, or why it was not read; and,
    /// for one read, the extents of its top-level members, which the IR holds (none for one that
    /// is not a JSON object, a whole gap).
    fn document(&self, key: &str) -> Option<(Document, Option<(usize, Members)>)> {
        let &k = self.index.get(key)?;
        let document = |read| Document { key: key.to_string(), read };
        let Some(b) = self.got.get(&k) else {
            let n = self.keys[k].1;
            let why = if n == 0 { format!("{key}: invalid JSON: an empty document") } else { format!("{key}: JSON document of {n} bytes exceeds {}", json::MAX_DOCUMENT) };
            return Some((document(Read::Unread(why)), None));
        };
        Some(match json::parse(b) {
            Ok(d) => (document(Read::Json(d.value.text())), Some((k, d.members))),
            Err(e) => (document(Read::Error(format!("{key}: {e}"))), Some((k, Vec::new()))),
        })
    }
}

impl StoreParser for Zarr2 {
    fn step(&mut self) -> Res<StoreStep> {
        if !self.asked {
            self.asked = true;
            // every node's documents, which the listing names, in one batch
            return Ok(StoreStep::Read(self.docs.iter().map(|&k| (k, 0, self.keys[k].1)).collect()));
        }
        // then whether a refinement claims the store, each in turn: the documents its test
        // names that the batch did not read (one inside an array, say), one batch each
        while self.refined.is_none() {
            let Some(&(_, r)) = REFINEMENTS.get(self.testing) else {
                self.refined = Some(None);
                break;
            };
            match self.claims(r)? {
                refine::Claim::Yes => self.refined = Some(Some(self.testing)),
                refine::Claim::No => self.testing += 1,
                refine::Claim::Need(key) => {
                    let k = self.index[&key];
                    return Ok(StoreStep::Read(vec![(k, 0, self.keys[k].1)]));
                }
            }
        }
        Ok(StoreStep::Done)
    }

    fn chosen(&self) -> Option<&'static str> {
        self.refined.flatten().map(|i| REFINEMENTS[i].0)
    }

    fn feed(&mut self, object: usize, _offset: u64, data: &[u8]) {
        self.got.insert(object, data.to_vec());
    }

    fn ignored(&mut self, keys: &[String]) {
        self.ignored = keys.to_vec();
    }

    /// The IR and the store's description (formats/zarr2/spec.md
    /// §7.3 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#73-the-description>):
    /// each node's documents as parsed, with none of the output's decisions, which the projection
    /// makes (`project/zarr2_nodes.rs`).
    fn finish(self: Box<Self>) -> crate::error::Res<(Ir, Box<dyn crate::parsed::AnyDescription>)> {
        let refined = self.refined.ok_or_else(|| Error::internal("the parser is not done"))?;
        let mut nodes = Vec::new();
        // each document read (a listing index) and its top-level members' extents, which the IR
        // holds, in the order of the nodes, each node's own document first
        let mut parsed: Vec<(usize, Members)> = Vec::new();
        for (path, &is_array) in &self.nodes {
            let key = join(path, if is_array { ".zarray" } else { ".zgroup" });
            let mut node = Node { path: path.clone(), kind: if is_array { Kind::Array } else { Kind::Group }, document: None, attributes: None };
            for (attributes, k) in [(false, key), (true, join(path, ".zattrs"))] {
                if let Some((d, held)) = self.document(&k) {
                    *if attributes { &mut node.attributes } else { &mut node.document } = Some(d);
                    parsed.extend(held);
                }
            }
            nodes.push(node);
        }
        for p in &self.implicit {
            nodes.push(Node { path: p.clone(), kind: Kind::Implicit, document: None, attributes: None });
        }
        // the stored arrays: every array node whose `.zarray` reads with a shape, presented or
        // not (spec/stored-array.md §7 <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>)
        let layouts: Vec<(String, usize, crate::zarr_stored::Layout)> = self.nodes.iter().filter(|(_, a)| **a).filter_map(|(path, _)| {
            let key = join(path, ".zarray");
            let k = *self.index.get(&key)?;
            let d = json::parse(self.got.get(&k)?).ok()?;
            Some((path.clone(), k, crate::zarr_stored::zarr2(&d.value)?))
        }).collect();
        let Zarr2 { mut ir, objects, keys, ignored, .. } = *self;
        // each document read is a held object: a value per top-level member, the rest gaps (a
        // document of no member is a gap, one of more than MAX_MEMBERS one value, `json`)
        for (k, members) in &parsed {
            json::hold(&mut ir, objects[*k], keys[*k].1, members)?;
        }
        crate::ir::check::finish(&mut ir)?;
        describe(&mut ir, &objects, &keys, &layouts)?;
        let documents = parsed.iter().map(|(k, _)| keys[*k].0.clone()).collect();
        // the profile the description names, which its projection reads: the refinement's, by name
        let profile = match refined {
            None => Profile::Zarr2,
            Some(i) => Profile::from_name(REFINEMENTS[i].0).ok_or_else(|| Error::internal(format!("the description names no profile {}", REFINEMENTS[i].0)))?,
        };
        Ok((ir, Box::new(Description { profile, nodes, documents, ignored })))
    }
}

/// Adds the stored arrays of a store whose arrays are `layouts` (each its path, its document's
/// listing index and what the document says), from its finished IR (spec/stored-array.md §6
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir>): each keyed by
/// its document's object, its one declaration, and its units the objects of its chunk keys that
/// are not empty, each the whole object, by its key.
fn describe(ir: &mut Ir, objects: &[u32], keys: &[(String, u64)], layouts: &[(String, usize, crate::zarr_stored::Layout)]) -> Res<()> {
    let at: HashMap<&str, usize> = layouts.iter().enumerate().map(|(i, (p, _, _))| (p.as_str(), i)).collect();
    let mut units: Vec<Vec<(Vec<u64>, crate::array::Row)>> = vec![Vec::new(); layouts.len()];
    for (key, n) in keys {
        if *n == 0 {
            continue;
        }
        // the array that is the key's nearest proper ancestor (no array is inside another)
        let mut owner = at.get("").map(|&i| (key.as_str(), i));
        for (cut, _) in key.match_indices('/') {
            if let Some(&i) = at.get(&key[..cut]) {
                owner = Some((&key[cut + 1..], i));
            }
        }
        let Some((rest, i)) = owner else { continue };
        if let Some(c) = layouts[i].2.storage.as_ref().and_then(|s| s.keys.coords(rest)) {
            units[i].push((c, crate::array::Row { ranges: Some(vec![(Some(key.clone()), 0, *n)]), ..Default::default() }));
        }
    }
    let mut d = crate::zarr_stored::Described::default();
    for ((_, k, layout), units) in layouts.iter().zip(&units) {
        let e = objects[*k];
        layout.describe(e, vec![crate::array::Place::Element { element: e, member: None, range: None }], units, &mut d)?;
    }
    ir.describe(d.arrays, d.chains, d.map)
}

/// The parser of the profile's store run (`StoreFormat`; crate::run::store).
pub fn store_parser(ir: crate::ir::Ir, objects: Vec<u32>, keys: &[(String, u64)], _chunking: &crate::out::Chunking) -> crate::ir::Res<Box<dyn crate::run::store::StoreParser>> {
    Ok(Box::new(Zarr2::new(ir, objects, keys)?))
}

/// The profile's store run: the format (`crate::formats::Store`) and refkv's convention of it
/// (`crate::layouts::Convention`).
pub struct Store;

impl crate::formats::Store for Store {
    type Description = Description;
    fn parser(&self, ir: crate::ir::Ir, objects: Vec<u32>, keys: &[(String, u64)], chunking: &crate::out::Chunking)
              -> crate::ir::Res<Box<dyn crate::run::store::StoreParser>> {
        store_parser(ir, objects, keys, chunking)
    }
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = Description;
    type Plan = crate::project::zarr2_nodes::Plan;
    fn plan(&self, ir: &crate::ir::Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        crate::project::zarr2_nodes::hierarchy(ir, description)
    }
    fn write(&self, ir: &crate::ir::Ir, description: &Description, url: &str, _copied: &crate::project::Copied,
               chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        crate::project::zarr2::project(ir, &plan, url)
    }
}
