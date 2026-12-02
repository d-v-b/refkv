//! refkv's Rust core: sans-IO parsers of each format into refkv's internal intermediate
//! representation (design/ARCHITECTURE.md §3
//! <https://github.com/d-v-b/refkv/blob/main/design/ARCHITECTURE.md#3-proposal-an-intermediate-representation>),
//! a compact columnar IR with runs, with its invariants, the checker of a source model schema, the
//! projections, the run and the hosts' rules. The core has no I/O and builds for wasm32; the Python
//! bindings are a crate of their own (rust/refkv-python/src/lib.rs, the module `refkv._core`).

use crate::error::Error;

pub mod array;
pub mod codecs;
pub mod error;
pub mod expr;
pub mod formats;
pub mod host;
pub mod infra;
pub mod ir;
pub mod layouts;
pub mod out;
pub mod parsed;
pub mod project;
pub mod routines;
pub mod rules;
pub mod run;
pub mod zarr_stored;

#[cfg(target_arch = "wasm32")]
pub mod wasm;

/// A sans-IO parser: `step` gives the next batch of ranges to read (or done),
/// `feed` gives one range's bytes, `finish` the IR, the parser's description of the source (its
/// format's own type, `Description`; each profile's in its document's section "The
/// description"), and the parser's counts (`parsed::ParseStats`).
pub trait Parser {
    /// The format's description, which `finish` gives and the format's projection reads.
    type Description: parsed::Description;
    fn new(size: u64) -> Self;
    fn step(&mut self) -> crate::error::Res<run::step::Step>;
    fn feed(&mut self, offset: u64, data: Vec<u8>);
    fn finish(self) -> crate::error::Res<parsed::Parsed<Self::Description>>;
    /// The profile of the format's family the parser chose the file to be, once it is done: the
    /// container's own, or a refinement of it (a profile whose registry `chosen_by` is the
    /// container), from its table (`crate::formats::refinements`; a TIFF is TIFF's, NDPI's or
    /// QPTIFF's). The run becomes a run of it. None for a parser that chooses none, whose run
    /// keeps its format.
    fn chosen(&self) -> Option<&'static str> {
        None
    }
}

/// `Parser` for a parser whose inherent methods are the trait's, of the description `$d`
/// (`crate::parser!(Nd2, Description);`, in the parser's module).
macro_rules! parser {
    ($t:ty, $d:ty) => {
        impl $crate::Parser for $t {
            type Description = $d;
            fn new(size: u64) -> Self {
                <$t>::new(size)
            }
            fn step(&mut self) -> crate::error::Res<$crate::run::step::Step> {
                <$t>::step(self)
            }
            fn feed(&mut self, offset: u64, data: Vec<u8>) {
                <$t>::feed(self, offset, data)
            }
            fn finish(self) -> crate::error::Res<$crate::parsed::Parsed<$d>> {
                <$t>::finish(self)
            }
        }
    };
}
pub(crate) use parser;

/// Runs a parser over bytes in memory (tests, tools).
pub fn parse_typed<P: Parser>(data: &[u8]) -> crate::error::Res<parsed::Parsed<P::Description>> {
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

/// `parse_typed`, with the description as JSON and the parser's counts among its members
/// (`parsed::Parsed::into_json`), as the tests and tools read it.
pub fn parse_bytes<P: Parser>(data: &[u8]) -> crate::error::Res<(ir::Ir, serde_json::Value)> {
    parse_typed::<P>(data)?.erase().into_json()
}
