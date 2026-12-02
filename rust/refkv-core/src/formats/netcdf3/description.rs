//! The netCDF3 profile's description of a file (formats/netcdf3/spec.md §7.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#77-the-description>): its
//! dimensions, attributes and variables as the header gives them, which refkv's plan and
//! projection read (`project.rs`). Its JSON, a host's `description()`, is its `Serialize`'s.

pub use crate::infra::text::Text;
use serde::Serialize;
use serde_json::Value as J;

/// The description: the header's version, record count and length, and its dimensions, global
/// attributes and variables, with the element that holds the header.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub version: u8,
    /// None: the all-ones value a streaming writer leaves
    pub numrecs: Option<u64>,
    pub records: u64,
    pub recsize: u64,
    /// the header's bytes
    pub header: u64,
    pub dimensions: Vec<Dimension>,
    pub attributes: Vec<Attribute>,
    pub variables: Vec<Variable>,
    pub elements: Elements,
}

impl crate::parsed::Description for Description {}

/// A dimension: its name and length (0 the unlimited one's).
#[derive(Clone, Debug, Serialize)]
pub struct Dimension {
    pub name: Text,
    pub length: u64,
}

/// An attribute: its name, type, count and value, and, of one of one value, its bytes in
/// hexadecimal (`infra::text::hex`).
#[derive(Clone, Debug, Serialize)]
pub struct Attribute {
    pub name: Text,
    #[serde(rename = "type")]
    pub ty: &'static str,
    pub count: u64,
    /// its values as source metadata (formats/netcdf3/spec.md §5
    /// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#5-attributes>)
    pub value: J,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

/// A variable: its name, dimensions (their indexes), type, whether a record variable, shape (a
/// record variable's first the record count), `begin`, `vsize` and attributes.
#[derive(Clone, Debug, Serialize)]
pub struct Variable {
    pub name: Text,
    pub dimensions: Vec<usize>,
    #[serde(rename = "type")]
    pub ty: &'static str,
    pub record: bool,
    pub shape: Vec<u64>,
    pub begin: u64,
    pub vsize: u64,
    pub attributes: Vec<Attribute>,
}

/// The element that holds the header.
#[derive(Clone, Debug, Serialize)]
pub struct Elements {
    pub header: u32,
}
