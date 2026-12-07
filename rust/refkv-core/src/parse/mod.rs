//! What a parser is: a file's ([`Parser`], held as a [`FileParser`] or an [`AnyParser`]) and a store's
//! ([`store::StoreParser`]), sans-IO, what each asks of its host next, and what the formats' parsers
//! share around their own steps. A run ([`crate::run`]) drives one.

pub mod beside;
pub mod sans;
pub mod step;
pub mod store;

use crate::error::Error;
use crate::parse::step::Step;
use crate::parsed::{AnyDescription, Description, Parsed};
use std::marker::PhantomData;

/// A sans-IO parser: `step` gives the next batch of ranges to read (or done),
/// `feed` gives one range's bytes, `finish` the IR, the parser's description of the source (its
/// format's own type, `Description`; each profile's in its document's section "The
/// description"), and the parser's counts (`parsed::ParseStats`).
pub trait Parser {
    /// The format's description, which `finish` gives and the format's projection reads.
    type Description: Description;
    fn new(size: u64) -> Self;
    fn step(&mut self) -> crate::error::Res<Step>;
    fn feed(&mut self, offset: u64, data: Vec<u8>);
    fn finish(self) -> crate::error::Res<Parsed<Self::Description>>;
    /// The caller's limits (`crate::limits`), told before the first step: the parser sets them on
    /// each IR it builds (`Ir::limit`), and passes them to each parser it runs within its own, so
    /// that a source passes a limit only as a refusal naming it. A parser may not ignore them.
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()>;
    /// The caller wants the IR's stored arrays described in full, told before the first step: the
    /// parser may then read what only that description needs, which no output does
    /// (spec/stored-array.md §6
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir>, "In full").
    /// Without it, the parser reads only what its output needs.
    fn describe_in_full(&mut self) {}
    /// The caller named the run's profile (spec/zarrify.md §1.7
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>), told
    /// before the first step: a container's parser then reads the file as the container's, and
    /// chooses none of its specializations (`chosen` is None). A parser of no container ignores it.
    fn named(&mut self) {}
    /// The profile of the format's family the parser chose the file to be, once it is done: the
    /// container's own, or a refinement of it (a profile whose registry `chosen_by` is the
    /// container), from its table (`crate::formats::refinements`; an HDF5 file is HDF5's, IMS's or
    /// H5J's). The run becomes a run of it. None for a parser that chooses none, whose run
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
            fn step(&mut self) -> crate::error::Res<$crate::parse::step::Step> {
                <$t>::step(self)
            }
            fn feed(&mut self, offset: u64, data: Vec<u8>) {
                <$t>::feed(self, offset, data)
            }
            fn finish(self) -> crate::error::Res<$crate::parsed::Parsed<$d>> {
                <$t>::finish(self)
            }
            fn limits(&mut self, limits: &$crate::limits::Limits) -> crate::error::Res<()> {
                <$t>::limits(self, limits)
            }
        }
    };
}
pub(crate) use parser;

/// Runs a parser over bytes in memory (tests, tools).
pub fn parse_typed<P: Parser>(data: &[u8]) -> crate::error::Res<Parsed<P::Description>> {
    let mut p = P::new(data.len() as u64);
    loop {
        match p.step()? {
            Step::Read(r) => {
                for (o, n) in r {
                    p.feed(o, data[o as usize..(o + n) as usize].to_vec());
                }
            }
            Step::Beside => return Err(Error::rejected("the file names siblings, which its bytes alone cannot give")),
            Step::Done => break,
        }
    }
    p.finish()
}

/// `parse_typed`, with the description as JSON and the parser's counts among its members
/// (`parsed::Parsed::into_json`), as the tests and tools read it.
pub fn parse_bytes<P: Parser>(data: &[u8]) -> crate::error::Res<(crate::ir::Ir, serde_json::Value)> {
    parse_typed::<P>(data)?.erase().into_json()
}

/// A file run's parser, of any format.
pub struct AnyParser(Box<dyn Parse>);

/// A parse whose description is held as any format's.
pub type AnyParsed = Parsed<Box<dyn AnyDescription>>;

/// `Parser`, as a trait object (a run is sent between threads: the Python host releases the GIL).
trait Parse: Send + Sync {
    fn step(&mut self) -> crate::error::Res<Step>;
    fn feed(&mut self, o: u64, b: Vec<u8>);
    fn finish(self: Box<Self>) -> crate::error::Res<AnyParsed>;
    fn chosen(&self) -> Option<&'static str>;
    fn describe_in_full(&mut self);
    fn named(&mut self);
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()>;
}

impl<P: Parser + Send + Sync> Parse for P {
    fn step(&mut self) -> crate::error::Res<Step> {
        Parser::step(self)
    }
    fn feed(&mut self, o: u64, b: Vec<u8>) {
        Parser::feed(self, o, b)
    }
    fn finish(self: Box<Self>) -> crate::error::Res<AnyParsed> {
        Parser::finish(*self).map(Parsed::erase)
    }
    fn chosen(&self) -> Option<&'static str> {
        Parser::chosen(self)
    }
    fn describe_in_full(&mut self) {
        Parser::describe_in_full(self)
    }
    fn named(&mut self) {
        Parser::named(self)
    }
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        Parser::limits(self, limits)
    }
}

/// A file run's parser whose description is a `D`: what a format gives (`formats::File::parser`),
/// of which a run holds an [`AnyParser`].
pub struct FileParser<D>(Box<dyn Parse>, PhantomData<fn() -> D>);

impl<D: Description> FileParser<D> {
    /// A parser `P` of a file of `size` bytes.
    pub fn of<P: Parser<Description = D> + Send + Sync + 'static>(size: u64) -> Self {
        FileParser(Box::new(P::new(size)), PhantomData)
    }
    /// The parser of a format no file run reads, which rejects with `message` and so gives no
    /// description.
    pub fn refused(message: &'static str) -> Self {
        FileParser(Box::new(Refused(message)), PhantomData)
    }
    /// The parser, as any format's.
    pub fn erase(self) -> AnyParser {
        AnyParser(self.0)
    }
}

/// The parser of a format no file run reads: it rejects with its message.
struct Refused(&'static str);

impl Parse for Refused {
    fn step(&mut self) -> crate::error::Res<Step> {
        Err(Error::rejected(self.0))
    }
    fn feed(&mut self, _: u64, _: Vec<u8>) {}
    fn finish(self: Box<Self>) -> crate::error::Res<AnyParsed> {
        Err(Error::rejected(self.0))
    }
    fn chosen(&self) -> Option<&'static str> {
        None
    }
    fn describe_in_full(&mut self) {}
    fn named(&mut self) {}
    fn limits(&mut self, _: &crate::limits::Limits) -> crate::error::Res<()> { Ok(()) }
}

impl AnyParser {
    pub fn step(&mut self) -> crate::error::Res<Step> {
        self.0.step()
    }
    pub fn feed(&mut self, o: u64, b: Vec<u8>) {
        self.0.feed(o, b)
    }
    pub fn finish(self) -> crate::error::Res<AnyParsed> {
        self.0.finish()
    }
    /// The profile of its format's family the parser chose the file to be (`Parser::chosen`).
    pub fn chosen(&self) -> Option<&'static str> {
        self.0.chosen()
    }
    /// The caller wants the stored arrays described in full (`Parser::describe_in_full`).
    pub fn describe_in_full(&mut self) {
        self.0.describe_in_full()
    }
    /// The caller named the run's profile (`Parser::named`), told before the first step.
    pub fn named(&mut self) {
        self.0.named()
    }
    /// The caller's limits (`Parser::limits`), told before the first step.
    pub fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.0.limits(limits)
    }
}
