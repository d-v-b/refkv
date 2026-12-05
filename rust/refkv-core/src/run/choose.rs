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
//! own (`Parser::chosen`: HDF5's of IMS and H5J).
//!
//! The chooser is sans-IO, as a parser is: [`Chooser::step`] gives the ranges to read or the
//! choice, and [`Chooser::feed`] takes what was read.

use crate::error::{Error, Res};
use crate::formats::{Claim, Format, Probe, SNIFF, SNIFF_LATE};
use crate::infra::fed::Fed;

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
    /// the end of the first bytes the chooser last asked for
    asked: usize,
    size: u64,
    fed: Fed,
    /// the bytes the chooser asked for, in the order read
    read: Vec<(u64, Vec<u8>)>,
    /// the profile of `Format::SNIFFED` whose detector is asked now
    at: usize,
    rounds: u32,
}

impl Chooser {
    /// The choice for a file of `size` bytes whose first bytes the host holds already are `held`
    /// (none, or as many as it holds): the chooser asks for the rest of those it needs.
    pub fn new(held: Vec<u8>, size: u64) -> Chooser {
        let mut fed = Fed::default();
        if !held.is_empty() {
            fed.feed(0, held.clone());
        }
        Chooser { head: held, asked: 0, size, fed, read: Vec::new(), at: 0, rounds: 0 }
    }

    /// The read of the file's first `n` bytes (at most its size) past those held, if any are not.
    fn head_to(&mut self, n: usize) -> Res<Option<Choice>> {
        let n = n.min(usize::try_from(self.size).unwrap_or(usize::MAX));
        let have = self.head.len();
        if have >= n {
            return Ok(None);
        }
        if self.asked >= n {
            return Err(Error::internal(format!("the host gave {have} of the file's first {n} bytes")));
        }
        self.asked = n;
        Ok(Some(Choice::Read(vec![(have as u64, (n - have) as u64)])))
    }

    /// The ranges to read for the detector asked now (each within the file), or the choice.
    pub fn step(&mut self) -> Res<Choice> {
        if let Some(read) = self.head_to(SNIFF)? {
            return Ok(read);
        }
        while let Some(&f) = Format::SNIFFED.get(self.at) {
            let early = &self.head[..self.head.len().min(SNIFF)];
            match f.file().probe(&Probe { head: early, size: self.size, fed: &self.fed }) {
                Claim::Yes => return Ok(Choice::Chosen(f)),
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
        Ok(late_format.or_else(gzipped).map_or(Choice::None, Choice::Chosen))
    }

    /// The bytes of a range the chooser asked for.
    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        // the first bytes, when these continue them
        let have = self.head.len() as u64;
        if offset <= have && offset + data.len() as u64 > have {
            self.head.extend_from_slice(&data[(have - offset) as usize..]);
        }
        self.read.push((offset, data.clone()));
        self.fed.feed(offset, data);
    }

    /// The bytes the chooser asked for (not those held when it was made), which the chosen
    /// profile's parser is given where it asks for them.
    pub fn into_read(self) -> Vec<(u64, Vec<u8>)> {
        self.read
    }
}

/// The profile of a file whose bytes `read` gives, with the bytes the chooser read
/// (`Chooser::into_read`), which a host seeds the profile's run with: for tests and tools that
/// hold the file.
pub fn choose(size: u64, mut read: impl FnMut(u64, u64) -> Res<Vec<u8>>) -> Res<Option<(Format, Vec<(u64, Vec<u8>)>)>> {
    let mut c = Chooser::new(Vec::new(), size);
    loop {
        match c.step()? {
            Choice::Read(want) => {
                for (o, n) in want {
                    c.feed(o, read(o, n)?);
                }
            }
            Choice::Chosen(f) => return Ok(Some((f, c.into_read()))),
            Choice::None => return Ok(None),
        }
    }
}
