//! The HDF5 parser's description of a file (formats/hdf5/spec.md §8.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#87-the-description>): every
//! object of the file as the parser read it, with none of the hierarchy's decisions, which
//! refkv's convention makes from it (`crate::project::hdf5_nodes`). The parser describes an HDF5
//! file, one a refinement extends (the same, with the refinement's member: an H5J file's
//! channels), or one it handed to a refinement that replaces the parse (an Imaris file, as the IMS
//! parser describes it), each refinement's description held without its type
//! ([`crate::parsed::Refined`], `super::refine`); the HDF5 profile and its refinements each take
//! the one type, [`Description`]. Its JSON, a host's `description()`, is its `Serialize`'s.

use crate::error::{Error, Res};
use crate::parsed::Refined;
use serde::ser::{SerializeMap, Serializer};
use serde::Serialize;
use crate::infra::deep::Json;
use serde_json::{Map, Value as J};
use std::collections::BTreeMap;

/// What the HDF5 parser describes: an HDF5 file (with the member of a refinement that extends the
/// parse), or a file a refinement that replaces the parse read, as that refinement describes it
/// (an Imaris file's, its JSON the IMS parser's).
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Description {
    Hdf5(Box<File>),
    Refined(Refined),
}

impl crate::parsed::Description for Description {}

impl Description {
    /// The description of an HDF5 file: an internal error for a replacing refinement's.
    pub fn file(&self) -> Res<&File> {
        match self {
            Description::Hdf5(f) => Ok(f),
            Description::Refined(_) => Err(Error::internal("a refinement's description is not an HDF5 file's")),
        }
    }

    /// The description of a replacing refinement, which it takes as its own type
    /// ([`Refined::get`]): an internal error for an HDF5 file's.
    pub fn refined(&self) -> Res<&Refined> {
        match self {
            Description::Refined(d) => Ok(d),
            Description::Hdf5(_) => Err(Error::internal("an HDF5 file's description is not a refinement's")),
        }
    }
}

/// An HDF5 file: its superblock's version, its user block's bytes, its objects in canonical
/// order, and the member a refinement that extends the parse adds (an H5J file's channels).
#[derive(Clone, Debug)]
pub struct File {
    pub superblock: u8,
    pub user_block: u64,
    pub objects: Vec<Object>,
    /// the refinement's member: its name, the refinement's profile's, and its description, which
    /// the refinement takes as its own type ([`Refined::get`])
    pub refined: Option<(&'static str, Refined)>,
}

/// The members in order, the refinement's last, named by its profile (an H5J file's `h5j`), when
/// there is one.
impl Serialize for File {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("superblock", &self.superblock)?;
        m.serialize_entry("user_block", &self.user_block)?;
        m.serialize_entry("objects", &self.objects)?;
        if let Some((name, refined)) = &self.refined {
            m.serialize_entry(name, refined)?;
        }
        m.end()
    }
}

/// A segment of an object's path, or a link's name: its text, UTF-8, or else its bytes as Latin-1
/// (`crate::infra::text::text_json`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(untagged)]
pub enum Text {
    Utf8(String),
    Latin1 { latin1: String },
}

impl Text {
    /// The text of bytes `b`.
    pub fn of(b: &[u8]) -> Text {
        match std::str::from_utf8(b) {
            Ok(s) => Text::Utf8(s.to_string()),
            Err(_) => Text::Latin1 { latin1: crate::infra::text::latin1(b) },
        }
    }

    /// Its text, and whether its bytes are UTF-8.
    pub fn text(&self) -> (&str, bool) {
        match self {
            Text::Utf8(s) => (s, true),
            Text::Latin1 { latin1 } => (latin1, false),
        }
    }
}

/// An object of the file: its address, its canonical path's segments, its kind and attributes; a
/// group's links; a dataset's dimensions and what it is (`Dataset`), or why it does not read.
#[derive(Clone, Debug)]
pub struct Object {
    pub address: u64,
    pub segments: Vec<Text>,
    pub kind: Kind,
    pub attributes: Vec<Attribute>,
    pub group: Option<Group>,
    /// a dataset's dimensions, from its dataspace message, whatever else of it reads
    pub dims: Option<Vec<u64>>,
    /// a dataset's description, or the rejection its description records
    pub dataset: Option<Result<Box<Dataset>, String>>,
    /// why a dataset's elements or skipped chunks do not read
    pub unread: Option<String>,
}

/// An object's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Group,
    Dataset,
    NamedDatatype,
    Object,
}

/// A group's links, in ascending byte order of their names, and the creation order of each when
/// the group tracks it.
#[derive(Clone, Debug)]
pub struct Group {
    pub links: Vec<Link>,
    /// each link's creation order, by name, as source metadata
    pub link_order: Option<Map<String, J>>,
}

/// A link: soft, to a path; hard, to an address; or of another type, an external link's file and
/// path.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Link {
    Soft { name: Text, soft: String },
    Hard { name: Text, hard: u64 },
    Other {
        name: Text,
        #[serde(rename = "type")]
        kind: u8,
        file: Option<Text>,
        path: Option<Text>,
    },
}

impl Link {
    pub fn name(&self) -> &Text {
        match self {
            Link::Soft { name, .. } | Link::Hard { name, .. } | Link::Other { name, .. } => name,
        }
    }
}

/// An attribute: its name, and that it is shared, or its datatype (its description and its message's
/// bytes as hex), dimensions (None for a null dataspace), the bytes of a one-element value as hex,
/// and its value; or why it does not read. Its datatype's description, and a compound's value, nest
/// as deep as the datatype, so are held as `deep::Json`.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Attribute {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub datatype: Option<Json>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_hex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dims: Option<Option<Vec<u64>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    /// its value as source metadata, null of a null dataspace's; none when its datatype has no
    /// JSON form
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Json>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A dataset's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    Compact,
    Contiguous,
    Chunked,
    Null,
    Virtual,
}

/// A dataset: its datatype (its description and its message's bytes as hex), dimensions and
/// maximum dimensions, layout, filters, fill value, external files, chunks, storage, dimension
/// scale structures, and the elements the parser decodes. Its datatype's description nests as deep
/// as the datatype, so is held as `deep::Json`.
#[derive(Clone, Debug)]
pub struct Dataset {
    pub datatype: Json,
    pub type_hex: String,
    pub dims: Vec<u64>,
    /// None of an axis with no limit
    pub maxdims: Option<Vec<Option<u64>>>,
    pub layout: Layout,
    pub filters: Vec<Filter>,
    pub fill: Option<String>,
    /// the external files' (name, offset, size), None when they do not read; None outside of a
    /// dataset with external files
    pub external: Option<Option<Vec<(String, u64, u64)>>>,
    /// a chunked dataset's chunk shape, grid, index and whether its edge chunks are stored raw
    pub chunked: Option<Chunked>,
    pub storage: Storage,
    pub dimension_scale: Option<DimensionScale>,
    pub dimension_list: Option<DimensionList>,
    pub values: Option<Values>,
}

/// A filter of a dataset's pipeline: its ID and client data values.
#[derive(Clone, Debug, Serialize)]
pub struct Filter {
    pub id: u64,
    pub values: Vec<u32>,
}

/// A chunked dataset's chunk shape, grid, index type, and whether its edge chunks are stored raw.
#[derive(Clone, Debug, Serialize)]
pub struct Chunked {
    pub chunk: Vec<u64>,
    pub grid: Vec<u64>,
    pub index: &'static str,
    pub raw_edges: bool,
}

/// Where a dataset's elements are stored, the IR's element that holds them, and, in a store
/// run's description, its file's object.
#[derive(Clone, Debug, Serialize)]
pub struct Storage {
    #[serde(flatten)]
    pub kind: StorageKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<u32>,
}

/// A layout's storage: a compact dataset's data in the file; a contiguous dataset's address
/// (None when unallocated) and length, its offset in the file, and whether it lies outside the
/// file; a chunked dataset's chunks, its shortest chunk unfiltered, and its chunks of a filter
/// mask; none of another layout.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum StorageKind {
    Compact {
        offset: u64,
        length: usize,
    },
    Contiguous {
        address: Option<u64>,
        length: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        offset: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        outside: Option<bool>,
    },
    Chunked {
        count: usize,
        shortest: Option<u64>,
        masked: Vec<Masked>,
    },
    None {},
}

/// A chunk whose filter mask skips a filter: its grid index, size and mask, and the Adler-32 of its
/// bytes when deflate is the filter it skipped and they were read.
#[derive(Clone, Debug, Serialize)]
pub struct Masked {
    pub index: u64,
    pub size: u64,
    pub mask: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adler: Option<u32>,
}

/// A dataset's `CLASS` and `NAME`, the fixed-length strings of HDF5's Dimension Scales.
#[derive(Clone, Debug, Serialize)]
pub struct DimensionScale {
    #[serde(rename = "CLASS", skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(rename = "NAME", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A `DIMENSION_LIST` attribute: the count of scales of each entry (None when its data is not
/// whole entries) and each axis's scales' addresses (None when it is not a list of an entry an
/// axis, an axis's None when its scales do not read); or that it does not read.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum DimensionList {
    Unread { unread: bool },
    List { counts: Option<Vec<u32>>, scales: Option<Vec<Option<Vec<u64>>>> },
}

/// The elements the parser decodes: each string's (offset, length) in the file, flat, and their
/// count; a record's bytes as hex and the texts of each string and reference member; each
/// reference's path; or why they do not read.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Values {
    Strings { spans: Vec<u64>, count: usize },
    Records { elements: String, texts: Vec<Vec<String>> },
    References { paths: Vec<String> },
    Invalid { invalid: String },
}

impl Serialize for Object {
    /// The members in the order the description has always given them: a dataset's dimensions
    /// where its dataspace's are, else after its datatype.
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("address", &self.address)?;
        m.serialize_entry("segments", &self.segments)?;
        m.serialize_entry("kind", &self.kind)?;
        m.serialize_entry("attributes", &self.attributes)?;
        if let Some(g) = &self.group {
            m.serialize_entry("links", &g.links)?;
            if let Some(order) = &g.link_order {
                m.serialize_entry("link_order", order)?;
            }
        }
        let described = match &self.dataset {
            Some(Ok(d)) => Some(d),
            _ => None,
        };
        // the dataset's own dimensions take the place of its dataspace's
        if let Some(dims) = &self.dims {
            m.serialize_entry("dims", described.map_or(dims, |d| &d.dims))?;
        }
        if let Some(d) = described {
            m.serialize_entry("datatype", &d.datatype)?;
            m.serialize_entry("type", &d.type_hex)?;
            if self.dims.is_none() {
                m.serialize_entry("dims", &d.dims)?;
            }
            if let Some(x) = &d.maxdims {
                m.serialize_entry("maxdims", x)?;
            }
            m.serialize_entry("layout", &d.layout)?;
            m.serialize_entry("filters", &d.filters)?;
            if let Some(x) = &d.fill {
                m.serialize_entry("fill", x)?;
            }
            if let Some(x) = &d.external {
                m.serialize_entry("external", x)?;
            }
            if let Some(c) = &d.chunked {
                m.serialize_entry("chunk", &c.chunk)?;
                m.serialize_entry("grid", &c.grid)?;
                m.serialize_entry("index", c.index)?;
                m.serialize_entry("raw_edges", &c.raw_edges)?;
            }
            m.serialize_entry("storage", &d.storage)?;
            if let Some(x) = &d.dimension_scale {
                m.serialize_entry("dimension_scale", x)?;
            }
            if let Some(x) = &d.dimension_list {
                m.serialize_entry("dimension_list", x)?;
            }
            if let Some(x) = &d.values {
                m.serialize_entry("values", x)?;
            }
        }
        if let Some(Err(e)) = &self.dataset {
            m.serialize_entry("error", e)?;
        }
        if let Some(u) = &self.unread {
            m.serialize_entry("unread", u)?;
        }
        m.end()
    }
}

/// An HDF5 file that names siblings, read as a store (formats/hdf5/spec.md §8.6
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#86-external-files>): the named
/// file's key, the siblings found, and each file's description by its key, its storage elements
/// the store IR's.
#[derive(Clone, Debug, Serialize)]
pub struct Store {
    pub named_key: String,
    pub siblings: Vec<String>,
    /// each file's description; its order is the map's, as it has always been
    /// by key, in the order of their bytes
    pub files: BTreeMap<String, Description>,
}

impl crate::parsed::Description for Store {
    fn named_key(&self) -> Option<&str> {
        Some(&self.named_key)
    }
}
