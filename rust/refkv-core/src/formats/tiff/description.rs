//! The TIFF family's description of a file (formats/tiff/spec.md §7.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#76-the-description>), and of an
//! image across files (formats/tiff/spec.md §7.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#74-several-files>): what the
//! parser found (`describe.rs`), which refkv's plan reads (`plan.rs`). One parser describes a
//! TIFF and its refinements' files, so the family's profiles share one type, [`Description`],
//! which holds a refinement's own description of a file (NDPI's, formats/ndpi/spec.md §7.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#71-the-description>) without
//! naming its type. Its JSON, a host's `description()`, is its `Serialize`'s.

use super::{Loaded, Refine, Typed};
use crate::infra::text::text_json;
use crate::parsed::Refined;
use serde::ser::{SerializeMap, SerializeSeq, SerializeStruct};
use serde::{Serialize, Serializer};
use serde_json::Value as J;

/// The description of a file: a TIFF's (or a refined file's that TIFF describes, a QPTIFF's), or
/// a refinement's own (an NDPI's).
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Description {
    Tiff(Box<TiffFile>),
    Refined(RefinedFile),
}

impl crate::parsed::Description for Description {}

/// A refined file's description that its refinement makes itself (`refine::Refine::describe_file`):
/// the refinement, and its description, whose JSON is the refinement's own.
#[derive(Clone)]
pub struct RefinedFile {
    pub refinement: &'static dyn Refine,
    pub description: Refined,
}

impl std::fmt::Debug for RefinedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.description.fmt(f)
    }
}

impl Serialize for RefinedFile {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.description.serialize(s)
    }
}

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
/// `Loaded`, or a refinement's `Typed`, NDPI's).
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

/// A value read by its field type as the description writes it: integers, floats as
/// `infra::number::tagged_float_json` writes them, rationals as `[numerator, denominator]` pairs.
impl Serialize for Entry<Typed> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.value {
            Typed::Ints(v) => self.write(v, s),
            Typed::Signed(v) => self.write(v, s),
            Typed::Floats(v) => self.write(&v.iter().map(|&x| crate::infra::number::tagged_float_json(x.to_bits(), 8, x)).collect::<Vec<J>>(), s),
            Typed::Rats(r) => self.write(r, s),
        }
    }
}

/// An IFD's entries, as an object by tag number in the IFD's order.
pub(crate) fn tags<V, S: Serializer>(tags: &[Entry<V>], s: S) -> Result<S::Ok, S::Error>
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
pub(crate) fn base64_or_null<S: Serializer>(b: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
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
/// reads of the summary, which its JSON does not repeat. The summary, read as deep as it nests
/// within the caller's `json_depth`, is copied, written and dropped a level at a time
/// (`crate::infra::deep::Json`).
#[derive(Clone, Debug, Serialize)]
pub struct MicroManager {
    pub summary: crate::infra::deep::Json,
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
    pub channel_names: Vec<crate::infra::deep::Json>,
}

impl MicroManager {
    /// The header of `summary` (a JSON object) and the index map's `entries`.
    pub fn new(summary: J, entries: Vec<MmEntry>) -> MicroManager {
        let positive = |k: &str| summary[k].as_f64().map(f64::abs).filter(|v| *v > 0.0);
        let (pixel_size_um, z_step_um) = (positive("PixelSize_um"), positive("z-step_um"));
        let names = summary["ChNames"].as_array().into_iter().flatten().take(super::MAX_OMERO as usize);
        let channel_names = names.map(|n| crate::infra::deep::Json(crate::infra::deep::clone_json(n))).collect();
        MicroManager { summary: crate::infra::deep::Json(summary), entries, pixel_size_um, z_step_um, channel_names }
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
