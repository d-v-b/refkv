//! The VSI profile's description of a slide (formats/vsi/spec.md §9.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#96-the-description>): what the
//! parser found of the `.vsi` file's and the tile files' known structures, in Olympus's own terms,
//! which refkv's plan (`plan.rs`) and projection read. Its JSON, a host's `description()`, is its
//! `Serialize`'s. The parser builds it in `describe.rs`.

use super::ets::Sis;
use super::tree::Value;
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Serialize, Serializer};

/// The description: the `.vsi` file, its TIFF header and IFDs, its metadata tree, its stacks, and
/// the tile files read.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    /// the `.vsi` file's key, size, and object element
    pub key: String,
    pub size: u64,
    pub element: u32,
    pub header: Header,
    pub ifds: Vec<Ifd>,
    /// the metadata tree, as the root's source metadata writes it (`tree::container_json`): as deep
    /// as the file's containers nest, so held as `deep::Json`
    pub tree: crate::infra::deep::Json,
    /// the second tag of the collection volume's `Default sample IFD` field
    pub macro_ifd: Option<u32>,
    pub stacks: Vec<Stack>,
    pub tile_files: Vec<TileFile>,
    /// the keys the store's listing ignored (`StoreParser::ignored`)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<String>,
}

impl crate::parsed::Description for Description {
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone(), empty_dirs: Vec::new() }
    }
}

/// The `.vsi` file's TIFF header, and its element.
#[derive(Clone, Debug, Serialize)]
pub struct Header {
    pub byte_order: String,
    pub magic: u16,
    pub first_ifd: u32,
    pub element: u32,
}

/// An IFD of the chain, or the EXIF IFD of one: where it is, the tags the profile reads (`Tag`,
/// written as an object by tag number), and, of a main-chain IFD in a TIFF region, its struct and
/// its strips' and tiles' data elements.
#[derive(Clone, Debug, Serialize)]
pub struct Ifd {
    pub index: usize,
    pub exif: bool,
    pub offset: u64,
    pub next: u32,
    #[serde(serialize_with = "tags")]
    pub tags: Vec<Tag>,
    pub element: Option<u32>,
    /// each entry's `data` element, or None for one the IR has none of
    pub strips: Option<Vec<Option<u32>>>,
    pub tiles: Option<Vec<Option<u32>>>,
}

impl Ifd {
    /// The tag `tag`, if the IFD has it.
    pub fn tag(&self, tag: u16) -> Option<&Tag> {
        self.tags.iter().find(|t| t.tag == tag)
    }

    /// The unsigned values of `tag`, where the profile reads them.
    pub fn ints(&self, tag: u16) -> Option<&[u64]> {
        match &self.tag(tag)?.value {
            Some(TagValue::Ints(v)) => Some(v),
            _ => None,
        }
    }
}

/// An IFD's entry of a tag the profile reads: its field type, count and value.
#[derive(Clone, Debug, Serialize)]
pub struct Tag {
    #[serde(skip)]
    pub tag: u16,
    #[serde(rename = "type")]
    pub typ: u16,
    pub count: u32,
    /// None for another type, or a value outside the file
    pub value: Option<TagValue>,
}

/// A tag's value: unsigned integers, or JPEGTables' bytes (written in base64).
#[derive(Clone, Debug)]
pub enum TagValue {
    Ints(Vec<u64>),
    Bytes(Vec<u8>),
}

impl Serialize for TagValue {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            TagValue::Ints(v) => v.serialize(s),
            TagValue::Bytes(b) => base64(b, s),
        }
    }
}

/// An IFD's tags, as an object by tag number in the IFD's order.
fn tags<S: Serializer>(tags: &[Tag], s: S) -> Result<S::Ok, S::Error> {
    let mut m = s.serialize_map(Some(tags.len()))?;
    for t in tags {
        m.serialize_entry(&t.tag.to_string(), t)?;
    }
    m.end()
}

/// Bytes, written in base64.
pub(crate) fn base64<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&crate::infra::text::base64(b))
}

/// A stack (formats/vsi/spec.md §2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#22-stacks>): its id, the values
/// the profile takes from the tree (each the first field of its tag, as read; None without it),
/// its dimensions, z increment and channels, and its tile file.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Stack {
    pub id: u32,
    pub name: Option<Value>,
    #[serde(rename = "type")]
    pub stack_type: Option<Value>,
    /// the table `stack_types`' name of its type
    pub type_name: Option<String>,
    pub has_external_file: Option<Value>,
    pub image_boundary: Option<Value>,
    pub dimension_sizes: Option<Value>,
    /// the second tags of the frame volume's `Default sample IFD` and `Coarse frame IFD` fields
    pub default_ifd: Option<u32>,
    pub coarse_ifd: Option<u32>,
    pub frame_scale: Option<Value>,
    pub frame_origin: Option<Value>,
    pub frame_unit: Option<Value>,
    pub display_limits: Option<Value>,
    pub creation_time: Option<Value>,
    /// the first number of the objective's magnification anywhere under the stack's properties
    pub magnification: Option<Value>,
    pub dimensions: Vec<Dimension>,
    pub z_increment: Option<Increment>,
    pub channels: Vec<Channel>,
    /// the index of its tile file in `tile_files`, where one was read
    pub tile_file: Option<usize>,
}

/// A dimension description volume of a stack: its second tag, its meaning's code where the tree
/// gives one, and its meaning (`z`, `t`, `c`, the table's name of the code, or `unknown`).
#[derive(Clone, Debug, Serialize)]
pub struct Dimension {
    pub index: usize,
    pub meaning_code: Option<Value>,
    pub meaning: String,
}

/// The z dimension's increment: its value and its unit's text.
#[derive(Clone, Debug, Serialize)]
pub struct Increment {
    pub value: Value,
    pub unit: Option<String>,
}

/// A channel of the c dimension (formats/vsi/spec.md §4.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#42-channels>): its names, its
/// LUT's color as `RRGGBB`, its display limits and its wavelength.
#[derive(Clone, Debug, Serialize)]
pub struct Channel {
    pub dimension_name: Option<String>,
    pub channel_name: Option<String>,
    pub lut_color: Option<String>,
    pub display_limits: Option<Value>,
    pub wavelength: Option<Value>,
}

/// A tile file read: its key, size, object element and stack (its index in `stacks`), its SIS and
/// ETS headers, its `ets` element, and its directory.
#[derive(Clone, Debug, Serialize)]
pub struct TileFile {
    pub key: String,
    pub size: u64,
    pub element: u32,
    pub stack: usize,
    pub sis: Sis,
    pub ets: EtsHeader,
    pub header: u32,
    pub tiles: Vec<Tile>,
}

/// A tile file's ETS header, as the profile reads it.
#[derive(Clone, Debug, Serialize)]
pub struct EtsHeader {
    pub version: i32,
    pub pixel_type: i32,
    pub channels: i32,
    pub colorspace: i32,
    pub compression: i32,
    pub quality: i32,
    pub tile_width: i32,
    pub tile_height: i32,
    pub tile_depth: i32,
    #[serde(serialize_with = "base64")]
    pub background: Vec<u8>,
    pub component_order: i32,
    pub use_pyramid: bool,
    pub dimensions: i32,
    /// the sizes of the first `dimensions` coordinates (at most 10)
    pub dimension_sizes: Vec<i32>,
}

/// A tile of the directory: its data element, offset and size, and its coordinates in the
/// record's order, written as one array `[element, offset, size, c0, c1, ...]`.
#[derive(Clone, Debug)]
pub struct Tile {
    pub element: u32,
    pub offset: i64,
    pub size: i32,
    pub coords: Vec<i32>,
}

impl Serialize for Tile {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut q = s.serialize_seq(Some(3 + self.coords.len()))?;
        q.serialize_element(&self.element)?;
        q.serialize_element(&self.offset)?;
        q.serialize_element(&self.size)?;
        for c in &self.coords {
            q.serialize_element(c)?;
        }
        q.end()
    }
}
