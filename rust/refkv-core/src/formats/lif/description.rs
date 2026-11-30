//! The LIF profile's description of a LIF, LOF or LIFEXT file, and of a LAS X project
//! (spec/zarrify/lif.md §9 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#9-the-description>):
//! what the parser found of the file's known structures, in Leica's own terms, beside the IR
//! (`describe.rs` and `xlef.rs` build it). refkv's plan (`plan.rs`) reads it. Its JSON, a host's
//! `description()`, is its `Serialize`'s.
//!
//! The attributes of the XML's elements are source metadata, which the output copies verbatim:
//! each element's attributes stay a JSON object, as the XML writes them. The attributes the plan
//! reads of an image's `Memory`, dimensions and channels are typed beside that object, as the XML
//! gives their text; they are not members of the JSON, whose object holds them already.

use serde::Serialize;
use serde_json::{Map, Value as J};

/// Which file of the family a file is (spec/zarrify/lif.md §2.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#22-the-xml-header>).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum File {
    Lif,
    Lof,
    Lifext,
}

impl File {
    /// Its name, as the description writes it.
    pub fn name(self) -> &'static str {
        match self {
            File::Lif => "lif",
            File::Lof => "lof",
            File::Lifext => "lifext",
        }
    }
}

/// A file's description: which file of the family it is, its size, its XML's characters, root,
/// version and first `Element`'s `UniqueID`, a LOF's own parts, every memory block the walk
/// found, the tail, and each image element of the XML. It holds none of an output's decisions:
/// the data type, the axes and their order, the channels' order and colors, the bands, the
/// fields, the scales and units, and which images are presented are refkv's plan's.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub file: File,
    pub size: u64,
    pub xml_characters: u64,
    /// the XML's root element's name; `Data` of an older writer's LOF
    pub root: Option<String>,
    /// the root's `Version` (2 where it has none that is an integer); none of an older writer's
    /// LOF, whose root has none and which is read as of version 2
    pub version: Option<u64>,
    pub unique_id: Option<String>,
    pub object: Option<Object>,
    pub blocks: Vec<Block>,
    pub tail: Option<Tail>,
    pub images: Vec<Image>,
}

impl crate::parsed::Description for Description {}

/// A LOF's parts that a LIF file does not have (spec/zarrify/lif.md §2.5
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#25-leica-object-files>): its two
/// version fields, where its XML block is and its XML's characters, and whether its XML is an
/// older writer's.
#[derive(Clone, Debug, Serialize)]
pub struct Object {
    pub versions: [u32; 2],
    pub xml_at: u64,
    pub xml_characters: u64,
    pub older: bool,
}

/// A memory block the walk found: where it starts, its ID (none where it is not well-formed
/// UTF-16, and of a LOF's one block, which has no ID field), its data's size and where its data
/// starts.
#[derive(Clone, Debug, Serialize)]
pub struct Block {
    pub offset: u64,
    pub id: Option<String>,
    pub size: u64,
    pub data: u64,
}

/// The bytes after the last block.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Tail {
    pub offset: u64,
    pub length: u64,
}

/// An image element of the XML (spec/zarrify/lif.md §2.3
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#23-images>): its `Name`, the
/// names of the elements down to it, the parent block a LIFEXT file's image names
/// (spec/zarrify/lif.md §2.6 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#26-lifext-files>),
/// its attributes, `Memory`, dimensions and channels, its `TileScanInfo` attachment, the memory
/// block it names (an index into `blocks`), and the key of its stored array.
#[derive(Clone, Debug, Serialize)]
pub struct Image {
    pub name: Option<String>,
    pub path: Vec<Option<String>>,
    pub parent: Option<String>,
    pub attributes: Map<String, J>,
    pub memory: Option<Memory>,
    pub dimensions: Vec<Dimension>,
    pub channels: Vec<Channel>,
    pub tile_scan: Option<TileScan>,
    pub block: Option<usize>,
    /// `[element, index]`: the element of the XML that declares the image's stored array, and the
    /// image's index among the images that XML declares; none of an image with no stored array,
    /// which refkv's plan rejects
    pub declared_by: Option<(u32, usize)>,
}

/// An image's `Memory` element: its attributes, and the one the plan reads.
#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct Memory {
    pub attributes: Map<String, J>,
    #[serde(skip)]
    pub memory_block_id: Option<String>,
}

impl Memory {
    /// The `Memory` of the element whose attributes are `attributes`.
    pub fn of(attributes: Map<String, J>) -> Memory {
        Memory { memory_block_id: attr(&attributes, "MemoryBlockID"), attributes }
    }
}

/// A `DimensionDescription`: its attributes, and those the plan reads, as given.
#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct Dimension {
    pub attributes: Map<String, J>,
    #[serde(skip)]
    pub dim_id: Option<String>,
    #[serde(skip)]
    pub number_of_elements: Option<String>,
    #[serde(skip)]
    pub bytes_inc: Option<String>,
    #[serde(skip)]
    pub length: Option<String>,
    #[serde(skip)]
    pub unit: Option<String>,
    #[serde(skip)]
    pub bit_inc: Option<String>,
}

impl Dimension {
    /// The dimension whose attributes are `attributes`.
    pub fn of(attributes: Map<String, J>) -> Dimension {
        Dimension {
            dim_id: attr(&attributes, "DimID"),
            number_of_elements: attr(&attributes, "NumberOfElements"),
            bytes_inc: attr(&attributes, "BytesInc"),
            length: attr(&attributes, "Length"),
            unit: attr(&attributes, "Unit"),
            bit_inc: attr(&attributes, "BitInc"),
            attributes,
        }
    }
}

/// A `ChannelDescription`: its attributes, and those the plan reads, as given.
#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct Channel {
    pub attributes: Map<String, J>,
    #[serde(skip)]
    pub data_type: Option<String>,
    #[serde(skip)]
    pub resolution: Option<String>,
    #[serde(skip)]
    pub bytes_inc: Option<String>,
    #[serde(skip)]
    pub channel_tag: Option<String>,
    #[serde(skip)]
    pub lut_name: Option<String>,
    #[serde(skip)]
    pub bit_inc: Option<String>,
}

impl Channel {
    /// The channel whose attributes are `attributes`.
    pub fn of(attributes: Map<String, J>) -> Channel {
        Channel {
            data_type: attr(&attributes, "DataType"),
            resolution: attr(&attributes, "Resolution"),
            bytes_inc: attr(&attributes, "BytesInc"),
            channel_tag: attr(&attributes, "ChannelTag"),
            lut_name: attr(&attributes, "LUTName"),
            bit_inc: attr(&attributes, "BitInc"),
            attributes,
        }
    }
}

/// An attribute of an element's attributes (`Tree::attrs`: each the first of its name, its
/// references decoded), as `Tree::attr` gives it.
fn attr(m: &Map<String, J>, name: &str) -> Option<String> {
    m.get(name).and_then(J::as_str).map(str::to_string)
}

/// An image's `TileScanInfo` attachment: its attributes, and each of its tiles'.
#[derive(Clone, Debug, Serialize)]
pub struct TileScan {
    pub attributes: Map<String, J>,
    pub tiles: Vec<Map<String, J>>,
}

// ---- a LAS X project (spec/zarrify/lif.md §8
// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/lif.md#8-las-x-documents>)

/// A LAS X project's description: the named document's version and key, the keys of the other
/// files the run found, the documents in the order they were read, the LOFs, each with its own
/// description, and the keys the store's listing ignored.
#[derive(Clone, Debug, Serialize)]
pub struct SetDescription {
    pub version: u64,
    pub named_key: String,
    pub files: Vec<String>,
    pub documents: Vec<Document>,
    pub lofs: Vec<Lof>,
    /// the keys the store's listing ignored (`StoreParser::ignored`), absent when none
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<String>,
}

impl crate::parsed::Description for SetDescription {
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone(), empty_dirs: Vec::new() }
    }
    fn named_key(&self) -> Option<&str> {
        Some(&self.named_key)
    }
}

/// A document of a project: its key, its element's `Name` and attributes, whether it is an image,
/// its `Memory`'s attributes and the children of that `Memory` that name files, the documents it
/// names, and the LOF its `Block` names (an index into `lofs`).
#[derive(Clone, Debug, Serialize)]
pub struct Document {
    pub key: String,
    pub name: Option<String>,
    pub attributes: Map<String, J>,
    pub image: bool,
    pub memory: Option<Map<String, J>>,
    pub entries: Vec<Entry>,
    pub references: Vec<Reference>,
    pub lof: Option<usize>,
}

/// A child of a document's `Memory` element that names a file: its tag, its `File`, and its
/// `Offset` and `Size` as given.
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub tag: String,
    pub file: String,
    pub offset: Option<String>,
    pub size: Option<String>,
}

/// A document's `Reference`: the key of the document it names, its `UUID`, and that document (an
/// index into `documents`).
#[derive(Clone, Debug, Serialize)]
pub struct Reference {
    pub key: String,
    pub uuid: Option<String>,
    pub document: usize,
}

/// A LOF of a project: its key and size, its object's element in the store IR, the document
/// whose `Block` names it (an index into `documents`), and its own description, whose elements
/// are the store IR's.
#[derive(Clone, Debug, Serialize)]
pub struct Lof {
    pub key: String,
    pub size: u64,
    pub object: u32,
    pub document: usize,
    pub description: Description,
}
