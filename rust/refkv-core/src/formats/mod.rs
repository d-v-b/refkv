//! Every format's module, `src/formats/<m>/mod.rs` (`<m>` the profile's name, `-` as `_`), by the
//! registry (formats/<name>/profile.json at the repository's root; build.rs), so that adding a
//! format adds its own directory and edits no shared list. A format's directory holds its parser,
//! its own modules (its description, plan, stored arrays, codecs, store run), its source model
//! (`schema.json`), and its projection (`project.rs`), which build.rs mounts as
//! `crate::project::<m>` beside the projections' shared helpers.
//!
//! A format is what refkv reads: [`File`] for a format whose input is a file (its module's
//! `Profile`), [`Store`] for one whose input is a store, or a file with its siblings (its `Store`).
//! What refkv writes of what it read is a layout's ([`crate::layouts`]): refkv's convention of the
//! format is its projection's `Convention` (and `StoreConvention`), a
//! [`crate::layouts::Convention`] in its `project.rs`, which no parser uses, and refkv's plan of
//! a source, where a format has one, is its projection's `plan` module. A layout of the registry
//! (kind `layout`) is not a format: its directory is here, as every entry of the registry's is,
//! but its module (`Layout`, a [`crate::layouts::Beside`]) is mounted as `crate::layouts::<m>`.

use crate::ir::Ir;
use crate::parsed::Description;
use crate::parse::store::StoreParser;
use crate::parse::{AnyParser, FileParser};

include!(concat!(env!("OUT_DIR"), "/modules.rs"));

/// The bytes a file's signatures test, and of what a gzipped file inflates to (spec/zarrify.md §1.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>).
pub const SNIFF: usize = 552;
/// The bytes its late signatures test: up to a superblock after a 64 KiB user block.
pub const SNIFF_LATE: usize = 65_600;

// `Format`: one variant per file profile of the registry (formats/<name>/profile.json; build.rs)
include!(concat!(env!("OUT_DIR"), "/formats.rs"));

impl Format {
    /// The format of a profile's name, if a file profile's.
    pub fn from_name(s: &str) -> Option<Format> {
        Format::ALL.iter().copied().find(|f| f.name() == s)
    }

    /// The format a file's first bytes give, if one of these: the first, in the registry's
    /// `sniff` order, whose profile's `detect` takes the first `SNIFF` of them, else the first
    /// whose `detect_late` takes them all, else, of a gzip member, the first whose `detect_gzipped`
    /// takes what they inflate to (spec/zarrify.md §1.2
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>). A host passes
    /// `SNIFF` bytes, and `SNIFF_LATE` if that gives no format.
    pub fn sniff(head: &[u8]) -> Option<Format> {
        let early = &head[..head.len().min(SNIFF)];
        Format::SNIFFED
            .iter()
            .copied()
            .find(|f| f.file().detect(early))
            .or_else(|| Format::SNIFFED.iter().copied().find(|f| f.file().detect_late(head)))
            .or_else(|| {
                let inflated = crate::infra::gz::start(head, SNIFF as u64)?;
                Format::SNIFFED.iter().copied().find(|f| f.file().detect_gzipped(&inflated))
            })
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
    /// The profile's name, which a store run reports as its profile until its parser chooses a
    /// refinement.
    pub fn profile(self) -> &'static str {
        self.name()
    }

    /// The format a store's keys choose (spec/zarrify.md §1.4
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>): the first of
    /// [`StoreFormat::CHOSEN`] whose keys the store has; None for a store none chooses. Its profile
    /// is then the format's own or a refinement's whose detector claims the store
    /// (`crate::run::choose::StoreChooser`): a Zarr v2 store is OME-Zarr's or not.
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

/// Zarr v2 and v3 stores read as inputs: their arrays' stored descriptions (shared by both parsers).
pub mod zarr_stored;

/// The format families: each container's refinements (the profiles whose registry `chosen_by`
/// names it), which its parser reads by the hooks its module's `refine.rs` defines: in a run that
/// names a refinement with a detector of its own, or, for one with none, once it found the input to
/// be theirs; so its module
/// imports no refinement, while a refinement imports its container (build.rs).
pub mod refinements {
    include!(concat!(env!("OUT_DIR"), "/refinements.rs"));
}

/// Where a detector's test of a file stands: decided, or the ranges to read first.
pub enum Claim {
    Yes,
    No,
    Need(Vec<(u64, u64)>),
}

/// What a format's detector reads of a file of unknown format ([`File::probe`]): its first bytes,
/// up to [`SNIFF`] of them (`head`), its size, and every byte read for choosing so far (`fed`,
/// the head among them).
pub struct Probe<'a> {
    pub head: &'a [u8],
    pub size: u64,
    pub fed: &'a crate::infra::fed::Fed,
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
    /// The profile's detector, which chooses it for a file of unknown format, asked in the
    /// registry's `sniff` order apart from any parse (`crate::run::choose`): a cheap test of the
    /// file's own structure that may ask for more of its bytes, and that never reads what a parse
    /// finds or what an output can present. By default, the profile's signature (`detect`).
    fn probe(&self, p: &Probe<'_>) -> Claim {
        if self.detect(p.head) { Claim::Yes } else { Claim::No }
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
    fn probe(&self, p: &Probe<'_>) -> Claim;
    fn detect_late(&self, head: &[u8]) -> bool;
    fn detect_gzipped(&self, inflated: &[u8]) -> bool;
    fn parser(&self, size: u64) -> AnyParser;
    fn whole(&self) -> bool;
}

impl<P: File> AnyFile for P {
    fn detect(&self, head: &[u8]) -> bool {
        File::detect(self, head)
    }
    fn probe(&self, p: &Probe<'_>) -> Claim {
        File::probe(self, p)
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
    /// key `k`), whose `finish` gives a `Self::Description`.
    fn parser(&self, ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> crate::ir::Res<Box<dyn StoreParser>>;
    /// The profile of a store whose keys chose the format ([`StoreFormat::choose`]): the format's
    /// own, or one of its family's whose detector claims the store, or a document to read first
    /// (`crate::run::choose::StoreChooser`). `listed(key)` says whether the listing has `key`, and
    /// `doc(key)` is a document read (Err: it is not JSON, or could not be read), or None while it
    /// is not read. A document the detector needs but cannot read is its error (Err), which fails the
    /// choice: the store is rejected, to be read by naming its profile, never chosen as another
    /// profile for it. A format whose family has no refinement with a detector gives its own.
    fn detect(&self, _listed: &dyn Fn(&str) -> bool, _doc: &mut dyn FnMut(&str) -> Option<crate::ir::Res<crate::infra::json::Jv>>) -> crate::ir::Res<Detected> {
        Ok(Detected::Own)
    }
}

/// Where the detection of a store's profile stands ([`Store::detect`]).
#[derive(Debug, PartialEq, Eq)]
pub enum Detected {
    /// the store format's own profile
    Own,
    /// a refinement of the format, whose detector claims the store
    Refinement(&'static str),
    /// the key of a document to read first
    Need(String),
}

/// A [`Store`] of any format, which `StoreFormat::store` gives.
pub trait AnyStore: Sync {
    fn parser(&self, ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> crate::ir::Res<Box<dyn StoreParser>>;
    fn detect(&self, listed: &dyn Fn(&str) -> bool, doc: &mut dyn FnMut(&str) -> Option<crate::ir::Res<crate::infra::json::Jv>>) -> crate::ir::Res<Detected>;
}

impl<P: Store> AnyStore for P {
    fn parser(&self, ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> crate::ir::Res<Box<dyn StoreParser>> {
        Store::parser(self, ir, objects, keys)
    }
    fn detect(&self, listed: &dyn Fn(&str) -> bool, doc: &mut dyn FnMut(&str) -> Option<crate::ir::Res<crate::infra::json::Jv>>) -> crate::ir::Res<Detected> {
        Store::detect(self, listed, doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rejection_names_every_key_that_chooses() {
        for (_, by) in StoreFormat::CHOSEN {
            match by {
                ChosenBy::RootKeys(names) => assert!(names.iter().all(|n| NOT_CHOSEN.contains(n))),
                ChosenBy::Suffix(s) => assert!(NOT_CHOSEN.contains(&format!("ends in {s}"))),
            }
        }
    }
}
