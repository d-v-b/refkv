//! The sans-IO HDF5 parser (formats/hdf5/spec.md
//! <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md>): any HDF5 file, NWB files
//! first among them, as a Zarr hierarchy of its groups and datasets. Its phases, each run in
//! rounds (the reader's replay):
//!
//! 1. **Sniff**: whether the file is a refinement's (`super::refine`: a profile whose registry
//!    `chosen_by` is `hdf5`), each one's test after the superblock. A file a refinement that
//!    replaces the parse claims (an Imaris file, IMS's) is that refinement's: the parser hands
//!    every byte to the refinement's parser and is that parser from then on (`chosen`). A file a
//!    refinement that extends the parse claims (an H5J file) goes on through the phases below.
//! 2. **Walk**: every object reachable from the root group by hard links, by level (the IMS
//!    walk's `visit`), then each object read strictly, so that a structure the hierarchy
//!    depends on rejects the input when it cannot be read.
//! 3. **Data**: the elements of every dataset whose elements the description decodes
//!    (variable-length strings, object references and records: their storage, read and decoded),
//!    the global heap collections that strings name, and the Adler-32 of the chunks deflate
//!    skipped.
//! 4. **Description**: every object of the file as it gives it (formats/hdf5/spec.md §8.7
//!    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#87-the-description>), with
//!    none of the hierarchy's decisions: the projection makes them (`crate::project::hdf5_nodes`).
//! 5. **Extension**: the phase of the refinement that extends the parse, given the description
//!    (an H5J file's channels), which adds its member to the description, or finds the file is not
//!    the refinement's after all.
//!
//! `finish` emits the IR as the IMS walk does (formats/ims/spec.md §5
//! <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#5-source-metadata>), every
//! dataset's storage described whatever the room.

use crate::error::Error;

use super::types::{self, describe, present, values_json, Dt, Field, FieldKind, Kind, Lookup, Present};
use super::walk::{lenient, visit, Emit, Visit};
use super::{le, Acc, Collection, Dataset, Fail, Index, Layout, Target, CHECKSUM, DEFLATE, FLETCHER32, H5, R, SHUFFLE, UNDEFINED};
use super::masks::{stored_chunks, StoredChunk, SKIPPED_READ};
use super::refine::{Extension, Reading, Refining, Replacement};
use crate::formats::refinements::HDF5 as REFINEMENTS;
use crate::parse::beside::{written_key, Written};
use crate::ir::{Ir, NO_INDEX};
use crate::parse::step::Step;
use crate::rules::{self, num, Bound, Vars};
use crate::infra::text::{hex, utf8_or_latin1};
use super::description::{self as dsc, Attribute, Chunked, Description, DimensionList, DimensionScale, Filter, Group, Link, Masked, Object, Storage, StorageKind, Text, Values};
use serde_json::{json, Value as J};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc as Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Sniff,
    Walk,
    Check,
    Names,
    Data,
    Facts,
    /// the phase of the refinement that extends the parse (`super::refine::Extension`)
    Extension,
    Done,
}

/// The external link type of a link message.
const EXTERNAL: u8 = 64;
/// The external data files message.
const EXTERNAL_FILES: u16 = 0x07;

/// The budget of the rounds of dependent reads, which a caller raises (spec/zarrify.md §1.10
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>).
const MAX_ROUNDS: &str = "hdf5.max_rounds";

/// The filters the parser itself undoes, to read strings, references and records.
const READABLE: [u64; 3] = [DEFLATE, SHUFFLE, FLETCHER32];

/// The strings of the datasets of strings, and the bytes of one dataset of strings, references or
/// records, that the profile reads to describe them: past them a dataset is described as not read,
/// whatever the caller's `hdf5.max_strings` and `hdf5.max_storage_bytes`, which refuse the input
/// past a lower value (formats/hdf5/spec.md §8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#83-checks>).
const READ_STRINGS: u64 = 1 << 20;
const READ_STORAGE: u64 = 1 << 26;

pub struct Hdf5 {
    /// the keys the file names as siblings, and of them those its external links name
    names: BTreeSet<String>,
    link_keys: BTreeSet<String>,
    /// each dataset's external slots, by its address
    slots: HashMap<u64, Vec<super::ExternalSlot>>,
    /// the siblings a store run found, with their sizes; None in a file run
    found: Option<HashMap<String, u64>>,
    h: H5,
    rules: Bound,
    phase: Phase,
    /// which refinements' claims count (`Refining`)
    refining: Refining,
    /// the refinement that replaced the parse, by name, with its parser, once one claims the file
    replaced: Option<(&'static str, Box<dyn Replacement>)>,
    /// the bytes fed while sniffing, which a replacing refinement's parser is given
    log: Vec<(u64, Vec<u8>)>,
    /// the refinement that extends the parse, by name, with its phase: from the sniff that finds
    /// the file is its, until its phase finds it is not
    extended: Option<(&'static str, Box<dyn Extension>)>,
    rounds: u64,
    requests: u64,
    requested: u64,
    visited: HashMap<u64, Visit>,
    level: Vec<u64>,
    depth: u64,
    extension: Option<Visit>,
    /// the objects in canonical order, each with its canonical path's segments
    order: Vec<(u64, Vec<Vec<u8>>)>,
    paths: HashMap<u64, String>,
    /// each presented dataset of strings or references: its elements' bytes, row-major
    storage: HashMap<u64, Vec<u8>>,
    /// the datasets of strings among them
    strings: BTreeSet<u64>,
    /// the datasets of records among them, with their datatypes
    records: HashMap<u64, Dt>,
    /// the global heap collections read, by address
    heaps: BTreeMap<u64, Rc<Collection>>,
    /// each chunk deflate skipped, by its dataset's header and grid index: its bytes' Adler-32
    adlers: HashMap<(u64, u128), u32>,
    /// each dataset whose elements or skipped chunks do not read, with why
    unread: HashMap<u64, String>,
    /// the description, once made
    facts: Option<dsc::File>,
    /// the walk's room in elements, when a test sets it (else the schema's)
    pub room: Option<u64>,
    /// the strings counted toward the budget before the file's, when a test sets it (so that a
    /// small file reaches the budget); else none
    pub strings_before: u128,
}

impl Hdf5 {
    /// The read rounds the parse took (the reader's replay), which a store run's summary holds.
    pub(crate) fn rounds(&self) -> u64 {
        self.rounds
    }

    pub fn new(size: u64) -> Self {
        let mut h = H5::new(size);
        h.symtab_soft = true;
        Hdf5 {
            h,
            rules: rules::defaults("hdf5"),
            phase: Phase::Sniff,
            refining: Refining::Any,
            replaced: None,
            log: Vec::new(),
            extended: None,
            rounds: 0,
            requests: 0,
            requested: 0,
            visited: HashMap::new(),
            level: Vec::new(),
            depth: 0,
            extension: None,
            order: Vec::new(),
            paths: HashMap::new(),
            storage: HashMap::new(),
            strings: BTreeSet::new(),
            records: HashMap::new(),
            heaps: BTreeMap::new(),
            adlers: HashMap::new(),
            unread: HashMap::new(),
            facts: None,
            room: None,
            strings_before: 0,
            names: BTreeSet::new(),
            link_keys: BTreeSet::new(),
            slots: HashMap::new(),
            found: None,
        }
    }

    /// The keys the file names as siblings, once its run has stepped to `Step::Beside`.
    pub fn sibling_keys(&self) -> &BTreeSet<String> {
        &self.names
    }

    /// The siblings a store run found, by key with their sizes: the parse goes on past
    /// `Step::Beside`, presenting what they let it. A sibling's parser is given none, so that links
    /// are followed one level deep.
    pub fn resolve(&mut self, found: HashMap<String, u64>) {
        self.found = Some(found);
    }

    /// The keys of the files external links name, which a store run reads.
    pub fn link_keys(&self) -> &BTreeSet<String> {
        &self.link_keys
    }

    /// Which refinements' claims count (`Refining`), before the first step: a new parser counts
    /// any's.
    pub fn refining(&mut self, refining: Refining) {
        self.refining = refining;
    }

    /// Whether the parser handed the file to a refinement that replaces the parse.
    pub fn replaced(&self) -> bool {
        self.replaced.is_some()
    }

    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        if let Some((_, parser)) = self.replaced.as_mut() {
            parser.feed(offset, data);
            return;
        }
        if self.phase == Phase::Sniff {
            self.log.push((offset, data.clone()));
        }
        self.h.src.store.feed(offset, data);
    }

    fn check(&self, role: &str, env: Vars<'static>) -> R<()> {
        self.rules.check(role, env).map_err(Fail::Bad)
    }

    fn limit(&self, name: &str) -> u64 {
        self.rules.limit_u64(name)
    }

    pub fn step(&mut self) -> crate::error::Res<Step> {
        loop {
            if let Some((_, parser)) = self.replaced.as_mut() {
                return parser.step();
            }
            self.h.src.want.clear();
            let r = match self.phase {
                Phase::Sniff => self.sniff(),
                Phase::Walk => self.walk(),
                Phase::Check => self.strict(),
                Phase::Names => self.read_names(),
                Phase::Data => self.data(),
                Phase::Facts => self.make_description(),
                Phase::Extension => self.extend(),
                Phase::Done => return Ok(Step::Done),
            };
            match r {
                Ok(()) => {
                    if self.replaced.is_some() {
                        continue;
                    }
                    let named = self.phase == Phase::Names;
                    let extension_read = self.phase == Phase::Extension;
                    self.phase = match self.phase {
                        Phase::Sniff => Phase::Walk,
                        Phase::Walk => Phase::Check,
                        Phase::Check => Phase::Names,
                        Phase::Names => Phase::Data,
                        Phase::Data => Phase::Facts,
                        Phase::Facts if self.extended.is_some() => Phase::Extension,
                        _ => Phase::Done,
                    };
                    // a file a refinement extends is read alone, until its phase finds the file is
                    // not the refinement's: the files it names are not read (an H5J file's,
                    // formats/h5j/spec.md §8.1 <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#81-choosing-the-profile>)
                    if (named || extension_read) && self.found.is_none() && !self.names.is_empty() && self.extended.is_none() {
                        return Ok(Step::Beside);
                    }
                }
                Err(Fail::Bad(m)) => return Err(m),
                Err(Fail::Miss) => {
                    let mut want = std::mem::take(&mut self.h.src.want);
                    if want.is_empty() {
                        return Err(Error::internal("a round wants nothing"));
                    }
                    self.rounds += 1;
                    if self.rounds > self.limit("max_rounds") {
                        return Err(Error::over(MAX_ROUNDS, format!("more than {} rounds of dependent reads", self.limit("max_rounds"))));
                    }
                    want.sort_unstable();
                    want.dedup();
                    let mut merged: Vec<(u64, u64)> = Vec::new();
                    for (o, n) in want {
                        if let Some(last) = merged.last_mut() {
                            if o <= last.0 + last.1 {
                                last.1 = last.1.max(o + n - last.0);
                                continue;
                            }
                        }
                        merged.push((o, n));
                    }
                    self.requests += merged.len() as u64;
                    self.requested += merged.iter().map(|r| r.1).sum::<u64>();
                    return Ok(Step::Read(merged));
                }
            }
        }
    }

    // ---- phase 1: the refinements' tests (formats/hdf5/spec.md §8.1
    // <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#81-choosing-the-profile>)

    /// Whether the file is a refinement's: each replacing refinement's test, then each extending
    /// one's (the precedence `super::refine` sets, whatever the table's order), until one whose
    /// claim counts (`Refining`) claims it. A run that requires an extension rejects a file it
    /// does not claim; a run of the HDF5 profile its caller named tests none.
    fn sniff(&mut self) -> R<()> {
        if self.refining == Refining::Named {
            self.log.clear();
            return Ok(());
        }
        let sb = self.h.superblock()?;
        for &(name, r) in REFINEMENTS {
            let Reading::Replaces(start) = r.reading() else { continue };
            if r.claims(&mut self.h, sb.root)? && self.refining.counts(name) {
                let mut parser = start(self.h.file_size());
                parser.limits(&self.h.limits).map_err(Fail::Bad)?;
                for (o, d) in std::mem::take(&mut self.log) {
                    parser.feed(o, d);
                }
                self.replaced = Some((name, parser));
                return Ok(());
            }
        }
        if self.refining != Refining::Stored {
            for &(name, r) in REFINEMENTS {
                let Reading::Extends { start, .. } = r.reading() else { continue };
                if r.claims(&mut self.h, sb.root)? && self.refining.counts(name) {
                    let mut extension = start();
                    extension.limits(&self.h.limits).map_err(Fail::Bad)?;
                    self.extended = Some((name, extension));
                    break;
                }
            }
        }
        if let (Refining::Requires(name), None) = (self.refining, &self.extended) {
            return match REFINEMENTS.iter().find(|r| r.0 == name).map(|r| r.1.reading()) {
                Some(Reading::Extends { unclaimed, .. }) => super::bad(unclaimed),
                _ => Err(Fail::Bad(Error::internal(format!("{name} is no extension of HDF5")))),
            };
        }
        self.log.clear();
        Ok(())
    }

    // ---- phase 5: the phase of the refinement that extends the parse (`super::refine::Extension`)

    /// The extension's phase, given the description. A file it finds is not the refinement's after
    /// all is the HDF5 profile's, and rejected by a run that requires the refinement.
    fn extend(&mut self) -> R<()> {
        let file = self.facts.as_ref().ok_or(Fail::Bad(Error::internal("no description")))?;
        let Some((_, extension)) = self.extended.as_mut() else { return Ok(()) };
        let Some(reason) = extension.read(file, &self.h.src.store, &mut self.h.src.want)? else { return Ok(()) };
        if let Refining::Requires(_) = self.refining {
            return Err(Fail::Bad(reason));
        }
        self.extended = None;
        Ok(())
    }

    // ---- phase 2: the walk (formats/hdf5/spec.md §8.2
    // <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#82-reading>)

    fn walk(&mut self) -> R<()> {
        let sb = self.h.superblock()?;
        if self.depth == 0 && self.level.is_empty() {
            self.level = vec![sb.root];
        }
        if self.extension.is_none() {
            if let Some(e) = sb.extension {
                let mut acc = Acc::default();
                let h = acc.take(lenient(self.h.header(e)));
                acc.done()?;
                self.extension = Some(Visit { header: h.flatten(), ..Default::default() });
            } else {
                self.extension = Some(Visit::default());
            }
        }
        let collections = self.limit("walk_collections") as usize;
        loop {
            let mut acc = Acc::default();
            for at in self.level.clone() {
                if self.visited.contains_key(&at) {
                    continue;
                }
                if let Some(v) = acc.take(visit(&mut self.h, at, collections)) {
                    self.visited.insert(at, v);
                }
            }
            acc.done()?;
            self.depth += 1;
            let mut next = BTreeSet::new();
            for at in &self.level {
                if let Some(l) = self.visited.get(at).and_then(|v| v.links.as_ref()) {
                    for (_, t) in &l.list {
                        if let Target::Hard(a) = t {
                            if !self.visited.contains_key(a) {
                                next.insert(*a);
                            }
                        }
                    }
                }
            }
            let objects = self.visited.len() as u64 + next.len() as u64;
            self.check("objects", rules::env([("objects", num(objects as f64)), ("depth", num(self.depth as f64)), ("more", rules::flag(!next.is_empty()))]))?;
            if next.is_empty() {
                break;
            }
            self.level = next.into_iter().collect();
        }
        self.tree();
        Ok(())
    }

    /// The objects in canonical order: depth first from the root group, each group's hard links
    /// in ascending byte order of their names, each object at the first path that reaches it
    /// (formats/hdf5/spec.md §2.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#22-paths>).
    fn tree(&mut self) {
        let root = self.h.sb.as_ref().map_or(0, |s| s.root);
        let mut seen = HashSet::new();
        let mut stack: Vec<(u64, Vec<Vec<u8>>)> = vec![(root, Vec::new())];
        while let Some((at, segs)) = stack.pop() {
            if !self.visited.contains_key(&at) || !seen.insert(at) {
                continue;
            }
            let path = format!("/{}", segs.iter().map(|s| utf8_or_latin1(s)).collect::<Vec<_>>().join("/"));
            self.paths.insert(at, path);
            if let Some(l) = &self.visited[&at].links {
                let mut kids: Vec<(&Vec<u8>, u64)> = l.list.iter().filter_map(|(n, t)| if let Target::Hard(a) = t { Some((n, *a)) } else { None }).collect();
                kids.sort();
                for (n, a) in kids.into_iter().rev() {
                    if !seen.contains(&a) {
                        let mut s = segs.clone();
                        s.push(n.clone());
                        stack.push((a, s));
                    }
                }
            }
            self.order.push((at, segs));
        }
    }

    fn path(&self, at: u64) -> String {
        self.paths.get(&at).cloned().unwrap_or_else(|| format!("object at {at}"))
    }

    /// Each object read strictly: its header, a group's links, its attributes, a dataset's
    /// messages and chunk index (formats/hdf5/spec.md §8.3
    /// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#83-checks>).
    fn strict(&mut self) -> R<()> {
        let mut acc = Acc::default();
        let root = self.h.superblock()?.root;
        for (at, _) in self.order.clone() {
            let r = (|| -> R<()> {
                let h = self.h.header(at)?;
                let (group, dataset) = (h.has(super::SYMBOL_TABLE) || h.has(super::LINK_INFO), h.has(super::LAYOUT));
                // the root is opened as a group whatever it is, so one that is not a group rejects the
                // file: it is the hierarchy's root, which any other object would leave without one
                if group || at == root {
                    self.h.links(at)?;
                }
                self.h.attributes(at)?;
                if dataset && !group {
                    let ds = self.h.dataset(at, true)?;
                    if ds.layout == Layout::Chunked {
                        self.h.chunks(at, &ds, true)?;
                    }
                }
                Ok(())
            })();
            let r = r.map_err(|f| match f {
                Fail::Bad(m) => Fail::Bad(m.context(|m| format!("{}: {m}", self.path(at)))),
                f => f,
            });
            acc.take(r);
            if acc.stopped() {
                break;
            }
        }
        acc.done()
    }

    /// The keys the file names, and each dataset's external slots (formats/hdf5/spec.md §8.6
    /// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#86-external-files>): a name
    /// the steps of a written name reject stays recorded and names no key.
    fn read_names(&mut self) -> R<()> {
        let mut acc = Acc::default();
        for (at, _) in self.order.clone() {
            let r = (|| -> R<()> {
                let h = self.h.header(at)?;
                if h.has(super::SYMBOL_TABLE) || h.has(super::LINK_INFO) {
                    let Some(links) = lenient(self.h.links(at))? else { return Ok(()) };
                    for (_, t) in &links.list {
                        if let Target::Other(EXTERNAL, Some(v)) = t {
                            let file = v.get(1..).and_then(|b| b.split(|&c| c == 0).next()).unwrap_or(&[]);
                            let key = written_key(file, "", Written::default());
                            self.link_keys.extend(key.clone());
                            self.names.extend(key);
                        }
                    }
                } else if h.has(EXTERNAL_FILES) {
                    let Some(slots) = lenient(self.h.external_slots(&h))? else { return Ok(()) };
                    self.names.extend(slots.iter().filter_map(|s| written_key(&s.name, "", Written::default())));
                    self.slots.insert(at, slots);
                }
                Ok(())
            })();
            acc.take(r);
            if acc.stopped() {
                break;
            }
        }
        acc.done()
    }

    /// The ranges of the contiguous data of `total` bytes of the dataset at `at` in its external
    /// files, as (key, offset, length), in the data's order; None unless a store run found every
    /// file the data lies in and each range lies within its file.
    fn external_ranges(&self, at: u64, total: u128) -> Option<Vec<(String, u64, u64)>> {
        super::stored::external_ranges(self.slots.get(&at)?, total, self.found.as_ref()?)
    }

    // ---- phase 3: the pointers of strings and references (formats/hdf5/spec.md §4
    // <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#4-variable-length-strings>, §5
    // <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#5-object-references>)

    /// The dataset's elements' bytes, row-major: its contiguous storage, its compact data, or
    /// its chunks decoded (deflate and shuffle) and placed; unallocated parts are zero.
    fn elements(&mut self, at: u64, ds: &Dataset, size: u64) -> R<Vec<u8>> {
        let count = super::product(&ds.dims);
        let total = count.saturating_mul(size as u128);
        if total > READ_STORAGE as u128 {
            return super::bad(format!("a dataset of strings or references of more than {READ_STORAGE} bytes"));
        }
        self.check("storage", rules::env([("bytes", num(total as f64))]))?;
        let total = total as usize;
        match ds.layout {
            Layout::Compact => Ok(ds.compact.1.clone()),
            Layout::Contiguous => match ds.contiguous.0 {
                Some(a) => self.h.read(a, total as u64),
                None => Ok(vec![0; total]),
            },
            _ => {
                let ch = self.h.chunks(at, ds, true)?;
                let mut out = vec![0u8; total];
                let cb = super::product(&ds.chunk) as usize * size as usize;
                let mut acc = Acc::default();
                let mut got = Vec::new();
                for (coords, a, n, mask) in &ch.list {
                    if let Some(b) = acc.take(self.h.read(*a, *n)) {
                        got.push((coords.clone(), b, *mask));
                    }
                }
                acc.done()?;
                for (coords, raw, mask) in got {
                    let mut b = raw;
                    for (i, f) in ds.filters.iter().enumerate().rev() {
                        if mask >> i & 1 != 0 {
                            continue;
                        }
                        b = match *f {
                            DEFLATE => miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&b, cb).map_err(|e| Fail::Bad(Error::rejected(format!("a chunk does not inflate: {e:?}"))))?,
                            FLETCHER32 => b[..b.len().saturating_sub(CHECKSUM as usize)].to_vec(),
                            _ => unshuffle(&b, size as usize),
                        };
                    }
                    if b.len() != cb {
                        return super::bad("a chunk's bytes are not its byte count");
                    }
                    place(&mut out, &b, &coords, &ds.chunk, &ds.dims, size as usize);
                }
                Ok(out)
            }
        }
    }

    /// The Adler-32 of each chunk of the dataset at `at` that deflate skipped, which the literal
    /// around it needs (formats/hdf5/spec.md §3.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#32-chunks>).
    fn read_skipped(&mut self, at: u64, ds: &Dataset, size: u64) -> R<()> {
        if ds.layout != Layout::Chunked {
            return Ok(());
        }
        let ch = self.h.chunks(at, ds, true)?;
        let bytes = super::product(&ds.chunk).saturating_mul(size as u128);
        let Some(chunks) = stored_chunks(&ds.filters, bytes, ch.list.iter().map(|c| (c.2, c.3)), SKIPPED_READ) else { return Ok(()) };
        let mut acc = Acc::default();
        for (c, chunk) in ch.list.iter().zip(chunks) {
            let Some(StoredChunk { stored, skipped: Some(DEFLATE) }) = chunk else { continue };
            let idx = super::ravel(&c.0, &ds.grid);
            if self.adlers.contains_key(&(at, idx)) {
                continue;
            }
            if let Some(b) = acc.take(self.h.read(c.1, stored)) {
                self.adlers.insert((at, idx), adler32(&b));
            }
        }
        acc.done()
    }

    fn data(&mut self) -> R<()> {
        let mut acc = Acc::default();
        // the strings decoded so far: a dataset past those the profile reads is not read, and one
        // past the caller's lower budget refuses the input (formats/hdf5/spec.md §8.3
        // <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#83-checks>)
        let mut strings = self.strings_before;
        for (at, _) in self.order.clone() {
            let r = (|| -> R<()> {
                let h = self.h.header(at)?;
                if h.has(super::SYMBOL_TABLE) || h.has(super::LINK_INFO) || !h.has(super::LAYOUT) {
                    return Ok(());
                }
                let ds = self.h.dataset(at, true)?;
                let dt = types::parse(&self.h.datatype(&h)?.0)?;
                let p = decodable(h.has(EXTERNAL_FILES), &ds, &dt);
                // every string dataset counts, in every round, whether it was read in an earlier
                // one or not: the budget passes at the same dataset whatever the rounds
                if p == Some(Present::Strings) {
                    strings = strings.saturating_add(super::product(&ds.dims));
                }
                // a dataset read, or found not to read, in an earlier round is done
                if self.storage.contains_key(&at) || self.unread.contains_key(&at) {
                    return Ok(());
                }
                let Some(p) = p else { return self.read_skipped(at, &ds, dt.size) };
                if p == Present::Strings {
                    if strings > READ_STRINGS as u128 {
                        return super::bad(format!("more than {READ_STRINGS} strings"));
                    }
                    self.check("strings", rules::env([("strings", num(strings as f64))]))?;
                }
                let b = self.elements(at, &ds, dt.size)?;
                if let Present::Records(_) = p {
                    self.records.insert(at, dt.clone());
                }
                if p == Present::Strings {
                    self.strings.insert(at);
                }
                self.storage.insert(at, b);
                Ok(())
            })();
            // a dataset whose elements do not read is described so; the hierarchy rejects the
            // input if it presents the dataset
            match r {
                // a rejection is recorded; a budget's refusal or a bug fails the parse
                Err(Fail::Bad(m)) if m.is_rejection() && m.limit().is_none() => {
                    self.unread.insert(at, m.to_string());
                }
                r => {
                    acc.take(r);
                }
            }
        }
        acc.done()?;
        // the collections that the datasets' strings name
        let mut wanted: BTreeSet<u64> = BTreeSet::new();
        for at in &self.strings {
            let b = &self.storage[at];
            for k in 0..b.len() / 16 {
                let (n, c) = (le(b, 16 * k, 4)?, le(b, 16 * k + 4, 8)?);
                if n > 0 && c != 0 && c != UNDEFINED {
                    wanted.insert(c);
                }
            }
        }
        // the collections that the records' strings name
        for (at, dt) in &self.records {
            let b = &self.storage[at];
            vlen_collections(dt, b.len() / dt.size.max(1) as usize, b, &mut wanted);
        }
        // the collections that the attributes' strings name
        for (at, _) in self.order.clone() {
            let Some(attrs) = lenient(self.h.attributes(at))? else { continue };
            for a in &attrs.list {
                let Ok((t, dims, data)) = super::attribute_parts(&a.data) else { continue };
                let Ok(dt) = types::parse(&t) else { continue };
                vlen_collections(&dt, super::product(&dims) as usize, &data, &mut wanted);
            }
        }
        let mut acc = Acc::default();
        for c in wanted {
            if self.heaps.contains_key(&c) {
                continue;
            }
            // a collection that does not read is none: a dataset's string that names it is
            // described so, an attribute's string not decoded
            if let Some(Some(col)) = acc.take(lenient(self.h.collection(c))) {
                self.heaps.insert(c, col);
            }
            if acc.stopped() {
                break;
            }
        }
        acc.done()
    }

    // ---- phase 4: the description (formats/hdf5/spec.md §8.7
    // <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#87-the-description>)

    /// The attributes of an object, in ascending byte order of their names: each one's name, and
    /// its datatype, dimensions and value, or that it is shared, or why it does not read.
    fn attributes_description(&self, attrs: &super::Attrs) -> R<Vec<Attribute>> {
        let mut list: Vec<&super::Attr> = attrs.list.iter().collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        let mut out = Vec::with_capacity(list.len());
        for a in list {
            let name = utf8_or_latin1(&a.name);
            let mut e = Attribute { name: name.clone(), ..Attribute::default() };
            let r = (|| -> R<()> {
                let parts = super::attribute_parts_at(&a.data)?;
                if parts.flags & 3 != 0 {
                    e.shared = Some(true);
                    return Ok(());
                }
                let d = &a.data;
                let t = &d[parts.datatype.0 as usize..(parts.datatype.0 + parts.datatype.1) as usize];
                let dt = types::parse(t)?;
                e.datatype = Some(describe(&dt));
                e.type_hex = Some(hex(t));
                let space = super::parse_dataspace(&d[parts.dataspace.0 as usize..(parts.dataspace.0 + parts.dataspace.1) as usize])?;
                let Some(dims) = space.dims else {
                    e.dims = Some(None);
                    e.value = Some(J::Null);
                    return Ok(());
                };
                let n = super::product(&dims).saturating_mul(dt.size as u128);
                if parts.data as u128 + n > d.len() as u128 {
                    return super::bad(format!("attribute {name}: its data runs past its message"));
                }
                let data = &d[parts.data as usize..(parts.data as u128 + n) as usize];
                if super::product(&dims) == 1 {
                    e.data = Some(hex(data));
                }
                e.value = values_json(&dt, &dims, data, self);
                e.dims = Some(Some(dims));
                Ok(())
            })();
            if let Err(f) = r {
                let m = match f {
                    Fail::Bad(m) if m.is_rejection() && m.limit().is_none() => m,
                    // a budget's refusal or a bug fails the parse, not recorded as a reason
                    Fail::Bad(m) => return Err(Fail::Bad(m)),
                    // its bytes were read with the header's: a bug
                    Fail::Miss => return Err(Fail::Bad(Error::internal("an attribute's message is not read"))),
                };
                e = Attribute { name, error: Some(m.to_string()), ..Attribute::default() };
            }
            out.push(e);
        }
        Ok(out)
    }

    /// An object of the file as the description gives it: its address, the segments of its
    /// canonical path, its kind and attributes; a group's links; a dataset's datatype, dataspace,
    /// layout, filters, fill value, storage, dimension scale structures and decoded elements.
    fn object_json(&mut self, at: u64, segs: &[Vec<u8>]) -> R<Object> {
        let h = self.h.header(at)?;
        let group = h.has(super::SYMBOL_TABLE) || h.has(super::LINK_INFO);
        let kind = if group {
            dsc::Kind::Group
        } else if h.has(super::LAYOUT) {
            dsc::Kind::Dataset
        } else if h.has(super::DATATYPE) {
            dsc::Kind::NamedDatatype
        } else {
            dsc::Kind::Object
        };
        let attrs = self.h.attributes(at)?;
        let mut o = Object {
            address: at, segments: segs.iter().map(|s| Text::of(s)).collect(), kind, attributes: self.attributes_description(&attrs)?,
            group: None, dims: None, dataset: None, unread: None,
        };
        if group {
            let links = self.h.links(at)?;
            let mut list: Vec<&(Vec<u8>, Target)> = links.list.iter().collect();
            list.sort_by(|a, b| a.0.cmp(&b.0));
            let links_json: Vec<Link> = list
                .into_iter()
                .map(|(n, t)| match t {
                    Target::Soft(p) => Link::Soft { name: Text::of(n), soft: utf8_or_latin1(p) },
                    Target::Hard(a) => Link::Hard { name: Text::of(n), hard: *a },
                    Target::Other(kind, value) => {
                        let (file, path) = match (kind, value) {
                            (&EXTERNAL, Some(v)) => external_value(v),
                            _ => (None, None),
                        };
                        Link::Other { name: Text::of(n), kind: *kind, file, path }
                    }
                })
                .collect();
            // in creation order (names by their bytes where two share an index), not the map's
            let link_order = links.created.as_ref().map(|created| {
                let mut order: Vec<(&Vec<u8>, &u64)> = created.iter().collect();
                order.sort_by_key(|&(n, c)| (*c, n.clone()));
                order.into_iter().map(|(n, c)| (utf8_or_latin1(n), json!(c))).collect()
            });
            o.group = Some(Group { links: links_json, link_order });
        } else if kind == dsc::Kind::Dataset {
            // its dimensions, from the dataspace message, whatever else of it reads
            let space = h.message(super::DATASPACE, true).and_then(|m| super::parse_dataspace(m.unwrap_or_default()));
            o.dims = lenient(space)?.and_then(|s| s.dims);
            o.dataset = Some(match self.dataset_json(at, &h, &attrs) {
                Ok(d) => Ok(Box::new(d)),
                // a rejection is recorded; a budget's refusal or a bug fails the parse
                Err(Fail::Bad(m)) if m.is_rejection() && m.limit().is_none() => Err(m.to_string()),
                Err(Fail::Bad(m)) => return Err(Fail::Bad(m)),
                Err(Fail::Miss) => return Err(Fail::Miss),
            });
            o.unread = self.unread.get(&at).cloned();
        }
        Ok(o)
    }

    /// What the description gives of the dataset at `at` beyond its attributes.
    fn dataset_json(&mut self, at: u64, h: &super::Header, attrs: &super::Attrs) -> R<dsc::Dataset> {
        let base = self.h.src.base;
        let ds = self.h.dataset(at, true)?;
        let (type_message, _) = self.h.datatype(h)?;
        let dt = types::parse(&type_message)?;
        let layout = match ds.layout {
            Layout::Compact => dsc::Layout::Compact,
            Layout::Contiguous => dsc::Layout::Contiguous,
            Layout::Chunked => dsc::Layout::Chunked,
            Layout::Null => dsc::Layout::Null,
            Layout::Virtual => dsc::Layout::Virtual,
        };
        let external = if h.has(EXTERNAL_FILES) {
            let total = super::product(&ds.dims).saturating_mul(dt.size as u128);
            Some(self.external_ranges(at, total))
        } else {
            None
        };
        let mut chunked = None;
        let kind = match ds.layout {
            Layout::Compact => StorageKind::Compact { offset: base + ds.compact.0, length: ds.compact.1.len() },
            Layout::Contiguous => {
                let (address, length) = ds.contiguous;
                let offset = address.map(|a| base + a);
                let outside = address.filter(|&a| a.checked_add(length).is_none_or(|e| e > self.h.size())).map(|_| true);
                StorageKind::Contiguous { address, length, offset, outside }
            }
            Layout::Chunked => {
                chunked = Some(Chunked {
                    chunk: ds.chunk.clone(),
                    grid: ds.grid.clone(),
                    index: match ds.index {
                        Some(Index::Btree1) => "btree1",
                        Some(Index::Single) => "single",
                        Some(Index::Implicit) => "implicit",
                        Some(Index::Farray) => "fixed_array",
                        Some(Index::Earray) => "extensible_array",
                        Some(Index::Btree2) => "btree2",
                        None => "none",
                    },
                    raw_edges: ds.raw_edges,
                });
                let ch = self.h.chunks(at, &ds, true)?;
                let shortest = ch.list.iter().filter(|c| c.3 == 0).map(|c| c.2).min();
                let masked: Vec<Masked> = ch
                    .list
                    .iter()
                    .filter(|c| c.3 != 0)
                    .map(|c| {
                        let idx = super::ravel(&c.0, &ds.grid);
                        Masked { index: idx as u64, size: c.2, mask: c.3, adler: self.adlers.get(&(at, idx)).copied() }
                    })
                    .collect();
                StorageKind::Chunked { count: ch.list.len(), shortest, masked }
            }
            Layout::Null | Layout::Virtual => StorageKind::None {},
        };
        // the dimension scale structures (HDF5's Dimension Scales): the dataset's `CLASS` and
        // `NAME` as fixed-length strings, and what its `DIMENSION_LIST` attaches to each axis
        let scale = DimensionScale {
            class: fixed_attribute(attrs, b"CLASS").map(|t| utf8_or_latin1(&t)),
            name: fixed_attribute(attrs, b"NAME").map(|t| utf8_or_latin1(&t)),
        };
        let dimension_scale = (scale.class.is_some() || scale.name.is_some()).then_some(scale);
        let dimension_list = attrs.list.iter().find(|a| a.name == b"DIMENSION_LIST").map(|a| self.dimension_list(&a.data, ds.dims.len()));
        let values = match self.storage.get(&at) {
            Some(b) => Some(match present(&dt) {
                Ok(Present::Strings) => self.string_spans(at, b)?,
                Ok(Present::Records(fields)) => match self.record_texts(at, &fields, b, dt.size) {
                    Ok(texts) => Values::Records { elements: hex(b), texts },
                    Err(Fail::Bad(m)) => Values::Invalid { invalid: m.to_string() },
                    Err(Fail::Miss) => return Err(Fail::Miss),
                },
                _ => Values::References {
                    paths: (0..b.len() / 8).map(|k| self.paths.get(&le(b, 8 * k, 8).unwrap_or(UNDEFINED)).cloned().unwrap_or_default()).collect(),
                },
            }),
            None => None,
        };
        Ok(dsc::Dataset {
            datatype: describe(&dt),
            type_hex: hex(&type_message),
            dims: ds.dims.clone(),
            maxdims: ds.maxdims.as_ref().map(|m| m.iter().map(|&v| (v != UNDEFINED).then_some(v)).collect()),
            layout,
            filters: ds.filters.iter().zip(&ds.client_data).map(|(f, cd)| Filter { id: *f, values: cd.clone() }).collect(),
            fill: ds.fill.as_ref().map(|f| hex(f)),
            external,
            chunked,
            storage: Storage { kind, element: None, object: None },
            dimension_scale,
            dimension_list,
            values,
        })
    }

    /// A `DIMENSION_LIST` attribute's message `data` of a dataset of `rank` axes: the count of
    /// scales it attaches to each entry (none when its data is not whole entries), and the scales
    /// of each axis by their addresses (none when it is not a list of object references of one
    /// entry an axis), an axis whose scales do not read none; or that it does not read.
    fn dimension_list(&self, data: &[u8], rank: usize) -> DimensionList {
        let Ok((t, dims, data)) = super::attribute_parts(data) else { return DimensionList::Unread { unread: true } };
        let counts = (data.len() % 16 == 0).then(|| data.chunks(16).map(|e| u32::from_le_bytes([e[0], e[1], e[2], e[3]])).collect::<Vec<_>>());
        let attached = types::parse(&t).is_ok_and(|dt| {
            dt.size == 16 && matches!(&dt.kind, Kind::Vlen { string: false, base, .. } if matches!(base.kind, Kind::Reference { kind: 0 }))
        });
        let scales = (attached && dims == [rank as u64] && data.len() == 16 * rank).then(|| {
            (0..rank)
                .map(|k| {
                    let (n, c, i) = (le(&data, 16 * k, 4).unwrap_or(0), le(&data, 16 * k + 4, 8).unwrap_or(0), le(&data, 16 * k + 12, 4).unwrap_or(0));
                    if n == 0 {
                        return Some(Vec::new());
                    }
                    self.heap(c, i).map(|b| b.chunks_exact(8).map(|a| u64::from_le_bytes(a.try_into().expect("8 bytes"))).collect())
                })
                .collect::<Vec<_>>()
        });
        DimensionList::List { counts, scales }
    }

    /// The strings of a dataset of variable-length strings (its elements' bytes `b`): each one's
    /// (offset, length) in the file, (0, 0) for an empty one, and their count; or why one does not
    /// read.
    fn string_spans(&self, at: u64, b: &[u8]) -> R<Values> {
        let base = self.h.src.base;
        let r = (|| -> R<Vec<u64>> {
            let mut spans = Vec::with_capacity(b.len() / 8);
            for k in 0..b.len() / 16 {
                let (n, c, i) = (le(b, 16 * k, 4)?, le(b, 16 * k + 4, 8)?, le(b, 16 * k + 12, 4)?);
                let (o, len) = if n == 0 || c == 0 || c == UNDEFINED {
                    (0, 0)
                } else {
                    let col = self.heaps.get(&c).ok_or(Fail::Bad(Error::rejected(format!("{}: element {k} names no global heap collection", self.path(at)))))?;
                    let &(o, m) = col.objects.get(&i).ok_or(Fail::Bad(Error::rejected(format!("{}: element {k} names no object of its collection", self.path(at)))))?;
                    if m != n {
                        return super::bad(format!("{}: element {k} is {n} bytes long, its heap object {m}", self.path(at)));
                    }
                    (base + o + 16, n)
                };
                spans.push(o);
                spans.push(len);
            }
            Ok(spans)
        })();
        match r {
            Ok(spans) => Ok(Values::Strings { spans, count: b.len() / 16 }),
            Err(Fail::Bad(m)) => Ok(Values::Invalid { invalid: m.to_string() }),
            // the heaps were read before: a bug, not a reason to record
            Err(Fail::Miss) => Err(Fail::Bad(Error::internal("a string's heap is not read"))),
        }
    }

    /// The texts of each string and reference member of a dataset of records (its elements' bytes
    /// `b`, `size` bytes each), by member in the order `fields` gives them, a fixed-size member's
    /// none: a string's text, a reference's path.
    fn record_texts(&self, at: u64, fields: &[Field], b: &[u8], size: u64) -> R<Vec<Vec<String>>> {
        let size = size as usize;
        let count = if size == 0 { 0 } else { b.len() / size };
        let mut out = Vec::with_capacity(fields.len());
        for (j, f) in fields.iter().enumerate() {
            let mut texts = Vec::new();
            if !matches!(f.kind, FieldKind::Fixed { .. }) {
                for k in 0..count {
                    let v = &b[k * size + f.offset as usize..];
                    let text = match f.kind {
                        FieldKind::Reference => self.paths.get(&le(v, 0, 8)?).cloned().unwrap_or_default(),
                        FieldKind::Text { fixed: Some(pad) } => {
                            let n = fields.get(j + 1).map_or(size as u64, |g| g.offset) - f.offset;
                            match types::fixed_text(&v[..n as usize], pad) {
                                J::String(t) => t,
                                o => o["latin1"].as_str().unwrap_or("").to_string(),
                            }
                        }
                        _ => {
                            let (n, c, i) = (le(v, 0, 4)?, le(v, 4, 8)?, le(v, 12, 4)?);
                            if n == 0 || c == 0 || c == UNDEFINED {
                                String::new()
                            } else {
                                let d = self.heap(c, i).ok_or(Fail::Bad(Error::rejected(format!("{}: record {k} names no global heap object", self.path(at)))))?;
                                utf8_or_latin1(&d)
                            }
                        }
                    };
                    texts.push(text);
                }
            }
            out.push(texts);
        }
        Ok(out)
    }

    fn make_description(&mut self) -> R<()> {
        let sb = self.h.superblock()?;
        let mut objects = Vec::with_capacity(self.order.len());
        for (at, segs) in self.order.clone() {
            objects.push(self.object_json(at, &segs)?);
        }
        self.facts = Some(dsc::File { superblock: sb.version, user_block: self.h.src.base, objects, refined: None });
        Ok(())
    }


    // ---- the IR

    pub fn finish(mut self) -> crate::error::Res<crate::parsed::Parsed<Description>> {
        // a refinement that replaced the parse describes the file in its stead
        if let Some((_, parser)) = self.replaced.take() {
            return parser.finish();
        }
        if self.phase != Phase::Done {
            return Err(Error::internal("the parse is not done"));
        }
        let size = self.h.size();
        let mut facts = self.facts.take().ok_or_else(|| Error::internal("no description"))?;
        // every dataset's storage is described, whatever the room: an output may present any of them
        let must: HashSet<u64> = facts.objects.iter().filter(|o| o.kind == dsc::Kind::Dataset).map(|o| o.address).collect();
        let room = self.room.unwrap_or(self.limit("walk_elements") + size / self.limit("walk_bytes_per_element"));
        let inner = self.extended.as_ref().map(|(_, x)| x.inner()).unwrap_or_default();
        let mut e = Emit { ir: Ir::new(self.h.file_size()).limited(&self.h.limits)?, h: &self.h, chunks_of: HashMap::new(), data_of: HashMap::new(), room, must, rec: Default::default(), inner, grafted: HashMap::new() };
        let sb = self.h.sb.clone().ok_or_else(|| Error::internal("no superblock"))?;
        e.superblock(&sb)?;
        if let Some(ext) = self.extension.take() {
            if let Some(h) = &ext.header {
                let s = e.ir.struct_(0, "superblock_extension", NO_INDEX, 0, None)?;
                e.header(s, h)?;
            }
        }
        let mut order: Vec<u64> = self.order.iter().map(|o| o.0).collect();
        let seen: HashSet<u64> = order.iter().copied().collect();
        let mut rest: Vec<u64> = self.visited.keys().copied().filter(|a| !seen.contains(a)).collect();
        rest.sort_unstable();
        order.extend(rest);
        let objects = e.ir.struct_(0, "objects", NO_INDEX, 0, None)?;
        let mut collections: BTreeMap<u64, Rc<Collection>> = self.heaps.clone();
        let mut structs = Vec::with_capacity(order.len());
        for i in 0..order.len() {
            structs.push(e.ir.struct_(objects, "", i as u64, 0, None)?);
        }
        // the datasets first, whatever the room, then the other objects while it lasts
        let (first, rest): (Vec<usize>, Vec<usize>) = (0..order.len()).partition(|&i| e.must.contains(&order[i]));
        for i in first.into_iter().chain(rest) {
            if e.full() && !e.must.contains(&order[i]) {
                continue;
            }
            let v = &self.visited[&order[i]];
            e.object(structs[i], order[i], v)?;
            for c in &v.collections {
                collections.insert(c.at, c.clone());
            }
        }
        if !collections.is_empty() && !e.full() {
            let g = e.ir.struct_(0, "global_heaps", NO_INDEX, 0, None)?;
            for (k, c) in collections.values().enumerate() {
                if e.full() {
                    break;
                }
                e.collection(g, k as u64, c)?;
            }
        }
        // each dataset's storage element: the struct of its chunks, or its contiguous data
        for o in facts.objects.iter_mut().filter(|o| o.kind == dsc::Kind::Dataset) {
            let at = o.address;
            let Some(Ok(d)) = o.dataset.as_mut() else { continue };
            let el = match d.layout {
                dsc::Layout::Chunked => e.chunks_of.get(&at),
                _ => e.data_of.get(&at),
            };
            if let Some(&el) = el {
                d.storage.element = Some(el);
            }
        }
        let super::walk::Emit { mut ir, rec, data_of, grafted, .. } = e;
        ir.sort_values();
        crate::ir::check::finish(&mut ir)?;
        let em = super::stored::Emitted { order: &order, structs: &structs, rec: &rec, data_of: &data_of };
        let grafts = self.extended.as_ref().map(|(_, x)| x.grafts(&grafted)).unwrap_or_default();
        super::stored::describe(&mut ir, &mut self.h, &em, &self.visited, &self.slots, self.found.as_ref(), &grafts)?;
        // the extension's member of the description, by the refinement's name
        if let Some((name, x)) = &self.extended {
            facts.refined = Some((name, x.description(&grafted)?));
        }
        let stats = crate::parsed::ParseStats::all(self.requests, self.requested, self.rounds);
        Ok(crate::parsed::Parsed { ir, description: Description::Hdf5(Box::new(facts)), stats })
    }
}

impl Lookup for Hdf5 {
    fn heap(&self, collection: u64, index: u64) -> Option<Vec<u8>> {
        let col = self.heaps.get(&collection)?;
        let &(o, n) = col.objects.get(&index)?;
        self.h.src.get(o + 16, n).map(|b| b.to_vec())
    }
    fn path(&self, address: u64) -> Option<String> {
        self.paths.get(&address).cloned()
    }
}

/// The global heap collections that `count` values of `dt` in `data` name: those of
/// variable-length strings, also as compound members.
fn vlen_collections(dt: &Dt, count: usize, data: &[u8], out: &mut BTreeSet<u64>) {
    let w = dt.size as usize;
    let mut offsets = Vec::new();
    fn find(dt: &Dt, base: usize, offsets: &mut Vec<usize>) {
        match &dt.kind {
            Kind::Vlen { string: true, .. } => offsets.push(base),
            Kind::Vlen { base: of, .. } if matches!(of.kind, Kind::Reference { kind: 0 }) => offsets.push(base),
            Kind::Compound(m) => m.iter().for_each(|m| find(&m.dt, base + m.offset as usize, offsets)),
            _ => {}
        }
    }
    find(dt, 0, &mut offsets);
    if offsets.is_empty() {
        return;
    }
    for k in 0..count {
        for &o in &offsets {
            let at = k * w + o;
            if let (Ok(n), Ok(c)) = (le(data, at, 4), le(data, at + 4, 8)) {
                if n > 0 && c != 0 && c != UNDEFINED {
                    out.insert(c);
                }
            }
        }
    }
}

/// The bytes, to their first NUL, of the object's fixed-length string attribute `name`.
fn fixed_attribute(attrs: &super::Attrs, name: &[u8]) -> Option<Vec<u8>> {
    let a = attrs.list.iter().find(|a| a.name == name)?;
    let (t, _, data) = super::attribute_parts(&a.data).ok()?;
    let dt = types::parse(&t).ok()?;
    if !matches!(dt.kind, Kind::Str { .. }) {
        return None;
    }
    Some(data.split(|&b| b == 0).next().unwrap_or(&[]).to_vec())
}

/// An external link's value: a version and flags byte, then the file's name and the object's
/// path, each NUL-terminated.
fn external_value(v: &[u8]) -> (Option<Text>, Option<Text>) {
    let mut parts = v.get(1..).unwrap_or(&[]).split(|&c| c == 0);
    let file = parts.next().map(Text::of);
    let path = parts.next().map(Text::of);
    (file, path)
}

/// HDF5's byte shuffle undone: `b` holds each element's k-th bytes together, for k in turn.
fn unshuffle(b: &[u8], size: usize) -> Vec<u8> {
    if size <= 1 || b.len() < size {
        return b.to_vec();
    }
    let n = b.len() / size;
    let mut out = b.to_vec();
    for i in 0..n {
        for k in 0..size {
            out[i * size + k] = b[k * n + i];
        }
    }
    out
}

/// Places a chunk's elements (`size` bytes each, row-major over `chunk`) at grid coordinates
/// `coords` into `out`, the dataset's elements row-major over `dims`; elements past the
/// dataset's edge are dropped.
fn place(out: &mut [u8], b: &[u8], coords: &[u64], chunk: &[u64], dims: &[u64], size: usize) {
    let rank = dims.len();
    if rank == 0 {
        let n = size.min(out.len()).min(b.len());
        out[..n].copy_from_slice(&b[..n]);
        return;
    }
    let total = super::product(chunk) as usize;
    let mut idx = vec![0u64; rank];
    for k in 0..total {
        let mut rem = k as u64;
        for d in (0..rank).rev() {
            idx[d] = rem % chunk[d];
            rem /= chunk[d];
        }
        let mut flat = 0u64;
        let mut inside = true;
        for d in 0..rank {
            let g = coords[d] * chunk[d] + idx[d];
            if g >= dims[d] {
                inside = false;
                break;
            }
            flat = flat * dims[d] + g;
        }
        if inside {
            let (o, s) = (flat as usize * size, k * size);
            if o + size <= out.len() && s + size <= b.len() {
                out[o..o + size].copy_from_slice(&b[s..s + size]);
            }
        }
    }
}

/// RFC 1950's Adler-32.
fn adler32(b: &[u8]) -> u32 {
    let (mut a, mut c) = (1u32, 0u32);
    for run in b.chunks(5552) {
        for &x in run {
            a += x as u32;
            c += a;
        }
        a %= 65521;
        c %= 65521;
    }
    c << 16 | a
}

/// How a dataset whose elements the description decodes is presented (formats/hdf5/spec.md §8.7
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#87-the-description>): one of
/// variable-length strings, object references or records, of no external files, held in as many
/// bytes as its elements, compact, contiguous, or chunked with only the filters the parser undoes
/// (Fletcher32 last) and its edge chunks whole; else None.
fn decodable(external: bool, ds: &Dataset, dt: &Dt) -> Option<Present> {
    let p = present(dt).ok().filter(|p| matches!(p, Present::Strings | Present::References | Present::Records(_)))?;
    let bytes = super::product(&ds.dims).saturating_mul(dt.size as u128);
    let k = ds.filters.len();
    let held = match ds.layout {
        Layout::Compact => ds.compact.1.len() as u128 == bytes,
        Layout::Contiguous => ds.contiguous.0.is_none() || ds.contiguous.1 as u128 == bytes,
        Layout::Chunked => !ds.raw_edges && ds.filters.iter().enumerate().all(|(i, &f)| READABLE.contains(&f) && (f != FLETCHER32 || i + 1 == k)),
        _ => false,
    };
    (!external && held).then_some(p)
}

impl crate::Parser for Hdf5 {
    type Description = Description;
    fn new(size: u64) -> Self {
        Hdf5::new(size)
    }
    fn step(&mut self) -> crate::error::Res<Step> {
        Hdf5::step(self)
    }
    fn feed(&mut self, offset: u64, data: Vec<u8>) {
        Hdf5::feed(self, offset, data)
    }
    fn finish(self) -> crate::error::Res<crate::parsed::Parsed<Description>> {
        Hdf5::finish(self)
    }
    /// The caller's limits on the IR the parse emits, and on a refinement's, before it begins.
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.h.limits = limits.clone();
        self.rules = rules::bound("hdf5", limits);
        Ok(())
    }
    /// A run of the HDF5 profile its caller named reads the file as HDF5's: no refinement's claim
    /// counts (`Refining::Named`). A run that requires a refinement (H5J's) keeps requiring it.
    fn named(&mut self) {
        if self.refining == Refining::Any {
            self.refining = Refining::Named;
        }
    }
    /// The refinement that replaced the parse, or that extends it; None for the HDF5 profile's own.
    fn chosen(&self) -> Option<&'static str> {
        self.replaced.as_ref().map(|r| r.0).or(self.extended.as_ref().map(|x| x.0))
    }
}

/// The HDF5 profile's file run (formats/hdf5/spec.md).
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = Description;
    /// The HDF5 signature at offset 0.
    fn detect(&self, head: &[u8]) -> bool {
        head.len() >= 8 && &head[..8] == super::SIGNATURE
    }
    /// A superblock after a user block.
    fn detect_late(&self, head: &[u8]) -> bool {
        super::user_block(head).is_some()
    }
    fn parser(&self, size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::of::<Hdf5>(size)
    }
}

#[cfg(test)]
mod tests {
    /// The budget of rounds is one the source model names, which a caller sets.
    #[test]
    fn the_rounds_budget_is_the_model_s() {
        assert!(crate::limits::Limits::new([(super::MAX_ROUNDS, 1)]).is_ok());
    }
}
