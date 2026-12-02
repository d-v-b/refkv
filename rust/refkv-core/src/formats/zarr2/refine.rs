//! What a refinement of the Zarr v2 store format adds to it (a profile whose registry `chosen_by`
//! is `zarr2`, such as OME-Zarr). To its parser, the test of whether a store is the refinement's
//! ([`Refine::claims`]), which the parser runs after its batch of documents, each refinement in the
//! table `crate::formats::refinements::ZARR2` in turn until one claims the store. A store none
//! claims is Zarr v2's. To its convention, the layer the plan of a claimed store
//! (`project/zarr2_nodes.rs`) writes in place of the Zarr v2 convention's ([`Refine::layer`]).

use crate::infra::json::Jv;
use crate::ir::Res;
use serde_json::{Map, Value as J};
use std::collections::{BTreeMap, HashMap};

/// Where a refinement's test of a store stands: decided, or a document to read first.
pub enum Claim {
    Yes,
    No,
    Need(String),
}

/// What the Zarr v2 convention made of a store's nodes, which a refinement's layer reads.
pub struct Found<'a> {
    /// each explicit group's attributes, an empty object where it has none, by path
    pub groups: BTreeMap<String, Jv>,
    /// each array presented, by path
    pub arrays: BTreeMap<String, Array>,
    /// why each array not presented is not, by path
    pub not_presented: &'a BTreeMap<String, String>,
    /// the store's objects, each its key and size
    pub objects: Vec<(String, u64)>,
}

/// An array presented: the dimensions of its `.zarray`, its Zarr v3 data type, and whether its
/// elements' bytes are its last axis.
pub struct Array {
    pub dims: usize,
    pub data_type: String,
    pub trailing: bool,
}

/// What a refinement writes in place of the Zarr v2 convention's.
#[derive(Default)]
pub struct Layer {
    /// what it writes of an explicit group, by path: of one it does not name, the Zarr v2
    /// convention's
    pub groups: BTreeMap<String, Group>,
    /// the `dimension_names` of an array, by path
    pub dims: HashMap<String, Jv>,
    /// the members it adds to the root's source metadata after the Zarr v2 convention's, each a
    /// path and the reason it is named for; one without any is not written
    pub reasons: Vec<(&'static str, BTreeMap<String, String>)>,
    /// the objects referenced at their own keys, where they are no chunk's
    pub objects: Vec<String>,
    /// the members it adds to the summary
    pub summary: Map<String, J>,
}

/// What a refinement writes of an explicit group.
pub struct Group {
    /// the attributes of its `zarr.json`, before refkv's
    pub written: Vec<(&'static str, Jv)>,
    /// the attributes its source metadata keeps
    pub attributes: Jv,
    /// the members it adds to its source metadata
    pub own: Vec<(&'static str, Jv)>,
}

/// The refinement `profile` names, if it names one: none is Zarr v2's own.
pub fn of(profile: &str) -> Option<&'static dyn Refine> {
    crate::formats::refinements::ZARR2.iter().find(|(name, _)| *name == profile).map(|(_, r)| *r)
}

/// A refinement of Zarr v2, which its module's `Refinement` implements.
pub trait Refine: Sync {
    /// Whether the store is the refinement's, or the key of a document to read first: `listed(key)`
    /// says whether the listing has `key`, and `doc(key)` is a listed document's value (Err: the
    /// rejection), or None while it is not read.
    fn claims(&self, listed: &dyn Fn(&str) -> bool, doc: &mut dyn FnMut(&str) -> Option<Res<Jv>>) -> Res<Claim>;
    /// What refkv's convention writes of a store the refinement claimed, beyond the Zarr v2
    /// convention's: its checks, which reject the store, and its layer.
    fn layer(&self, found: Found) -> Res<Layer>;
}
