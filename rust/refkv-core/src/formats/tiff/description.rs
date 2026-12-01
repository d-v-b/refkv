//! The TIFF family's description of a file (formats/tiff/spec.md §7.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#76-the-description>,
//! formats/ndpi/spec.md §7.1 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#71-the-description>),
//! and of an image across files (formats/tiff/spec.md §7.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#74-several-files>): what the
//! parser found (`describe.rs`), which refkv's plan reads (`plan.rs`). One parser describes a
//! TIFF, a QPTIFF and an NDPI, so the three profiles share one type, [`Description`]. Its JSON,
//! a host's `description()`, is its `Serialize`'s.

use super::{Loaded, Nv};
use crate::infra::text::text_json;
use serde::ser::{SerializeMap, SerializeSeq, SerializeStruct};
use serde::{Serialize, Serializer};
use serde_json::Value as J;

/// The description of a file: a TIFF's or a QPTIFF's, or an NDPI's.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Description {
    Tiff(Box<TiffFile>),
    Ndpi(Box<NdpiFile>),
}

impl crate::parsed::Description for Description {}

/// A file's byte order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ByteOrder {
    Little,
    Big,
}

/// A TIFF or a QPTIFF: its header, its tree's IFDs (`chain`: the main chain's, by index in
/// `ifds`), the short last LZW strips it read for their tails, and, of a TIFF but not of a
/// QPTIFF, the structures the first IFD's ImageDescription and the file's header hold.
#[derive(Clone, Debug, Serialize)]
pub struct TiffFile {
    pub byte_order: ByteOrder,
    pub bigtiff: bool,
    pub size: u64,
    pub chain: Vec<usize>,
    pub ifds: Vec<TiffIfd>,
    pub lzw_tails: Vec<LzwTail>,
    /// None of a QPTIFF, whose description has none of these members
    #[serde(flatten)]
    pub structures: Option<Structures>,
}

/// A TIFF's structures: its OME-XML, its Micro-Manager header, its ImageJ hyperstack and its
/// Aperio description, each null where it has none.
#[derive(Clone, Debug, Serialize)]
pub struct Structures {
    pub ome: Option<Ome>,
    pub micromanager: Option<MicroManager>,
    pub imagej: Option<ImageJ>,
    pub aperio: Option<Pairs>,
}

/// An IFD of the tree: where it is, its element, its SubIFDs (by index in `ifds`), the values of
/// the tags the profile reads (written as an object by tag number, in the IFD's order), its
/// `tiles` and `strips` elements (null until the parse is done, and where it has none), and, of
/// a refined file, the member its refinement adds (QPTIFF's `qpi`, its QPI description).
#[derive(Clone, Debug, Serialize)]
pub struct TiffIfd {
    pub offset: u64,
    pub element: u32,
    pub subifds: Vec<usize>,
    #[serde(serialize_with = "tags")]
    pub tags: Vec<Entry<Loaded>>,
    pub tiles: Option<u32>,
    pub strips: Option<u32>,
    #[serde(flatten)]
    pub refined: IfdMember,
}

/// The member a refinement adds to an IFD's description (`refine::Refine::ifd_member`), by its
/// name, with the refinement's own description of the IFD, null where it has none; no member of
/// a TIFF's IFD.
#[derive(Clone, Debug, Default)]
pub struct IfdMember(pub Option<(&'static str, Option<crate::parsed::Refined>)>);

impl Serialize for IfdMember {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(self.0.is_some() as usize))?;
        if let Some((name, value)) = &self.0 {
            m.serialize_entry(name, value)?;
        }
        m.end()
    }
}

/// An IFD's entry of a tag the description holds: its field type, count and value (a TIFF's
/// `Loaded`, an NDPI's `Nv`).
#[derive(Clone, Debug)]
pub struct Entry<V> {
    pub tag: u16,
    pub typ: u16,
    pub count: u64,
    pub value: V,
}

impl<V> Entry<V> {
    fn write<S: Serializer>(&self, value: &impl Serialize, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_struct("Entry", 3)?;
        m.serialize_field("type", &self.typ)?;
        m.serialize_field("count", &self.count)?;
        m.serialize_field("value", value)?;
        m.end()
    }
}

/// A TIFF value as the description writes it: integers as a list, a rational as `[numerator,
/// denominator]` pairs, ImageDescription as a text value (up to its first NUL), and other bytes
/// (JPEGTables) in base64.
impl Serialize for Entry<Loaded> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.value {
            Loaded::Ints(v) => self.write(v, s),
            Loaded::Pairs(p) => self.write(p, s),
            Loaded::Bytes(b) if self.tag == 270 => self.write(&text_json(b.split(|&c| c == 0).next().unwrap_or(&[])), s),
            Loaded::Bytes(b) => self.write(&crate::infra::text::base64(b), s),
        }
    }
}

/// An NDPI value as the description writes it: integers, floats as `project::float_json` writes
/// them, rationals as `[numerator, denominator]` pairs.
impl Serialize for Entry<Nv> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.value {
            Nv::Ints(v) => self.write(v, s),
            Nv::Signed(v) => self.write(v, s),
            Nv::Floats(v) => self.write(&v.iter().map(|&x| crate::project::float_json(x.to_bits(), 8, x)).collect::<Vec<J>>(), s),
            Nv::Rats(r) => self.write(r, s),
        }
    }
}

/// An IFD's entries, as an object by tag number in the IFD's order.
fn tags<V, S: Serializer>(tags: &[Entry<V>], s: S) -> Result<S::Ok, S::Error>
where
    Entry<V>: Serialize,
{
    let mut m = s.serialize_map(Some(tags.len()))?;
    for t in tags {
        m.serialize_entry(&t.tag.to_string(), t)?;
    }
    m.end()
}

/// Bytes, written in base64.
fn base64<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&crate::infra::text::base64(b))
}

/// Bytes or none, written in base64 or as null.
fn base64_or_null<S: Serializer>(b: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
    match b {
        Some(b) => base64(b, s),
        None => s.serialize_none(),
    }
}

/// The short last strip `strip` of the tree's IFD `ifd` (by index in `ifds`) in LZW strips, read
/// at `offset` for `read` bytes: its stream cut where its rows end and continued with zero rows
/// (`lzw::tail`), or why it could not be.
#[derive(Clone, Debug, Serialize)]
pub struct LzwTail {
    pub ifd: usize,
    pub strip: usize,
    pub offset: u64,
    pub read: u64,
    #[serde(flatten)]
    pub tail: Tail,
}

/// A short last LZW strip's tail: the bytes of its stream kept (`prefix`) and the bytes that end
/// it (`tail`, in base64), or the problem its stream has.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Tail {
    Tail {
        prefix: u64,
        #[serde(serialize_with = "base64")]
        tail: Vec<u8>,
    },
    Problem {
        problem: String,
    },
}

/// (name, value) pairs, written as an object in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pairs(pub Vec<(String, String)>);

impl Serialize for Pairs {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            m.serialize_entry(k, v)?;
        }
        m.end()
    }
}

/// The first IFD's OME-XML (formats/tiff/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#3-ome-xml>): the root's
/// `UUID`, the first image's name, its Pixels' attributes, its TiffData elements, its first
/// Plane at (0, 0, 0) and the attributes of its first `MAX_OMERO` Channels.
#[derive(Clone, Debug, Serialize)]
pub struct Ome {
    pub uuid: Option<String>,
    pub name: Option<String>,
    pub pixels: Pairs,
    pub tiff_data: Vec<TiffData>,
    pub plane: Option<Pairs>,
    pub channels: Vec<Pairs>,
}

/// A TiffData element: its attributes, the `FileName` of its `UUID` (or its text), and its
/// `UUID`'s text beside a `FileName`.
#[derive(Clone, Debug, Serialize)]
pub struct TiffData {
    pub attributes: Pairs,
    pub file: Option<String>,
    pub uuid: Option<String>,
}

/// A Micro-Manager stack file's own header (formats/tiff/spec.md §7.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#75-micro-manager-stacks>): its
/// summary, source metadata the plan copies as it is, and its index map; and what refkv's plan
/// reads of the summary, which its JSON does not repeat.
#[derive(Clone, Debug, Serialize)]
pub struct MicroManager {
    pub summary: J,
    #[serde(rename = "index_map")]
    pub entries: Vec<MmEntry>,
    /// the summary's `PixelSize_um`, its magnitude, when a number above 0
    #[serde(skip)]
    pub pixel_size_um: Option<f64>,
    /// the summary's `z-step_um`, its magnitude, when a number above 0
    #[serde(skip)]
    pub z_step_um: Option<f64>,
    /// the first `MAX_OMERO` members of the summary's `ChNames`, when a list
    #[serde(skip)]
    pub channel_names: Vec<J>,
}

impl MicroManager {
    /// The header of `summary` (a JSON object) and the index map's `entries`.
    pub fn new(summary: J, entries: Vec<MmEntry>) -> MicroManager {
        let positive = |k: &str| summary[k].as_f64().map(f64::abs).filter(|v| *v > 0.0);
        let (pixel_size_um, z_step_um) = (positive("PixelSize_um"), positive("z-step_um"));
        let channel_names = summary["ChNames"].as_array().into_iter().flatten().take(super::MAX_OMERO as usize).cloned().collect();
        MicroManager { summary, entries, pixel_size_um, z_step_um, channel_names }
    }
}

/// An entry of a Micro-Manager file's index map, written as `[channel, slice, frame, position,
/// ifd]`.
#[derive(Clone, Copy, Debug)]
pub struct MmEntry {
    pub channel: u32,
    pub slice: u32,
    pub frame: u32,
    pub position: u32,
    pub ifd: u32,
}

impl Serialize for MmEntry {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut q = s.serialize_seq(Some(5))?;
        for x in [self.channel, self.slice, self.frame, self.position, self.ifd] {
            q.serialize_element(&x)?;
        }
        q.end()
    }
}

/// An ImageJ hyperstack (formats/tiff/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#41-planes>): its images, frames,
/// channels and slices; of a stack in one IFD, the bytes of a plane, and each plane after the
/// first (null until the parse is done).
#[derive(Clone, Debug, Serialize)]
pub struct ImageJ {
    pub images: u64,
    pub frames: u64,
    pub channels: u64,
    pub slices: u64,
    pub plane_bytes: Option<u64>,
    pub planes: Option<Vec<ImageJPlane>>,
}

/// A plane after the first of an ImageJ stack in one IFD: its `imagej/planes/<p>` element, its
/// `strips` struct, and its strips' data elements in IFD 0's order.
#[derive(Clone, Debug, Serialize)]
pub struct ImageJPlane {
    pub element: u32,
    pub strips: u32,
    pub data: Vec<u32>,
}

/// An NDPI: its header (little-endian, never BigTIFF) and its main chain's IFDs.
#[derive(Clone, Debug, Serialize)]
pub struct NdpiFile {
    pub byte_order: ByteOrder,
    pub bigtiff: bool,
    pub size: u64,
    pub ifds: Vec<NdpiIfd>,
}

/// An NDPI IFD: where it is, its element, the values of its tags of NDPI's table, its `tiles`
/// element (null until the parse is done, and where it has none), and, of an image (a
/// Magnification above 0), what the plan reads of its tiles and its stream.
#[derive(Clone, Debug, Serialize)]
pub struct NdpiIfd {
    pub offset: u64,
    pub element: u32,
    #[serde(serialize_with = "tags")]
    pub tags: Vec<Entry<Nv>>,
    pub tiles: Option<u32>,
    #[serde(flatten)]
    pub image: Option<NdpiImage>,
    /// a `strips` member, null, which an image across files adds to every IFD of a file that has
    /// none (`set::remap`): never of a file run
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
    /// the acquisition's Fluorescence a single channel is labeled with: its text, when UTF-8,
    /// not empty and at most `MAX_NAME` bytes
    #[serde(skip)]
    pub label: Option<String>,
    #[serde(flatten)]
    pub stream: Option<Stream>,
}

/// An NDPI image's TileOffsets and TileByteCounts, each value plus its high table's times 2^32,
/// and whether its high tables fit them (`Tiff::ndpi_tiles`).
#[derive(Clone, Debug, Serialize)]
pub struct TileTables {
    pub offsets: Vec<u64>,
    pub byte_counts: Vec<u64>,
    pub high_tables_fit: bool,
}

/// A level's McuStarts with its McuStartsHighBytes (`Tiff::mcu_starts`).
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

/// The elements of an NDPI image's McuStarts and McuStartsHighBytes entries (`Tiff::ent_facts`).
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
        m.serialize_field("pixel_format", &crate::formats::ndpi::hex(&self.pixel_format))?;
        m.serialize_field("width", &self.width)?;
        m.serialize_field("height", &self.height)?;
        m.end()
    }
}

/// A JPEG strip's frame header (`ndpi::Frame`).
#[derive(Clone, Copy, Debug)]
pub struct Frame(pub crate::formats::ndpi::Frame);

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

/// An image across files (formats/tiff/spec.md §7.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#74-several-files>), the `tiff`
/// store run's: the named file's description, its key, each other file's key and description,
/// their elements those of the store IR, and the keys the listing ignored.
#[derive(Clone, Debug, Serialize)]
pub struct FileSet {
    #[serde(flatten)]
    pub named: Description,
    pub named_key: String,
    pub files: Vec<SetFile>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<String>,
}

/// A file of an image across files other than the named one: its key and description.
#[derive(Clone, Debug, Serialize)]
pub struct SetFile {
    pub key: String,
    pub description: Description,
}

impl crate::parsed::Description for FileSet {
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone(), empty_dirs: Vec::new() }
    }
    fn named_key(&self) -> Option<&str> {
        Some(&self.named_key)
    }
}
