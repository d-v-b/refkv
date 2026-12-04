//! A parser that replays its reading from the start each round: what was fed, what a round wants (a
//! read of bytes not fed is a miss, [`Fail::Miss`], which adds their range), and the first failure of
//! a sequence of independent readings ([`Acc`]).

use crate::infra::fed::{Fed, Overlap};

/// The least a missed read asks for (a window, so that the structure's next bytes come with it).
pub const WINDOW: u64 = 1024;
/// The most a structure's read-ahead asks for (its allocated size comes from the file).
pub const HINT_MAX: u64 = 1 << 16;

#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// bytes not fed yet (they are wanted)
    Miss,
    /// the file breaks a rule
    Bad(crate::error::Error),
}

pub type R<T> = Result<T, Fail>;

pub fn bad<T>(m: impl Into<String>) -> R<T> {
    Err(Fail::Bad(crate::error::Error::Rejected(m.into())))
}

/// The outcome of a sequence of independent computations, as a sequential reading would
/// give it: the first failure in order (a miss before a rejection is a miss: the round is
/// retried), and every miss collected meanwhile.
#[derive(Default, Debug)]
pub struct Acc {
    first: Option<Fail>,
}

impl Acc {
    pub fn take<T>(&mut self, r: R<T>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(f) => {
                if self.first.is_none() {
                    self.first = Some(f);
                }
                None
            }
        }
    }
    /// A rejection came first: nothing after it matters.
    pub fn stopped(&self) -> bool {
        matches!(self.first, Some(Fail::Bad(_)))
    }
    pub fn missed(&self) -> bool {
        matches!(self.first, Some(Fail::Miss))
    }
    pub fn done(self) -> R<()> {
        match self.first {
            None => Ok(()),
            Some(f) => Err(f),
        }
    }
}

// ---- the bytes fed

/// A file read sans-IO: what was fed (ranges that touch merged into one, so that a read finds
/// its bytes in the one range at or before it), and what a round wants.
pub struct Src {
    /// The bytes from the base address to the end of the file: the addresses' range.
    pub size: u64,
    /// The superblock's offset in the file, which every address is relative to.
    pub base: u64,
    pub store: Fed,
    pub want: Vec<(u64, u64)>,
}

impl Src {
    /// The `n` bytes at `at`, as `read`; a miss asks for at least `hint` bytes, at most
    /// `HINT_MAX` (the structure's allocated size, so that what follows its header comes
    /// with it).
    pub fn read_hint(&mut self, at: u64, n: u64, hint: u64) -> R<Vec<u8>> {
        let r = self.read(at, n);
        if r == Err(Fail::Miss) {
            if let Some(w) = self.want.last_mut() {
                w.1 = w.1.max(hint.min(HINT_MAX).min(self.size - at));
            }
        }
        r
    }

    pub fn new(size: u64) -> Src {
        Src { size, base: 0, store: Fed::new(Overlap::MergeNew), want: Vec::new() }
    }

    /// Takes `base` for the base address: what was the file's start is now address -`base`.
    pub fn rebase(&mut self, base: u64) {
        self.size -= base;
        self.base = base;
    }

    /// The `n` bytes at address `at`, if they were fed.
    pub fn get(&self, at: u64, n: u64) -> Option<&[u8]> {
        self.store.get(at + self.base, n)
    }

    /// The `n` bytes at `at`, which MUST lie within the file (§7.1 <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#71-hdf5-structures>).
    pub fn read(&mut self, at: u64, n: u64) -> R<Vec<u8>> {
        match at.checked_add(n) {
            Some(e) if e <= self.size => {}
            _ => return bad(format!("read of {n} bytes at {at}, outside the {}-byte file", self.size)),
        }
        if n == 0 {
            return Ok(Vec::new());
        }
        if let Some(b) = self.get(at, n) {
            return Ok(b.to_vec());
        }
        self.want.push((at + self.base, n.max(WINDOW).min(self.size - at)));
        Err(Fail::Miss)
    }

    pub fn within(&self, at: u64, n: u64) -> bool {
        at.checked_add(n).is_some_and(|e| e <= self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;

    #[test]
    fn store_merges_touching_ranges() {
        let mut s = Fed::new(Overlap::MergeNew);
        s.feed(10, vec![1, 2, 3]);
        s.feed(13, vec![4, 5]);
        s.feed(0, vec![9; 4]);
        s.feed(2, vec![7; 9]);
        assert_eq!(s.get(0, 15).unwrap(), &[9, 9, 7, 7, 7, 7, 7, 7, 7, 7, 7, 2, 3, 4, 5]);
        assert_eq!(s.held(), 15);
        assert!(s.get(14, 2).is_none());
    }

    #[test]
    fn acc_keeps_the_first_failure_in_order() {
        let mut a = Acc::default();
        assert_eq!(a.take::<u8>(Ok(1)), Some(1));
        a.take::<u8>(Err(Fail::Miss));
        a.take::<u8>(bad("x"));
        assert!(!a.stopped());
        assert_eq!(a.done(), Err(Fail::Miss));
        let mut b = Acc::default();
        b.take::<u8>(bad("y"));
        assert!(b.stopped());
        b.take::<u8>(Err(Fail::Miss));
        assert_eq!(b.done(), Err(Fail::Bad(Error::rejected("y"))));
    }

    #[test]
    fn a_read_ahead_asks_for_the_hint_within_its_bounds() {
        // (offset, hint) -> the range wanted on a miss
        for (at, hint, want) in [(10, 3000, (10, 3000)), (10, 100, (10, WINDOW)), (10, 1 << 20, (10, HINT_MAX)), (99_000, 3000, (99_000, 1000))] {
            let mut s = Src::new(100_000);
            assert_eq!(s.read_hint(at, 24, hint), Err(Fail::Miss));
            assert_eq!(s.want, vec![want]);
        }
        let mut s = Src::new(100_000);
        s.store.feed(0, vec![7; 64]);
        assert_eq!(s.read_hint(8, 24, 3000).unwrap(), vec![7; 24]);
        assert!(s.want.is_empty());
    }

    #[test]
    fn src_wants_what_it_lacks() {
        let mut s = Src::new(5000);
        assert_eq!(s.read(10, 4), Err(Fail::Miss));
        assert_eq!(s.want, vec![(10, WINDOW)]);
        assert!(matches!(s.read(4990, 20), Err(Fail::Bad(_))));
        s.store.feed(10, vec![1; 1024]);
        assert_eq!(s.read(12, 2).unwrap(), vec![1, 1]);
    }

    #[test]
    fn a_rebased_source_reads_and_asks_by_file_offset() {
        let mut s = Src::new(5000);
        s.rebase(1024);
        assert_eq!(s.size, 3976);
        assert_eq!(s.read(10, 2), Err(Fail::Miss));
        assert_eq!(s.want.last().map(|w| w.0), Some(1034));
        s.store.feed(1034, vec![7; 2]);
        assert_eq!(s.read(10, 2).unwrap(), vec![7, 7]);
        assert!(matches!(s.read(3976, 1), Err(Fail::Bad(_))));
    }
}
