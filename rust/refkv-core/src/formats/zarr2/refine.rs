//! What a refinement of the Zarr v2 store format adds to its parser (a profile whose registry
//! `chosen_by` is `zarr2`, such as OME-Zarr): the test of whether a store is the refinement's
//! ([`Refine::claims`]). It is the refinement's detector, which the store chooser runs before any
//! parser, each refinement in the table `crate::formats::refinements::ZARR2` in turn until one
//! claims the store (`crate::run::choose::StoreChooser`); and a run that names the refinement runs
//! it again, after its batch of documents, rejecting a store it does not claim
//! ([`Refine::unclaimed`]). A store none claims is Zarr v2's. What a refinement adds to refkv's
//! convention, its layer, is the projection's (`layer.rs`, `crate::project::zarr2::layer`).

use crate::infra::json::Jv;
use crate::ir::Res;

/// Where a refinement's test of a store stands: decided, or a document to read first.
pub enum Claim {
    Yes,
    No,
    Need(String),
}

/// A refinement of Zarr v2 to its parser, which its module's `Refinement` implements.
pub trait Refine: Sync {
    /// Whether the store is the refinement's, or the key of a document to read first: `listed(key)`
    /// says whether the listing has `key`, and `doc(key)` is a listed document's value (Err: the
    /// rejection), or None while it is not read.
    fn claims(&self, listed: &dyn Fn(&str) -> bool, doc: &mut dyn FnMut(&str) -> Option<Res<Jv>>) -> Res<Claim>;
    /// The rejection of a store that a run naming the refinement reads and the test does not claim.
    fn unclaimed(&self) -> crate::error::Error;
}
