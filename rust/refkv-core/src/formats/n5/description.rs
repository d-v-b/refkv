//! The N5 store format's description of a store (spec/zarrify/n5.md §8.3
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/n5.md#83-the-description>): each node,
//! by path and kind, with its document as parsed, which refkv's plan and projection
//! (`project.rs`) read. Its JSON, a host's `description()`, is its `Serialize`'s.

use serde::Serialize;

/// The description: each node, in the order read (from the root down), the documents the IR
/// holds, and the keys the listing ignored that the store reader recorded.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub nodes: Vec<Node>,
    /// the keys of the nodes' documents, in the order of the nodes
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

/// A node: its path, its kind, and its `attributes.json`'s JSON text, as parsed.
#[derive(Clone, Debug, Serialize)]
pub struct Node {
    pub path: String,
    pub kind: Kind,
    pub json: String,
}

/// A node's kind: a dataset (its document has `dimensions`), or a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Dataset,
    Group,
}
