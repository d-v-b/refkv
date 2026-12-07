//! What a refinement of the HDF5 container adds to its parser (a profile whose registry
//! `chosen_by` is `hdf5`, such as IMS and H5J), by the hooks of [`Refine`], which the refinement's
//! module implements as its `Refinement`: the parser asks each refinement in the table
//! `crate::formats::refinements::HDF5` and names none of them (formats/hdf5/spec.md §8.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#81-choosing-the-profile>).
//!
//! Once the superblock is read, the parser tests whether the file is a refinement's
//! ([`Refine::claims`]). A refinement reads a file it claims in one of two ways ([`Reading`]): in
//! place of the HDF5 parse, by a parser of its own fed every byte the parse was fed so far, which
//! reads the file from there (IMS's); or after it, by a phase of its own once the HDF5 description
//! is made, which adds a member to that description (H5J's channels).
//!
//! **Precedence is the kinds', not the table's**, whose order is the names' (H5J before IMS): the
//! parser tests every refinement that replaces the parse before any that extends it. A file a
//! replacing refinement claims is that profile's alone and never reaches the HDF5 parse that an
//! extension extends, so no extension's claim can stand beside it: an H5J file is "not an Imaris
//! file" (formats/h5j/spec.md §8.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#81-choosing-the-profile>). Within
//! a kind the table's order holds, and two refinements of one kind must claim no file in common.
//!
//! What a run asks of its parser ([`Refining`]) decides which claims count. The tests run in the
//! order above until one whose claim counts claims the file, so a run that requires a refinement
//! tests past a claim that does not count (an Imaris file's, in a run of the H5J profile), and
//! the run then reads what that refinement's reading reads; a store run tests no extension, as an
//! extension reads its file alone (formats/h5j/spec.md §8.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#81-choosing-the-profile>).

use super::description::{Description, File};
use super::R;
use crate::error::{Error, Res};
use crate::infra::fed::Fed;
use crate::ir::Ir;
use crate::parsed::{Parsed, Refined};
use crate::parse::step::Step;
use std::collections::HashMap;

/// A refinement of HDF5, which its module's `Refinement` implements.
pub trait Refine: Sync {
    /// How the refinement reads a file it claims.
    fn reading(&self) -> Reading;
    /// Whether the file is the refinement's, from the HDF5 structures `h` reads: `root` is the
    /// address of the root group's header. A structure on the test's path that does not read
    /// makes the file no refinement's (the HDF5 profile then reads or rejects it).
    fn claims(&self, h: &mut super::H5, root: u64) -> R<bool>;
}

/// How a refinement reads a file it claims.
pub enum Reading {
    /// In place of the HDF5 parse: the refinement's parser of a file of the given size, which is
    /// fed the bytes the parse was fed and from then on is the parse.
    Replaces(fn(u64) -> Box<dyn Replacement>),
    /// After the HDF5 parse's description: `start` begins the refinement's phase ([`Extension`]),
    /// and `unclaimed` is the rejection of a file its test does not claim in a run that requires
    /// the refinement ([`Refining::Requires`]).
    Extends { start: fn() -> Box<dyn Extension>, unclaimed: &'static str },
}

/// A replacing refinement's parser, which gives its description as the HDF5 parser's
/// (`Description::Refined`), so that a run of the HDF5 profile that becomes a run of the
/// refinement's has the description that profile takes.
pub trait Replacement: Send + Sync {
    fn step(&mut self) -> Res<Step>;
    fn feed(&mut self, offset: u64, data: Vec<u8>);
    fn finish(self: Box<Self>) -> Res<Parsed<Description>>;
    /// The caller's limits (`crate::Parser::limits`), told before it is fed.
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()>;
}

impl<P: crate::Parser<Description = Description> + Send + Sync> Replacement for P {
    fn step(&mut self) -> Res<Step> {
        crate::Parser::step(self)
    }
    fn feed(&mut self, offset: u64, data: Vec<u8>) {
        crate::Parser::feed(self, offset, data)
    }
    fn finish(self: Box<Self>) -> Res<Parsed<Description>> {
        crate::Parser::finish(*self)
    }
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        crate::Parser::limits(self, limits)
    }
}

/// An extending refinement's phase, after the HDF5 description: what it reads, what of its reading
/// the IR holds, and its member of the description.
pub trait Extension: Send + Sync {
    /// The phase, given the HDF5 description `file`, run in rounds as the parse's are: it reads
    /// what it wants of the bytes `store` holds, and when some are missing adds their ranges to
    /// `want` and fails with `Fail::Miss`, until it decides. None: the file is the refinement's.
    /// Some: it is not after all, and is the HDF5 profile's; the error rejects a run that requires
    /// the refinement.
    fn read(&mut self, file: &File, store: &Fed, want: &mut Vec<(u64, u64)>) -> R<Option<Error>>;
    /// The IRs that take the place of contiguous datasets' data, by the dataset header's address
    /// (`super::walk::Emit::inner`).
    fn inner(&self) -> HashMap<u64, &Ir>;
    /// The stored arrays of each IR grafted, the ids the graft gave it (`grafted`, by the dataset
    /// header's address) and its offset, which `super::stored::describe` places.
    fn grafts<'a>(&'a self, grafted: &'a HashMap<u64, Vec<u32>>) -> Vec<(&'a crate::array::Stored, &'a [u32], u64)>;
    /// The refinement's member of the description (`File::refined`), its element ids those
    /// `grafted` gives.
    fn description(&self, grafted: &HashMap<u64, Vec<u32>>) -> Res<Refined>;
    /// The caller's limits (`crate::Parser::limits`), told before its phase begins, for the IRs it
    /// grafts.
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()>;
}

/// Which refinements' claims count in a run; the module's precedence holds in each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refining {
    /// Any refinement's: a file run of the HDF5 profile, which becomes a run of the profile its
    /// parser chose (`crate::Parser::chosen`).
    Any,
    /// The extension's of this name alone, whose file the input must be: a run of that profile,
    /// which the input names (spec/zarrify.md §1.7
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>).
    /// Every test runs, the others' claims ignored; a file it does not claim is rejected with its
    /// `unclaimed`.
    Requires(&'static str),
    /// A store run's, which reads the files a file names (formats/hdf5/spec.md §8.6
    /// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#86-external-files>): no
    /// extension is tested, as each reads its file alone (formats/h5j/spec.md §8.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#81-choosing-the-profile>), so
    /// the store reads every file as HDF5; a
    /// replacing refinement still takes a file it claims, which the store then leaves out.
    Stored,
    /// None's: the named file of a run of the HDF5 profile its caller named (spec/zarrify.md §1.7
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>), a
    /// file run or a store run, which reads it as HDF5's, an IMS or H5J file too: no test runs.
    Named,
}

impl Refining {
    /// Whether the claim of the refinement `name` counts.
    pub fn counts(self, name: &str) -> bool {
        match self {
            Refining::Requires(n) => n == name,
            Refining::Any | Refining::Stored => true,
            Refining::Named => false,
        }
    }
}
