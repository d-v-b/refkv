//! The NIfTI profile's description of a single file or a header-and-image pair
//! (formats/nifti/spec.md §7.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#76-the-description>): what the
//! parser found, which refkv's plan and projection read (`project.rs`). Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use serde::{Serialize, Serializer};
use serde_json::Value as J;

/// The description: the version, the byte order and every field of the header as the root's
/// source metadata gives them, the extender's bytes (None for a pair's header file too short to
/// hold one), the voxel data's range (in what a gzipped file's stream inflates to), a gzipped
/// file's stream, the ids of the IR's elements, and a pair's files' keys. It holds none of the
/// output's decisions: no data type, axes, scales, affine or chunks.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub version: u8,
    pub byte_order: &'static str,
    /// the header's fields, as source metadata (`infra::record::header_json`)
    pub header: J,
    pub extender: Option<Vec<u8>>,
    pub voxels: Voxels,
    pub elements: Elements,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gzip: Option<Gzip>,
    /// a pair's header file's key
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_key: Option<String>,
    /// a pair's image file's key
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_key: Option<String>,
    /// the keys a pair's store listing ignored (`StoreParser::ignored`)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<String>,
}

impl crate::parsed::Description for Description {
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone(), empty_dirs: Vec::new() }
    }
}

/// The voxel data's range: its offset and its bytes.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Voxels {
    pub offset: u64,
    pub bytes: u64,
}

/// The elements the projection reads, as each kind of input has them.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Elements {
    /// a single file's: its header, its extender, its voxels and its extensions in the chain's order
    File { header: u32, extender: u32, voxels: u32, extensions: Vec<u32> },
    /// a gzipped file's: its voxels, the whole file
    Gzip { voxels: u32 },
    /// a pair's: the header file's header, extender (where the file holds one) and extensions, and
    /// the image file's voxels
    Pair {
        header: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        extender: Option<u32>,
        extensions: Vec<u32>,
        voxels: u32,
    },
}

impl Elements {
    /// The header's element, which holds its bytes (None: a gzipped file's, in its stream).
    pub fn header(&self) -> Option<u32> {
        match self {
            Elements::File { header, .. } | Elements::Pair { header, .. } => Some(*header),
            Elements::Gzip { .. } => None,
        }
    }

    /// The voxel data's element.
    pub fn voxels(&self) -> u32 {
        match self {
            Elements::File { voxels, .. } | Elements::Gzip { voxels } | Elements::Pair { voxels, .. } => *voxels,
        }
    }
}

/// A gzipped file's stream (formats/nifti/spec.md §7.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#74-gzipped-files>): the bytes
/// before its voxels, its inflated header, which the IR cannot hold (its JSON: hex,
/// `infra::gz::head`), and the extensions its start holds.
#[derive(Clone, Debug, Serialize)]
pub struct Gzip {
    pub skip: u64,
    #[serde(serialize_with = "hex")]
    pub head: Vec<u8>,
    pub extensions: Vec<Extension>,
}

/// An extension of a gzipped file's chain, as the root's source metadata gives it: its `esize`
/// and `ecode`, and the text of a text code's of at most `SHOWN` bytes (`infra::text::json_text`).
#[derive(Clone, Debug, Serialize)]
pub struct Extension {
    pub esize: i32,
    pub ecode: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<J>,
}

/// Bytes as `infra::gz::head` writes them.
fn hex<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    crate::infra::gz::head(bytes).serialize(s)
}
