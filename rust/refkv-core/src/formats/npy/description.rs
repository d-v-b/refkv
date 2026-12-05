//! The NumPy profile's description of a file (formats/npy/spec.md §8.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#86-the-description>): what the parser
//! found, which refkv's plan and projection read (`project.rs`). Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use serde::Serialize;
use serde_json::Value as J;

/// The description: the root's source metadata, and the arrays the profile presents. It holds
/// none of the output's decisions: a data type, a chunk and a codec are the plan's, and so is
/// leaving out a member whose array would be at `refkv_source`, or whose name without `.npy` is not
/// a node name, which are here as any other.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub own: Own,
    pub arrays: Vec<PresentedArray>,
}

impl crate::parsed::Description for Description {}

/// The root's source metadata (formats/npy/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#51-the-root>): a `.npy` file's
/// header, or a `.npz` archive's members. The plan changes the entries of the members it leaves
/// out (`project.rs`, `own`).
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Own {
    /// a `.npy` file: its header, as source metadata (null where it was not read)
    Npy { array: Option<J> },
    /// a `.npz` archive: each member, in the central directory's order
    Npz { members: Vec<Member> },
}

impl Own {
    /// The input's kind, as the summary writes it.
    pub fn kind(&self) -> &'static str {
        match self {
            Own::Npy { .. } => "npy",
            Own::Npz { .. } => "npz",
        }
    }
}

/// A `.npz` archive's member: its entry's name, method and sizes, and the path of the array it
/// presents, or the reason it presents none; its header, as source metadata, once read.
#[derive(Clone, Debug, Serialize)]
pub struct Member {
    pub name: String,
    pub method: u64,
    pub size: u64,
    pub compressed_size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<J>,
}

/// An array the profile presents, or one refkv's output leaves out: its path, its header's text (None: not
/// text the profile reads), the element that keys its stored array's description (its `header`
/// element; None: no stored array), and, for a deflated member, its stream's CRC-32 and the size of
/// what it inflates to.
#[derive(Clone, Debug, Serialize)]
pub struct PresentedArray {
    pub path: String,
    pub header: Option<String>,
    pub stored: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deflate: Option<Deflate>,
}

/// A deflated member's CRC-32 and the size of what its stream inflates to, as the central
/// directory gives them.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Deflate {
    pub crc: u32,
    pub size: u64,
}
