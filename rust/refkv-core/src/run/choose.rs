//! Choosing the profile of a file of unknown format, apart from parsing it (spec/zarrify.md §1.2
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): each file profile with a
//! place in the registry's `sniff` order has a detector ([`crate::formats::File::probe`]), a cheap
//! test of the file's own structure, and the first, in that order, to claim the file is its
//! profile; else the first whose late signature its head is (`detect_late`), else, of a gzip
//! member, the first whose signature what it inflates to is (`detect_gzipped`). A detector reads
//! every byte the host holds, and may ask for more of the file's, a round at a time; the late and
//! gzipped signatures read only the head the host gave. Once chosen, the profile's parser reads the file, and a file it rejects is
//! rejected, not tried as another profile; the parser chooses no other profile but a refinement with
//! no detector of its own (`Parser::chosen`: HDF5's of IMS and H5J).
//!
//! The chooser is sans-IO, as a parser is: [`Chooser::step`] gives the ranges to read or the
//! choice, and [`Chooser::feed`] takes what was read.

use crate::error::{Error, Res};
use crate::formats::{Claim, Format, Probe, SNIFF};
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
    head: Vec<u8>,
    size: u64,
    fed: Fed,
    /// the bytes read for the detectors, past the head, in the order read
    read: Vec<(u64, Vec<u8>)>,
    /// the profile of `Format::SNIFFED` whose detector is asked now
    at: usize,
    rounds: u32,
}

impl Chooser {
    /// The choice for a file of `size` bytes whose first bytes are `head`: at least `SNIFF` of
    /// them, or `SNIFF_LATE` when those give no signature, as a host reads them, or all it holds,
    /// when more. The detectors read every one of them without asking; a signature sees its own
    /// length of them (`SNIFF`; a late signature `SNIFF_LATE`).
    pub fn new(head: Vec<u8>, size: u64) -> Chooser {
        let mut fed = Fed::default();
        if !head.is_empty() {
            fed.feed(0, head.clone());
        }
        Chooser { head, size, fed, read: Vec::new(), at: 0, rounds: 0 }
    }

    /// The ranges to read for the detector asked now (each within the file), or the choice.
    pub fn step(&mut self) -> Res<Choice> {
        let early = &self.head[..self.head.len().min(SNIFF)];
        while let Some(&f) = Format::SNIFFED.get(self.at) {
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
        let late = &self.head[..self.head.len().min(crate::formats::SNIFF_LATE)];
        let late_format = Format::SNIFFED.iter().copied().find(|f| f.file().detect_late(late));
        let gzipped = || {
            let inflated = crate::infra::gz::start(late, SNIFF as u64)?;
            Format::SNIFFED.iter().copied().find(|f| f.file().detect_gzipped(&inflated))
        };
        Ok(late_format.or_else(gzipped).map_or(Choice::None, Choice::Chosen))
    }

    /// The bytes of a range the chooser asked for.
    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        self.read.push((offset, data.clone()));
        self.fed.feed(offset, data);
    }

    /// The bytes read for the detectors (not the head), which the chosen profile's parser is
    /// given where it asks for them.
    pub fn into_read(self) -> Vec<(u64, Vec<u8>)> {
        self.read
    }
}

/// The profile of a file whose bytes `read` gives, chosen with the first `SNIFF` of them, then,
/// when those give no signature, `SNIFF_LATE` of them, as a host reads them, with the bytes its
/// detectors read past those (`Chooser::into_read`), which the host seeds the profile's run with:
/// for a host that reads as it is asked, and for tests and tools that hold the file.
pub fn choose(size: u64, mut read: impl FnMut(u64, u64) -> Res<Vec<u8>>) -> Res<Option<(Format, Vec<(u64, Vec<u8>)>)>> {
    let want = size.min(SNIFF as u64);
    let mut head = read(0, want)?;
    if Format::sniff(&head).is_none() && want < size {
        head = read(0, size.min(crate::formats::SNIFF_LATE as u64))?;
    }
    let mut c = Chooser::new(head, size);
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
