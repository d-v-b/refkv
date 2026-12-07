//! The safetensors profile's descriptions (formats/safetensors/spec.md §8.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#85-the-description>, of a
//! file; §9.7 <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#97-the-description>,
//! of a store), which refkv's plan reads (`plan.rs`). Their JSON, a host's `description()`, is
//! their `Serialize`'s.

use serde::Serialize;
use serde_json::Value as J;

/// A file's description (or a shard's in a store): its header's length, its `__metadata__`, each
/// tensor as its entry gives it, in the header's order, and the IR's elements.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub header_length: u64,
    /// the header's `__metadata__`, as source metadata
    pub metadata: Option<J>,
    pub tensors: Vec<Tensor>,
    pub elements: Elements,
}

impl crate::parsed::Description for Description {}

/// A tensor's header entry: its name, `dtype`, shape and `data_offsets`, and its other members,
/// as source metadata (an object, as deep as the header nests it).
#[derive(Clone, Debug, Serialize)]
pub struct Tensor {
    pub name: String,
    pub dtype: String,
    pub shape: Vec<u64>,
    pub data_offsets: [u64; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<crate::infra::deep::Json>,
}

/// The IR's elements of the header's length, the header, and each tensor's data, where it has
/// bytes.
#[derive(Clone, Debug, Serialize)]
pub struct Elements {
    pub length: u32,
    pub header: u32,
    pub tensors: Vec<Option<u32>>,
}

/// A store's description: each shard, in the listing's order, and each document (an index or a
/// configuration); and the keys the listing ignored, which the store reader recorded.
#[derive(Clone, Debug, Serialize)]
pub struct StoreDescription {
    pub shards: Vec<Shard>,
    pub documents: Vec<Document>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<String>,
}

impl crate::parsed::Description for StoreDescription {
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone(), empty_dirs: Vec::new() }
    }
}

/// A shard: its key and object, and its header's description, or why its header fails a check.
#[derive(Clone, Debug, Serialize)]
pub struct Shard {
    pub key: String,
    pub object: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<Description>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A JSON document beside the shards: its key and object, and its text, or why it was not read.
#[derive(Clone, Debug, Serialize)]
pub struct Document {
    pub key: String,
    pub object: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub json: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
