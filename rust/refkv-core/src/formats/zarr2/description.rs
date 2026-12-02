//! The Zarr v2 store format's description of a store (formats/zarr2/spec.md §7.3
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#73-the-description>): each
//! node's documents as parsed, which refkv's plan (`project/zarr2_nodes.rs`) and projection
//! (`project.rs`) read. Its JSON, a host's `description()`, is its `Serialize`'s.

use serde::Serialize;

/// The description: the profile the store is decided to be, each node, the documents the IR
/// holds, and the keys the listing ignored that the store reader recorded. It holds none of the
/// output's decisions: a node's `zarr.json` and its source metadata are the plan's.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub profile: Profile,
    pub nodes: Vec<Node>,
    /// the keys of the documents the IR holds, in the order of the nodes, each node's own
    /// document first
    pub documents: Vec<String>,
    /// the recorded ignored keys, in the order of their UTF-8 bytes (`StoreParser::ignored`);
    /// none written when there are none
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<String>,
}

impl crate::parsed::Description for Description {
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone(), empty_dirs: Vec::new() }
    }
}

/// The profile a Zarr v2 store is decided to be: Zarr v2's, or OME-Zarr's when its root
/// declares OME-NGFF 0.4 (spec/zarrify.md §1.4
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Profile {
    #[serde(rename = "zarr2")]
    Zarr2,
    #[serde(rename = "ome-zarr")]
    OmeZarr,
}

impl Profile {
    /// The profile of the name `name`, if the description names it.
    pub fn from_name(name: &str) -> Option<Profile> {
        [Profile::Zarr2, Profile::OmeZarr].into_iter().find(|p| p.name() == name)
    }

    /// The profile's name, the convention the hierarchy declares.
    pub fn name(self) -> &'static str {
        match self {
            Profile::Zarr2 => "zarr2",
            Profile::OmeZarr => "ome-zarr",
        }
    }
}

/// A node: its path, its kind, and, for an array or an explicit group, its own document (its
/// `.zarray` or `.zgroup`) and its `.zattrs` if the listing has one.
#[derive(Clone, Debug, Serialize)]
pub struct Node {
    pub path: String,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<Document>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attributes: Option<Document>,
}

/// A node's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Array,
    Group,
    /// a group with no document of its own, an ancestor of a node
    Implicit,
}

/// A document of a node: its key, and its JSON as parsed, or why it does not parse, or why it
/// was not read.
#[derive(Clone, Debug, Serialize)]
pub struct Document {
    pub key: String,
    #[serde(flatten)]
    pub read: Read,
}

/// What reading a document gave.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Read {
    /// why it was not read: it is empty, or too large
    Unread(String),
    /// its JSON text, as parsed
    Json(String),
    /// why it does not parse
    Error(String),
}
