//! refkv's Rust core: sans-IO parsers of each format into refkv's internal intermediate
//! representation (design/ARCHITECTURE.md §3
//! <https://github.com/d-v-b/refkv/blob/main/design/ARCHITECTURE.md#3-proposal-an-intermediate-representation>),
//! a compact columnar IR with runs, with its invariants, the checker of a source model schema, the
//! projections, the run and the hosts' rules. The core has no I/O and builds for wasm32; the Python
//! bindings are a crate of their own (rust/refkv-python/src/lib.rs, the module `refkv._core`).

use crate::error::Error;

pub mod array;
pub mod error;
pub mod expr;
pub mod formats;
pub mod host;
pub mod infra;
pub mod ir;
pub mod out;
pub mod project;
pub mod routines;
pub mod rules;
pub mod run;
pub mod zarr_stored;

#[cfg(target_arch = "wasm32")]
pub mod wasm;

/// A sans-IO parser: `step` gives the next batch of ranges to read (or done),
/// `feed` gives one range's bytes, `finish` the IR and the parser's description of the source (each
/// profile's in its document's section "The description"), with the parser's counts
/// (`requests`, `requested`, `rounds`), which the run takes apart (`run::parse_counts`).
pub trait Parser {
    fn new(size: u64) -> Self;
    fn step(&mut self) -> crate::error::Res<run::step::Step>;
    fn feed(&mut self, offset: u64, data: Vec<u8>);
    fn finish(self) -> crate::error::Res<(ir::Ir, serde_json::Value)>;
    /// The profile the parser found the file to be, when the parser decides it (the TIFF
    /// parser's: TIFF, NDPI or QPTIFF); else None, and the run keeps its format.
    fn found(&self) -> Option<&'static str> {
        None
    }
}

/// `Parser` for a parser whose inherent methods are the trait's (`crate::parser!(Nd2);`, in the
/// parser's module).
macro_rules! parser {
    ($t:ty) => {
        impl $crate::Parser for $t {
            fn new(size: u64) -> Self {
                <$t>::new(size)
            }
            fn step(&mut self) -> crate::error::Res<$crate::run::step::Step> {
                <$t>::step(self)
            }
            fn feed(&mut self, offset: u64, data: Vec<u8>) {
                <$t>::feed(self, offset, data)
            }
            fn finish(self) -> crate::error::Res<($crate::ir::Ir, serde_json::Value)> {
                <$t>::finish(self)
            }
        }
    };
}
pub(crate) use parser;

/// Runs a parser over bytes in memory (tests, tools).
pub fn parse_bytes<P: Parser>(data: &[u8]) -> crate::error::Res<(ir::Ir, serde_json::Value)> {
    let mut p = P::new(data.len() as u64);
    loop {
        match p.step()? {
            run::step::Step::Read(r) => {
                for (o, n) in r {
                    p.feed(o, data[o as usize..(o + n) as usize].to_vec());
                }
            }
            run::step::Step::Beside => return Err(Error::rejected("the file names siblings, which its bytes alone cannot give")),
            run::step::Step::Done => break,
        }
    }
    p.finish()
}
