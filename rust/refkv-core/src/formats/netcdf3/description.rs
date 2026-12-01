//! The netCDF3 profile's description of a file (formats/netcdf3/spec.md §7.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#77-the-description>): its
//! dimensions, attributes and variables as the header gives them, which refkv's plan and
//! projection read (`project.rs`). Its JSON, a host's `description()`, is its `Serialize`'s.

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

/// A name of the header, as text (conventions §6
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#6-source-metadata-as-json>,
/// `infra::text::text_json`): its UTF-8, or its ISO 8859-1 characters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Text {
    Utf8(String),
    Latin1 { latin1: String },
}

impl Text {
    /// The text of bytes `b`, as `infra::text::text_json` writes it.
    pub fn of(b: &[u8]) -> Text {
        match std::str::from_utf8(b) {
            Ok(s) => Text::Utf8(s.to_string()),
            Err(_) => Text::Latin1 { latin1: crate::infra::text::latin1(b) },
        }
    }

    /// Its characters, whichever form.
    pub fn as_str(&self) -> &str {
        match self {
            Text::Utf8(s) | Text::Latin1 { latin1: s } => s,
        }
    }

    /// Its UTF-8, if it is UTF-8.
    pub fn utf8(&self) -> Option<&str> {
        match self {
            Text::Utf8(s) => Some(s),
            Text::Latin1 { .. } => None,
        }
    }
}

/// A dimension: its name and length (0 the unlimited one's).
#[derive(Clone, Debug, Serialize)]
pub struct Dimension {
    pub name: Text,
    pub length: u64,
}

/// An attribute: its name, type, count and value, and, of one of one value, its bytes in
/// hexadecimal (`hdf5::file::hex`).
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
