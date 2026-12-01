//! A store run (design/IR.md §4
//! <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>): a store format's
//! parser and the object reads it asks for, sans-IO. The host lists the store (S3
//! `ListObjectsV2` or a directory walk, under the reader policy) and gives the listing to
//! [`StoreRun::new`], which builds the IR's directories and objects ([`Ir::listing`]); then
//! the host loops `poll()` (the object reads to make now, concurrently, at most the host's
//! connections at a time), `complete()` (each one's bytes), until `poll()` gives None; then
//! `finish()` or `into_output()`.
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
//! **Held objects.** The run keeps the bytes of every object it read whole; at the end, every
//! object the parser gave children (a held object) takes them ([`Ir::hold_all`]), so the mirror
//! rebuilds it. A held object the run did not read whole is an error of the parser.
//!
//! **Budget.** Requests at most `2^20 + 4 × objects`, bytes at most `2^24 + 2 × Z` (Z the
//! listed sizes' sum); a range outside its object is refused.

use crate::error::{Error, Res};
use crate::ir::Ir;
use crate::out::{Chunking, Out};
use crate::parsed::{AnyDescription, Description};
use crate::project::Copied;
use serde_json::{json, Value as J};
use std::sync::Arc;
use std::collections::HashMap;

/// The most spans of one object a request holds (the hosts read a request's spans in turn, and
/// its requests concurrently).
const SPANS_PER_REQUEST: usize = 16;

/// A batch of reads a store parser asks for, or done.
pub enum StoreStep {
    /// (object, offset, length): `object` indexes the listing.
    Read(Vec<(usize, u64, u64)>),
    /// Keys the parser needs to know about, which the listing does not have (a VSI input's
    /// tile files, formats/vsi/spec.md §9.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#92-the-tile-files>): the
    /// host tells which exist, and their sizes ([`StoreRun::found`]), each found one becoming an
    /// object of the run and of the IR ([`StoreParser::found`]).
    Probe(Vec<String>),
    Done,
}

/// A store format's sans-IO parser: it starts from the IR of the listing (`ir`, with
/// `objects[k]` the element of listed key `k`) and adds the held objects' elements.
pub trait StoreParser: Send + Sync {
    fn step(&mut self) -> crate::ir::Res<StoreStep>;
    fn feed(&mut self, object: usize, offset: u64, data: &[u8]);
    /// The empty objects whose keys end in `/` (each with its `/`), which the listing ignores
    /// and does not record (spec/zarrify.md §1.4
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>), told before
    /// the first step ([`StoreRun::ignore`]): a SAFE directory's are its directories. The
    /// recorded ignored keys are told apart ([`StoreParser::ignored`]).
    fn folders(&mut self, _folders: &[String]) {}
    /// The keys the listing ignored and the store reader recorded (in the order of their UTF-8
    /// bytes), told before the first step ([`StoreRun::ignore`]), for a projection that reads
    /// them, and keeps them in its own description: a projection takes the description as its own
    /// type, which holds only what the parser kept. Whatever it keeps, the run gives the
    /// description a host sees its `ignored`, and `refkv_source` records them (`Listed`).
    fn ignored(&mut self, _keys: &[String]) {}
    /// The IR (finished: `check::finish`) and the parser's description of the input (the design of
    /// d-v-b/refkv#278, "The description"; each profile's in its document's section "The
    /// description"), which its projection reads: its profile's `StoreProfile::Description`.
    fn finish(self: Box<Self>) -> crate::ir::Res<(Ir, Box<dyn AnyDescription>)>;
    /// The bytes the parser read for the convention's projection apart from what it describes
    /// (edge chunks it copies, windows it samples), by their (offset, length) in the object that
    /// holds them, asked before [`StoreParser::finish`]: the projection's `copied`, as a file
    /// run's [`crate::run::FileProfile::reads`] give a file projection's.
    fn copied(&mut self) -> crate::project::Copied {
        crate::project::Copied::new()
    }
    /// The parser's own counts (its batches), which the output's summary holds after the
    /// projection's members, asked before [`StoreParser::finish`]; null for none.
    fn counts(&self) -> J {
        J::Null
    }
    /// The profile of the format's family the parser chose the store to be, once it has decided:
    /// the format's own, or a refinement of it (a profile whose registry `chosen_by` is the
    /// format), from its table (`crate::formats::refinements`; a Zarr v2 store is OME-Zarr's when
    /// its root declares OME-NGFF 0.4). None for the format's own, and before the parser decides.
    fn chosen(&self) -> Option<&'static str> {
        None
    }
    /// A probed key (`StoreStep::Probe`), in the order asked: `index` is its listing index when
    /// it exists (`size` its size), and the parser adds it to the IR as an object, whose element
    /// it returns; None for a key that does not exist.
    fn found(&mut self, key: &str, index: usize, size: Option<u64>) -> crate::ir::Res<Option<u32>> {
        let _ = (key, index, size);
        Err(Error::internal("this store format probes no keys"))
    }
    /// The host found the probed key `written` at the key `key` (spec/zarrify.md §1.9
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>,
    /// **Case**), told before its [`StoreParser::found`]: `found`'s key is `key`, and is not called
    /// when that key is an object already.
    fn resolved(&mut self, written: &str, key: &str) -> crate::ir::Res<()> {
        let _ = (written, key);
        Err(Error::internal("this store format's keys are found as written"))
    }
    /// Whether the probed key `key` is a sibling whose absence the profile reads as the named
    /// file having none (GRIB's index files): a run given a scope ([`StoreRun::scope`]) answers
    /// such a probe outside it absent, and rejects any other.
    fn optional(&self, key: &str) -> bool {
        let _ = key;
        false
    }
}

/// A store profile's half of a store run, which its module declares as `pub struct Store` (and
/// `StoreFormat` names, as an [`AnyStoreProfile`]): its parser, and refkv's convention's
/// projection, with the types they hand each other: the parser's description of the store
/// (`Description`) and the convention's decisions made from it (`Plan`), as a file profile's
/// (`crate::run::FileProfile`).
pub trait StoreProfile: Sync + 'static {
    /// What the parser finds of a store, which the projection reads.
    type Description: Description;
    /// refkv's convention's decisions of a store, made from its IR and description alone.
    type Plan;
    /// The parser of the store whose listing's IR is `ir` (`objects[k]` the element of listed
    /// key `k`), whose `finish` gives a `Self::Description`.
    fn parser(&self, ir: Ir, objects: Vec<u32>, keys: &[(String, u64)], chunking: &Chunking) -> crate::ir::Res<Box<dyn StoreParser>>;
    /// refkv's plan of the store, with `chunking`.
    fn plan(&self, ir: &Ir, description: &Self::Description, chunking: &Chunking) -> Res<Self::Plan>;
    /// The convention's projection of the store, without `refkv_source`; `copied` holds the
    /// bytes the parser read for it ([`StoreParser::copied`]).
    fn project(&self, ir: &Ir, description: &Self::Description, url: &str, copied: &Copied, chunking: &Chunking) -> Res<Out>;
}

/// A [`StoreProfile`] of any format, which `StoreFormat` dispatches to: its description is held as
/// any format's, and taken as the profile's own type again where the profile reads it.
pub trait AnyStoreProfile: Sync {
    fn parser(&self, ir: Ir, objects: Vec<u32>, keys: &[(String, u64)], chunking: &Chunking) -> crate::ir::Res<Box<dyn StoreParser>>;
    fn project(&self, ir: &Ir, description: &dyn AnyDescription, url: &str, copied: &Copied, chunking: &Chunking) -> Res<Out>;
}

impl<P: StoreProfile> AnyStoreProfile for P {
    fn parser(&self, ir: Ir, objects: Vec<u32>, keys: &[(String, u64)], chunking: &Chunking) -> crate::ir::Res<Box<dyn StoreParser>> {
        StoreProfile::parser(self, ir, objects, keys, chunking)
    }
    fn project(&self, ir: &Ir, description: &dyn AnyDescription, url: &str, copied: &Copied, chunking: &Chunking) -> Res<Out> {
        StoreProfile::project(self, ir, description.get()?, url, copied, chunking)
    }
}

// `StoreFormat`: one variant per profile of the registry with a store run (formats/<name>/profile.json; build.rs)
include!(concat!(env!("OUT_DIR"), "/store_formats.rs"));

/// How a store's keys choose a store format (the registry's `store_run.root_keys`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChosenBy {
    /// any one of these keys at the store's root (a key without `/`)
    RootKeys(&'static [&'static str]),
    /// a key, at any depth, that ends in this
    Suffix(&'static str),
}

/// The rejection of a store whose keys choose no format (spec/zarrify.md §1.4
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>). It names the
/// formats in another order than [`StoreFormat::CHOSEN`]'s, and SAFE by a shorter name than its
/// title, so it is written out rather than built from the registry (#459 records building it);
/// a test checks that it names every key that chooses a format.
pub const NOT_CHOSEN: &str = "not a Zarr v3, Zarr v2, N5, SAFE, Neuroglancer precomputed or safetensors store: the root has no \
zarr.json, .zarray, .zgroup, attributes.json, manifest.safe or info, and no key ends in .safetensors";

impl StoreFormat {
    /// The convention the mirror declares.
    pub fn profile(self) -> &'static str {
        self.name()
    }

    /// The format a store's keys choose (spec/zarrify.md §1.4
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>): the first of
    /// [`StoreFormat::CHOSEN`] whose keys the store has; None for a store none chooses. A Zarr v2
    /// store's run finds out whether it is OME-Zarr's (its summary's `format`).
    pub fn choose<'a>(keys: impl IntoIterator<Item = &'a str>) -> Option<StoreFormat> {
        let keys: Vec<&str> = keys.into_iter().collect();
        let root: std::collections::HashSet<&str> = keys.iter().copied().filter(|k| !k.contains('/')).collect();
        StoreFormat::CHOSEN
            .iter()
            .find(|(_, by)| match by {
                ChosenBy::RootKeys(names) => names.iter().any(|n| root.contains(n)),
                ChosenBy::Suffix(s) => keys.iter().any(|k| k.ends_with(s)),
            })
            .map(|&(f, _)| f)
    }
}

/// What a store run read for the convention's projection, apart from the IR and the description:
/// the bytes the projection copies (`StoreParser::copied`), the parser's counts
/// (`StoreParser::counts`), and the chunking the run read them for, which the projection cuts
/// with.
#[derive(Clone, Debug, Default)]
pub struct Read {
    pub copied: crate::project::Copied,
    pub counts: J,
    pub chunking: Chunking,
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
    reads_limit: u64,
    bytes_limit: u64,
    pub stats: StoreStats,
    done: bool,
    ignored: Vec<String>,
    /// the keys the parser asked the host to probe, not yet answered (`found`)
    probes: Vec<String>,
    answered: usize,
    /// the keys probed so far, at most `beside::MAX_FILES`
    probed: u64,
    /// the keys of the objects so far
    known: std::collections::HashSet<String>,
    /// the keys the host may be asked to probe ([`StoreRun::scope`]); None: every key
    scope: Option<Vec<String>>,
    /// for each probe of the pending batch, whether it is outside the scope (the run answers it)
    outside: Vec<bool>,
    /// how the parser and the projection cut the store's arrays, from the run's start
    chunking: Chunking,
}

impl StoreRun {
    /// A run over the listing `keys` (relative keys, sizes). `concurrency`: the requests the
    /// host makes at a time (it shares a large object's spans among them).
    /// The run has the convention's chunking (`Chunking::default`).
    pub fn new(format: StoreFormat, keys: Vec<(String, u64)>, concurrency: usize) -> Res<StoreRun> {
        Self::with_chunking(format, keys, concurrency, Chunking::default())
    }

    /// `new`, for a run whose parser and projection cut the store's arrays as `chunking` says:
    /// it reads the ranges that projection copies, and its output is cut so.
    pub fn with_chunking(format: StoreFormat, keys: Vec<(String, u64)>, concurrency: usize, chunking: Chunking) -> Res<StoreRun> {
        Self::build(format, keys, concurrency, chunking, &|ir, objects, keys| format.store_profile().parser(ir, objects, keys, &chunking))
    }

    /// A run of the parser `make` gives (for the listing's IR, its objects and keys), as `format`,
    /// with the convention's chunking.
    #[allow(clippy::type_complexity)]
    pub fn with(format: StoreFormat, keys: Vec<(String, u64)>, concurrency: usize,
                make: &dyn Fn(Ir, Vec<u32>, &[(String, u64)]) -> crate::ir::Res<Box<dyn StoreParser>>) -> Res<StoreRun> {
        Self::build(format, keys, concurrency, Chunking::default(), make)
    }

    #[allow(clippy::type_complexity)]
    fn build(format: StoreFormat, keys: Vec<(String, u64)>, concurrency: usize, chunking: Chunking,
             make: &dyn Fn(Ir, Vec<u32>, &[(String, u64)]) -> crate::ir::Res<Box<dyn StoreParser>>) -> Res<StoreRun> {
        let mut ir = Ir::new_store();
        let objects = ir.listing(&keys)?;
        let parser = make(ir, objects.clone(), &keys)?;
        let total: u64 = keys.iter().map(|k| k.1).fold(0u64, |a, b| a.saturating_add(b));
        Ok(StoreRun {
            format,
            known: keys.iter().map(|k| k.0.clone()).collect(),
            read_any: vec![false; keys.len()],
            reads_limit: (1 << 20) + 4 * keys.len() as u64,
            bytes_limit: (1u64 << 24).saturating_add(total.saturating_mul(2)),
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
        })
    }

    /// How the run's parser and projection cut the store's arrays.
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

    /// The keys the listing ignores (spec/zarrify.md §1.4
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>), which are
    /// not objects of the IR, given before the first poll: `keys`, the relative keys of the
    /// ignored objects the store reader recorded, and `folders`, those of the empty objects
    /// whose keys end in `/` (each with its `/`), which are not recorded. The parser is told
    /// the folders before its first step ([`StoreParser::folders`]: a SAFE directory's empty
    /// `d/` objects are its directories); the description carries the recorded keys (`ignored`, in the
    /// order of their UTF-8 bytes) to the output, which records them on `refkv_source`'s source
    /// metadata ([`crate::run::source::write`]).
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
        self.parser.as_ref().and_then(|p| p.chosen()).unwrap_or(self.format.profile())
    }

    /// The requests to make now, concurrently; None when the parser is done. An empty list is
    /// a batch of probes ([`StoreRun::probes`]): the host answers each with [`StoreRun::found`],
    /// then polls again.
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
        // a batch is pending until served, even one of empty ranges only (no request)
        if !self.round.is_empty() || !self.asked.is_empty() {
            if self.got.iter().any(|g| g.is_none()) {
                return Err(Error::Internal("poll before every request of the batch completed".into()));
            }
            self.serve()?;
        }
        let p = self.parser.as_mut().ok_or_else(|| Error::internal("no parser"))?;
        match p.step()? {
            StoreStep::Done => {
                self.done = true;
                Ok(None)
            }
            StoreStep::Read(ranges) => {
                self.begin(ranges)?;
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
                if self.probed > crate::run::beside::MAX_FILES {
                    return Err(Error::budget(format!("the input names more than {} files", crate::run::beside::MAX_FILES)));
                }
                self.stats.batches += 1;
                self.outside = vec![false; keys.len()];
                self.probes = keys;
                self.answered = 0;
                Ok(Some(Vec::new()))
            }
        }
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
            self.reads_limit += 4;
            self.bytes_limit = self.bytes_limit.saturating_add(size.saturating_mul(2));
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
            return Err(Error::budget(format!("more than {} object reads", self.reads_limit)));
        }
        if self.stats.bytes > self.bytes_limit {
            return Err(Error::budget(format!("more than {} bytes read", self.bytes_limit)));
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

    /// Feeds the batch's ranges from the spans read, and keeps the objects read whole.
    fn serve(&mut self) -> Res<()> {
        let round = std::mem::take(&mut self.round);
        let got = std::mem::take(&mut self.got);
        let mut spans: HashMap<usize, Vec<((u64, u64), Vec<u8>)>> = HashMap::new();
        for (q, parts) in round.into_iter().zip(got) {
            let size = self.keys[q.object].1;
            let parts = parts.unwrap();
            if q.spans.len() == 1 && q.spans[0] == (0, size) {
                self.whole.insert(q.object, parts[0].clone());
            }
            spans.entry(q.object).or_default().extend(q.spans.into_iter().zip(parts));
        }
        let p = self.parser.as_mut().ok_or_else(|| Error::internal("no parser"))?;
        for (k, o, n) in std::mem::take(&mut self.asked) {
            if n == 0 {
                p.feed(k, o, &[]);
                continue;
            }
            let (s, b) = spans[&k].iter().find(|(s, _)| s.0 <= o && o + n <= s.1).ok_or_else(|| Error::internal("a range no span holds"))?;
            p.feed(k, o, &b[(o - s.0) as usize..(o - s.0 + n) as usize]);
        }
        Ok(())
    }

    /// The IR (its held objects holding their bytes), the description, the profile decided, the
    /// run's counts, and what the run read for the convention's projection ([`Read`]), which
    /// `store_output` takes with them.
    pub fn finish(mut self) -> Res<StoreParsed> {
        if !self.done {
            return Err(Error::Internal("the run is not done".into()));
        }
        let mut p = self.parser.take().ok_or_else(|| Error::internal("no parser"))?;
        let read = Read { copied: p.copied(), counts: p.counts(), chunking: self.chunking };
        let profile = match p.chosen() {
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
            let b = self.whole.get(&k).ok_or_else(|| Error::internal(format!("the held object {:?} was not read whole", self.keys[k].0)))?;
            held.push((o, b.as_slice()));
        }
        ir.hold_all(held)?;
        let stats = self.stats_json();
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
        Ok(self.to_json()?.to_string())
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
/// convention's projection.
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
    let mut out = format.store_profile().project(ir, description, url, &read.copied, &read.chunking)?;
    crate::run::shard::refuse(&out)?;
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
    crate::run::source::write(&mut out, ir, &description.unlisted(), profile)?;
    let objects: std::collections::HashMap<String, u64> =
        ir.sources().objects.iter().map(|&o| (ir.key(o), ir.len[o as usize])).collect();
    crate::run::seal::out(&mut out, None, &objects, checksums)?;
    Ok(out)
}

/// Runs a store format over objects in memory through a run (tests, tools): `read(k)` gives
/// listed object `k`'s bytes.
pub fn run_store(format: StoreFormat, keys: Vec<(String, u64)>, read: &dyn Fn(usize) -> Vec<u8>) -> Res<(Ir, J, J, Read)> {
    run_store_parsed(format, keys, read)?.into_json()
}

/// `run_store`, with the description as its format's.
pub fn run_store_parsed(format: StoreFormat, keys: Vec<(String, u64)>, read: &dyn Fn(usize) -> Vec<u8>) -> Res<StoreParsed> {
    let mut r = StoreRun::new(format, keys, 8)?;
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


    /// A parser that probes `batch` new keys each step, forever, or for `until` steps (then done);
    /// the keys it calls optional are those `optional` holds.
    struct Prober { batch: usize, next: usize, ir: Option<Ir>, until: usize, optional: &'static [&'static str] }

    impl Prober {
        fn new(batch: usize, ir: Ir) -> Prober {
            Prober { batch, next: 0, ir: Some(ir), until: usize::MAX, optional: &[] }
        }
    }

    impl StoreParser for Prober {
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
            Ok(Box::new(Prober::new(crate::run::beside::MAX_FILES as usize, ir)))
        }).unwrap();
        assert!(run.poll().unwrap().is_some());
        for _ in 0..crate::run::beside::MAX_FILES {
            run.found(None).unwrap();
        }
        assert_eq!(run.poll().err(), Some(Error::budget("the input names more than 65536 files")));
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
