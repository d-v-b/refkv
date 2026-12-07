//! A store format's parser: what it asks of its run ([`crate::run::store::StoreRun`]) and what the
//! run tells it.

use crate::error::Error;
use crate::ir::Ir;
use crate::parsed::AnyDescription;
use serde_json::Value as J;

/// A batch of reads a store parser asks for, or done.
pub enum StoreStep {
    /// (object, offset, length): `object` indexes the listing.
    Read(Vec<(usize, u64, u64)>),
    /// Keys the parser needs to know about, which the listing does not have (a VSI input's
    /// tile files, formats/vsi/spec.md §9.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#92-the-tile-files>): the
    /// host tells which exist, and their sizes (`StoreRun::found`), each found one becoming an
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
    /// the first step (`StoreRun::ignore`): a SAFE directory's are its directories. The
    /// recorded ignored keys are told apart ([`StoreParser::ignored`]).
    fn folders(&mut self, _folders: &[String]) {}
    /// The keys the listing ignored and the store reader recorded (in the order of their UTF-8
    /// bytes), told before the first step (`StoreRun::ignore`), for a projection that reads
    /// them, and keeps them in its own description: a projection takes the description as its own
    /// type, which holds only what the parser kept. Whatever it keeps, the run gives the
    /// description a host sees its `ignored`, and `refkv_source` records them (`Listed`).
    fn ignored(&mut self, _keys: &[String]) {}
    /// The caller wants the IR's stored arrays described in full, told before the first step
    /// (`StoreRun::describe`): the parser may then read what only that description needs, which no
    /// output does (spec/stored-array.md §6
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir>, "In full").
    /// Without it, the parser reads only what its output needs.
    fn describe_in_full(&mut self) {}
    /// The caller named the run's profile (spec/zarrify.md §1.7
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>), told
    /// before the first step: a container's parser then reads the store as the container's, and
    /// chooses none of its specializations (`chosen` is None). A parser of no container ignores it.
    fn named(&mut self) {}
    /// The caller named the refinement `profile` of the parser's format, which a detector chose or
    /// the caller asked for (spec/zarrify.md §1.7
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>), told
    /// before the first step: the parser reads the store as that refinement's, rejects one the
    /// refinement's test does not claim, and `chosen` gives it. It gives the refinement's name; a
    /// format with no such refinement gives an internal error.
    fn refinement(&mut self, profile: &str) -> crate::ir::Res<&'static str> {
        Err(crate::error::Error::internal(format!("{profile} is no refinement of this store format")))
    }
    /// The caller's limits (`crate::limits`), told before the first step: the run sets them on the
    /// listing's IR it gives the parser, and the parser passes them to each file parser it runs
    /// (`crate::Parser::limits`). A parser may not ignore them.
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()>;
    /// The IR (finished: `check::finish`) and the parser's description of the input (the design of
    /// d-v-b/refkv#278, "The description"; each profile's in its document's section "The
    /// description"), which its layouts read: its format's `formats::Store::Description`.
    fn finish(self: Box<Self>) -> crate::ir::Res<(Ir, Box<dyn AnyDescription>)>;
    /// The parser's own counts (its batches), which the output's summary holds after the
    /// projection's members, asked before [`StoreParser::finish`]; null for none. The run adds its
    /// layouts' batch to `batches`.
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
    /// file having none (GRIB's index files): a run given a scope (`StoreRun::scope`) answers
    /// such a probe outside it absent, and rejects any other.
    fn optional(&self, key: &str) -> bool {
        let _ = key;
        false
    }
}
