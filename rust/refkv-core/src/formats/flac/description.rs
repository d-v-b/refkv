//! The FLAC profile's description of a file (formats/flac/spec.md §8.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/flac/spec.md#84-the-description>): what the
//! parser found, which refkv's plan and projection read (`project.rs`). Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use crate::infra::id3::Id3v2;
use serde::Serialize;
use serde_json::Value as J;

/// The description: STREAMINFO, the frames and samples, the metadata blocks and tags as source
/// metadata, and the elements the projection references.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub streaminfo: Streaminfo,
    pub frames: usize,
    /// the first frame's block size
    pub block_size: u64,
    /// the frames' blocking strategy, the first frame's: "fixed" or "variable"
    pub blocking_strategy: &'static str,
    pub samples: u64,
    pub blocks: Vec<Block>,
    pub seek_table: Option<SeekTable>,
    /// the last VORBIS_COMMENT block's fields, as source metadata; None for none, or for one that
    /// does not read
    pub vorbis_comment: Option<J>,
    /// each CUESHEET block's fields, as source metadata (null for one that does not read)
    pub cuesheets: Vec<J>,
    /// each PICTURE block's fields, as source metadata
    pub pictures: Vec<J>,
    /// each APPLICATION block's id and size, as source metadata
    pub applications: Vec<J>,
    pub id3v2: Vec<Id3v2>,
    /// the ID3v1 tag's fields, as source metadata (`infra::id3::id3v1_json`)
    pub id3v1: Option<J>,
    pub elements: Elements,
}

impl crate::parsed::Description for Description {}

/// STREAMINFO's fields (RFC 9639 §8.2), its MD5 signature as hexadecimal digits.
#[derive(Clone, Debug, Serialize)]
pub struct Streaminfo {
    pub min_block_size: u64,
    pub max_block_size: u64,
    pub min_frame_size: u64,
    pub max_frame_size: u64,
    pub sample_rate: u64,
    pub channels: u64,
    pub bits_per_sample: u64,
    pub total_samples: u64,
    pub md5: String,
}

impl From<&super::StreamInfo> for Streaminfo {
    fn from(s: &super::StreamInfo) -> Streaminfo {
        Streaminfo {
            min_block_size: s.min_block, max_block_size: s.max_block, min_frame_size: s.min_frame, max_frame_size: s.max_frame,
            sample_rate: s.rate, channels: s.channels, bits_per_sample: s.bits, total_samples: s.total,
            md5: s.md5.iter().map(|b| format!("{b:02x}")).collect(),
        }
    }
}

/// A metadata block: its type, by name where RFC 9639 names it, else its number, and its size.
#[derive(Clone, Debug, Serialize)]
pub struct Block {
    #[serde(rename = "type")]
    pub kind: BlockType,
    pub size: u64,
}

/// A metadata block's type: its name, or the number of a type RFC 9639 does not name.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum BlockType {
    Named(&'static str),
    Number(u8),
}

/// The SEEKTABLE block's points that are not placeholders, and its placeholders.
#[derive(Clone, Debug, Serialize)]
pub struct SeekTable {
    pub points: usize,
    pub placeholders: usize,
}

/// The elements the projection references: the first frame, STREAMINFO, the ID3v1 tag where
/// the file has one, and each picture's data (None: a picture of no data).
#[derive(Clone, Debug, Serialize)]
pub struct Elements {
    pub frames: u32,
    pub streaminfo: u32,
    pub id3v1: Option<u32>,
    pub pictures: Vec<Option<u32>>,
}
