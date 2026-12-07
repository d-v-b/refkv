//! A store run (design/IR.md §4
//! <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>): a store format's
//! parser and the object reads it asks for, sans-IO. The host lists the store (S3
//! `ListObjectsV2` or a directory walk, under the reader policy) and gives the listing to
//! [`StoreRun::new`], which builds the IR's directories and objects ([`Ir::listing`]); then
//! the host loops `poll()` (the object reads to make now, concurrently, at most the host's
//! connections at a time), `complete()` (each one's bytes), until `poll()` gives None; then
//! `finish()` or `into_output()`.
//!
//! **The layouts' reads.** Once the parser is done, the run finishes its IR and description and
//! asks the layouts what they copy or sample ([`crate::layouts::reads`]), as a file run does: those
//! ranges, by virtual offset, are its last batch. A parse that refkv's convention or a layout
//! refuses is still the run's parse, which `finish` gives: its output gives the refusal
//! ([`Read::refused`]), so a host that only parses (`refkv.build.read`) reads it.
//!
//! **Batches.** A parser asks for a batch of reads at a time: (object, offset, length) ranges,
//! a whole document being `(object, 0, size)`. A store format reads its documents in as few
//! batches as its structure allows (a Zarr v2 store's every `.zarray`, `.zgroup` and
//! `.zattrs` in one, since the listing names them all), so the reads of a batch run
//! concurrently, as #37's prefetch of documents does today. An object's ranges of a batch, merged
//! when at most 4 KiB apart (amplification at most 4), are its spans, each a range request (a
//! whole object is one), in requests of at most 16 spans, which the host makes concurrently, so
//! that far apart ranges of one object (a GRIB file's message heads) are read at once. Objects
//! are never merged: each is its own URL.
//!
//! **Held objects.** The run keeps the bytes of every object its parser read whole; when the parser
//! is done, every object it gave children (a held object) takes them ([`Ir::hold_all`]), so the
//! mirror rebuilds it. A held object the run did not read whole is an error of the parser.
//!
//! **Budget.** Requests at most `2^20 + 4 × objects`, bytes at most `2^24 + 2 × Z` (Z the
//! listed sizes' sum); a range outside its object is refused.

use crate::limits::Limits;
use crate::error::{Error, Res};
use crate::ir::Ir;
use crate::out::Chunking;
use crate::parse::store::{StoreParser, StoreStep};
use crate::parsed::AnyDescription;
use serde_json::{json, Value as J};
use std::sync::Arc;
use std::collections::HashMap;

/// The most spans of one object a request holds (the hosts read a request's spans in turn, and
/// its requests concurrently).
const SPANS_PER_REQUEST: usize = 16;

// The formats of store runs, and how a store's keys choose one, are the input side's
// (`crate::formats`); hosts name them here.
pub use crate::formats::{ChosenBy, StoreFormat, NOT_CHOSEN};

/// What a store run read for the layouts, apart from the IR and the description: the bytes of the
/// ranges they copy or sample (`layouts::reads`), by (virtual offset, length); the parser's counts
/// (`StoreParser::counts`), their `batches` with the layouts' batch; and the chunking the run read
/// them for, which the layouts cut with; and the refusal of refkv's convention or a layout, if
/// one refused the parse, which its output gives (`store_output`).
#[derive(Clone, Debug, Default)]
pub struct Read {
    pub copied: crate::project::Copied,
    pub counts: J,
    pub chunking: Chunking,
    pub refused: Option<Error>,
}

/// One request: object `object` (its key `key`), the spans (start, end) to read of it.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectRequest {
    pub object: usize,
    pub key: String,
    pub spans: Vec<(u64, u64)>,
}

#[derive(Default, Debug, Clone)]
pub struct StoreStats {
    pub objects: u64,
    pub batches: u64,
    pub ranges: u64,
    pub asked: u64,
    pub requests: u64,
    pub spans: u64,
    pub bytes: u64,
}

/// What a run's layouts copy or sample of its parse, by (virtual offset, length): `layouts::reads`.
type Reads = fn(&crate::layouts::Input, &Chunking) -> Res<Vec<(u64, u64)>>;

/// A store parser's finished parse, which the run keeps until it is finished itself: its IR and
/// description, its profile, and its counts.
struct Held {
    ir: Ir,
    description: Box<dyn AnyDescription>,
    profile: &'static str,
    counts: J,
}

/// The gap (bytes) below which two ranges of one object are one span, and the amplification cap.
const GAP: u64 = 4 << 10;
const CAP: f64 = 4.0;

pub struct StoreRun {
    pub format: StoreFormat,
    keys: Vec<(String, u64)>,
    objects: Vec<u32>,
    parser: Option<Box<dyn StoreParser>>,
    asked: Vec<(usize, u64, u64)>,
    round: Vec<ObjectRequest>,
    got: Vec<Option<Vec<Vec<u8>>>>,
    whole: HashMap<usize, Vec<u8>>,
    read_any: Vec<bool>,
    concurrency: usize,
    /// the requests and the bytes the run may read: the limits `requests` and `bytes_read` the
    /// caller set, else defaults that grow with each object found
    reads_limit: u64,
    bytes_limit: u64,
    /// the limits the caller set
    limits: Limits,
    pub stats: StoreStats,
    done: bool,
    ignored: Vec<String>,
    /// the keys the parser asked the host to probe, not yet answered (`found`)
    probes: Vec<String>,
    answered: usize,
    /// the keys probed so far, at most `beside::MAX_FILES` (the limit `files`)
    probed: u64,
    /// the keys of the objects so far
    known: std::collections::HashSet<String>,
    /// the keys the host may be asked to probe ([`StoreRun::scope`]); None: every key
    scope: Option<Vec<String>>,
    /// for each probe of the pending batch, whether it is outside the scope (the run answers it)
    outside: Vec<bool>,
    /// how the layouts cut the store's arrays, from the run's start
    chunking: Chunking,
    reads: Reads,
    /// the profile the parser chose, once it is finished
    chosen: Option<&'static str>,
    /// the refinement of the format the caller named (`refinement`), which a rejection names
    naming: Option<&'static str>,
    /// the objects read whole before the run (`seed`), from which their reads are served
    seeded: HashMap<usize, Vec<u8>>,
    /// the parser's parse once it is done, or its error, which `finish` gives
    held: Option<Res<Held>>,
    /// the batch is the layouts': the virtual offset of each of its ranges, in the order asked
    copying: Option<Vec<u64>>,
    copied: crate::project::Copied,
    /// the refusal of refkv's convention or a layout, when one refused the parse (`Read::refused`)
    refused: Option<Error>,
}

impl StoreRun {
    /// A run over the listing `keys` (relative keys, sizes). `concurrency`: the requests the
    /// host makes at a time (it shares a large object's spans among them).
    /// The run has the convention's chunking (`Chunking::default`).
    pub fn new(format: StoreFormat, keys: Vec<(String, u64)>, concurrency: usize) -> Res<StoreRun> {
        Self::with_chunking(format, keys, concurrency, Chunking::default())
    }

    /// `new`, for a run whose layouts cut the store's arrays as `chunking` says: it reads the
    /// ranges they copy, and its output is cut so.
    pub fn with_chunking(format: StoreFormat, keys: Vec<(String, u64)>, concurrency: usize, chunking: Chunking) -> Res<StoreRun> {
        Self::with_limits(format, keys, concurrency, chunking, &Limits::default())
    }

    /// `with_chunking`, for a caller that sets limits of the budget (`crate::limits`): the
    /// listing's IR and each IR the parser builds have them, and a store that passes one is
    /// refused naming it.
    pub fn with_limits(format: StoreFormat, keys: Vec<(String, u64)>, concurrency: usize, chunking: Chunking, limits: &Limits) -> Res<StoreRun> {
        Self::build(format, keys, concurrency, chunking, limits, crate::layouts::reads, &|ir, objects, keys| format.store().parser(ir, objects, keys))
    }

    /// A run of the parser `make` gives (for the listing's IR, its objects and keys), as `format`,
    /// with the convention's chunking. Its description need not be the format's, so no layout is
    /// asked what it reads.
    #[allow(clippy::type_complexity)]
    pub fn with(format: StoreFormat, keys: Vec<(String, u64)>, concurrency: usize,
                make: &dyn Fn(Ir, Vec<u32>, &[(String, u64)]) -> crate::ir::Res<Box<dyn StoreParser>>) -> Res<StoreRun> {
        Self::build(format, keys, concurrency, Chunking::default(), &Limits::default(), |_, _| Ok(Vec::new()), make)
    }

    #[allow(clippy::type_complexity)]
    fn build(format: StoreFormat, keys: Vec<(String, u64)>, concurrency: usize, chunking: Chunking, limits: &Limits, reads: Reads,
             make: &dyn Fn(Ir, Vec<u32>, &[(String, u64)]) -> crate::ir::Res<Box<dyn StoreParser>>) -> Res<StoreRun> {
        let mut ir = Ir::new_store().limited(limits)?;
        let objects = ir.listing(&keys)?;
        let mut parser = make(ir, objects.clone(), &keys)?;
        parser.limits(limits)?;
        let (reads_limit, bytes_limit) = read_limits(&keys, limits);
        Ok(StoreRun {
            format,
            known: keys.iter().map(|k| k.0.clone()).collect(),
            read_any: vec![false; keys.len()],
            reads_limit,
            bytes_limit,
            limits: limits.clone(),
            keys,
            objects,
            parser: Some(parser),
            asked: Vec::new(),
            round: Vec::new(),
            got: Vec::new(),
            whole: HashMap::new(),
            concurrency: concurrency.max(1),
            stats: StoreStats::default(),
            done: false,
            ignored: Vec::new(),
            probes: Vec::new(),
            answered: 0,
            probed: 0,
            scope: None,
            outside: Vec::new(),
            chunking,
            reads,
            chosen: None,
            naming: None,
            seeded: HashMap::new(),
            held: None,
            copying: None,
            copied: Default::default(),
            refused: None,
        })
    }

    /// How the run's layouts cut the store's arrays.
    pub fn chunking(&self) -> Chunking {
        self.chunking
    }

    /// The scope of the input (spec/zarrify.md §1.9
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>,
    /// **Scope**), before the first poll: the keys besides the listing's the host may be asked to
    /// probe, each a key or a directory's key followed by `/` (every key below it); none, the
    /// listing's objects alone. A run without a scope probes any key. A probed key outside it is
    /// not given to the host: the run answers it absent when the profile calls it optional
    /// ([`StoreParser::optional`]), and rejects the input otherwise, `out of scope: the input
    /// names the file "<key>"`, as it does a key the host found by listing (**Case**) outside it.
    pub fn scope(&mut self, within: Vec<String>) -> Res<()> {
        if self.stats.batches > 0 || self.done {
            return Err(Error::internal("the scope given after the first poll"));
        }
        for e in &within {
            let key = e.strip_suffix('/').unwrap_or(e);
            if key.is_empty() || key.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
                return Err(Error::internal(format!("the scope's {e:?} is not a key or a directory's")));
            }
        }
        self.scope = Some(within);
        Ok(())
    }

    /// Whether the key `key` is in the scope.
    fn within(&self, key: &str) -> bool {
        self.scope.as_ref().is_none_or(|w| w.iter().any(|e| e == key || (e.ends_with('/') && key.starts_with(e.as_str()))))
    }

    /// The caller wants the store's stored arrays described in full, before the first poll
    /// (`StoreParser::describe_in_full`): the parser may read what only that description needs.
    pub fn describe(&mut self) -> Res<()> {
        if self.stats.batches > 0 || self.done {
            return Err(Error::internal("the stored arrays asked for after the first poll"));
        }
        self.parser.as_mut().ok_or_else(|| Error::internal("no parser"))?.describe_in_full();
        Ok(())
    }

    /// The caller named the run's profile, before the first poll (`StoreParser::named`;
    /// spec/zarrify.md §1.7
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>): a
    /// container's run then reads the store as the container's, and becomes no run of a
    /// specialization of it.
    pub fn named(&mut self) -> Res<()> {
        if self.stats.batches > 0 || self.done {
            return Err(Error::internal("the profile named after the first poll"));
        }
        self.parser.as_mut().ok_or_else(|| Error::internal("no parser"))?.named();
        Ok(())
    }

    /// The caller named the refinement `profile` of the run's format, which a detector chose
    /// (`crate::run::choose::StoreChooser`) or the caller asked for, before the first poll
    /// (`StoreParser::refinement`; spec/zarrify.md §1.7
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>): the
    /// run reads the store as that refinement's, and rejects one the refinement's test does not
    /// claim.
    pub fn refinement(&mut self, profile: &str) -> Res<()> {
        if self.stats.batches > 0 || self.done {
            return Err(Error::internal("the profile named after the first poll"));
        }
        if crate::formats::refinements::chosen_by(profile) != Some(self.format.name()) {
            return Err(Error::internal(format!("{profile} is no refinement of {}", self.format.name())));
        }
        let name = self.parser.as_mut().ok_or_else(|| Error::internal("no parser"))?.refinement(profile)?;
        self.naming = Some(name);
        Ok(())
    }

    /// An object the host read whole before the run, such as a document a detector read
    /// (`crate::run::choose::StoreChooser::into_read`), given before the first poll: a read of it
    /// is served from these bytes, with no request. It counts in the run's counts as a request of
    /// the object, as the run's own reads count.
    pub fn seed(&mut self, key: &str, data: Vec<u8>) -> Res<()> {
        if self.stats.batches > 0 || self.done {
            return Err(Error::internal("an object seeded after the first poll"));
        }
        let k = self.keys.iter().position(|(name, _)| name == key)
            .ok_or_else(|| Error::internal(format!("{key}, seeded, is not listed")))?;
        let size = self.keys[k].1;
        if data.len() as u64 != size {
            return Err(Error::Failed(format!("{key}: the bytes seeded are not its {size}")));
        }
        if self.seeded.contains_key(&k) {
            return Ok(());
        }
        if !self.read_any[k] {
            self.read_any[k] = true;
            self.stats.objects += 1;
        }
        self.stats.requests += 1;
        self.stats.spans += 1;
        self.stats.bytes += size;
        if self.stats.requests > self.reads_limit {
            return Err(Error::over("requests", format!("more than {} object reads", self.reads_limit)));
        }
        if self.stats.bytes > self.bytes_limit {
            return Err(Error::over("bytes_read", format!("more than {} bytes read", self.bytes_limit)));
        }
        self.whole.insert(k, data.clone());
        self.seeded.insert(k, data);
        Ok(())
    }

    /// The keys the listing ignores (spec/zarrify.md §1.4
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>), which are
    /// not objects of the IR, given before the first poll: `keys`, the relative keys of the
    /// ignored objects the store reader recorded, and `folders`, those of the empty objects
    /// whose keys end in `/` (each with its `/`), which are not recorded. The parser is told
    /// the folders before its first step ([`StoreParser::folders`]: a SAFE directory's empty
    /// `d/` objects are its directories); the description carries the recorded keys (`ignored`, in the
    /// order of their UTF-8 bytes) to the output, which records them on `refkv_source`'s source
    /// metadata ([`crate::project::source::write`]).
    pub fn ignore(&mut self, keys: Vec<String>, folders: Vec<String>) -> Res<()> {
        if self.stats.batches > 0 || self.done {
            return Err(Error::internal("the ignored keys given after the first poll"));
        }
        let mut keys = keys;
        keys.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        let p = self.parser.as_mut().ok_or_else(|| Error::internal("no parser"))?;
        p.folders(&folders);
        p.ignored(&keys);
        self.ignored = keys;
        Ok(())
    }

    /// The profile the run's store is decided to be so far (the format's own until its parser
    /// decides otherwise), which a rejection names: a host asks it after the last poll, before
    /// the output, whose checks are that profile's.
    pub fn profile(&self) -> &'static str {
        self.parser.as_ref().map_or(self.chosen, |p| p.chosen()).or(self.naming).unwrap_or(self.format.profile())
    }

    /// The requests to make now, concurrently; None when the parser is done and the layouts'
    /// reads are made. An empty list is a batch of probes ([`StoreRun::probes`]): the host answers
    /// each with [`StoreRun::found`], then polls again.
    pub fn poll(&mut self) -> Res<Option<Vec<ObjectRequest>>> {
        loop {
            let got = self.step()?;
            // (a batch of empty ranges alone is an empty list too, with no probes)
            if got.as_ref().is_none_or(|g| !g.is_empty()) || self.probes.is_empty() {
                return Ok(got);
            }
            // a batch of probes: those outside the scope are the run's to answer, and the host is
            // given the batch only when one is in it
            let p = self.parser.as_ref().ok_or_else(|| Error::internal("no parser"))?;
            self.outside = self.probes.iter().map(|k| !self.within(k)).collect();
            if let Some((k, _)) = self.probes.iter().zip(&self.outside).find(|&(k, &o)| o && !p.optional(k)) {
                return Err(Error::OutOfScope { key: k.clone() });
            }
            self.skip()?;
            if self.answered < self.probes.len() {
                return Ok(got);
            }
        }
    }

    /// One step of [`StoreRun::poll`].
    fn step(&mut self) -> Res<Option<Vec<ObjectRequest>>> {
        if self.done {
            return Ok(None);
        }
        if self.answered < self.probes.len() {
            return Err(Error::Internal("poll before every probe of the batch was answered".into()));
        }
        self.probes.clear();
        self.outside.clear();
        self.answered = 0;
        loop {
            // a batch is pending until served, even one of empty ranges only (no request)
            if !self.round.is_empty() || !self.asked.is_empty() {
                if self.got.iter().any(|g| g.is_none()) {
                    return Err(Error::Internal("poll before every request of the batch completed".into()));
                }
                self.serve()?;
                if self.parser.is_none() {
                    self.done = true;
                    return Ok(None);
                }
            }
            let p = self.parser.as_mut().ok_or_else(|| Error::internal("no parser"))?;
            return match p.step()? {
                StoreStep::Done => {
                    self.held = Some(self.close());
                    let ranges = match self.layouts_read() {
                        Ok(ranges) => ranges,
                        // the parse stands, and its output gives the refusal
                        Err(e @ (Error::Rejected(_) | Error::Budget(..))) => {
                            self.refused = Some(e);
                            Vec::new()
                        }
                        Err(e) => return Err(e),
                    };
                    if ranges.is_empty() {
                        self.done = true;
                        return Ok(None);
                    }
                    self.begin(ranges)?;
                    if self.served_seeded() {
                        continue;
                    }
                    Ok(Some(self.round.clone()))
                }
                StoreStep::Read(ranges) => {
                    self.begin(ranges)?;
                    if self.served_seeded() {
                        continue;
                    }
                    Ok(Some(self.round.clone()))
                }
                StoreStep::Probe(keys) => {
                    if keys.is_empty() {
                        return Err(Error::internal("a batch of no probes"));
                    }
                    let mut seen: std::collections::HashSet<&str> = self.keys.iter().map(|k| k.0.as_str()).collect();
                    for k in &keys {
                        if k.is_empty() || k.split('/').any(|s| s.is_empty() || s == "." || s == "..") || !seen.insert(k.as_str()) {
                            return Err(Error::internal(format!("the probed key {k:?} is listed already, or is not a key")));
                        }
                    }
                    self.probed += keys.len() as u64;
                    let most = self.limits.or("files", crate::parse::beside::MAX_FILES);
                    if self.probed > most {
                        return Err(Error::over("files", format!("the input names more than {most} files")));
                    }
                    self.stats.batches += 1;
                    self.outside = vec![false; keys.len()];
                    self.probes = keys;
                    self.answered = 0;
                    Ok(Some(Vec::new()))
                }
            };
        }
    }

    /// Whether the batch just begun is served from seeded objects alone, with no request: its
    /// ranges are then fed at once.
    fn served_seeded(&self) -> bool {
        self.round.is_empty() && self.asked.iter().any(|(k, _, _)| self.seeded.contains_key(k))
    }

    /// The keys of the pending batch of probes the host answers, in order: those in the scope.
    pub fn probes(&self) -> Vec<String> {
        self.probes.iter().zip(&self.outside).filter(|&(_, &o)| !o).map(|(k, _)| k.clone()).collect()
    }

    /// The answer to the next probe of the batch (in order): the key's size when it exists,
    /// None when it does not. A found key becomes an object of the run, its reads budgeted
    /// like a listed one's.
    pub fn found(&mut self, size: Option<u64>) -> Res<()> {
        self.answer(size, None)?;
        self.skip()
    }

    /// Answers absent the probes outside the scope that come next in the batch.
    fn skip(&mut self) -> Res<()> {
        while self.outside.get(self.answered) == Some(&true) {
            self.answer(None, None)?;
        }
        Ok(())
    }

    /// The answer to the next probe of the batch when the host found it at another key, by listing
    /// (spec/zarrify.md §1.9
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>,
    /// **Case**): `key` is the object's key, which may be an object of the run already.
    pub fn found_as(&mut self, size: u64, key: &str) -> Res<()> {
        if key.is_empty() || key.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
            return Err(Error::internal(format!("the key {key:?} a probe was found at is not a key")));
        }
        if !self.within(key) {
            return Err(Error::OutOfScope { key: key.to_string() });
        }
        self.answer(Some(size), Some(key))?;
        self.skip()
    }

    fn answer(&mut self, size: Option<u64>, at: Option<&str>) -> Res<()> {
        let k = self.answered;
        if k >= self.probes.len() {
            return Err(Error::Internal("a probe answered that was not asked".into()));
        }
        let written = self.probes[k].clone();
        self.answered += 1;
        let key = at.map_or_else(|| written.clone(), str::to_string);
        let index = self.keys.len();
        let p = self.parser.as_mut().ok_or_else(|| Error::internal("no parser"))?;
        if key != written {
            p.resolved(&written, &key)?;
        }
        if size.is_some() && self.known.contains(&key) {
            return Ok(());
        }
        let e = p.found(&key, index, size)?;
        if let (Some(size), Some(e)) = (size, e) {
            self.known.insert(key.clone());
            self.keys.push((key, size));
            self.objects.push(e);
            self.read_any.push(false);
            if self.limits.get("requests").is_none() {
                self.reads_limit += 4;
            }
            if self.limits.get("bytes_read").is_none() {
                self.bytes_limit = self.bytes_limit.saturating_add(size.saturating_mul(2));
            }
        }
        Ok(())
    }

    fn begin(&mut self, ranges: Vec<(usize, u64, u64)>) -> Res<()> {
        if ranges.is_empty() {
            return Err(Error::internal("a batch of no reads"));
        }
        let mut by: std::collections::BTreeMap<usize, Vec<(u64, u64)>> = Default::default();
        for &(k, o, n) in &ranges {
            let (key, size) = self.keys.get(k).ok_or_else(|| Error::internal(format!("a read of object {k}, which the listing has not")))?;
            if o.checked_add(n).is_none_or(|e| e > *size) {
                return Err(Error::rejected(format!("{key}: a read of [{o}, {}) outside its {size} bytes", o.saturating_add(n))));
            }
            by.entry(k).or_default().push((o, n));
            self.stats.asked += n;
        }
        self.stats.batches += 1;
        self.stats.ranges += ranges.len() as u64;
        self.asked = ranges;
        self.round.clear();
        for (k, rs) in by {
            // an object seeded whole is served from its bytes (`serve`)
            if self.seeded.contains_key(&k) {
                continue;
            }
            let spans = crate::run::plan::plan_spans(&rs, GAP, CAP, self.concurrency);
            if spans.is_empty() {
                continue;
            }
            if !self.read_any[k] {
                self.read_any[k] = true;
                self.stats.objects += 1;
            }
            self.stats.spans += spans.len() as u64;
            self.stats.bytes += spans.iter().map(|s| s.1 - s.0).sum::<u64>();
            // an object's spans in requests of at most SPANS_PER_REQUEST, which the host makes
            // concurrently: a GRIB file's message heads, megabytes apart, are read at once (a
            // fixed count, not the host's concurrency, so that every host makes the same requests)
            for group in spans.chunks(SPANS_PER_REQUEST) {
                self.stats.requests += 1;
                self.round.push(ObjectRequest { object: k, key: self.keys[k].0.clone(), spans: group.to_vec() });
            }
        }
        if self.stats.requests > self.reads_limit {
            return Err(Error::over("requests", format!("more than {} object reads", self.reads_limit)));
        }
        if self.stats.bytes > self.bytes_limit {
            return Err(Error::over("bytes_read", format!("more than {} bytes read", self.bytes_limit)));
        }
        self.got = vec![None; self.round.len()];
        Ok(())
    }

    /// The spans of request `k` of the last poll (none: no such request).
    pub fn round_spans(&self, k: usize) -> Vec<(u64, u64)> {
        self.round.get(k).map(|q| q.spans.clone()).unwrap_or_default()
    }

    /// Request `k` of the last poll: each span's bytes.
    pub fn complete(&mut self, k: usize, parts: Vec<Vec<u8>>) -> Res<()> {
        let q = self.round.get(k).ok_or_else(|| Error::Internal(format!("no request {k}")))?;
        if parts.len() != q.spans.len() || parts.iter().zip(&q.spans).any(|(p, s)| p.len() as u64 != s.1 - s.0) {
            return Err(Error::Failed(format!("{}: the bytes given are not those of the spans asked", q.key)));
        }
        self.got[k] = Some(parts);
        Ok(())
    }

    /// Feeds the batch's ranges from the spans read, and keeps the objects read whole; the layouts'
    /// batch, once the parser is finished, is kept for them.
    fn serve(&mut self) -> Res<()> {
        let round = std::mem::take(&mut self.round);
        let got = std::mem::take(&mut self.got);
        let mut spans: HashMap<usize, Vec<((u64, u64), Vec<u8>)>> = HashMap::new();
        for (q, parts) in round.into_iter().zip(got) {
            let size = self.keys[q.object].1;
            let parts = parts.unwrap();
            if self.parser.is_some() && q.spans.len() == 1 && q.spans[0] == (0, size) {
                self.whole.insert(q.object, parts[0].clone());
            }
            spans.entry(q.object).or_default().extend(q.spans.into_iter().zip(parts));
        }
        for (k, _, _) in &self.asked {
            if let Some(b) = self.seeded.get(k) {
                spans.entry(*k).or_insert_with(|| vec![((0, b.len() as u64), b.clone())]);
            }
        }
        let copying = self.copying.take();
        for (i, (k, o, n)) in std::mem::take(&mut self.asked).into_iter().enumerate() {
            let data: &[u8] = if n == 0 {
                &[]
            } else {
                let (s, b) = spans[&k].iter().find(|(s, _)| s.0 <= o && o + n <= s.1).ok_or_else(|| Error::internal("a range no span holds"))?;
                &b[(o - s.0) as usize..(o - s.0 + n) as usize]
            };
            match (&copying, self.parser.as_mut()) {
                (Some(at), _) => {
                    self.copied.insert((at[i], n), data.to_vec());
                }
                (None, Some(p)) => p.feed(k, o, data),
                (None, None) => return Err(Error::internal("no parser")),
            }
        }
        Ok(())
    }

    /// The parser's parse, finished: the IR (its held objects holding their bytes), the
    /// description, its profile and its counts.
    fn close(&mut self) -> Res<Held> {
        let p = self.parser.take().ok_or_else(|| Error::internal("no parser"))?;
        let whole = std::mem::take(&mut self.whole);
        let counts = p.counts();
        self.chosen = p.chosen();
        let profile = match self.chosen {
            Some(c) if crate::formats::refinements::chosen_by(c).unwrap_or(c) == self.format.name() => c,
            Some(c) => return Err(Error::internal(format!("{c} is no profile of {}'s family", self.format.name()))),
            None => self.format.profile(),
        };
        let (mut ir, mut description) = p.finish()?;
        // the keys the listing ignored are the description's `ignored`, as a host sees it, and
        // `unlisted` gives them, whatever its parser kept of them
        if !self.ignored.is_empty() {
            description = Box::new(Listed { description, ignored: self.ignored.clone() });
        }
        ir.sort_values();
        let kids = ir.has_children();
        // objects that hold bytes already (the parser's) need no whole read
        let mut want = Vec::new();
        for (k, &o) in self.objects.iter().enumerate() {
            let ou = o as usize;
            if !ir.held(&kids, ou) || ir.value_bytes(o).is_some() {
                continue;
            }
            want.push((k, o));
        }
        let mut held = Vec::with_capacity(want.len());
        for (k, o) in want {
            let b = whole.get(&k).ok_or_else(|| Error::internal(format!("the held object {:?} was not read whole", self.keys[k].0)))?;
            held.push((o, b.as_slice()));
        }
        ir.hold_all(held)?;
        Ok(Held { ir, description, profile, counts })
    }

    /// The ranges the layouts read of the parse ([`crate::layouts::reads`]), as ranges of its
    /// objects: none when the parser failed to finish, which `finish` gives.
    fn layouts_read(&mut self) -> Res<Vec<(usize, u64, u64)>> {
        let Some(Ok(h)) = &self.held else { return Ok(Vec::new()) };
        let input = crate::layouts::Input { origin: crate::layouts::Origin::Store(self.format), ir: &h.ir, description: &*h.description };
        let mut ranges = (self.reads)(&input, &self.chunking)?;
        if ranges.is_empty() {
            return Ok(Vec::new());
        }
        ranges.sort_unstable();
        ranges.dedup();
        let sources = h.ir.sources();
        let index: HashMap<u32, usize> = self.objects.iter().enumerate().map(|(k, &o)| (o, k)).collect();
        let mut asked = Vec::with_capacity(ranges.len());
        for &(at, n) in &ranges {
            let (o, base) = sources.at(&h.ir, at).ok_or_else(|| Error::internal("a layout's range in no object"))?;
            let k = index.get(&o).ok_or_else(|| Error::internal("a layout's range in an unknown object"))?;
            asked.push((*k, at - base, n));
        }
        self.copying = Some(ranges.into_iter().map(|r| r.0).collect());
        Ok(asked)
    }

    /// The IR (its held objects holding their bytes), the description, the profile decided, the
    /// run's counts, and what the run read for the layouts ([`Read`]), which `store_output` takes
    /// with them.
    pub fn finish(mut self) -> Res<StoreParsed> {
        if !self.done {
            return Err(Error::Internal("the run is not done".into()));
        }
        let stats = self.stats_json();
        let Held { ir, description, profile, mut counts } = self.held.take().ok_or_else(|| Error::internal("no parse"))??;
        // a parser counts its own batches, and the layouts' is the run's
        if !self.copied.is_empty() && let Some(n) = counts.get("batches").and_then(J::as_u64) {
            counts["batches"] = json!(n + 1);
        }
        let read = Read { copied: self.copied, counts, chunking: self.chunking, refused: self.refused };
        Ok(StoreParsed { format: self.format, ir, description: Arc::from(description), profile, stats, read })
    }

    /// The run's counts: objects read, batches, ranges asked and their bytes, requests, spans
    /// and bytes read, objects listed.
    pub fn stats_json(&self) -> J {
        let s = &self.stats;
        json!({"objects": s.objects, "batches": s.batches, "ranges": s.ranges, "asked": s.asked,
               "requests": s.requests, "spans": s.spans, "bytes": s.bytes, "listed": self.keys.len()})
    }

    /// Finishes: the output (`store_output`), sealed for a host that records the ranges'
    /// checksums when `checksums`.
    pub fn into_output(self, url: &str, checksums: bool) -> Res<crate::out::Out> {
        self.finish()?.output(url, checksums)
    }
}

/// A typed store description with the keys the listing ignored ([`StoreRun::ignore`]), which the
/// run holds in its place: its JSON is the description's with those keys as its last member
/// `ignored` (in place, where it has one); its
/// [`crate::parsed::Description::unlisted`] gives them; and it is taken as the description's own
/// type ([`AnyDescription::get`]). So a store parser keeps the keys (`StoreParser::ignored`) only
/// for a projection that reads them.
struct Listed {
    description: Box<dyn AnyDescription>,
    ignored: Vec<String>,
}

impl AnyDescription for Listed {
    fn to_json(&self) -> Res<J> {
        let mut d = self.description.to_json()?;
        if let Some(m) = d.as_object_mut() {
            m.insert("ignored".into(), json!(self.ignored));
        }
        Ok(d)
    }
    fn to_text(&self) -> Res<String> {
        // written and dropped a level at a time: a description may be as deep as its input
        let d = self.to_json()?;
        let text = crate::infra::deep::to_text(&d);
        crate::infra::deep::drop_json(d);
        Ok(text)
    }
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone(), ..self.description.unlisted() }
    }
    fn named_key(&self) -> Option<&str> {
        self.description.named_key()
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self.description.as_any()
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self.description.as_any_mut()
    }
}

/// A finished store run of `format`: the IR (its held objects holding their bytes), the parser's
/// description, the profile the store was decided to be (a Zarr v2 store whose root declares
/// OME-NGFF 0.4 is OME-Zarr's; else the format's), the run's counts, and what the run read for the
/// layouts.
pub struct StoreParsed {
    pub format: StoreFormat,
    pub ir: Ir,
    pub description: crate::run::Shared,
    pub profile: &'static str,
    pub stats: J,
    pub read: Read,
}

impl StoreParsed {
    /// The output (`store_output`), sealed for a host that records the ranges' checksums when
    /// `checksums`.
    pub fn output(&self, url: &str, checksums: bool) -> Res<crate::out::Out> {
        store_output(self.format, &self.ir, &*self.description, self.profile, self.stats.clone(), &self.read, url, checksums)
    }

    /// The IR, the description as JSON, the run's counts and what it read: the form the tests
    /// and tools read.
    pub fn into_json(self) -> Res<(Ir, J, J, Read)> {
        let description = self.description.to_json()?;
        Ok((self.ir, description, self.stats, self.read))
    }
}

/// The output of a store parse: the format's projection (given the bytes the run read for it,
/// `read.copied`), the references to the store's objects under `refkv_source` with the keys no
/// reference names (`source::write`), and a summary: the projection's, then the parser's counts
/// (`read.counts`), with the run's counts, the IR's element count (and, but for SAFE, whose
/// projection counts its objects itself, the profile it was decided to be, `profile`, and the IR's object count). Last, the
/// output is sealed
/// (`seal::out`), its url sources the objects of the IR its references use, for a host that
/// records the ranges' checksums when `checksums`.
#[allow(clippy::too_many_arguments)]
pub fn store_output(format: StoreFormat, ir: &Ir, description: &dyn AnyDescription, profile: &str, stats: J, read: &Read, url: &str,
                    checksums: bool) -> Res<crate::out::Out> {
    if let Some(e) = &read.refused {
        return Err(e.clone());
    }
    let input = crate::layouts::Input { origin: crate::layouts::Origin::Store(format), ir, description };
    let mut out = crate::layouts::write(&input, &crate::layouts::Options { url, copied: &read.copied, chunking: read.chunking }, None)?;
    crate::project::shard::refuse(&out)?;
    let mut summary = std::mem::take(&mut out.summary);
    if let Some(m) = summary.as_object_mut() {
        if let Some(c) = read.counts.as_object() {
            m.extend(c.clone());
        }
        if format != StoreFormat::Safe {
            // the profile: a Zarr v2 store whose root declares OME-NGFF 0.4 is OME-Zarr's
            m.insert("format".into(), json!(profile));
        }
        m.insert("reads".into(), stats);
        m.insert("elements".into(), json!(ir.len()));
        if format != StoreFormat::Safe {
            m.insert("objects".into(), json!(ir.objects));
        }
    }
    out.summary = summary;
    crate::project::source::write(&mut out, ir, &description.unlisted(), profile)?;
    let objects: std::collections::HashMap<String, u64> =
        ir.sources().objects.iter().map(|&o| (ir.key(o), ir.len[o as usize])).collect();
    crate::run::seal::out(&mut out, None, &objects, checksums)?;
    Ok(out)
}

/// The requests and the bytes a run of the store whose listing is `keys` may read, by the
/// caller's `limits` (`requests`, `bytes_read`): by default `2^20 + 4 × o` requests and
/// `2^24 + 2 × Z` bytes for `o` objects of `Z` bytes in all. The store chooser's reads, which seed
/// the run, count toward them too (`crate::run::choose::StoreChooser`).
pub(crate) fn read_limits(keys: &[(String, u64)], limits: &Limits) -> (u64, u64) {
    let total: u64 = keys.iter().map(|k| k.1).fold(0u64, |a, b| a.saturating_add(b));
    (limits.or("requests", (1 << 20) + 4 * keys.len() as u64),
     limits.or("bytes_read", (1u64 << 24).saturating_add(total.saturating_mul(2))))
}

/// Runs a store format over objects in memory through a run (tests, tools): `read(k)` gives
/// listed object `k`'s bytes.
pub fn run_store(format: StoreFormat, keys: Vec<(String, u64)>, read: &dyn Fn(usize) -> Vec<u8>) -> Res<(Ir, J, J, Read)> {
    run_store_parsed(format, keys, read)?.into_json()
}

/// `run_store`, with the description as its format's: the run of the profile of the format's
/// family that the store's detectors choose (`crate::run::choose::StoreChooser::within`), seeded
/// with the documents they read.
pub fn run_store_parsed(format: StoreFormat, keys: Vec<(String, u64)>, read: &dyn Fn(usize) -> Vec<u8>) -> Res<StoreParsed> {
    use crate::run::choose::{StoreChoice, StoreChooser};
    let index: HashMap<&str, usize> = keys.iter().enumerate().map(|(k, (key, _))| (key.as_str(), k)).collect();
    let mut chooser = StoreChooser::within(format, &keys, &Limits::default());
    let profile = loop {
        match chooser.step()? {
            StoreChoice::Read(want) => {
                for key in want {
                    chooser.feed(&key, read(index[key.as_str()]));
                }
            }
            StoreChoice::Chosen(p) => break p,
            StoreChoice::None => break format.name(),
        }
    };
    let mut r = StoreRun::new(format, keys.clone(), 8)?;
    if profile != format.name() {
        r.refinement(profile)?;
    }
    for (key, data) in chooser.into_read() {
        r.seed(&key, data)?;
    }
    while let Some(reqs) = r.poll()? {
        for (k, q) in reqs.iter().enumerate() {
            let b = read(q.object);
            r.complete(k, q.spans.iter().map(|&(a, e)| b[a as usize..e as usize].to_vec()).collect())?;
        }
    }
    r.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A description that carries no listing keys of its own (a typed one whose parser ignores
    /// `StoreParser::ignored`).
    #[derive(serde::Serialize)]
    struct Bare {}
    impl crate::parsed::Description for Bare {}

    /// A parser done at once whose typed description carries none of the keys the listing
    /// ignored.
    struct Forgets(Option<Ir>);

    impl StoreParser for Forgets {
        fn limits(&mut self, _: &crate::limits::Limits) -> crate::error::Res<()> { Ok(()) }
        fn step(&mut self) -> crate::ir::Res<StoreStep> {
            Ok(StoreStep::Done)
        }
        fn feed(&mut self, _: usize, _: u64, _: &[u8]) {}
        fn finish(mut self: Box<Self>) -> crate::ir::Res<(Ir, Box<dyn AnyDescription>)> {
            let mut ir = self.0.take().unwrap();
            crate::ir::check::finish(&mut ir)?;
            Ok((ir, Box::new(Bare {})))
        }
    }

    #[test]
    fn a_typed_description_a_parser_kept_no_ignored_keys_of_has_them_all_the_same() {
        let mut run = StoreRun::with(StoreFormat::Zarr2, vec![("a".into(), 1)], 1, &|ir, _, _| Ok(Box::new(Forgets(Some(ir))))).unwrap();
        run.ignore(vec!["z".into(), "b".into()], Vec::new()).unwrap();
        assert!(run.poll().unwrap().is_none());
        let p = run.finish().unwrap();
        assert_eq!(p.description.to_json().unwrap(), json!({"ignored": ["b", "z"]}));
        assert_eq!(p.description.to_text().unwrap(), r#"{"ignored":["b","z"]}"#);
        assert_eq!(p.description.unlisted().ignored, vec!["b".to_string(), "z".to_string()]);
        // the projection takes it as the parser's own type
        assert!(p.description.get::<Bare>().is_ok());
    }


    /// A parser done at once that chooses the profile `.1` (`StoreParser::chosen`).
    struct Chooses(Option<Ir>, &'static str);

    impl StoreParser for Chooses {
        fn limits(&mut self, _: &crate::limits::Limits) -> crate::error::Res<()> { Ok(()) }
        fn step(&mut self) -> crate::ir::Res<StoreStep> {
            Ok(StoreStep::Done)
        }
        fn feed(&mut self, _: usize, _: u64, _: &[u8]) {}
        fn chosen(&self) -> Option<&'static str> {
            Some(self.1)
        }
        fn finish(mut self: Box<Self>) -> crate::ir::Res<(Ir, Box<dyn AnyDescription>)> {
            let mut ir = self.0.take().unwrap();
            crate::ir::check::finish(&mut ir)?;
            Ok((ir, Box::new(Bare {})))
        }
    }

    #[test]
    fn a_run_is_the_profile_of_its_family_its_parser_chose() {
        for (chosen, want) in [("ome-zarr", "ome-zarr"), ("zarr2", "zarr2")] {
            let mut run = StoreRun::with(StoreFormat::Zarr2, vec![("a".into(), 1)], 1, &|ir, _, _| Ok(Box::new(Chooses(Some(ir), chosen)))).unwrap();
            assert!(run.poll().unwrap().is_none());
            assert_eq!(run.profile(), want);
            assert_eq!(run.finish().unwrap().profile, want);
        }
    }

    #[test]
    fn a_parser_that_chooses_a_profile_outside_its_family_is_an_internal_error() {
        let mut run = StoreRun::with(StoreFormat::Zarr2, vec![("a".into(), 1)], 1, &|ir, _, _| Ok(Box::new(Chooses(Some(ir), "ndpi")))).unwrap();
        assert!(run.poll().unwrap().is_none());
        assert_eq!(run.finish().err(), Some(Error::internal("ndpi is no profile of zarr2's family")));
    }


    /// A parser done at once that counts its `batches`, and whose `finish` fails when `.1`.
    struct Counts(Option<Ir>, bool);

    impl StoreParser for Counts {
        fn limits(&mut self, _: &crate::limits::Limits) -> crate::error::Res<()> { Ok(()) }
        fn step(&mut self) -> crate::ir::Res<StoreStep> {
            Ok(StoreStep::Done)
        }
        fn feed(&mut self, _: usize, _: u64, _: &[u8]) {}
        fn counts(&self) -> J {
            json!({"batches": 4})
        }
        fn finish(mut self: Box<Self>) -> crate::ir::Res<(Ir, Box<dyn AnyDescription>)> {
            if self.1 {
                return Err(Error::rejected("the parse fails"));
            }
            let mut ir = self.0.take().unwrap();
            crate::ir::check::finish(&mut ir)?;
            Ok((ir, Box::new(Bare {})))
        }
    }

    /// A run of `Counts` over the objects `a` (10 bytes) and `b` (20), whose layouts read `reads`.
    fn counted(reads: Reads, fails: bool) -> StoreRun {
        let keys = vec![("a".into(), 10), ("b".into(), 20)];
        StoreRun::build(StoreFormat::Nrrd, keys, 1, Chunking::default(), &Limits::default(), reads, &|ir, _, _| Ok(Box::new(Counts(Some(ir), fails)))).unwrap()
    }

    /// Once the parser is done, the run reads what the layouts ask by virtual offset, each range
    /// once, of the objects they are in, and adds their batch to the parser's; none for none.
    #[test]
    fn a_run_reads_what_its_layouts_ask_after_its_parser() {
        let mut run = counted(|_, _| Ok(vec![(25, 5), (2, 3), (25, 5), (10, 1)]), false);
        let asked = run.poll().unwrap().unwrap();
        // `b`'s two ranges are near enough to be one span
        let want = [(0, "a", vec![(2, 5)]), (1, "b", vec![(0, 20)])];
        assert_eq!(asked.iter().map(|q| (q.object, q.key.as_str(), q.spans.clone())).collect::<Vec<_>>(), want);
        for (k, q) in asked.iter().enumerate() {
            run.complete(k, q.spans.iter().map(|&(x, y)| (x as u8..y as u8).map(|v| v + 100 * q.object as u8).collect()).collect()).unwrap();
        }
        assert!(run.poll().unwrap().is_none());
        assert!(run.poll().unwrap().is_none());
        let p = run.finish().unwrap();
        assert_eq!(p.read.copied, HashMap::from([((2, 3), vec![2, 3, 4]), ((10, 1), vec![100]), ((25, 5), vec![115, 116, 117, 118, 119])]));
        assert_eq!((&p.read.counts, &p.stats["batches"]), (&json!({"batches": 5}), &json!(1)));
        assert_eq!((&p.stats["ranges"], &p.stats["asked"]), (&json!(3), &json!(9)));

        let mut run = counted(|_, _| Ok(Vec::new()), false);
        assert!(run.poll().unwrap().is_none());
        let p = run.finish().unwrap();
        assert_eq!((p.read.copied.len(), p.read.counts), (0, json!({"batches": 4})));
    }

    /// A parse refkv's convention or a layout refuses (a rule, or a budget) is still the run's:
    /// `finish` gives it, with nothing read for the layouts, and its output gives the refusal.
    #[test]
    fn a_parse_a_layout_refuses_is_finished_and_its_output_refuses() {
        let runs = [
            (counted(|_, _| Err(Error::rejected("the layout refuses")), false), Error::rejected("the layout refuses")),
            (counted(|_, _| Err(Error::over("rows", "the layout's limit")), false), Error::over("rows", "the layout's limit")),
        ];
        for (mut run, refusal) in runs {
            assert!(run.poll().unwrap().is_none());
            let p = run.finish().unwrap();
            assert_eq!((p.read.copied.len(), &p.read.refused), (0, &Some(refusal.clone())));
            assert_eq!(p.output("s3://b/k/", false).err(), Some(refusal));
        }
    }

    #[test]
    fn a_layouts_bug_fails_the_poll() {
        let mut run = counted(|_, _| Err(Error::internal("a bug")), false);
        assert_eq!(run.poll().err(), Some(Error::internal("a bug")));
    }

    #[test]
    fn a_layouts_range_outside_the_store_is_refused() {
        let mut run = counted(|_, _| Ok(vec![(25, 6)]), false);
        assert_eq!(run.poll().err(), Some(Error::rejected("b: a read of [15, 21) outside its 20 bytes")));
    }

    /// A host names a rejection by `poll` and by `finish` apart, so the parser's own is `finish`'s.
    #[test]
    fn a_parser_that_fails_to_finish_fails_the_runs_finish_and_no_layout_is_asked() {
        let mut run = counted(|_, _| Err(Error::rejected("the layout refuses")), true);
        assert!(run.poll().unwrap().is_none());
        assert_eq!(run.finish().err(), Some(Error::rejected("the parse fails")));
    }

    /// A parser that probes `batch` new keys each step, forever, or for `until` steps (then done);
    /// the keys it calls optional are those `optional` holds.
    struct Prober { batch: usize, next: usize, ir: Option<Ir>, until: usize, optional: &'static [&'static str] }

    impl Prober {
        fn new(batch: usize, ir: Ir) -> Prober {
            Prober { batch, next: 0, ir: Some(ir), until: usize::MAX, optional: &[] }
        }
    }

    impl StoreParser for Prober {
        fn limits(&mut self, _: &crate::limits::Limits) -> crate::error::Res<()> { Ok(()) }
        fn step(&mut self) -> crate::ir::Res<StoreStep> {
            if self.next >= self.until.saturating_mul(self.batch) {
                return Ok(StoreStep::Done);
            }
            let keys = (self.next..self.next + self.batch).map(|i| format!("k{i}")).collect();
            self.next += self.batch;
            Ok(StoreStep::Probe(keys))
        }
        fn optional(&self, key: &str) -> bool {
            self.optional.contains(&key)
        }
        fn feed(&mut self, _: usize, _: u64, _: &[u8]) {}
        fn found(&mut self, _: &str, _: usize, _: Option<u64>) -> crate::ir::Res<Option<u32>> {
            Ok(None)
        }
        fn finish(mut self: Box<Self>) -> crate::ir::Res<(Ir, Box<dyn AnyDescription>)> {
            Ok((self.ir.take().unwrap(), Box::new(Bare {})))
        }
    }

    #[test]
    fn a_run_probes_at_most_the_bound_on_files() {
        let mut run = StoreRun::with(StoreFormat::Nrrd, vec![("a".into(), 1)], 1, &|ir, _, _| {
            Ok(Box::new(Prober::new(crate::parse::beside::MAX_FILES as usize, ir)))
        }).unwrap();
        assert!(run.poll().unwrap().is_some());
        for _ in 0..crate::parse::beside::MAX_FILES {
            run.found(None).unwrap();
        }
        assert_eq!(run.poll().err(), Some(Error::over("files", "the input names more than 65536 files")));
    }

    /// A run of a parser that probes two keys a step for two steps (`k0` to `k3`), `optional` of
    /// them optional, within `scope`.
    fn scoped(scope: &[&str], optional: &'static [&'static str]) -> StoreRun {
        let mut run = StoreRun::with(StoreFormat::Nrrd, vec![("a".into(), 1)], 1, &|ir, _, _| {
            Ok(Box::new(Prober { optional, until: 2, ..Prober::new(2, ir) }))
        }).unwrap();
        run.scope(scope.iter().map(|s| s.to_string()).collect()).unwrap();
        run
    }

    #[test]
    #[allow(clippy::type_complexity)]
    fn a_scoped_run_gives_the_host_the_probes_in_its_scope() {
        // (scope, optional keys, the batches the host is given)
        let cases: &[(&[&str], &'static [&'static str], &[&[&str]])] = &[
            (&["k0", "k1", "k2", "k3"], &[], &[&["k0", "k1"], &["k2", "k3"]]),
            (&["k1", "k2"], &["k0", "k3"], &[&["k1"], &["k2"]]),
            (&["k0", "k1"], &["k2", "k3"], &[&["k0", "k1"]]),
            (&[], &["k0", "k1", "k2", "k3"], &[]),
        ];
        for &(scope, optional, want) in cases {
            let mut run = scoped(scope, optional);
            let mut given = Vec::new();
            while run.poll().unwrap().is_some() {
                let keys = run.probes();
                for _ in &keys {
                    run.found(None).unwrap();
                }
                given.push(keys);
            }
            assert_eq!(given, want, "{scope:?}");
        }
    }

    #[test]
    fn a_key_below_a_directory_of_the_scope_is_in_it() {
        let mut run = StoreRun::with(StoreFormat::Nrrd, vec![("a".into(), 1)], 1, &|ir, _, _| Ok(Box::new(Prober::new(1, ir))))
            .unwrap();
        run.scope(vec!["d/".into(), "k".into()]).unwrap();
        for (key, want) in [("d/x", true), ("d/e/x", true), ("k", true), ("d", false), ("dx", false), ("k/x", false), ("x", false)] {
            assert_eq!(run.within(key), want, "{key}");
        }
    }

    #[test]
    fn a_required_probe_outside_the_scope_is_rejected() {
        let mut run = scoped(&["k0", "k1", "k2"], &[]);
        assert!(run.poll().unwrap().is_some());
        run.found(None).unwrap();
        run.found(None).unwrap();
        assert_eq!(run.poll().err(), Some(Error::OutOfScope { key: "k3".into() }));
    }

    #[test]
    fn a_key_found_by_listing_outside_the_scope_is_rejected() {
        let mut run = scoped(&["k0", "k1"], &[]);
        assert!(run.poll().unwrap().is_some());
        assert_eq!(run.found_as(1, "K0").err(), Some(Error::OutOfScope { key: "K0".into() }));
    }

    #[test]
    fn the_scope_is_given_before_the_first_poll() {
        let mut run = StoreRun::with(StoreFormat::Nrrd, vec![("a".into(), 1)], 1, &|ir, _, _| Ok(Box::new(Prober::new(1, ir))))
            .unwrap();
        assert!(run.poll().unwrap().is_some());
        assert_eq!(run.scope(Vec::new()).err(), Some(Error::internal("the scope given after the first poll")));
    }

    #[test]
    fn a_scope_of_no_key_is_refused() {
        let mut run = StoreRun::with(StoreFormat::Nrrd, vec![("a".into(), 1)], 1, &|ir, _, _| Ok(Box::new(Prober::new(1, ir))))
            .unwrap();
        for bad in ["", "/", "a//b", "../a", "./a/"] {
            assert!(run.scope(vec![bad.into()]).is_err(), "{bad:?}");
        }
    }
}
