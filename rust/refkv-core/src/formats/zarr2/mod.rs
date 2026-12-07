//! The Zarr v2 store format on the IR (formats/zarr2/spec.md §2
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#2-nodes>–§4 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#4-source-metadata>,
//! the store IR of conventions
//! design/IR.md §4 <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>), sans-IO.
//!
//! From the listing it finds the nodes (the candidates, classified from the root down), then
//! reads every node's documents (its `.zarray` or `.zgroup`, and its `.zattrs` if listed) in
//! one batch, and describes them; refkv's plan (`project/zarr2_nodes.rs`) checks each by the source
//! model schema (`src/formats/zarr2/schema.json`, in path order) and derives what the projection
//! writes: each array's `zarr.json` (without its attributes), its separator and chunk grid, and
//! each node's source metadata `S`. Each document read is a held
//! object: a value per top-level member (its value's text, `ascii[n]`, named by its key as
//! [`crate::ir::source_names`] names texts), the rest gaps; a document of more than 4096
//! members is one value, `json`. Every other object (chunks among
//! them) stays referenced. A store this format refuses is rejected with the reason. An array it
//! cannot present, below a root group, is left out and recorded instead (§3.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#34-arrays-that-are-not-presented>).
//!
//! A store is Zarr v2's unless its run names a refinement (`refine.rs`: the profiles whose registry
//! `chosen_by` is `zarr2`, such as OME-Zarr, whose root declares OME-NGFF 0.4, spec/zarrify.md
//! §1.4 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>), which the
//! store chooser chooses by the refinement's test before any parser ([`Store::detect`]). After the
//! batch a run that names one runs its test, reading the documents it names and the batch did not
//! (one batch each), and rejects a store it does not claim; the store is then that profile's
//! ([`StoreParser::chosen`]), and the description's `profile` names it: refkv's plan asks that
//! profile's projection for its layer (through `crate::project::zarr2::layer`), which checks the
//! store and gives what the projection writes in place of the Zarr v2 convention's.

use crate::error::Error;

use crate::ir::{Ir, Res};
use crate::infra::json::{self, Jv};
use crate::parse::store::{StoreParser, StoreStep};
use crate::formats::refinements::ZARR2 as REFINEMENTS;
use description::{Description, Document, Kind, Node, Read};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};


pub mod description;
pub mod refine;

pub use refine::Refine;

pub static ZARR2_SCHEMA: &str = include_str!("schema.json");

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
    /// the refinement the run names (its index in `REFINEMENTS`), whose test runs after the batch
    naming: Option<usize>,
    /// the refinement whose test claimed the store (its index in `REFINEMENTS`): None for Zarr v2's
    refined: Option<usize>,
    /// the documents the refinements' tests read, parsed
    tested: HashMap<usize, Res<Jv>>,
    /// the recorded ignored keys (`StoreParser::ignored`)
    ignored: Vec<String>,
    /// the bounds of the caller's limits its documents are read within (`StoreParser::limits`)
    within: json::Within,
}

/// Why a document `key` of `n` bytes is not read, if it is not: it is empty, or longer than the
/// bounds `within` (spec/zarrify.md §1.6
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>).
fn unread(within: &json::Within, key: &str, n: u64) -> Option<Error> {
    if n == 0 {
        Some(Error::rejected(format!("{key}: invalid JSON: an empty document")))
    } else if n > within.bytes {
        Some(within.too_long(format!("{key}: JSON document of {n} bytes exceeds {}", within.bytes)))
    } else {
        None
    }
}

/// Whether the document of the node at `path` (an array's, or a group's) is one the store leaves
/// out where it cannot be read: an array's below the root, whose node is then left out
/// (formats/zarr2/spec.md §3.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#34-arrays-that-are-not-presented>);
/// a group's, or the root's, refuses the store.
fn omissible(path: &str, array: bool) -> bool {
    array && !path.is_empty()
}

/// Why a document `key` of `n` bytes is not read, if it is not, by whether the store leaves it out
/// where it cannot be read (`omissible`): such a one by the defaults, in the words they have,
/// whatever the caller's limits (`json::parse_omissible`), then by the caller's lower ones; any
/// other by the caller's `within`.
fn unread_by(within: &json::Within, key: &str, n: u64, omissible: bool) -> Option<Error> {
    if omissible {
        unread(&json::Within::PLAIN, key, n).or_else(|| unread(within, key, n))
    } else {
        unread(within, key, n)
    }
}

impl Zarr2 {
    /// The nodes of the listing (formats/zarr2/spec.md
    /// §2 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#2-nodes>), and the
    /// documents to read; a store with no root node, a candidate with both `.zarray` and
    /// `.zgroup`, or a group's or the root's document that cannot be read as JSON for its size (an
    /// array's is described as unread) is rejected, one longer than the caller's `json_bytes` (the
    /// limits `ir` has, which a run sets before it makes the parser) refused naming it. A node
    /// where refkv's convention puts the source metadata is refkv's plan's to reject
    /// (`project/zarr2_nodes.rs`).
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
        // an array's document below the root that is not read (empty or too large) is described
        // as such; a group's, or the root's, rejects the store, as does one past a caller's limit
        let within = json::Within::of(ir.limits());
        let mut docs = Vec::new();
        for (p, &array) in &nodes {
            let own = index[&join(p, if array { ".zarray" } else { ".zgroup" })];
            for k in std::iter::once(own).chain(index.get(&join(p, ".zattrs")).copied()) {
                let (key, n) = &keys[k];
                let Some(problem) = unread_by(&within, key, *n, omissible(p, array)) else {
                    docs.push(k);
                    continue;
                };
                if !omissible(p, array) || problem.limit().is_some() {
                    return Err(problem);
                }
            }
        }
        Ok(Zarr2 { ir, objects, keys: keys.to_vec(), index, nodes, implicit, docs, asked: false, got: HashMap::new(),
                   naming: None, refined: None, tested: HashMap::new(), ignored: Vec::new(), within })
    }

    /// Whether the store is the refinement `r`'s (`Refine::claims`), or the document to read
    /// first. A document the test reads and cannot parse rejects the store.
    fn claims(&mut self, r: &dyn Refine) -> Res<refine::Claim> {
        let (keys, index, got, tested, within) = (&self.keys, &self.index, &self.got, &mut self.tested, &self.within);
        r.claims(&|key| index.contains_key(key), &mut |key| {
            let k = index[key];
            if let Some(r) = tested.get(&k) {
                return Some(r.clone());
            }
            let r = match unread(within, key, keys[k].1) {
                Some(e) => Err(e),
                None => json::parse(got.get(&k)?, within).map(|d| d.value).map_err(|e| json::keyed(e, key)),
            };
            tested.insert(k, r.clone());
            Some(r)
        })
    }

    /// A document read, by whether the store leaves it out where it cannot be read
    /// (`omissible`): such a one within the defaults, then the caller's lower limits
    /// (`json::parse_omissible`); any other within the caller's limits.
    fn parse(&self, b: &[u8], omissible: bool) -> crate::error::Res<json::Doc> {
        if omissible { json::parse_omissible(b, &self.within) } else { json::parse(b, &self.within) }
    }

    /// The description of the document `key`, if the listing has it (formats/zarr2/spec.md
    /// §7.3 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#73-the-description>):
    /// its key and its JSON as parsed, or why it does not parse, or why it was not read; and, for
    /// one read, the extents of its top-level members, which the IR holds (none for one that is not
    /// a JSON object, a whole gap). A document past a caller's limit refuses the store, naming it.
    fn document(&self, key: &str, omissible: bool) -> crate::error::Res<Option<(Document, Option<(usize, Members)>)>> {
        let Some(&k) = self.index.get(key) else { return Ok(None) };
        let document = |read| Document { key: key.to_string(), read };
        let Some(b) = self.got.get(&k) else {
            let e = unread_by(&self.within, key, self.keys[k].1, omissible).unwrap_or_else(|| Error::internal(format!("{key} was not read")));
            if e.limit().is_some() {
                return Err(e);
            }
            return Ok(Some((document(Read::Unread(e.to_string())), None)));
        };
        Ok(Some(match self.parse(b, omissible) {
            Ok(d) => (document(Read::Json(d.value.text())), Some((k, d.members))),
            Err(e) if e.limit().is_some() => return Err(json::keyed(e, key)),
            Err(e) => (document(Read::Error(format!("{key}: {e}"))), Some((k, Vec::new()))),
        }))
    }
}

impl StoreParser for Zarr2 {
    /// The caller's limits, which the documents it reads are read within; its IR is the run's,
    /// which the run limits, and it runs no file parser.
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.within = json::Within::of(limits);
        Ok(())
    }
    fn step(&mut self) -> Res<StoreStep> {
        if !self.asked {
            self.asked = true;
            // every node's documents, which the listing names, in one batch
            return Ok(StoreStep::Read(self.docs.iter().map(|&k| (k, 0, self.keys[k].1)).collect()));
        }
        // then, in a run that names a refinement, whether its test claims the store: the documents
        // it names that the batch did not read (one inside an array, say), one batch each
        if let Some(i) = self.naming.filter(|_| self.refined.is_none()) {
            match self.claims(REFINEMENTS[i].1)? {
                refine::Claim::Yes => self.refined = Some(i),
                refine::Claim::No => return Err(REFINEMENTS[i].1.unclaimed()),
                refine::Claim::Need(key) => {
                    let k = self.index[&key];
                    return Ok(StoreStep::Read(vec![(k, 0, self.keys[k].1)]));
                }
            }
        }
        Ok(StoreStep::Done)
    }

    fn chosen(&self) -> Option<&'static str> {
        self.refined.map(|i| REFINEMENTS[i].0)
    }

    /// A run that names the refinement `profile` (formats/zarr2/spec.md §7
    /// <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#7-zarr-v2-profile>,
    /// spec/zarrify.md §1.7
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>):
    /// after the batch its test runs, and a store it does not claim is rejected.
    fn refinement(&mut self, profile: &str) -> Res<&'static str> {
        let i = REFINEMENTS.iter().position(|(name, _)| *name == profile)
            .ok_or_else(|| Error::internal(format!("{profile} is no refinement of zarr2")))?;
        self.naming = Some(i);
        Ok(REFINEMENTS[i].0)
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
        if !self.asked || self.naming.is_some_and(|_| self.refined.is_none()) {
            return Err(Error::internal("the parser is not done"));
        }
        let refined = self.refined;
        let mut nodes = Vec::new();
        // each document read (a listing index) and its top-level members' extents, which the IR
        // holds, in the order of the nodes, each node's own document first
        let mut parsed: Vec<(usize, Members)> = Vec::new();
        for (path, &is_array) in &self.nodes {
            let key = join(path, if is_array { ".zarray" } else { ".zgroup" });
            let mut node = Node { path: path.clone(), kind: if is_array { Kind::Array } else { Kind::Group }, document: None, attributes: None };
            for (attributes, k) in [(false, key), (true, join(path, ".zattrs"))] {
                if let Some((d, held)) = self.document(&k, omissible(path, is_array))? {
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
        let layouts: Vec<(String, usize, crate::formats::zarr_stored::Layout)> = self.nodes.iter().filter(|(_, a)| **a).filter_map(|(path, _)| {
            let key = join(path, ".zarray");
            let k = *self.index.get(&key)?;
            let d = self.parse(self.got.get(&k)?, omissible(path, true)).ok()?;
            Some((path.clone(), k, crate::formats::zarr_stored::zarr2(&d.value)?))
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
        // the profile the description names, whose layer refkv's plan asks for
        // (`crate::project::zarr2::layer::of`)
        let profile = refined.map_or("zarr2", |i| REFINEMENTS[i].0);
        Ok((ir, Box::new(Description { profile, nodes, documents, ignored })))
    }
}

/// Adds the stored arrays of a store whose arrays are `layouts` (each its path, its document's
/// listing index and what the document says), from its finished IR (spec/stored-array.md §6
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir>): each keyed by
/// its document's object, its one declaration, and its units the objects of its chunk keys that
/// are not empty, each the whole object, by its key.
fn describe(ir: &mut Ir, objects: &[u32], keys: &[(String, u64)], layouts: &[(String, usize, crate::formats::zarr_stored::Layout)]) -> Res<()> {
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
    let mut d = crate::array::Stored::default();
    for ((_, k, layout), units) in layouts.iter().zip(&units) {
        let e = objects[*k];
        layout.describe(e, vec![crate::array::Place::whole(e)], units, &mut d)?;
    }
    ir.describe(d)
}

/// The parser of the profile's store run (`StoreFormat`; crate::formats).
pub fn store_parser(ir: crate::ir::Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> crate::ir::Res<Box<dyn crate::parse::store::StoreParser>> {
    Ok(Box::new(Zarr2::new(ir, objects, keys)?))
}

/// The profile's store run: the format (`crate::formats::Store`).
pub struct Store;

impl crate::formats::Store for Store {
    type Description = Description;
    fn parser(&self, ir: crate::ir::Ir, objects: Vec<u32>, keys: &[(String, u64)])
              -> crate::ir::Res<Box<dyn crate::parse::store::StoreParser>> {
        store_parser(ir, objects, keys)
    }

    /// The refinements' tests, each in turn (`refine.rs`): the first to claim the store chooses its
    /// profile, and a store none claims is Zarr v2's. A document a test cannot read makes that test
    /// claim nothing, and the store's run rejects the document as Zarr v2's rejects it.
    fn detect(&self, listed: &dyn Fn(&str) -> bool, doc: &mut dyn FnMut(&str) -> Option<Res<Jv>>) -> crate::formats::Detected {
        for &(name, r) in REFINEMENTS {
            match r.claims(listed, doc) {
                Ok(refine::Claim::Yes) => return crate::formats::Detected::Refinement(name),
                Ok(refine::Claim::No) | Err(_) => {}
                Ok(refine::Claim::Need(key)) => return crate::formats::Detected::Need(key),
            }
        }
        crate::formats::Detected::Own
    }
}
