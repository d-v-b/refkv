//! NDPI's description of a file (formats/ndpi/spec.md §7.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#71-the-description>): what the
//! TIFF parser found of an NDPI, which NDPI describes itself (`describe.rs`) and TIFF's
//! description holds as a refinement's (`tiff::description::Description::Refined`); refkv's plan
//! of it reads it (`plan.rs`). Its JSON, a host's `description()`, is its `Serialize`'s.

use crate::formats::tiff::description::{base64_or_null, tags, ByteOrder, Entry};
use crate::formats::tiff::Typed;
use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};
use serde_json::Value as J;

/// An NDPI: its header (little-endian, never BigTIFF) and its main chain's IFDs.
#[derive(Clone, Debug, Serialize)]
pub struct NdpiFile {
    pub byte_order: ByteOrder,
    pub bigtiff: bool,
    pub size: u64,
    pub ifds: Vec<NdpiIfd>,
}

impl crate::parsed::Description for NdpiFile {}

/// An NDPI IFD: where it is, its element, the values of its tags of NDPI's table, its `tiles`
/// element (null until the parse is done, and where it has none), and, of an image (a
/// Magnification above 0), what the plan reads of its tiles and its stream.
#[derive(Clone, Debug, Serialize)]
pub struct NdpiIfd {
    pub offset: u64,
    pub element: u32,
    #[serde(serialize_with = "tags")]
    pub tags: Vec<Entry<Typed>>,
    pub tiles: Option<u32>,
    #[serde(flatten)]
    pub image: Option<NdpiImage>,
    /// a `strips` member, null, which an image across files adds to every IFD of a file that has
    /// none (`describe::remap`): never of a file run
    #[serde(rename = "strips", skip_serializing_if = "Option::is_none")]
    pub set_strips: Option<()>,
}

/// An NDPI image's tiles with their high bytes, its McuStarts with McuStartsHighBytes, the
/// elements of those two entries, its focal offset, its acquisition tags (source metadata), and
/// its stream's header.
#[derive(Clone, Debug, Serialize)]
pub struct NdpiImage {
    pub tile_tables: Option<TileTables>,
    pub mcu_starts: Option<McuStarts>,
    pub elements: Elements,
    pub focal_offset: Option<i64>,
    pub acquisition: serde_json::Map<String, J>,
    #[serde(flatten)]
    pub stream: Option<Stream>,
}

/// An NDPI image's TileOffsets and TileByteCounts, each value plus its high table's times 2^32,
/// and whether its high tables fit them (`Tiff::high_tiles`).
#[derive(Clone, Debug, Serialize)]
pub struct TileTables {
    pub offsets: Vec<u64>,
    pub byte_counts: Vec<u64>,
    pub high_tables_fit: bool,
}

/// A level's McuStarts with its McuStartsHighBytes (`describe::mcu_starts`).
#[derive(Clone, Debug, Serialize)]
pub struct McuStarts {
    /// McuStarts, plus McuStartsHighBytes × 2^32 when `added`.
    pub starts: Vec<u64>,
    /// McuStartsHighBytes is absent or has as many values as McuStarts.
    pub same_length: bool,
    /// Checked only when `same_length` (true otherwise): McuStarts is not one in-line LONG, or
    /// McuStartsHighBytes is absent or holds its entry's high word, which its value has already.
    pub high_word: bool,
    /// McuStartsHighBytes is in `starts`: present, of the same length, and McuStarts not one
    /// in-line LONG.
    #[serde(rename = "high_added")]
    pub added: bool,
}

/// The elements of an NDPI image's McuStarts and McuStartsHighBytes entries
/// (`describe::ent_facts`).
#[derive(Clone, Debug, Serialize)]
pub struct Elements {
    pub mcu_starts: Option<EntryElements>,
    pub mcu_starts_high: Option<EntryElements>,
}

/// An entry's elements for the projection: its value's, its field type, and its high word's
/// where its value has it.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct EntryElements {
    pub value: Option<u32>,
    #[serde(rename = "type")]
    pub typ: u16,
    pub high: Option<u32>,
}

/// An NDPI image's stream header: a JPEG XR stream's, a JPEG strip's bytes before its first
/// restart interval (in base64), or a JPEG strip's frame header.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stream {
    Jpegxr {
        first: Option<[u64; 2]>,
        header: Option<XrHeader>,
        /// the header continues past the most bytes of the stream read for it (the budget
        /// `ndpi.max_stream_read`), and is None; only when it does
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        past_limit: bool,
    },
    JpegHeader(#[serde(serialize_with = "base64_or_null")] Option<Vec<u8>>),
    JpegFrame(Option<Frame>),
}

/// A JPEG XR stream's header: its pixel format's GUID (written as `ndpi::hex` writes it), its
/// width and its height.
#[derive(Clone, Copy, Debug)]
pub struct XrHeader {
    pub pixel_format: [u8; 16],
    pub width: u64,
    pub height: u64,
}

impl Serialize for XrHeader {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_struct("XrHeader", 3)?;
        m.serialize_field("pixel_format", &super::hex(&self.pixel_format))?;
        m.serialize_field("width", &self.width)?;
        m.serialize_field("height", &self.height)?;
        m.end()
    }
}

/// A JPEG strip's frame header (`ndpi::Frame`).
#[derive(Clone, Copy, Debug)]
pub struct Frame(pub super::Frame);

impl Serialize for Frame {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let f = &self.0;
        let mut m = s.serialize_struct("Frame", 5)?;
        m.serialize_field("at", &f.at)?;
        m.serialize_field("height", &f.height)?;
        m.serialize_field("width", &f.width)?;
        m.serialize_field("mcu_width", &f.mw)?;
        m.serialize_field("mcu_height", &f.mh)?;
        m.end()
    }
}
