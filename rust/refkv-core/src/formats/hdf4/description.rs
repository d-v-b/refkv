//! The HDF4 profile's description of a file (spec/zarrify/hdf4.md §9.6
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/hdf4.md#96-the-description>), which
//! `describe.rs` builds and refkv's plan reads (`project.rs`). Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use serde::Serialize;
use serde_json::Value as J;

pub use crate::formats::netcdf3::description::Text;

/// The description: the count of descriptors, the library version, the Vgroups, the Vdatas, the
/// SD interface's datasets, and the refs of the DFSD interface's datasets (NDG elements).
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub descriptors: usize,
    pub version: Option<Version>,
    pub vgroups: Vec<Vgroup>,
    pub vdatas: Vec<Vdata>,
    pub datasets: Vec<Dataset>,
    pub ndgs: Vec<u16>,
}

impl crate::parsed::Description for Description {}

/// The library version a file names (its version element).
#[derive(Clone, Debug, Serialize)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub release: u32,
    pub text: Text,
}

/// A Vgroup: its ref, name, class and version, its members and its version 4 attributes, each a
/// (tag, ref).
#[derive(Clone, Debug, Serialize)]
pub struct Vgroup {
    #[serde(rename = "ref")]
    pub rf: u16,
    pub name: Text,
    pub class: Text,
    pub version: u16,
    pub members: Vec<(u16, u16)>,
    pub attributes: Vec<(u16, u16)>,
}

/// A Vdata: its header's fields and its records' storage; of an attribute (class `Attr0.0`) the
/// profile reads, its value's bytes in hexadecimal and the value decoded.
#[derive(Clone, Debug, Serialize)]
pub struct Vdata {
    #[serde(rename = "ref")]
    pub rf: u16,
    pub name: Text,
    pub class: Text,
    pub version: u16,
    pub interlace: u16,
    pub records: u32,
    pub record_size: u16,
    pub fields: Vec<Field>,
    /// its version 4 attributes: (field index, or -1 for the whole Vdata; tag; ref)
    pub attributes: Vec<(i32, u16, u16)>,
    pub data: Option<Storage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<String>,
    /// the attribute's value as source metadata: a `char8` field's text, a number type's numbers,
    /// or null for another type
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<J>,
}

/// A Vdata's field: its name, type, size, offset in a record and order.
#[derive(Clone, Debug, Serialize)]
pub struct Field {
    pub name: Text,
    #[serde(rename = "type")]
    pub ty: u16,
    pub size: u16,
    pub offset: u16,
    pub order: u16,
}

/// A dataset of the SD interface: its Vgroup's ref, name, dimensions, attribute Vdatas' refs, its
/// NDG and SD refs, whether a coordinate variable, number type, dimension record, storage, and the
/// element of its stored array (`finish`'s).
#[derive(Clone, Debug, Serialize)]
pub struct Dataset {
    pub vgroup: u16,
    pub name: Text,
    pub dimensions: Vec<Dimension>,
    pub attributes: Vec<u16>,
    pub ndg: Option<u16>,
    pub sd: Option<u16>,
    pub coordinate: Option<bool>,
    pub number_type: Option<NumberType>,
    pub dimension_sizes: Option<Vec<u32>>,
    pub data: Option<Storage>,
    pub element: Option<u32>,
}

/// A dataset's dimension: its Vgroup's name, and whether it is the unlimited one (`UDim0.0`).
#[derive(Clone, Debug, Serialize)]
pub struct Dimension {
    pub name: Text,
    pub unlimited: bool,
}

/// A number type element's fields.
#[derive(Clone, Debug, Serialize)]
pub struct NumberType {
    pub version: u8,
    #[serde(rename = "type")]
    pub ty: u8,
    pub width: u8,
    pub class: u8,
}

/// A segment of an element's bytes: its offset in the file, or None for zeros (a linked block never
/// written), and its length.
pub type Segment = (Option<u64>, u64);

/// How an element is stored: plain (in linked blocks or not), compressed, chunked (a chunk's own
/// storage gives no table: `Unlisted`), external, or another special element.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Storage {
    Plain { length: u64, linked: bool, segments: Vec<Segment> },
    Compressed { length: u64, method: u16, model: u16, segments: Vec<Segment> },
    Chunked(Box<Chunked>),
    /// a chunked element named where its chunks are not listed (a chunk's own storage)
    #[serde(rename = "chunked")]
    Unlisted,
    External,
    Special { code: u16 },
}

/// A chunked element: its length, chunk table's ref, dimensions, fill value's bytes in
/// hexadecimal, and the chunks its table places.
#[derive(Clone, Debug, Serialize)]
pub struct Chunked {
    pub length: u64,
    pub table: u16,
    pub dimensions: Vec<ChunkDimension>,
    pub fill: String,
    pub chunks: Vec<Chunk>,
}

/// An axis of a chunked element: its flag, length and chunk length.
#[derive(Clone, Debug, Serialize)]
pub struct ChunkDimension {
    pub flag: u32,
    pub length: u64,
    pub chunk: u64,
}

/// A chunk: its coordinates in the grid, its element's tag and ref, and how that is stored.
#[derive(Clone, Debug, Serialize)]
pub struct Chunk {
    pub at: Vec<u64>,
    pub tag: u16,
    #[serde(rename = "ref")]
    pub rf: u16,
    pub data: Option<Storage>,
}
