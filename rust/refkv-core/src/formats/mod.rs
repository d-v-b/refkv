//! Every format's module, `src/formats/<m>/mod.rs` (`<m>` the profile's name, `-` as `_`), by the
//! registry (formats/<name>/profile.json at the repository's root; build.rs), so that adding a
//! format adds its own directory and edits no shared list. A format's directory holds its parser,
//! its own modules (its description, plan, stored arrays, codecs, store run), its source model
//! (`schema.json`), and its projection (`project.rs`), which build.rs mounts as
//! `crate::project::<m>` beside the projections' shared helpers.
//!
//! A format is what refkv reads: [`File`] for a format whose input is a file (its module's
//! `Profile`), [`Store`] for one whose input is a store, or a file with its siblings (its
//! `Store`). What refkv writes of what it read is a layout's ([`crate::layouts`]): refkv's
//! convention of the format is its module's `Convention` (and `StoreConvention`), a
//! [`crate::layouts::Convention`]. A layout of the registry (kind `layout`) is not a format, but
//! has its home here too, as every entry of the registry does: its module declares the layout
//! (`Layout`, a [`crate::layouts::Beside`]).

use crate::ir::Ir;
use crate::out::Chunking;
use crate::parsed::Description;
use crate::parse::store::StoreParser;
use crate::parse::{AnyParser, FileParser};

include!(concat!(env!("OUT_DIR"), "/modules.rs"));

/// The format families: each container's refinements (the profiles whose registry `chosen_by`
/// names it), which its parser asks, by the hooks its module's `refine.rs` defines, whether the
/// input is theirs; so its module imports no refinement, while a refinement imports its container
/// (build.rs).
pub mod refinements {
    include!(concat!(env!("OUT_DIR"), "/refinements.rs"));
}

/// A format of files: its signature and its parser, which its module declares as `pub struct
/// Profile` (and `Format::file` names, as an [`AnyFile`]). The run and the hosts read a file
/// through nothing else; what is written of it is a layout's.
pub trait File: Sync + 'static {
    /// What the parser finds of a source, which a layout reads (the design of d-v-b/refkv#278,
    /// "The description"; each profile's in its document's section "The description").
    type Description: Description;
    /// Whether a file's first bytes (up to 552 of them) are the profile's signature; asked only
    /// of a profile the registry gives a `sniff` precedence.
    fn detect(&self, head: &[u8]) -> bool {
        let _ = head;
        false
    }
    /// Whether a file's first bytes (up to `SNIFF_LATE` of them), that no `detect` took, are the
    /// profile's late signature.
    fn detect_late(&self, head: &[u8]) -> bool {
        let _ = head;
        false
    }
    /// Whether the first bytes (up to 552 of them) a gzip member inflates to are the profile's
    /// signature, for a profile that reads a file gzipped whole.
    fn detect_gzipped(&self, inflated: &[u8]) -> bool {
        let _ = inflated;
        false
    }
    /// A parser of a file of `size` bytes, whose description is `Self::Description`, whichever
    /// profile of its family it chooses (`Parser::chosen`).
    fn parser(&self, size: u64) -> FileParser<Self::Description>;
    /// Whether the parser takes whole responses (it finds each range in them), rather than
    /// exactly the ranges it asked for.
    fn whole(&self) -> bool {
        true
    }
}

/// A [`File`] of any format, which `Format::file` gives.
pub trait AnyFile: Sync {
    fn detect(&self, head: &[u8]) -> bool;
    fn detect_late(&self, head: &[u8]) -> bool;
    fn detect_gzipped(&self, inflated: &[u8]) -> bool;
    fn parser(&self, size: u64) -> AnyParser;
    fn whole(&self) -> bool;
}

impl<P: File> AnyFile for P {
    fn detect(&self, head: &[u8]) -> bool {
        File::detect(self, head)
    }
    fn detect_late(&self, head: &[u8]) -> bool {
        File::detect_late(self, head)
    }
    fn detect_gzipped(&self, inflated: &[u8]) -> bool {
        File::detect_gzipped(self, inflated)
    }
    fn parser(&self, size: u64) -> AnyParser {
        File::parser(self, size).erase()
    }
    fn whole(&self) -> bool {
        File::whole(self)
    }
}

/// A format of stores: its parser, which its module declares as `pub struct Store` (and
/// `StoreFormat::store` names, as an [`AnyStore`]).
pub trait Store: Sync + 'static {
    /// What the parser finds of a store, which a layout reads.
    type Description: Description;
    /// The parser of the store whose listing's IR is `ir` (`objects[k]` the element of listed
    /// key `k`), whose `finish` gives a `Self::Description`. It reads the bytes refkv's
    /// convention copies, cut as `chunking` says (`StoreParser::copied`).
    fn parser(&self, ir: Ir, objects: Vec<u32>, keys: &[(String, u64)], chunking: &Chunking) -> crate::ir::Res<Box<dyn StoreParser>>;
}

/// A [`Store`] of any format, which `StoreFormat::store` gives.
pub trait AnyStore: Sync {
    fn parser(&self, ir: Ir, objects: Vec<u32>, keys: &[(String, u64)], chunking: &Chunking) -> crate::ir::Res<Box<dyn StoreParser>>;
}

impl<P: Store> AnyStore for P {
    fn parser(&self, ir: Ir, objects: Vec<u32>, keys: &[(String, u64)], chunking: &Chunking) -> crate::ir::Res<Box<dyn StoreParser>> {
        Store::parser(self, ir, objects, keys, chunking)
    }
}

/// Compiles only when the format `P` and the convention `C` of it take one description type: a
/// layout reads what the format declares its parser gives. build.rs asserts it of each format.
/// (That the parser gives it is the type of `File::parser`.)
#[allow(dead_code)]
pub(crate) const fn same_description<P, C>()
where
    P: File,
    C: crate::layouts::Convention<Description = P::Description>,
{
}

/// [`same_description`], of a store format. (That a store's parser gives what its format declares
/// is not checked: `Store::parser` erases it.)
#[allow(dead_code)]
pub(crate) const fn same_store_description<P, C>()
where
    P: Store,
    C: crate::layouts::Convention<Description = P::Description>,
{
}
