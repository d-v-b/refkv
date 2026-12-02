//! The PNM profile's description of a file (formats/pnm/spec.md §8.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#85-the-description>): what the
//! parser found, which refkv's plan and projection read (`project.rs`). Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use serde::Serialize;
use serde_json::Value as J;

/// The description: the header's values, its comments, the raster's range, and the ids of its IR
/// elements. It holds none of the output's decisions: no data type, axes, channels or chunks.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    /// `P5` or `P6`
    pub magic: &'static str,
    pub width: u64,
    pub height: u64,
    pub maxval: u64,
    /// the samples of a pixel: 1 for `P5`, 3 for `P6`
    pub samples: u64,
    /// the bytes of a sample, by the maxval
    pub item: u64,
    /// each comment's text, as source metadata (`infra::text::text_json`)
    pub comments: Vec<J>,
    pub raster: Raster,
    pub elements: Elements,
}

impl crate::parsed::Description for Description {}

/// The raster's range: its offset, the header's length, and its bytes.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Raster {
    pub offset: u64,
    pub bytes: u64,
}

/// The elements a projection reads: the header, which keys the stored array, and the raster.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Elements {
    pub header: u32,
    pub data: u32,
}
