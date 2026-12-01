//! The MP4 profile's description of a file (spec/zarrify/mp4.md §8.5
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mp4.md#85-the-description>): what the
//! parser found of each track (`describe.rs`), which refkv's plan and projection read
//! (`project.rs`), and the H5J profile of each channel's MP4 file. Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use serde::Serialize;
use serde_json::Value as J;

/// The description: the ftyp box's brands, the movie's timescale and duration, and each track.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub brand: Option<Brand>,
    pub timescale: u64,
    pub duration: u64,
    pub tracks: Vec<Track>,
}

impl crate::parsed::Description for Description {}

/// The ftyp box's major brand, minor version and compatible brands.
#[derive(Clone, Debug, Serialize)]
pub struct Brand {
    pub major: String,
    pub minor: u64,
    pub compatible: Vec<String>,
}

/// A track as the parser found it, with none of an output's decisions.
#[derive(Clone, Debug, Serialize)]
pub struct Track {
    /// its trak box's place among the moov box's
    pub index: usize,
    pub id: u64,
    pub handler: String,
    pub timescale: u64,
    pub duration: u64,
    /// its edit list's entries, as source metadata
    pub edits: Vec<J>,
    /// its samples, their distinct sizes in order of first appearance, and their bytes
    pub samples: usize,
    pub sizes: Vec<u64>,
    pub bytes: u64,
    pub stz2: bool,
    /// the stsz box's one sample size, when it gives one
    pub stsz_sample_size: Option<u64>,
    /// the stsd box's count, the sample entries read, and whether a chunk or a fragment names
    /// another than the first
    pub sample_descriptions: u64,
    pub entries: usize,
    pub other_description: bool,
    /// the first sample entry
    pub entry: Option<Entry>,
    /// a video track's samples' presentation times, in decode order, and its sync samples
    pub pts: Option<Vec<i64>>,
    pub sync: Option<Vec<u64>>,
    pub elements: Elements,
}

/// The elements of a track the projection references: its trak box's struct and its first sample.
#[derive(Clone, Debug, Serialize)]
pub struct Elements {
    pub trak: u32,
    pub first: Option<u32>,
}

/// A sample entry: its type, the fields the profile reads, and the boxes of it that configure the
/// codec.
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    #[serde(rename = "type")]
    pub typ: String,
    pub width: u64,
    pub height: u64,
    pub channels: u64,
    pub sample_rate: u64,
    pub sound_version: u64,
    pub sample_size: u64,
    pub lpcm_flags: u64,
    pub lpcm_packet: u64,
    pub video_config: Option<VideoConfig>,
    pub esds: Option<Esds>,
    #[serde(rename = "pcmC")]
    pub pcmc: Option<PcmC>,
    pub enda: Option<bool>,
    pub jpeg: Option<Jpeg>,
}

/// A video sample entry's configuration box: its type, its payload (base64), and the fields read
/// from it, None when the profile cannot read them.
#[derive(Clone, Debug, Serialize)]
pub struct VideoConfig {
    #[serde(rename = "box")]
    pub box_type: String,
    pub data: String,
    pub fields: Option<SpsFields>,
}

/// The fields of a parameter set or configuration record the profile reads.
#[derive(Clone, Debug, Serialize)]
pub struct SpsFields {
    pub profile: u8,
    pub level: u8,
    pub chroma: u64,
    pub luma_bits: u64,
    pub chroma_bits: u64,
}

/// An esds box's decoder configuration: its object type indication, its decoder specific
/// information (base64), and of AAC its AudioSpecificConfig's fields; each None when the profile
/// cannot read the box.
#[derive(Clone, Debug, Serialize)]
pub struct Esds {
    pub object_type_indication: Option<u8>,
    pub config: Option<String>,
    pub aac: Option<Aac>,
}

/// An AudioSpecificConfig's fields.
#[derive(Clone, Debug, Serialize)]
pub struct Aac {
    pub object_type: u64,
    pub sample_rate: u64,
    pub channels: u64,
    pub short_frames: bool,
    pub sbr_sample_rate: Option<u64>,
    pub parametric_stereo: bool,
}

/// A PCMConfig box's format flags and sample size.
#[derive(Clone, Debug, Serialize)]
pub struct PcmC {
    pub format_flags: u8,
    pub sample_size: u8,
}

/// A Motion JPEG track's first sample's frame header.
#[derive(Clone, Debug, Serialize)]
pub struct Jpeg {
    pub marker: u8,
    pub precision: u8,
    pub width: u64,
    pub height: u64,
    pub components: u8,
}
