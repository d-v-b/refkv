//! The safetensors profile's store form (formats/safetensors/spec.md §9
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#9-the-store-form>): a
//! store of safetensors files, such as a model's repository of shards, sans-IO. Each
//! `.safetensors` object's header is read and checked as the file form reads it (`check`), and the
//! object is described in place: its length, its header and its tensors' data are its elements,
//! read at its URL, whether or not the hierarchy presents it. Beside the IR, the parser returns a
//! description of the store (formats/safetensors/spec.md §9.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#97-the-description>), from
//! which the projection makes refkv's plan (`plan.rs`). Each `*.safetensors.index.json`, and each `config.json` beside a shard, is
//! read whole as a JSON document and held. A shard whose header fails a check is described by the
//! check's message, and the store is not rejected.
//!
//! Rounds: every shard's first 64 KiB and every document whole, then the rest of each header
//! longer than the first read.

use crate::error::Error;

use super::{check, first_read, header_length, stored, Header};
use crate::infra::fed::{Fed, Overlap};
use crate::ir::{Ir, Res};
use crate::infra::json;
use crate::rules::{self, Bound};
use crate::parse::store::{StoreParser, StoreStep};
use super::description::{self as described, Document, StoreDescription};
use std::collections::{BTreeSet, HashMap};

/// The key of a shard.
pub fn is_shard(key: &str) -> bool {
    key.ends_with(".safetensors")
}

/// The key of a sharded checkpoint's index.
fn is_index(key: &str) -> bool {
    key.ends_with(".safetensors.index.json")
}

/// The directory of a key: its prefix before its last `/` (the root's, empty).
fn dir_of(key: &str) -> &str {
    key.rfind('/').map_or("", |i| &key[..i])
}

/// A shard: its listing index, and once read, its header's length, its checked header, or why it
/// is not presented.
struct Shard {
    k: usize,
    n: Option<u64>,
    header: Option<Header>,
    reason: Option<String>,
}

/// A JSON document the store form reads whole: an index or a configuration.
struct Doc {
    k: usize,
    bytes: Option<Vec<u8>>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Start,
    Rest,
    Done,
}

pub struct SafetensorsStore {
    rules: Bound,
    phase: Phase,
    ir: Option<Ir>,
    keys: Vec<(String, u64)>,
    elems: Vec<u32>,
    fed: HashMap<usize, Fed>,
    shards: Vec<Shard>,
    docs: Vec<Doc>,
    /// the keys the listing ignored, which the store reader recorded (`StoreParser::ignored`)
    ignored: Vec<String>,
}

impl SafetensorsStore {
    pub fn new(ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> Res<SafetensorsStore> {
        let dirs: BTreeSet<&str> = keys.iter().map(|k| k.0.as_str()).filter(|k| is_shard(k)).map(dir_of).collect();
        let shards = (0..keys.len()).filter(|&k| is_shard(&keys[k].0)).map(|k| Shard { k, n: None, header: None, reason: None }).collect();
        let docs = (0..keys.len())
            .filter(|&k| {
                let key = keys[k].0.as_str();
                is_index(key) || (key.rsplit('/').next() == Some("config.json") && dirs.contains(dir_of(key)))
            })
            .map(|k| Doc { k, bytes: None })
            .collect();
        Ok(SafetensorsStore {
            rules: rules::defaults("safetensors"), phase: Phase::Start, ir: Some(ir), keys: keys.to_vec(), elems: objects,
            fed: HashMap::new(), shards, docs, ignored: Vec::new(),
        })
    }

    /// The shards' and documents' elements, the description of the store (formats/safetensors/spec.md
    /// §9.7 <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#97-the-description>),
    /// and, on the finished IR, the descriptions of every tensor whose shard's header passed its
    /// checks (spec/stored-array.md §7
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>). Every such
    /// shard is described in place, whether or not the hierarchy presents it, and its tensors are
    /// keyed by its `header`; a shard whose header fails a check has the check's message.
    fn emit(&mut self) -> Res<StoreDescription> {
        let mut ir = self.ir.take().ok_or_else(|| Error::internal("no IR"))?;
        let keys = &self.keys;
        let mut reached = Vec::new();
        // each shard as the description gives it, in the listing's order
        let mut shards = Vec::new();
        for s in &self.shards {
            let e = self.elems[s.k];
            let mut entry = described::Shard { key: keys[s.k].0.clone(), object: e, header: None, error: None };
            match (&s.header, &s.reason) {
                (Some(h), None) => {
                    ir.describe_in_place(e)?;
                    let (header, tensors) = h.emit(&self.rules, &mut ir, e)?;
                    reached.push(tensors);
                    entry.header = Some(header);
                }
                (_, Some(why)) => entry.error = Some(why.clone()),
                (None, None) => return Err(Error::internal("a shard neither checked nor refused")),
            }
            shards.push(entry);
        }
        // the documents: each index and configuration read whole and held, or why not; one past the
        // caller's limits refuses the store, naming the limit
        let mut documents = Vec::new();
        let within = json::Within::of(self.rules.limits());
        for d in &self.docs {
            let (key, size) = (&keys[d.k].0, keys[d.k].1);
            let parsed = match &d.bytes {
                Some(b) => json::parse(b, &within),
                None if size > within.bytes => Err(within.too_long(format!("JSON document of {size} bytes exceeds {}", within.bytes))),
                None => Err(Error::rejected("invalid JSON: an empty document")),
            };
            match parsed {
                Err(e) if e.limit().is_some() => return Err(json::keyed(e, key)),
                Ok(doc) => {
                    json::hold(&mut ir, self.elems[d.k], size, &doc.members)?;
                    documents.push(Document { key: key.clone(), object: self.elems[d.k], json: Some(doc.value.text()), error: None });
                }
                Err(e) => documents.push(Document { key: key.clone(), object: self.elems[d.k], json: None, error: Some(e.to_string()) }),
            }
        }
        crate::ir::check::finish(&mut ir)?;
        let stored = stored::described(&reached)?;
        ir.describe(stored)?;
        self.ir = Some(ir);
        Ok(StoreDescription { shards, documents, ignored: self.ignored.clone() })
    }
}

impl StoreParser for SafetensorsStore {
    /// The caller's limits, which its rules and the documents it reads are bound to; its IR is
    /// the run's, which the run limits, and it runs no file parser.
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.rules = rules::bound("safetensors", limits);
        Ok(())
    }
    fn step(&mut self) -> Res<StoreStep> {
        let window = first_read(&self.rules);
        // the documents read: those within the caller's `json_bytes`; one past it refuses the store
        // (`emit`)
        let most = json::Within::of(self.rules.limits()).bytes;
        let mut asked = Vec::new();
        match self.phase {
            Phase::Start => {
                self.phase = Phase::Rest;
                for s in &self.shards {
                    let size = self.keys[s.k].1;
                    if size > 0 {
                        asked.push((s.k, 0, size.min(window)));
                    }
                }
                for d in &self.docs {
                    let size = self.keys[d.k].1;
                    if size > 0 && size <= most {
                        asked.push((d.k, 0, size));
                    }
                }
            }
            Phase::Rest => {
                self.phase = Phase::Done;
                for s in &mut self.shards {
                    let size = self.keys[s.k].1;
                    let fed = self.fed.get(&s.k);
                    let first = fed.and_then(|f| f.get(0, 8.min(size))).unwrap_or(&[]);
                    match header_length(&self.rules, size, first) {
                        Err(e) => s.reason = Some(e.to_string()),
                        Ok(n) => {
                            s.n = Some(n);
                            let have = fed.map_or(0, |f| f.reach(0));
                            if 8 + n > have {
                                asked.push((s.k, have, 8 + n - have));
                            }
                        }
                    }
                }
            }
            Phase::Done => {
                for s in &mut self.shards {
                    let (Some(n), None) = (s.n, &s.reason) else { continue };
                    let size = self.keys[s.k].1;
                    let raw = self.fed.get(&s.k).and_then(|f| f.get(8, n)).ok_or_else(|| Error::internal("a header was not fed"))?.to_vec();
                    // a shard whose header fails a check is described by its message; one past a budget
                    // refuses the store, naming the limit and the shard
                    match check(&self.rules, size, n, raw) {
                        Ok(h) => s.header = Some(h),
                        Err(e) if e.limit().is_some() => return Err(crate::infra::json::keyed(e, &self.keys[s.k].0)),
                        Err(e) => s.reason = Some(e.to_string()),
                    }
                }
                return Ok(StoreStep::Done);
            }
        }
        if asked.is_empty() {
            return self.step();
        }
        Ok(StoreStep::Read(asked))
    }

    fn feed(&mut self, object: usize, offset: u64, data: &[u8]) {
        if let Some(d) = self.docs.iter_mut().find(|d| d.k == object) {
            d.bytes = Some(data.to_vec());
            return;
        }
        self.fed.entry(object).or_insert_with(|| Fed::new(Overlap::MergeKeep)).feed(offset, data.to_vec());
    }

    fn finish(mut self: Box<Self>) -> crate::error::Res<(Ir, Box<dyn crate::parsed::AnyDescription>)> {
        if self.phase != Phase::Done {
            return Err(Error::internal("the parse is not done"));
        }
        let description = self.emit()?;
        Ok((self.ir.take().ok_or_else(|| Error::internal("no IR"))?, Box::new(description)))
    }

    fn ignored(&mut self, keys: &[String]) {
        self.ignored = keys.to_vec();
    }
}
