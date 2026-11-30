//! The GRIB profile's description of a file and its index (spec/zarrify/grib.md §8.7
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/grib.md#87-the-description>), which
//! refkv's plan and projection read (`project.rs`). Its JSON, a host's `description()`, is its
//! `Serialize`'s.

use super::meta::Grid;
use serde::ser::{SerializeMap, Serializer};
use serde::Serialize;

/// The description: the file's key, the key of the index whose offsets the run read the messages
/// at (when the file agreed with it), each message's offset and length, each field, each grid
/// once by its key, the run's batches, and the keys the listing ignored, which the store reader
/// recorded (`StoreParser::ignored`).
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub file_key: String,
    pub index_key: Option<String>,
    pub messages: Vec<(u64, u64)>,
    pub fields: Vec<Field>,
    /// each grid by its key (its section 3's identifying octets in hexadecimal), in the order of
    /// the fields
    #[serde(serialize_with = "grids")]
    pub grids: Vec<(String, Grid)>,
    pub reads: Reads,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<String>,
}

impl crate::parsed::Description for Description {
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone(), empty_dirs: Vec::new() }
    }
}

impl Description {
    /// The grid of key `key`.
    pub fn grid(&self, key: &str) -> Option<&Grid> {
        self.grids.iter().find(|g| g.0 == key).map(|g| &g.1)
    }
}

/// The grids as the description gives them: an object of each grid's template, shape, scanning
/// mode, Earth and projection, by its key (`grid_json`).
fn grids<S: Serializer>(grids: &[(String, Grid)], s: S) -> Result<S::Ok, S::Error> {
    let mut m = s.serialize_map(Some(grids.len()))?;
    for (k, g) in grids {
        m.serialize_entry(k, &super::grid_json(g))?;
    }
    m.end()
}

/// A field (spec/zarrify/grib.md §8.7
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/grib.md#87-the-description>): its
/// message and index in it, its identification, grid and product, its packing and bitmap, how its
/// chunk is made, the key of the description of its values (`element`, the element of its
/// message, and `array`, its index among the arrays the message declares), the index of the bitmap
/// that places them, its count of values, and what of it the parser does not interpret, if any.
#[derive(Clone, Debug, Serialize)]
pub struct Field {
    pub message: usize,
    pub field: usize,
    pub reference: i64,
    pub centre: u64,
    pub discipline: u8,
    pub identity: String,
    pub grid: String,
    pub product: u64,
    pub category: u8,
    pub number: u8,
    /// the first and second fixed surfaces: each its type and its value, if any
    pub surfaces: [(u8, Option<f64>); 2],
    pub step: Option<i64>,
    pub member: Option<u8>,
    pub statistic: Option<(u8, Option<i64>)>,
    pub qualifier: Option<String>,
    pub packing: u64,
    pub bitmap: u8,
    pub single: bool,
    pub parts: Vec<(u64, u64)>,
    pub element: u32,
    pub array: u64,
    pub mask: Option<u64>,
    pub values: u64,
    pub unread: Option<&'static str>,
}

/// The run's batches of reads.
#[derive(Clone, Debug, Serialize)]
pub struct Reads {
    pub batches: u64,
}
