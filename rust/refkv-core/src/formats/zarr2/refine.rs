//! What a refinement of the Zarr v2 store format adds to its parser (a profile whose registry
//! `chosen_by` is `zarr2`, such as OME-Zarr): the test of whether a store is the refinement's,
//! which the parser runs after its batch of documents, each refinement in the table
//! `crate::formats::refinements::ZARR2` in turn until one claims the store. A store none claims is
//! Zarr v2's.

use crate::infra::json::Jv;
use crate::ir::Res;

/// Where a refinement's test of a store stands: decided, or a document to read first.
pub enum Claim {
    Yes,
    No,
    Need(String),
}

/// A refinement of Zarr v2, which its module's `Refinement` implements.
pub trait Refine: Sync {
    /// Whether the store is the refinement's, or the key of a document to read first: `listed(key)`
    /// says whether the listing has `key`, and `doc(key)` is a listed document's value (Err: the
    /// rejection), or None while it is not read.
    fn claims(&self, listed: &dyn Fn(&str) -> bool, doc: &mut dyn FnMut(&str) -> Option<Res<Jv>>) -> Res<Claim>;
}
