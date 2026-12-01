//! The GRIB profile's description of a file and its index (formats/grib/spec.md §8.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#87-the-description>), which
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
    pub grids: Grids,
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
        self.grids.get(key)
    }
}

/// Each grid once by its key, in the order of the fields: a key given twice keeps its first grid,
/// at its first place, as the JSON object's `entry` did. Each is found by its key in constant
/// time: a file may hold as many grids as messages.
#[derive(Clone, Debug, Default)]
pub struct Grids {
    grids: Vec<(String, Grid)>,
    at: std::collections::HashMap<String, usize>,
}

impl Grids {
    /// Adds grid `grid` of key `key`, unless a grid of that key is already there.
    pub fn insert(&mut self, key: String, grid: impl FnOnce() -> Grid) {
        if !self.at.contains_key(&key) {
            self.at.insert(key.clone(), self.grids.len());
            self.grids.push((key, grid()));
        }
    }

    /// The grid of key `key`.
    pub fn get(&self, key: &str) -> Option<&Grid> {
        self.at.get(key).map(|&k| &self.grids[k].1)
    }
}

/// The grids as the description gives them: an object of each grid's template, shape, scanning
/// mode, Earth and projection, by its key (`grid_json`).
impl Serialize for Grids {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(self.grids.len()))?;
        for (k, g) in &self.grids {
            m.serialize_entry(k, &super::grid_json(g))?;
        }
        m.end()
    }
}

/// A field (formats/grib/spec.md §8.7
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#87-the-description>): its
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

#[cfg(test)]
mod tests {
    use super::{Grid, Grids};

    fn grid(points: u64) -> Grid {
        Grid { template: 0, points, nx: points, ny: 1, scan: 0, earth: None, projection: None, reason: None, key: Vec::new() }
    }

    /// A key given twice keeps its first grid at its first place; a grid is found by its key.
    #[test]
    fn grids_keep_the_first_place_and_the_first_grid_of_a_key() {
        let mut grids = Grids::default();
        for (key, points) in [("b", 1), ("a", 2), ("b", 3)] {
            grids.insert(key.into(), || grid(points));
        }
        let json = serde_json::to_value(&grids).unwrap();
        assert_eq!(json.as_object().unwrap().keys().collect::<Vec<_>>(), ["b", "a"]);
        assert_eq!(grids.get("b").map(|g| g.points), Some(1));
        assert_eq!(grids.get("a").map(|g| g.points), Some(2));
        assert!(grids.get("c").is_none());
    }
}
