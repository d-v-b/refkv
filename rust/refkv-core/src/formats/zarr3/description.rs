//! The Zarr v3 profile's description of a store, listed or zipped (formats/zarr3/spec.md §7.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#76-the-description>): each
//! candidate's document as parsed, and, of the zip form, the zip file's objects, which refkv's
//! plan (`project/zarr3_nodes.rs`) and projection (`project.rs`) read. Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use serde::Serialize;

/// The description: the store's form, each candidate's document, the documents the IR holds,
/// and, of the zip form, its stored objects, its compressed ones, the keys it ignored and its
/// entries' counts. It holds none of the output's decisions: which nodes are presented, and what
/// the hierarchy writes of each, are the plan's. Which candidates are nodes follows from their
/// documents (`super::nodes::walk`).
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub form: Form,
    /// the profile, `zarr3`
    pub profile: &'static str,
    pub candidates: Vec<Candidate>,
    /// the keys of the documents the IR holds, in path order
    pub documents: Vec<String>,
    /// the zip form's stored objects but the documents held: (key, data start, size), in key
    /// order
    #[serde(skip_serializing_if = "Option::is_none")]
    pub objects: Option<Vec<(String, u64, u64)>>,
    /// the zip form's objects that are not stored: (key, compression method), in key order
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compressed: Option<Vec<(String, u64)>>,
    /// the keys ignored, in the order of their UTF-8 bytes: the zip form's entries (always
    /// written), or the keys a listed store's reader recorded (`StoreParser::ignored`), written
    /// when there are any
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignored: Option<Vec<String>>,
    /// the zip form's counts of its entries
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts: Option<Counts>,
}

impl crate::parsed::Description for Description {
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone().unwrap_or_default(), empty_dirs: Vec::new() }
    }
}

/// The store's form (formats/zarr3/spec.md §7.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#72-reading>, §7.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#74-the-zip-form>).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    /// a listed store, whose objects are the listing's
    Store,
    /// a zip file whose entries are the store's objects
    Zip,
}

/// A candidate (a directory with a `zarr.json`): its path, and its document's JSON as parsed,
/// or why it does not parse, or why it was not read; and the caller's limit the reason is a
/// budget's, if it is one (`json_bytes`, `json_depth`), which refkv's plan names where the reason
/// refuses the store. The limit is no part of the description's JSON.
#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    pub path: String,
    #[serde(flatten)]
    pub read: Read,
    #[serde(skip)]
    pub limit: Option<&'static str>,
}

/// What reading a candidate's document gave.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Read {
    /// its JSON text, as parsed
    Json(String),
    /// why it does not parse
    Error(String),
    /// why it was not read
    Unread(String),
}

/// The zip form's counts: its entries, its objects (the last entry of each name), the entries a
/// later one of their name supersedes, and its empty objects.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Counts {
    pub entries: usize,
    pub objects: usize,
    pub superseded: usize,
    #[serde(rename = "emptyObjects")]
    pub empty_objects: u64,
}
