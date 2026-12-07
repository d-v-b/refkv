//! The Zarr v3 store format on the IR (formats/zarr3/spec.md §2
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#2-nodes>–§4
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#4-source-metadata>, the
//! profile's §7 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#7-zarr-v3-profile>),
//! sans-IO, in both forms:
//!
//! - **the store form** ([`Zarr3Store`], a [`StoreParser`]): a store IR whose objects are the
//!   listing's. Each node's `zarr.json` read is a held object, a value per top-level member as
//!   Zarr v2's documents are; every other object stays referenced.
//! - **the zip form** ([`Zarr3Zip`], a [`crate::Parser`]): a file IR of a zip file whose entries
//!   are the store's objects (formats/zarr3/spec.md §7.4
//!   <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#74-the-zip-form>): its end
//!   records, central directory and the local header and data of each object that is not empty.
//!
//! Both find the candidates (the directories with a `zarr.json`), read every candidate's
//! `zarr.json` in one batch, and classify them from the root down ([`nodes::walk`]): a node's
//! document is checked by the source model schema (`src/formats/zarr3/schema.json`), a node below an array
//! or a node left out is not a node, and a node that fails below the root is left out and
//! recorded. What the projection writes of a node is its own `zarr.json`, its attributes in place
//! but those the convention moves into the source metadata `S`, and `consolidated_metadata`
//! dropped. Its codecs, data type, fill value and chunk grid pass through unchanged; the
//! projection needs only each array's chunk keys.

use crate::error::Error;

use crate::ir::{Ir, Res, NO_INDEX};
use crate::infra::json::{self, Jv};
use crate::parse::step::Step;
use crate::rules::{self, Bound};
use crate::parse::store::{StoreParser, StoreStep};
use crate::array::Row;
use crate::formats::zarr_stored::Layout;
use crate::infra::zip::{self, DEFLATE_FORM};
use description::{Candidate, Counts, Description, Form, Read};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub mod description;
pub mod nodes;

pub const PROFILE: &str = "zarr3";
/// The rejection of a store, listed or zipped, whose root has no node.
const NOT_ZARR: &str = "not a Zarr v3 store: the root has no zarr.json";

fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") }
}

/// The proper ancestors of `path` (the root `""` first), nearest last.
pub(crate) fn ancestors(path: &str) -> Vec<&str> {
    if path.is_empty() {
        return Vec::new();
    }
    let mut v = vec![""];
    v.extend(path.match_indices('/').map(|(at, _)| &path[..at]));
    v
}

fn depth(path: &str) -> usize {
    if path.is_empty() { 0 } else { path.matches('/').count() + 1 }
}

/// The key of a node's document.
pub fn doc_key(path: &str) -> String {
    join(path, "zarr.json")
}

/// The candidates of a store's keys (formats/zarr3/spec.md
/// §2 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#2-nodes>): the directories
/// with an object `zarr.json`, the root among them, or the store is rejected.
fn candidates<'a>(keys: impl Iterator<Item = &'a str>) -> Res<Vec<String>> {
    let mut c = BTreeSet::new();
    for k in keys {
        match k.rsplit_once('/') {
            Some((head, "zarr.json")) => {
                c.insert(head.to_string());
            }
            None if k == "zarr.json" => {
                c.insert(String::new());
            }
            _ => {}
        }
    }
    if !c.contains("") {
        return Err(Error::rejected(NOT_ZARR));
    }
    let mut v: Vec<String> = c.into_iter().collect();
    v.sort_by(|a, b| (depth(a), a.as_str()).cmp(&(depth(b), b.as_str())));
    Ok(v)
}

/// Why a candidate's `zarr.json` of `n` bytes is not read, if it is not: it is empty, or longer
/// than the bounds `within` (spec/zarrify.md §1.6
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>), a budget's
/// refusal naming `json_bytes` where they are the caller's.
fn unread(within: &json::Within, key: &str, n: u64) -> Option<Error> {
    if n == 0 {
        Some(Error::rejected(format!("{key}: invalid JSON: an empty document")))
    } else if n > within.bytes {
        Some(within.too_long(format!("{key}: JSON document of {n} bytes exceeds {}", within.bytes)))
    } else {
        None
    }
}

/// Why the document of the candidate `p`, of `n` bytes by `size`, is not read, if it is not: the
/// root's by the caller's `within`, past which the store is refused; any other's, which is left
/// out where it cannot be read, by the defaults, in the words they have, whatever the caller's
/// limits (`json::parse_omissible`), then by the caller's lower ones.
fn unread_of(p: &str, within: &json::Within, size: impl Fn(&json::Within) -> Option<Error>) -> Option<Error> {
    if p.is_empty() { size(within) } else { size(&json::Within::PLAIN).or_else(|| size(within)) }
}

/// The document `b` of the candidate `p`, read: the root's within the caller's `within`, past
/// which the store is refused; any other's as a document the store leaves out where it cannot be
/// read (`json::parse_omissible`).
pub(crate) fn parse_doc(p: &str, b: &[u8], within: &json::Within) -> crate::error::Res<json::Doc> {
    if p.is_empty() { json::parse(b, within) } else { json::parse_omissible(b, within) }
}

/// Each candidate's document as the description gives it (formats/zarr3/spec.md
/// §7.6 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#76-the-description>): its
/// JSON as parsed `within` the caller's limits (`parse_doc`), or why it does not parse, or why it
/// was not read. A document past a caller's limit refuses the store, naming it.
fn candidates_described(cands: &[String], docs: &HashMap<String, crate::error::Res<Vec<u8>>>, within: &json::Within) -> Res<Vec<Candidate>> {
    cands.iter().map(|p| {
        let read = match docs.get(p) {
            Some(Ok(b)) => match parse_doc(p, b, within) {
                Ok(d) => Read::Json(d.value.text()),
                Err(e) if e.limit().is_some() => return Err(json::keyed(e, &doc_key(p))),
                Err(e) => Read::Error(format!("{}: {e}", doc_key(p))),
            },
            Some(Err(why)) if why.limit().is_some() => return Err(why.clone()),
            Some(Err(why)) => Read::Unread(why.to_string()),
            None => return Err(Error::internal(format!("{} was not read", doc_key(p)))),
        };
        Ok(Candidate { path: p.clone(), read })
    }).collect()
}

/// The documents the IR holds, by node, with their top-level members' extents: those of the
/// candidates the walk of the store's nodes reaches ([`nodes::walk`]); none where it rejects the
/// store, which the projection then rejects.
fn held(cands: &[String], docs: &HashMap<String, crate::error::Res<Vec<u8>>>, rules: &Bound) -> BTreeMap<String, Vec<(String, u64, u64)>> {
    nodes::walk(cands, docs, rules, &json::Within::of(rules.limits()), |_, _, _| {}).map(|w| w.held).unwrap_or_default()
}

/// The arrays a store's documents declare (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): each candidate
/// that is not below an array, whose document reads as a JSON object with `node_type` `array` and
/// a shape, whether or not the profile presents it; by path, with what its document says.
fn layouts(cands: &[String], docs: &HashMap<String, crate::error::Res<Vec<u8>>>, within: &json::Within) -> BTreeMap<String, Layout> {
    let mut out = BTreeMap::new();
    for p in cands {
        if ancestors(p).iter().any(|a| out.contains_key(*a)) {
            continue;
        }
        let Some(Ok(b)) = docs.get(p) else { continue };
        let Ok(d) = parse_doc(p, b, within) else { continue };
        if d.value.get("node_type").and_then(Jv::as_str) != Some("array") {
            continue;
        }
        if let Some(l) = crate::formats::zarr_stored::zarr3(&d.value) {
            out.insert(p.clone(), l);
        }
    }
    out
}

/// The array of `layouts` a key is below (the nearest), and the chunk indexes the key names, if
/// it is one of its chunk keys.
fn unit_of<'a>(layouts: &'a BTreeMap<String, Layout>, key: &str) -> Option<(&'a str, Vec<u64>)> {
    let mut owner = layouts.get_key_value("").map(|(p, l)| (key, p, l));
    for (at, _) in key.match_indices('/') {
        if let Some((p, l)) = layouts.get_key_value(&key[..at]) {
            owner = Some((&key[at + 1..], p, l));
        }
    }
    let (rest, p, l) = owner?;
    Some((p.as_str(), l.storage.as_ref()?.keys.coords(rest)?))
}

/// A shard whose index the parser reads: its array's path, its key, its chunk indexes, its size,
/// and where its index lies in it (offset, length).
struct ShardAt {
    path: String,
    key: String,
    coords: Vec<u64>,
    size: u64,
    at: u64,
    len: u64,
}

/// The shards whose indexes the parser reads, and the arrays whose units stay their shards
/// (formats/zarr3/stored-arrays.md): of each array of `layouts` whose units may be its inner
/// chunks, each of its shards among `objects` (key, size, and whether the object's bytes are as
/// the store holds them: not compressed in a zip file) that is not empty. An array with a shard
/// shorter than its index, or not as the store holds it, stays of its shards, and so does one
/// whose indexes would take the store past [`MAX_SHARD_INDEXES`](crate::formats::zarr_stored::MAX_SHARD_INDEXES) bytes of them, the arrays
/// counted in path order.
fn shard_reads<'a>(layouts: &BTreeMap<String, Layout>, objects: impl Iterator<Item = (&'a str, u64, bool)>) -> (Vec<ShardAt>, HashSet<String>) {
    let mut by: BTreeMap<&str, Vec<ShardAt>> = BTreeMap::new();
    let mut shards = HashSet::new();
    for (key, size, held) in objects {
        if size == 0 {
            continue;
        }
        let Some((p, coords)) = unit_of(layouts, key) else { continue };
        let Some(inner) = layouts.get(p).and_then(|l| l.inner.as_ref()) else { continue };
        match inner.shard.index_at(size).filter(|_| held) {
            Some(at) => by.entry(p).or_default().push(ShardAt { path: p.to_string(), key: key.to_string(), coords, size, at, len: inner.shard.index_len() }),
            None => {
                shards.insert(p.to_string());
            }
        }
    }
    let (mut total, mut reads) = (0u64, Vec::new());
    for (p, list) in by {
        if shards.contains(p) {
            continue;
        }
        let n = list.iter().fold(0u64, |a, r| a.saturating_add(r.len));
        if total.saturating_add(n) > crate::formats::zarr_stored::MAX_SHARD_INDEXES {
            shards.insert(p.to_string());
            continue;
        }
        total += n;
        reads.extend(list);
    }
    (reads, shards)
}

/// Makes each array of `layouts` whose units may be its inner chunks one of them, but those of
/// `shards` and an array a shard's index of which does not read, and gives `units` (path,
/// indexes, row) its inner chunks in place of its shards: from each shard's index of `reads`,
/// `index` gives its bytes, and `row` makes an inner chunk's row of its shard, offset and length.
fn inner_units<'b>(layouts: &mut BTreeMap<String, Layout>, mut shards: HashSet<String>, reads: &[ShardAt],
                   index: impl Fn(&ShardAt) -> Option<&'b [u8]>, row: impl Fn(&ShardAt, u64, u64) -> Row,
                   units: &mut Vec<(String, Vec<u64>, Row)>) {
    let mut chunks: HashMap<&str, Vec<(Vec<u64>, Row)>> = HashMap::new();
    for r in reads {
        if shards.contains(&r.path) {
            continue;
        }
        let read = layouts.get(&r.path).and_then(|l| l.inner.as_ref()).and_then(|i| i.shard.units(&r.coords, index(r)?, r.size));
        match read {
            Some(us) => chunks.entry(&r.path).or_default().extend(us.into_iter().map(|(c, o, n)| (c, row(r, o, n)))),
            None => {
                shards.insert(r.path.clone());
            }
        }
    }
    let inner: HashSet<String> = layouts.iter().filter(|(p, l)| l.inner.is_some() && !shards.contains(*p)).map(|(p, _)| p.clone()).collect();
    units.retain(|(p, _, _)| !inner.contains(p));
    for p in &inner {
        units.extend(chunks.remove(p.as_str()).into_iter().flatten().map(|(c, r)| (p.clone(), c, r)));
        if let Some(l) = layouts.get_mut(p) {
            l.of_inner_chunks();
        }
    }
}

/// Adds the stored arrays `layouts` to a finished IR: each keyed by `element[path]`, its
/// document's element `document[path]` its one declaration, and its units `units` (path,
/// indexes, where its bytes are).
fn describe(ir: &mut Ir, layouts: &BTreeMap<String, Layout>, element: &HashMap<String, u32>, document: &HashMap<String, u32>, units: Vec<(String, Vec<u64>, Row)>) -> Res<()> {
    let mut by: HashMap<String, Vec<(Vec<u64>, Row)>> = HashMap::new();
    for (p, c, e) in units {
        by.entry(p).or_default().push((c, e));
    }
    let mut d = crate::array::Stored::default();
    for (p, l) in layouts {
        let (Some(&e), Some(&doc)) = (element.get(p), document.get(p)) else {
            return Err(Error::internal(format!("the array {p:?} has no document in the IR")));
        };
        let place = crate::array::Place::whole(doc);
        l.describe(e, vec![place], by.get(p).map_or(&[][..], Vec::as_slice), &mut d)?;
    }
    ir.describe(d)
}

// ---- the store form

/// A listed Zarr v3 store (formats/zarr3/spec.md
/// §7.2 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#72-reading>).
pub struct Zarr3Store {
    ir: Ir,
    /// the source model's rules, bound to the caller's limits (`StoreParser::limits`), which the
    /// documents are read within
    rules: Bound,
    objects: Vec<u32>,
    keys: Vec<(String, u64)>,
    cands: Vec<String>,
    /// the candidates' documents to read (listing indexes), and those not read, and why
    docs: Vec<(String, usize)>,
    unread: HashMap<String, Error>,
    asked: bool,
    got: HashMap<usize, Vec<u8>>,
    /// the recorded ignored keys (`StoreParser::ignored`)
    ignored: Vec<String>,
    /// whether the caller wants the stored arrays described in full (`StoreParser::describe_in_full`),
    /// which reads the shards' indexes
    described: bool,
    /// whether the shards' indexes were asked for, and those read, by object and offset
    indexed: bool,
    indexes: HashMap<(usize, u64), Vec<u8>>,
}

impl Zarr3Store {
    /// Each candidate's document read, or why it was not.
    fn documents(&self) -> Res<HashMap<String, crate::error::Res<Vec<u8>>>> {
        let mut docs: HashMap<String, crate::error::Res<Vec<u8>>> = self.unread.iter().map(|(p, w)| (p.clone(), Err(w.clone()))).collect();
        for (p, k) in &self.docs {
            let b = self.got.get(k).cloned().ok_or_else(|| Error::internal(format!("{} was not read", self.keys[*k].0)))?;
            docs.insert(p.clone(), Ok(b));
        }
        Ok(docs)
    }

    /// The parser of a store whose listing is `keys`, its candidates' documents read within the
    /// limits `ir` has (which a run sets before it makes the parser).
    pub fn new(ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> Res<Zarr3Store> {
        let cands = candidates(keys.iter().map(|(k, _)| k.as_str()))?;
        let rules = rules::bound(PROFILE, ir.limits());
        let within = json::Within::of(rules.limits());
        let index: HashMap<&str, usize> = keys.iter().enumerate().map(|(i, (k, _))| (k.as_str(), i)).collect();
        let (mut docs, mut unread_) = (Vec::new(), HashMap::new());
        for p in &cands {
            let key = doc_key(p);
            let k = *index.get(key.as_str()).ok_or_else(|| Error::internal("a candidate without its document"))?;
            match unread_of(p, &within, |w| unread(w, &key, keys[k].1)) {
                Some(why) if why.limit().is_some() => return Err(why),
                Some(why) => {
                    unread_.insert(p.clone(), why);
                }
                None => docs.push((p.clone(), k)),
            }
        }
        Ok(Zarr3Store { ir, rules, objects, keys: keys.to_vec(), cands, docs, unread: unread_, asked: false, got: HashMap::new(), ignored: Vec::new(), described: false, indexed: false, indexes: HashMap::new() })
    }
}

impl StoreParser for Zarr3Store {
    /// The caller's limits, which its rules and the documents it reads are bound to; its IR is
    /// the run's, which the run limits, and it runs no file parser.
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.rules = rules::bound(PROFILE, limits);
        Ok(())
    }
    fn step(&mut self) -> Res<StoreStep> {
        if !self.asked && !self.docs.is_empty() {
            self.asked = true;
            // every candidate's document, which the listing names, in one batch
            return Ok(StoreStep::Read(self.docs.iter().map(|&(_, k)| (k, 0, self.keys[k].1)).collect()));
        }
        if self.described && !self.indexed {
            self.indexed = true;
            // then the index of each shard of an array whose units may be its inner chunks, in one batch
            let layouts = layouts(&self.cands, &self.documents()?, &json::Within::of(self.rules.limits()));
            let (reads, _) = shard_reads(&layouts, self.keys.iter().map(|(k, n)| (k.as_str(), *n, true)));
            if !reads.is_empty() {
                let index: HashMap<&str, usize> = self.keys.iter().enumerate().map(|(i, (k, _))| (k.as_str(), i)).collect();
                return Ok(StoreStep::Read(reads.iter().filter_map(|r| Some((*index.get(r.key.as_str())?, r.at, r.len))).collect()));
            }
        }
        Ok(StoreStep::Done)
    }

    fn feed(&mut self, object: usize, offset: u64, data: &[u8]) {
        if self.indexed {
            self.indexes.insert((object, offset), data.to_vec());
        } else {
            self.got.insert(object, data.to_vec());
        }
    }

    fn ignored(&mut self, keys: &[String]) {
        self.ignored = keys.to_vec();
    }

    fn describe_in_full(&mut self) {
        self.described = true;
    }

    fn finish(self: Box<Self>) -> crate::error::Res<(Ir, Box<dyn crate::parsed::AnyDescription>)> {
        let docs = self.documents()?;
        let within = json::Within::of(self.rules.limits());
        let held = held(&self.cands, &docs, &self.rules);
        let documents: Vec<String> = held.keys().map(|p| doc_key(p)).collect();
        let candidates = candidates_described(&self.cands, &docs, &within)?;
        let mut layouts = layouts(&self.cands, &docs, &within);
        let Zarr3Store { mut ir, objects, keys, docs: read, ignored, indexes, described, .. } = *self;
        // the recorded ignored keys, when there are any
        let ignored = (!ignored.is_empty()).then_some(ignored);
        let description = Description {
            form: Form::Store, profile: PROFILE, candidates, documents, objects: None, compressed: None, ignored, counts: None,
        };
        let index: HashMap<&str, usize> = read.iter().map(|(p, k)| (p.as_str(), *k)).collect();
        // each node's document read is a held object: a value per top-level member, the rest
        // gaps (one that is not a JSON object, a gap)
        for (p, members) in &held {
            let k = *index.get(p.as_str()).ok_or_else(|| Error::internal("a document held that was not read"))?;
            json::hold(&mut ir, objects[k], keys[k].1, members)?;
        }
        crate::ir::check::finish(&mut ir)?;
        // the stored arrays: each keyed by its document's object, its units the objects of its
        // chunk keys that are not empty, each the whole object, by its key
        let element: HashMap<String, u32> = layouts.keys().filter_map(|p| Some((p.clone(), objects[*index.get(p.as_str())?]))).collect();
        let mut units = keys.iter().filter(|(_, n)| *n > 0).filter_map(|(key, n)| {
            let (p, c) = unit_of(&layouts, key)?;
            Some((p.to_string(), c, Row { ranges: Some(vec![(Some(key.clone()), 0, *n)]), ..Row::default() }))
        }).collect();
        // described in full, a sharded array's inner chunks, each a range of its shard, where every
        // shard's index reads
        if described {
            let (reads, shards) = shard_reads(&layouts, keys.iter().map(|(k, n)| (k.as_str(), *n, true)));
            let at: HashMap<&str, usize> = keys.iter().enumerate().map(|(i, (k, _))| (k.as_str(), i)).collect();
            let index = |r: &ShardAt| at.get(r.key.as_str()).and_then(|i| indexes.get(&(*i, r.at))).map(Vec::as_slice);
            let row = |r: &ShardAt, o: u64, n: u64| Row { ranges: Some(vec![(Some(r.key.clone()), o, n)]), ..Row::default() };
            inner_units(&mut layouts, shards, &reads, index, row, &mut units);
        }
        describe(&mut ir, &layouts, &element, &element, units)?;
        Ok((ir, Box::new(description)))
    }
}

/// The parser of the profile's store run (`StoreFormat`; crate::formats).
pub fn store_parser(ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> Res<Box<dyn StoreParser>> {
    Ok(Box::new(Zarr3Store::new(ir, objects, keys)?))
}

// ---- the zip form

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Phase {
    Tail,
    Locator,
    Record,
    Cd,
    Local,
    Docs,
    Indexes,
    Done,
}

/// A zipped Zarr v3 store (formats/zarr3/spec.md
/// §7.4 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#74-the-zip-form>).
pub struct Zarr3Zip {
    /// the caller's limits (`crate::Parser::limits`), on the IR it builds
    limits: crate::limits::Limits,
    size: u64,
    phase: Phase,
    begun: bool,
    end: zip::End,
    entries: Vec<zip::Entry>,
    raw: HashMap<&'static str, Vec<u8>>,
    asked: Vec<(u64, u64)>,
    /// the ranges of the batch asked last, which `feed` takes
    asking: HashSet<(u64, u64)>,
    got: HashMap<(u64, u64), Vec<u8>>,
    /// the store's objects: key -> entry (the last of its name), in key order
    objects: BTreeMap<String, usize>,
    ignored: Vec<String>,
    superseded: usize,
    cands: Vec<String>,
    docs: HashMap<String, crate::error::Res<Vec<u8>>>,
    /// the entries of the candidates' documents read, and whether each is deflated
    reading: Vec<(String, usize, bool)>,
    /// whether the caller wants the stored arrays described in full (`Parser::describe_in_full`), which
    /// reads the shards' indexes
    described: bool,
}

/// Whether a relative key is one spec/zarrify.md §1.4
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs> ignores.
fn ignored_key(k: &str) -> bool {
    k.is_empty() || k.ends_with('/') || k.split('/').any(|s| s.is_empty() || s == "." || s == "..")
}

impl Zarr3Zip {
    pub fn new(size: u64) -> Zarr3Zip {
        Zarr3Zip {
            size, limits: Default::default(), phase: Phase::Tail, begun: false, end: zip::End::default(), entries: Vec::new(), raw: HashMap::new(),
            asked: Vec::new(), asking: HashSet::new(), got: HashMap::new(), objects: BTreeMap::new(), ignored: Vec::new(), superseded: 0,
            cands: Vec::new(), docs: HashMap::new(), reading: Vec::new(), described: false,
        }
    }

    fn take(&mut self, at: u64, n: u64, what: &str) -> Res<Vec<u8>> {
        self.got.remove(&(at, n)).ok_or_else(|| Error::internal(format!("no {what}")))
    }

    fn ask_cd(&mut self) -> Res<()> {
        let end = zip::cd_end(&self.end);
        if self.end.cd_offset.checked_add(self.end.cd_size) != Some(end) {
            return Err(Error::rejected("a zip file's central directory does not end where its end records start"));
        }
        self.phase = Phase::Cd;
        if self.end.cd_size > 0 {
            self.asked.push((self.end.cd_offset, self.end.cd_size));
        }
        Ok(())
    }

    /// The store's objects from the central directory: each entry's name is a key, the last
    /// entry of a name its object; ignored keys recorded as a listing's are.
    fn names(&mut self) {
        for (i, e) in self.entries.iter().enumerate() {
            if ignored_key(&e.name) {
                // a directory entry of no bytes is a folder marker, which is not recorded
                if !(e.us == 0 && (e.name.is_empty() || e.name.ends_with('/'))) {
                    self.ignored.push(e.name.clone());
                }
                continue;
            }
            if self.objects.insert(e.name.clone(), i).is_some() {
                self.superseded += 1;
            }
        }
        self.ignored.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    }

    fn advance(&mut self) -> Res<()> {
        let n = self.size;
        let s = &rules::bound(PROFILE, &self.limits);
        match self.phase {
            Phase::Tail if !self.begun => {
                self.begun = true;
                if n == 0 {
                    return Err(Error::rejected("not a zip file: no end of central directory record"));
                }
                let t = n.min(zip::MAX_TAIL);
                self.asked.push((n - t, t));
            }
            Phase::Tail => {
                let t = n.min(zip::MAX_TAIL);
                let tail = self.take(n - t, t, "tail")?;
                self.end = zip::eocd(s, &tail, n)?;
                self.raw.insert("tail", tail);
                if let Some((loc, _)) = self.end.zip64 {
                    self.phase = Phase::Locator;
                    self.asked.push((loc, 20));
                } else {
                    self.ask_cd()?;
                }
            }
            Phase::Locator => {
                let loc = self.end.zip64.ok_or_else(|| Error::internal("no ZIP64 locator"))?.0;
                let b = self.take(loc, 20, "locator")?;
                let rec = zip::zip64_locator(&b, &self.end)?;
                self.raw.insert("locator", b);
                self.end.zip64 = Some((loc, rec));
                self.phase = Phase::Record;
                self.asked.push((rec, 56));
            }
            Phase::Record => {
                let rec = self.end.zip64.ok_or_else(|| Error::internal("no ZIP64 record"))?.1;
                let b = self.take(rec, 56, "ZIP64 record")?;
                zip::zip64_record(s, &b, &mut self.end, rec)?;
                self.raw.insert("record", b);
                self.ask_cd()?;
            }
            Phase::Cd => {
                let (o, len) = (self.end.cd_offset, self.end.cd_size);
                let cd = if len == 0 { Vec::new() } else { self.take(o, len, "central directory")? };
                self.entries = zip::central_directory(s, &cd, &self.end)?;
                self.raw.insert("cd", cd);
                self.names();
                self.cands = candidates(self.objects.keys().map(String::as_str))?;
                for &i in self.objects.values() {
                    let e = &self.entries[i];
                    if e.us == 0 {
                        continue;
                    }
                    if e.lho.checked_add(30).is_none_or(|x| x > o) {
                        return Err(Error::rejected("a zip entry's local header is beyond the entries"));
                    }
                    self.asked.push((e.lho, 30));
                }
                self.phase = Phase::Local;
                if self.asked.is_empty() {
                    self.docs_step()?;
                }
            }
            Phase::Local => {
                let mut read = Vec::new();
                let objects: Vec<(String, usize)> = self.objects.iter().map(|(k, &i)| (k.clone(), i)).collect();
                for (key, i) in objects {
                    if self.entries[i].us == 0 {
                        continue;
                    }
                    let lho = self.entries[i].lho;
                    let head = self.got.get(&(lho, 30)).ok_or_else(|| Error::internal("no local header"))?.clone();
                    zip::local_header(&head, &mut self.entries[i], self.end.cd_offset)?;
                    read.push(i);
                    let e = &self.entries[i];
                    if e.method == 0 {
                        let short: String = key.chars().take(200).collect();
                        s.check("zip_stored", &mut rules::env([("key", rules::text(&short)), ("same_size", rules::flag(e.cs == e.us))]))?;
                    }
                }
                self.got.clear();
                zip::disjoint(&self.entries, &read)?;
                self.docs_step()?;
            }
            Phase::Docs => {
                let reading = std::mem::take(&mut self.reading);
                for (p, i, deflated) in reading {
                    let (ds, cs, us) = (self.entries[i].ds, self.entries[i].cs, self.entries[i].us);
                    let r = if deflated {
                        let b = self.take(ds, cs, "document")?;
                        zip::inflate(&b, &self.entries[i]).map_err(|why| why.context(|m| format!("{}: {m}", doc_key(&p))))
                    } else {
                        Ok(self.take(ds, us, "document")?)
                    };
                    self.docs.insert(p, r);
                }
                self.indexes_step();
            }
            // the shards' indexes read, which `finish` takes from `got`
            Phase::Indexes => self.phase = Phase::Done,
            Phase::Done => {}
        }
        Ok(())
    }

    /// Asks for every candidate's document: a stored one's bytes, a deflated one's stream to
    /// inflate; one that is empty, too large or otherwise compressed is not read.
    fn docs_step(&mut self) -> Res<()> {
        let s = rules::bound(PROFILE, &self.limits);
        let within = json::Within::of(&self.limits);
        let mut total = 0u64;
        for p in self.cands.clone() {
            let key = doc_key(&p);
            let i = *self.objects.get(&key).ok_or_else(|| Error::internal("a candidate without its document"))?;
            let e = &self.entries[i];
            let size = |w: &json::Within| {
                let too_large = (e.method == 8 && e.cs > w.bytes)
                    .then(|| w.too_long(format!("{key}: JSON document of {} compressed bytes exceeds {}", e.cs, w.bytes)));
                unread(w, &key, e.us).or(too_large)
            };
            let why = unread_of(&p, &within, size).or_else(|| {
                (e.method != 0 && e.method != 8).then(|| Error::rejected(format!("{key}: the zip entry has the compression method {}", e.method)))
            });
            if let Some(why) = why {
                if why.limit().is_some() {
                    return Err(why);
                }
                self.docs.insert(p, Err(why));
                continue;
            }
            let deflated = e.method == 8;
            if deflated {
                total = total.saturating_add(e.us);
                self.asked.push((e.ds, e.cs));
            } else {
                self.asked.push((e.ds, e.us));
            }
            self.reading.push((p, i, deflated));
        }
        s.check("zip_inflated", &mut rules::env([("total", rules::num(total as f64))]))?;
        self.phase = if self.reading.is_empty() { Phase::Done } else { Phase::Docs };
        Ok(())
    }

    /// Asks for the index of each shard of an array whose units may be its inner chunks, stored
    /// (method 0): the end or start of its entry's data.
    fn indexes_step(&mut self) {
        if !self.described {
            self.phase = Phase::Done;
            return;
        }
        let layouts = layouts(&self.cands, &self.docs, &json::Within::of(&self.limits));
        let objects = self.objects.iter().map(|(k, &i)| (k.as_str(), self.entries[i].us, self.entries[i].method == 0));
        let (reads, _) = shard_reads(&layouts, objects);
        for r in &reads {
            if let Some(at) = self.objects.get(&r.key).and_then(|&i| self.entries[i].ds.checked_add(r.at)) {
                self.asked.push((at, r.len));
            }
        }
        self.phase = if self.asked.is_empty() { Phase::Done } else { Phase::Indexes };
    }

    pub fn step(&mut self) -> Res<Step> {
        // the batch asked last was fed: its bytes are in `got`
        self.asked.clear();
        loop {
            if self.phase == Phase::Done {
                return Ok(Step::Done);
            }
            self.advance()?;
            if !self.asked.is_empty() {
                self.asked.sort_unstable();
                self.asked.dedup();
                self.asking = self.asked.iter().copied().collect();
                return Ok(Step::Read(self.asked.clone()));
            }
        }
    }

    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        let key = (offset, data.len() as u64);
        if self.asking.contains(&key) {
            self.got.insert(key, data);
        }
    }

    pub fn finish(self) -> Res<crate::parsed::Parsed<Description>> {
        if self.phase != Phase::Done {
            return Err(Error::internal("the parse is not done"));
        }
        let rules = rules::bound(PROFILE, &self.limits);
        let within = json::Within::of(&self.limits);
        let held = held(&self.cands, &self.docs, &rules);
        let (mut objects, mut compressed, mut empty) = (Vec::new(), Vec::new(), 0u64);
        let documents: HashSet<String> = held.keys().map(|p| doc_key(p)).collect();
        for (key, &i) in &self.objects {
            let e = &self.entries[i];
            if e.us == 0 {
                empty += 1;
            } else if e.method != 0 {
                compressed.push((key.clone(), e.method));
            }
            if documents.contains(key) {
                continue;
            }
            if e.method == 0 {
                objects.push((key.clone(), e.ds, e.us));
            }
        }
        let documents: Vec<String> = held.keys().map(|p| doc_key(p)).collect();
        let description = Description {
            form: Form::Zip, profile: PROFILE, candidates: candidates_described(&self.cands, &self.docs, &within)?, documents,
            objects: Some(objects), compressed: Some(compressed), ignored: Some(self.ignored.clone()),
            counts: Some(Counts { entries: self.entries.len(), objects: self.objects.len(), superseded: self.superseded, empty_objects: empty }),
        };
        let (mut ir, entries) = self.emit(&held)?;
        // the stored arrays: each keyed by its document's entry, its declaration the entry's
        // data, and its units the data of the entries of its chunk keys that are not empty; an
        // array with a chunk compressed in the zip file has no grid, its units being no bytes of
        // the file as the codecs take them
        let mut layouts = layouts(&self.cands, &self.docs, &within);
        let mut units = Vec::new();
        let mut deflated = HashSet::new();
        for (key, &i) in &self.objects {
            let e = &self.entries[i];
            let Some((p, c)) = (e.us > 0).then(|| unit_of(&layouts, key)).flatten() else { continue };
            match entries.get(key.as_str()) {
                Some(&(_, Some(data))) if e.method == 0 => units.push((p.to_string(), c, Row { element: Some(data), ..Row::default() })),
                _ => {
                    deflated.insert(p.to_string());
                }
            }
        }
        for p in &deflated {
            if let Some(l) = layouts.get_mut(p) {
                l.storage = None;
                l.inner = None;
            }
        }
        units.retain(|(p, _, _)| !deflated.contains(p));
        // described in full, a sharded array's inner chunks, each a range of its shard's data,
        // where every shard's index reads
        if self.described {
            let objects = self.objects.iter().map(|(k, &i)| (k.as_str(), self.entries[i].us, self.entries[i].method == 0));
            let (reads, shards) = shard_reads(&layouts, objects);
            let index = |r: &ShardAt| {
                let e = &self.entries[*self.objects.get(&r.key)?];
                self.got.get(&(e.ds.checked_add(r.at)?, r.len)).map(Vec::as_slice)
            };
            let row = |r: &ShardAt, o: u64, n: u64| Row { element: entries.get(r.key.as_str()).and_then(|x| x.1), range: Some((o, n)), ..Row::default() };
            inner_units(&mut layouts, shards, &reads, index, row, &mut units);
        }
        let element: HashMap<String, u32> = layouts.keys().filter_map(|p| Some((p.clone(), entries.get(doc_key(p).as_str())?.0))).collect();
        let document: HashMap<String, u32> = layouts.keys().filter_map(|p| Some((p.clone(), entries.get(doc_key(p).as_str())?.1?))).collect();
        describe(&mut ir, &layouts, &element, &document, units)?;
        Ok(crate::parsed::Parsed { ir, description, stats: Default::default() })
    }

    /// The file IR: the zip file's records, and each object that is not empty, its local header
    /// and data: a node's document read, as text (stored) or a derived element (deflated); any
    /// other object, its bytes as stored.
    fn emit(&self, held: &BTreeMap<String, Vec<(String, u64, u64)>>) -> Res<(Ir, HashMap<&str, (u32, Option<u32>)>)> {
        let mut ir = Ir::new(self.size).limited(&self.limits)?;
        let raw = zip::Records {
            tail: self.raw.get("tail").map_or(&[][..], Vec::as_slice),
            cd: self.raw.get("cd").map_or(&[][..], Vec::as_slice),
            record: self.raw.get("record").map(Vec::as_slice),
            locator: self.raw.get("locator").map(Vec::as_slice),
        };
        zip::emit_records(&mut ir, self.size, &self.end, &self.entries, &raw)?;
        let mut live: Vec<(usize, &str)> = self.objects.iter().map(|(k, &i)| (i, k.as_str())).collect();
        live.sort_unstable();
        // each object's entry and its data element, by key
        let mut made = HashMap::new();
        for (i, key) in live {
            let e = &self.entries[i];
            if e.us == 0 {
                continue;
            }
            let s = zip::emit_local(&mut ir, i as u64, e, None)?;
            let held = if key == "zarr.json" { Some("") } else { key.strip_suffix("/zarr.json") }.filter(|p| held.contains_key(*p));
            let doc = held.and_then(|p| self.docs.get(p)).and_then(|r| r.as_ref().ok());
            let data = match doc {
                Some(_) if e.method == 8 => Some(ir.derived(s, "data", 0, (e.ds, e.cs), &DEFLATE_FORM)?),
                Some(b) => Some(ir.value(s, "data", NO_INDEX, &format!("ascii[{}]", e.us), 0, (e.ds, e.us), Some(b))?),
                None if e.method == 0 => Some(ir.value(s, "data", NO_INDEX, &format!("bytes[{}]", e.us), 0, (e.ds, e.us), None)?),
                None if e.cs > 0 => Some(ir.value(s, "data", NO_INDEX, &format!("bytes[{}]", e.cs), 0, (e.ds, e.cs), None)?),
                None => None,
            };
            made.insert(key, (s, data));
        }
        ir.sort_values();
        crate::ir::check::finish(&mut ir)?;
        Ok((ir, made))
    }
}

impl crate::Parser for Zarr3Zip {
    type Description = Description;
    fn new(size: u64) -> Self {
        Zarr3Zip::new(size)
    }
    fn step(&mut self) -> Res<Step> {
        Zarr3Zip::step(self)
    }
    fn feed(&mut self, offset: u64, data: Vec<u8>) {
        Zarr3Zip::feed(self, offset, data)
    }
    fn finish(self) -> Res<crate::parsed::Parsed<Description>> {
        Zarr3Zip::finish(self)
    }
    fn describe_in_full(&mut self) {
        self.described = true;
    }
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.limits = limits.clone();
        Ok(())
    }
}

/// Whether a file's first bytes are the zip form's signature (formats/zarr3/spec.md
/// §7.1 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#71-choosing-the-profile>):
/// a ZIP local file header whose name, as far as they hold it, does not start with a segment
/// ending in `.SAFE` (a SAFE product's zip form).
pub fn is_zipped(head: &[u8]) -> bool {
    if head.len() < 30 || &head[..4] != zip::LOCAL {
        return false;
    }
    let n = crate::infra::fed::uint(head, 26, 2, true) as usize;
    let name = &head[30..head.len().min(30 + n)];
    match name.iter().position(|&b| b == b'/') {
        Some(at) => !name[..at].ends_with(b".SAFE"),
        None => true,
    }
}

/// The Zarr v3 profile's file run, of a store's zip form.
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = Description;
    fn detect(&self, head: &[u8]) -> bool {
        is_zipped(head)
    }
    fn parser(&self, size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::of::<Zarr3Zip>(size)
    }
    /// It takes exactly the ranges it asked for.
    fn whole(&self) -> bool {
        false
    }
}

/// The profile's store run: the format (`crate::formats::Store`).
pub struct Store;

impl crate::formats::Store for Store {
    type Description = Description;
    fn parser(&self, ir: crate::ir::Ir, objects: Vec<u32>, keys: &[(String, u64)])
              -> crate::ir::Res<Box<dyn crate::parse::store::StoreParser>> {
        store_parser(ir, objects, keys)
    }
}
