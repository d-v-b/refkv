//! The ENVI profile's description of a raster (spec/zarrify/envi.md §8.7
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/envi.md#87-the-description>): what the
//! parser found, which refkv's plan (`project::envi::image`) reads. Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use serde::Serialize;
use serde_json::Value as J;

/// The description: the header and data files, the header's fields and comments as source
/// metadata, the fields the layout reads as the parser checked them, the data's range in the data
/// file, and the ids of the IR's elements.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub header_file: File,
    pub data_file: File,
    /// each field's value by its name, as source metadata (`infra::text::text_json`)
    pub fields: J,
    /// the header's comments, as source metadata
    pub comments: J,
    pub samples: u64,
    pub lines: u64,
    pub bands: u64,
    pub interleave: String,
    /// the `data type` code
    pub data_type: u64,
    /// the `byte order`: 1 for big-endian
    pub byte_order: u8,
    pub header_offset: u64,
    /// the `file compression`: 1 for gzip
    pub file_compression: u8,
    /// the data's (start, length) in the data file
    pub data_range: [u64; 2],
    pub elements: Elements,
    /// the keys the store listing ignored (`StoreParser::ignored`)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<String>,
}

impl crate::parsed::Description for Description {
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone(), empty_dirs: Vec::new() }
    }
}

/// A file of the raster: its key and its size.
#[derive(Clone, Debug, Serialize)]
pub struct File {
    pub key: String,
    pub size: u64,
}

/// The elements: the header file's object and the data.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Elements {
    pub header: u32,
    pub data: u32,
}
