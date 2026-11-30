//! The MP3 profile's description of a file (spec/zarrify/mp3.md §8.4
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp3.md#84-the-description>): what the
//! parser found, which refkv's plan and projection read (`project.rs`). Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use serde::Serialize;
use serde_json::Value as J;

/// The description: the stream's parameters, each audio frame's bitrate and main data, the tags
/// as source metadata, and the elements the projection references.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub version: &'static str,
    pub layer: u8,
    pub sample_rate: u32,
    pub channels: u64,
    pub channel_mode: &'static str,
    pub samples_per_frame: u64,
    pub frames: usize,
    /// each audio frame's bitrate (kbit/s)
    pub kbps: Vec<u32>,
    pub crc_frames: u64,
    /// each audio frame's main data's bytes, which its bit reservoir holds
    pub main_data: Vec<u64>,
    /// the info frame's fields (a Xing, Info or VBRI tag)
    pub info: Option<Info>,
    pub id3v2: Vec<Id3v2>,
    /// the ID3v1 tag's fields, as source metadata (`id3v1_json`)
    pub id3v1: Option<J>,
    pub ape: Option<Ape>,
    pub stray_bytes: u64,
    pub elements: Elements,
}

impl crate::parsed::Description for Description {}

/// An info frame's fields (spec/zarrify/mp3.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp3.md#51-the-root>): its tag, and the
/// counts, quality, encoder and delays it holds, each null where it holds none.
#[derive(Clone, Debug, Serialize)]
pub struct Info {
    pub tag: String,
    pub frames: J,
    pub bytes: J,
    pub quality: J,
    pub encoder: J,
    pub delay: J,
    pub padding: J,
}

/// An ID3v2 tag's header: its version, flags and size, and whether a footer follows it.
#[derive(Clone, Debug, Serialize)]
pub struct Id3v2 {
    pub version: [u8; 2],
    pub flags: u8,
    pub size: u64,
    pub footer: bool,
}

/// An APE tag's version, size and item count.
#[derive(Clone, Debug, Serialize)]
pub struct Ape {
    pub version: u32,
    pub size: u64,
    pub items: u32,
}

/// The elements the projection references: the first audio frame, and the info frame and the
/// ID3v1 tag, where the file has them.
#[derive(Clone, Debug, Serialize)]
pub struct Elements {
    pub frames: u32,
    pub info: Option<u32>,
    pub id3v1: Option<u32>,
}
