//! The NRRD profile's description of an input (formats/nrrd/spec.md §8.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#87-the-description>): what the
//! parser found, which refkv's plan and projection read (`project.rs`). Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use serde::Serialize;
use serde_json::Value as J;

/// The description: the header's magic, fields, key/value pairs and comments as source metadata,
/// the fields the layout reads as the parser checked them (a number that is not finite as None,
/// a text as it is shown), the header and data files, the data's range in the data's object, and
/// the ids of the IR's elements.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub magic: String,
    /// each field's descriptor by its name, as source metadata (`infra::text::text_json`)
    pub fields: J,
    /// the key/value pairs by key, as source metadata
    pub key_values: J,
    /// the comments, as source metadata
    pub comments: Vec<J>,
    pub dimension: usize,
    /// the `type` field's descriptor, trimmed, in lower case
    #[serde(rename = "type")]
    pub type_name: String,
    pub item: u64,
    pub encoding: String,
    /// `little` or `big`; None where the header has no `endian`
    pub endian: Option<&'static str>,
    pub sizes: Vec<u64>,
    pub line_skip: u64,
    pub byte_skip: i64,
    /// each axis's space direction (None: `none`)
    pub directions: Option<Vec<Option<Vec<Option<f64>>>>>,
    pub origin: Option<Vec<Option<f64>>>,
    pub space_units: Option<Vec<String>>,
    pub spacings: Option<Vec<Option<f64>>>,
    pub units: Option<Vec<String>>,
    pub kinds: Option<Vec<String>>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub header_key: String,
    pub header_size: u64,
    pub data_key: String,
    pub data: Data,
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

impl Description {
    /// Whether the header is detached: its data in a file of its own.
    pub fn detached(&self) -> bool {
        self.data_key != self.header_key
    }
}

/// The data's range in the data's object: its offset and its bytes.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Data {
    pub offset: u64,
    pub bytes: u64,
}

/// The elements: the header file's object and its lines, the data file's object (the header
/// file's, for an attached header) and the data.
#[derive(Clone, Debug, Serialize)]
pub struct Elements {
    pub header_file: u32,
    pub lines: Vec<u32>,
    pub data_file: u32,
    pub data: u32,
}
