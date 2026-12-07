//! Choosing the profile of a file of unknown format, apart from parsing it (spec/zarrify.md §1.2
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): each file profile with a
//! place in the registry's `sniff` order has a detector ([`crate::formats::File::probe`]), a cheap
//! test of the file's own structure, and the first, in that order, to claim the file is its
//! profile; else the first whose late signature its first `SNIFF_LATE` bytes are (`detect_late`),
//! else, of a gzip member, the first whose signature what it inflates to is (`detect_gzipped`).
//! The chooser asks for the first `SNIFF` bytes before any detector, and for the first
//! `SNIFF_LATE` only when no detector claims the file, past what the host holds already; a
//! detector reads every byte held, and may ask for more of the file's, a round at a time. Once
//! chosen, the profile's parser reads the file, and a file it rejects is rejected, not tried as
//! another profile; the parser chooses no other profile but a refinement with no detector of its
//! own (`Parser::chosen`: HDF5's of IMS and H5J). A store's profile is chosen the same way, apart
//! from parsing it ([`StoreChooser`]): by its root keys, then by the detectors of the refinements
//! of the store format they choose (`Store::detect`), over the documents under its prefix.
//!
//! The chooser is sans-IO, as a parser is: [`Chooser::step`] gives the ranges to read or the
//! choice, and [`Chooser::feed`] takes what was read. It reads through the input's reader
//! ([`crate::run::reader::Reader`]), within the caller's limits, and hands it, with what it read,
//! to the run of the profile it chose (`crate::run::Run::chosen`,
//! `crate::run::store::StoreRun::chosen`): what it read counts once, toward the run's limits, and
//! is not read again.

use crate::error::{Error, Res};
use crate::formats::{Claim, Format, Probe, SNIFF, SNIFF_LATE};
use crate::infra::fed::Fed;
use crate::run::reader::Reader;

/// The most rounds of reads the detectors may ask for in all: a detector that needs more is not
/// cheap, and the file's profile must be named.
pub const MAX_ROUNDS: u32 = 16;

/// What the chooser wants next.
#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    /// the ranges to read, then `feed`, then `step` again
    Read(Vec<(u64, u64)>),
    /// the file's profile
    Chosen(Format),
    /// no profile's detector claims the file
    None,
}

/// The choice of a file's profile from its first bytes and what its detectors read.
pub struct Chooser {
    /// the file's first bytes, as many as are held
    head: Vec<u8>,
    size: u64,
    fed: Fed,
    /// the bytes the chooser asked for, in the order read, each with the seconds its request took
    read: Vec<(u64, Vec<u8>, f64)>,
    /// the profile of `Format::SNIFFED` whose detector is asked now
    at: usize,
    rounds: u32,
    /// the input's reads, within the caller's limits, which the chosen profile's run takes
    reader: Reader,
    /// the profile chosen, once it is
    chosen: Option<Format>,
    /// the ranges of the last step's read, counted, not yet fed
    pending: Vec<(u64, u64)>,
}

impl Chooser {
    /// The choice for a file of `size` bytes whose first bytes the host holds already are `held`
    /// (none, or as many as it holds), within the default limits: the chooser asks for the rest of
    /// those it needs.
    pub fn new(held: Vec<u8>, size: u64) -> Chooser {
        Chooser::limited(held, size, &crate::limits::Limits::default())
    }

    /// `new`, within the caller's `limits`: the chooser's reads count toward the limits
    /// `requests` and `bytes_read` of the run it hands them to (`crate::run::Run::chosen`).
    pub fn limited(held: Vec<u8>, size: u64, limits: &crate::limits::Limits) -> Chooser {
        let mut fed = Fed::default();
        if !held.is_empty() {
            fed.feed(0, held.clone());
        }
        let reader = Reader::file(size, limits);
        Chooser { head: held, size, fed, read: Vec::new(), at: 0, rounds: 0, reader, chosen: None, pending: Vec::new() }
    }

    /// The read of the file's first `n` bytes (at most its size) past those held, if any are not.
    /// (`feed` takes only the whole range, so a second read of the same bytes is never asked.)
    fn head_to(&mut self, n: usize) -> Res<Option<Choice>> {
        let n = n.min(usize::try_from(self.size).unwrap_or(usize::MAX));
        let have = self.head.len();
        if have >= n {
            return Ok(None);
        }
        Ok(Some(Choice::Read(vec![(have as u64, (n - have) as u64)])))
    }

    /// The ranges to read for the detector asked now (each within the file), or the choice. The
    /// ranges are counted toward the caller's limits before they are read, each a request: a read
    /// past them is a budget error, and is not asked for.
    pub fn step(&mut self) -> Res<Choice> {
        if !self.pending.is_empty() {
            return Err(Error::internal(format!("the host did not give the ranges asked, {:?}", self.pending)));
        }
        let choice = self.next()?;
        if let Choice::Read(ranges) = &choice {
            for &(_, n) in ranges {
                self.reader.charge(1, n)?;
            }
            self.pending = ranges.clone();
        }
        Ok(choice)
    }

    fn next(&mut self) -> Res<Choice> {
        if let Some(read) = self.head_to(SNIFF)? {
            return Ok(read);
        }
        while let Some(&f) = Format::SNIFFED.get(self.at) {
            let early = &self.head[..self.head.len().min(SNIFF)];
            match f.file().probe(&Probe { head: early, size: self.size, fed: &self.fed }) {
                Claim::Yes => {
                    self.chosen = Some(f);
                    return Ok(Choice::Chosen(f));
                }
                Claim::No => self.at += 1,
                Claim::Need(want) => {
                    // within the file, and not held already
                    let size = self.size;
                    let want: Vec<(u64, u64)> = want
                        .into_iter()
                        .map(|(o, n)| (o, n.min(size.saturating_sub(o))))
                        .filter(|&(o, n)| n > 0 && !self.fed.has(o, n))
                        .collect();
                    if want.is_empty() {
                        return Err(Error::internal(format!("{}'s detector asked only for bytes held or past the file", f.name())));
                    }
                    self.rounds += 1;
                    if self.rounds > MAX_ROUNDS {
                        return Err(Error::rejected(format!(
                            "the profile could not be chosen in {MAX_ROUNDS} rounds of reads: name the input's profile"
                        )));
                    }
                    return Ok(Choice::Read(want));
                }
            }
        }
        if let Some(read) = self.head_to(SNIFF_LATE)? {
            return Ok(read);
        }
        let late = &self.head[..self.head.len().min(SNIFF_LATE)];
        let late_format = Format::SNIFFED.iter().copied().find(|f| f.file().detect_late(late));
        let gzipped = || {
            let inflated = crate::infra::gz::start(late, SNIFF as u64)?;
            Format::SNIFFED.iter().copied().find(|f| f.file().detect_gzipped(&inflated))
        };
        self.chosen = late_format.or_else(gzipped);
        Ok(self.chosen.map_or(Choice::None, Choice::Chosen))
    }

    /// The bytes of a range the last step asked for, read by a request of `seconds`, held for the
    /// chosen profile's run: an internal error for bytes at no range's offset, and a failure for
    /// fewer or more bytes than a range asked there (the file changed as it was read).
    pub fn feed(&mut self, offset: u64, data: Vec<u8>, seconds: f64) -> Res<()> {
        let len = data.len() as u64;
        let Some(k) = self.pending.iter().position(|&r| r == (offset, len)) else {
            return Err(match self.pending.iter().find(|&&(o, _)| o == offset) {
                Some(&(_, n)) => Error::Failed(format!("the host gave {len} of the {n} bytes asked at {offset}")),
                None => Error::internal(format!("the host gave bytes at {offset}, which the chooser did not ask for")),
            });
        };
        self.pending.remove(k);
        // the first bytes, when these continue them
        let have = self.head.len() as u64;
        if offset <= have && offset + data.len() as u64 > have {
            self.head.extend_from_slice(&data[(have - offset) as usize..]);
        }
        self.read.push((offset, data.clone(), seconds));
        self.fed.feed(offset, data);
        Ok(())
    }

    /// The profile chosen, once it is.
    pub fn chosen(&self) -> Option<Format> {
        self.chosen
    }

    /// The limits the caller set, which the chosen profile's run reads within.
    pub fn limits(&self) -> &crate::limits::Limits {
        self.reader.limits()
    }

    /// The file's size.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The profile chosen, the file's size, the input's reader, and the bytes the chooser asked
    /// for (not those held when it was made), each with its request's seconds, which the chosen
    /// profile's run takes (`crate::run::Run::chosen`); None before a profile is chosen.
    #[allow(clippy::type_complexity)]
    pub(crate) fn into_chosen(self) -> Option<(Format, u64, Reader, Vec<(u64, Vec<u8>, f64)>)> {
        Some((self.chosen?, self.size, self.reader, self.read))
    }
}

/// The profile of a file whose bytes `read` gives, within the default limits, with the chooser
/// that chose it, which the profile's run takes (`crate::run::Run::chosen`): for tests and tools
/// that hold the file.
pub fn choose(size: u64, mut read: impl FnMut(u64, u64) -> Res<Vec<u8>>) -> Res<Option<(Format, Chooser)>> {
    let mut c = Chooser::new(Vec::new(), size);
    loop {
        match c.step()? {
            Choice::Read(want) => {
                for (o, n) in want {
                    c.feed(o, read(o, n)?, 0.0)?;
                }
            }
            Choice::Chosen(f) => return Ok(Some((f, c))),
            Choice::None => return Ok(None),
        }
    }
}

/// What the store chooser wants next.
#[derive(Debug, PartialEq, Eq)]
pub enum StoreChoice {
    /// the documents to read whole, by key, then `feed`, then `step` again
    Read(Vec<String>),
    /// the store's profile
    Chosen(&'static str),
    /// no store format's keys choose the store
    None,
}

/// The choice of a store's profile from its listing (spec/zarrify.md §1.4
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>), apart from
/// parsing it: the store format its root keys choose ([`crate::run::store::StoreFormat::choose`]),
/// then the format's own profile or a refinement's whose detector claims the store, by the
/// documents under the store's prefix it reads ([`crate::formats::Store::detect`]: a Zarr v2
/// store is OME-Zarr's or not). A document a detector needs but cannot read fails the choice:
/// the store is rejected, to be read by naming its profile, never chosen as another. Sans-IO, as
/// a parser is: [`StoreChooser::step`] gives the documents to read or the choice, and
/// [`StoreChooser::feed`] takes what was read.
///
/// It reads through the input's reader ([`Reader`]), within the caller's limits, which it hands
/// to the run of the profile it chose ([`crate::run::store::StoreRun::chosen`]): a document past
/// `json_bytes` or `json_depth` (the caller's, or the default) refuses the store, naming the limit,
/// and one within a raised limit is read; and its reads count toward the run's `requests` and
/// `bytes_read`, a read past them refused before it is made.
pub struct StoreChooser {
    /// the listing, which the chosen profile's run takes
    keys: Vec<(String, u64)>,
    sizes: std::collections::HashMap<String, u64>,
    format: Option<crate::run::store::StoreFormat>,
    /// the documents read or found unreadable, by key
    docs: std::collections::HashMap<String, Res<crate::infra::json::Jv>>,
    /// the documents read, in the order read, which the chosen profile's run is served
    read: Vec<(String, Vec<u8>)>,
    rounds: u32,
    /// the input's reads, within the caller's limits, which the chosen profile's run takes
    reader: Reader,
    /// a document read past the caller's limits, which refuses the store
    refused: Option<Error>,
    /// the profile chosen, once it is
    chosen: Option<&'static str>,
    /// the document of the last step's read, counted, not yet fed
    pending: Option<String>,
}

impl StoreChooser {
    /// The choice for a store whose listing is `keys` (relative keys, sizes), within the caller's
    /// `limits`.
    pub fn new(keys: Vec<(String, u64)>, limits: &crate::limits::Limits) -> StoreChooser {
        let format = crate::run::store::StoreFormat::choose(keys.iter().map(|(k, _)| k.as_str()));
        StoreChooser {
            sizes: keys.iter().cloned().collect(),
            reader: Reader::store(&keys, limits),
            keys,
            format,
            docs: Default::default(),
            read: Vec::new(),
            rounds: 0,
            refused: None,
            chosen: None,
            pending: None,
        }
    }

    /// The choice, within the family of the store format `format`, for a store whose listing is
    /// `keys`, whose format the caller knows: the format's own profile, or a refinement's whose
    /// detector claims the store.
    pub fn within(format: crate::run::store::StoreFormat, keys: Vec<(String, u64)>, limits: &crate::limits::Limits) -> StoreChooser {
        StoreChooser { format: Some(format), ..StoreChooser::new(keys, limits) }
    }

    /// The store format the store's root keys choose, whose family the choice is made in; None
    /// when no store format's keys choose the store.
    pub fn format(&self) -> Option<&'static str> {
        self.format.map(|f| f.name())
    }

    /// The documents to read for the detector asked now, or the choice.
    pub fn step(&mut self) -> Res<StoreChoice> {
        let Some(format) = self.format else { return Ok(StoreChoice::None) };
        if let Some(e) = &self.refused {
            return Err(e.clone());
        }
        if let Some(key) = &self.pending {
            return Err(Error::internal(format!("the host did not give {key}, asked")));
        }
        loop {
            let (sizes, docs) = (&self.sizes, &self.docs);
            // a document the detector needs but cannot read fails the choice: the store is rejected,
            // to be read by naming its profile
            let detected = match format.store().detect(&|k| sizes.contains_key(k), &mut |k| docs.get(k).cloned()) {
                Ok(d) => d,
                Err(Error::Rejected(m)) => return Err(Error::Rejected(format!("{m}: the profile could not be chosen: name the input's profile"))),
                Err(e) => return Err(e),
            };
            let profile = match detected {
                crate::formats::Detected::Own => format.name(),
                crate::formats::Detected::Refinement(p) => p,
                crate::formats::Detected::Need(key) => {
                    let n = self.charge(format, &key)?;
                    if n == 0 {
                        continue;
                    }
                    self.pending = Some(key.clone());
                    return Ok(StoreChoice::Read(vec![key]));
                }
            };
            self.chosen = Some(profile);
            return Ok(StoreChoice::Chosen(profile));
        }
    }

    /// The read the detector of `format` asked for, of the document `key`, before it is made: its
    /// bytes, counted toward the caller's limits (a refusal past them, or past `json_bytes`);
    /// none for an empty document, which is not read, and which the detector is told it cannot
    /// read.
    fn charge(&mut self, format: crate::run::store::StoreFormat, key: &str) -> Res<u64> {
        let Some(&n) = self.sizes.get(key) else {
            return Err(Error::internal(format!("{}'s detector asked for {key}, which the listing has not", format.name())));
        };
        if self.docs.contains_key(key) {
            return Err(Error::internal(format!("{}'s detector asked for {key} again", format.name())));
        }
        // an empty document is not read: the detector is told it cannot be; one longer than
        // `json_bytes` (the caller's, or its default) refuses the store, naming the limit, as
        // the run's read of it does
        if n == 0 {
            self.docs.insert(key.to_string(), Err(Error::rejected(format!("{key}: invalid JSON: an empty document"))));
            return Ok(0);
        }
        if n > self.reader.json.bytes {
            return Err(self.reader.json.too_long(format!("{key}: JSON document of {n} bytes exceeds {}", self.reader.json.bytes)));
        }
        self.reader.charge(1, n)?;
        self.rounds += 1;
        if self.rounds > MAX_ROUNDS {
            return Err(Error::rejected(format!(
                "the profile could not be chosen in {MAX_ROUNDS} rounds of reads: name the input's profile"
            )));
        }
        Ok(n)
    }

    /// The bytes of the document the last step asked for, whole; an error for another's, or for
    /// bytes not its listed size.
    pub fn feed(&mut self, key: &str, data: Vec<u8>) -> Res<()> {
        if self.pending.as_deref() != Some(key) {
            return Err(Error::internal(format!("the host gave {key}, which the chooser did not ask for")));
        }
        if self.sizes.get(key) != Some(&(data.len() as u64)) {
            return Err(Error::Failed(format!("{key}: the bytes given are not its listed size")));
        }
        self.pending = None;
        let doc = self.reader.document(key, &data);
        if let Err(e) = &doc && e.limit().is_some() && self.refused.is_none() {
            self.refused = Some(e.clone());
        }
        self.docs.insert(key.to_string(), doc);
        self.read.push((key.to_string(), data));
        Ok(())
    }

    /// The profile chosen, once it is.
    pub fn chosen(&self) -> Option<&'static str> {
        self.chosen
    }

    /// The limits the caller set, which the chosen profile's run reads within.
    pub fn limits(&self) -> &crate::limits::Limits {
        self.reader.limits()
    }

    /// The store format, the profile chosen, the listing, the input's reader, and the documents
    /// read, each whole, which the chosen profile's run takes
    /// (`crate::run::store::StoreRun::chosen`); None before a profile is chosen.
    #[allow(clippy::type_complexity)]
    pub(crate) fn into_chosen(self) -> Option<(crate::run::store::StoreFormat, &'static str, Vec<(String, u64)>, Reader, Vec<(String, Vec<u8>)>)> {
        Some((self.format?, self.chosen?, self.keys, self.reader, self.read))
    }
}
