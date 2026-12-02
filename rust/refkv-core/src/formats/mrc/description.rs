//! The MRC profile's description of a file (formats/mrc/spec.md §8.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#85-the-description>): what the
//! parser found, which refkv's plan and projection read (`project.rs`). Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use serde::{Serialize, Serializer};
use serde_json::Value as J;

/// The description: the byte order, every field of the header as the root's source metadata gives
/// them, a gzipped file's inflated header, and the ids of its IR elements. It holds none of the
/// output's decisions (no data type, kind, axes or voxel size), and nothing of the array that its
/// stored array says (`stored.rs`): its shape, the bits of an element, its codecs and where its
/// data is.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub byte_order: &'static str,
    /// the header's fields, as source metadata (`project::header_json`)
    pub header: J,
    pub elements: Elements,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gzip: Option<Gzip>,
}

impl crate::parsed::Description for Description {}

/// The file's elements: the header and the extended header, or of a gzipped file, which has
/// neither, the stream. The header, or the stream, is the key of the array's description.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Elements {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extended: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<u32>,
}

/// Of a gzipped file (formats/mrc/spec.md §8.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#84-gzipped-files>), its inflated
/// header, which the IR cannot hold (its JSON: hex, `infra::gz::head`).
#[derive(Clone, Debug, Serialize)]
pub struct Gzip {
    #[serde(serialize_with = "hex")]
    pub head: Vec<u8>,
}

/// Bytes as `infra::gz::head` writes them.
fn hex<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    crate::infra::gz::head(bytes).serialize(s)
}
