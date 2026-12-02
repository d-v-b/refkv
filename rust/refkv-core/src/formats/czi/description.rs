//! The CZI profile's description of a file (formats/czi/spec.md §7.10
//! <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#710-the-description>), and of an
//! image across files (§7.9 <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#79-several-files>):
//! what the parser found of the file's known structures, in CZI's own terms, beside the IR
//! (`describe.rs` builds it). refkv's plan (`plan.rs`) reads it, with the stored arrays (`stored.rs`),
//! which say what a subblock's pixels are: its stored size, its samples, their bits, its codecs and
//! where its data is. Its JSON, a host's `description()`, is its `Serialize`'s.

use crate::formats::czi::cxml;
use serde::{Serialize, Serializer};

/// A file's description: its size, the entries it was given (a part's, of its master's
/// directory), the file header, the segments the profile read, the subblock directory and its
/// entries, the metadata segment, and the attachment directory.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Description {
    pub size: u64,
    pub given: usize,
    pub file_header: FileHeader,
    pub segments: Vec<Segment>,
    pub directory: Option<Directory>,
    pub entries: Vec<Entry>,
    pub metadata: Option<Metadata>,
    pub attachments: Option<Attachments>,
}

impl crate::parsed::Description for Description {}

/// The description of an image across files (formats/czi/spec.md §7.9
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#79-several-files>): the named
/// file's, its key, and each part's key and description, their elements the store IR's.
#[derive(Clone, Debug, Serialize)]
pub struct SetDescription {
    #[serde(flatten)]
    pub named: Description,
    pub named_key: String,
    pub files: Vec<Part>,
}

impl crate::parsed::Description for SetDescription {
    fn named_key(&self) -> Option<&str> {
        Some(&self.named_key)
    }
}

/// A part of an image across files: its key and its description.
#[derive(Clone, Debug, Serialize)]
pub struct Part {
    pub key: String,
    pub description: Description,
}

/// Bytes of the file as text: UTF-8, or each byte a Latin-1 character (`text_json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text(pub Vec<u8>);

impl Serialize for Text {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        crate::infra::text::text_json(&self.0).serialize(s)
    }
}

/// A float of the file: a number, or `NaN`, `Infinity` or `-Infinity` as text.
#[derive(Clone, Copy, Debug)]
pub struct Float(pub f64);

impl Serialize for Float {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let v = self.0;
        if v.is_nan() {
            s.serialize_str("NaN")
        } else if v.is_infinite() {
            s.serialize_str(if v > 0.0 { "Infinity" } else { "-Infinity" })
        } else {
            s.serialize_f64(v)
        }
    }
}

/// The file header's fields (formats/czi/spec.md §2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#22-the-file-header>).
#[derive(Clone, Debug, Default, Serialize)]
pub struct FileHeader {
    pub major: i32,
    pub minor: i32,
    pub primary_file_guid: String,
    pub file_guid: String,
    pub file_part: i32,
    pub directory_position: i64,
    pub metadata_position: i64,
    pub update_pending: i32,
    pub attachment_directory_position: i64,
}

/// A segment the profile read: where it is, its id and sizes, and whether a header or directory
/// references it (else the walk found it).
#[derive(Clone, Debug, Serialize)]
pub struct Segment {
    pub offset: u64,
    pub id: String,
    pub allocated_size: i64,
    pub used_size: i64,
    pub referenced: bool,
}

/// The subblock directory: where it is, and its entry count.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Directory {
    pub position: u64,
    pub entry_count: i64,
}

/// A directory entry (formats/czi/spec.md §2.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#23-the-subblock-directory>): its
/// element (none where its file's IR has none of its bytes), its fields and dimension entries, and
/// its subblock where this file holds it. `compression` is the entry's field, which the chain of the
/// subblock's stored array does not stand for: JpgFile's lossless streams and lossless JPEG's are one
/// `jpeg`, and two codec forms of the profile's (formats/czi/spec.md §3.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#32-conforming-and-unplaced-subblocks>).
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub element: Option<u32>,
    pub schema: Text,
    pub pixel_type: i32,
    pub file_position: i64,
    pub file_part: i32,
    pub compression: i32,
    pub pyramid_type: u8,
    pub dimensions: Vec<Dimension>,
    pub subblock: Option<Subblock>,
}

/// A dimension entry: its letter, start, size and start coordinate. The stored sizes of X and Y are
/// the shape of the subblock's stored array; no other dimension's is read.
#[derive(Clone, Debug, Serialize)]
pub struct Dimension {
    /// the letter's byte as a Latin-1 character
    pub dimension: String,
    pub start: i32,
    pub size: i32,
    pub start_coordinate: Float,
}

/// A subblock's header (formats/czi/spec.md §2.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#24-subblocks>): its struct (the
/// key of its description), sizes and header length, whether its copy of its entry agrees (none
/// where the IR has no struct of it), and what its stream's codec header gives where the copy
/// agrees.
#[derive(Clone, Debug, Serialize)]
pub struct Subblock {
    pub element: Option<u32>,
    pub metadata_size: i64,
    pub attachment_size: i64,
    pub data_size: i64,
    pub header_length: u64,
    pub agrees: Option<bool>,
    pub stream: Option<Stream>,
}

/// What a subblock's stream gives: its coded size, of a JpgFile stream whether it is lossless, and
/// of a Zstd1 stream whether it is hi-lo packed and its header's size.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Stream {
    pub width: u64,
    pub height: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lossless: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hilo: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header_size: Option<u64>,
}

/// The metadata segment: where it is, its XML's and attachment's sizes, its XML's element, and
/// the values the profile reads of the XML (formats/czi/spec.md §2.7
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#27-the-metadata-xml>).
#[derive(Clone, Debug, Serialize)]
pub struct Metadata {
    pub position: u64,
    pub xml_size: i64,
    pub attachment_size: i64,
    pub xml: Option<u32>,
    pub values: Values,
}

/// The values the profile reads of the metadata XML, as read: a channel's low and high each a
/// number, or `NaN`, `Infinity` or `-Infinity` as text.
#[derive(Clone, Debug, Default)]
pub struct Values(pub cxml::Values);

impl Serialize for Values {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Channel<'a> {
            name: &'a Option<String>,
            color: &'a Option<String>,
            bits: Option<u64>,
            low: Option<Float>,
            high: Option<Float>,
        }
        #[derive(Serialize)]
        struct Scene<'a> {
            index: u64,
            name: &'a Option<String>,
        }
        #[derive(Serialize)]
        struct Document<'a> {
            name: &'a Option<String>,
            creation_date: &'a Option<String>,
        }
        /// `Information/Image/Size<letter>`, by letter
        struct Sizes<'a>(&'a [(u8, u64)]);
        impl Serialize for Sizes<'_> {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_map(self.0.iter().map(|(l, n)| ((*l as char).to_string(), n)))
            }
        }
        #[derive(Serialize)]
        struct Out<'a> {
            px: Option<f64>,
            py: Option<f64>,
            pz: Option<f64>,
            inc: Option<f64>,
            bits: Option<u64>,
            info: Vec<Channel<'a>>,
            display: Vec<Channel<'a>>,
            scenes: Vec<Scene<'a>>,
            sizes: Sizes<'a>,
            document: Document<'a>,
        }
        fn ch(c: &cxml::Channel) -> Channel<'_> {
            Channel { name: &c.name, color: &c.color, bits: c.bits, low: c.low.map(Float), high: c.high.map(Float) }
        }
        let v = &self.0;
        Out {
            px: v.px,
            py: v.py,
            pz: v.pz,
            inc: v.inc,
            bits: v.bits,
            info: v.info.iter().map(ch).collect(),
            display: v.display.iter().map(ch).collect(),
            scenes: v.scenes.iter().map(|(index, name)| Scene { index: *index, name }).collect(),
            sizes: Sizes(&v.sizes),
            document: Document { name: &v.document[0], creation_date: &v.document[1] },
        }
        .serialize(s)
    }
}

/// The attachment directory: where it is, its entry count, and its entries.
#[derive(Clone, Debug, Serialize)]
pub struct Attachments {
    pub position: u64,
    pub entry_count: i64,
    pub entries: Vec<Attachment>,
}

/// An attachment entry (formats/czi/spec.md §2.6
/// <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#26-attachments>): its schema, and
/// of an `A1` entry its fields.
#[derive(Clone, Debug, Serialize)]
pub struct Attachment {
    pub schema: Text,
    #[serde(flatten)]
    pub a1: Option<A1>,
}

/// An `A1` attachment entry's fields: its file position and part, content GUID, content file type
/// and name, each text without its trailing NULs.
#[derive(Clone, Debug, Serialize)]
pub struct A1 {
    pub file_position: i64,
    pub file_part: i32,
    pub content_guid: String,
    pub content_file_type: Text,
    pub name: Text,
}
