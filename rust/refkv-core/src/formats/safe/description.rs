//! The SAFE profile's description of a product (formats/safe/spec.md §8.11
//! <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#811-the-description>), of
//! either form, which refkv's plan and projection read (`project.rs`). Its JSON, a host's
//! `description()`, is its `Serialize`'s.

use super::jp2::Codestream;
use super::product::Geocoding;
use crate::infra::xmltree::Element;
use serde::{Serialize, Serializer};

/// The description: the product's level and form, its product and tile metadata as XML trees, its
/// tile geocoding, its band files, its objects, the empty directories it presents, the keys it
/// ignored, and its reads.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub level: &'static str,
    pub form: Form,
    pub product_metadata: Document,
    pub tile_metadata: Document,
    pub geocoding: Geocoding,
    pub bands: Vec<Band>,
    pub objects: Vec<Object>,
    pub empty_dirs: Vec<String>,
    /// the keys ignored: a zip's entries the product does not hold, or the keys a directory's
    /// listing ignored, which the store reader recorded (`StoreParser::ignored`)
    pub ignored: Vec<String>,
    pub reads: Reads,
}

impl crate::parsed::Description for Description {
    fn unlisted(&self) -> crate::parsed::Unlisted {
        crate::parsed::Unlisted { ignored: self.ignored.clone(), empty_dirs: self.empty_dirs.clone() }
    }
}

/// The product's form: a directory (a store) or a zip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    Store,
    Zip,
}

/// A metadata document: its key, and its tree.
#[derive(Clone, Debug, Serialize)]
pub struct Document {
    pub key: String,
    #[serde(serialize_with = "element")]
    pub document: Element,
}

/// An XML tree as the description gives it (`Element::to_json`).
fn element<S: Serializer>(e: &Element, s: S) -> Result<S::Ok, S::Error> {
    e.to_json().serialize(s)
}

/// A band file: its image file, key, basename, resolution and band name; where its object's
/// bytes start in the input (`base`); its codestream; and the IR element that keys its stored
/// array.
#[derive(Clone, Debug, Serialize)]
pub struct Band {
    pub image_file: String,
    pub key: String,
    pub basename: String,
    pub resolution: u64,
    pub name: String,
    pub base: u64,
    #[serde(serialize_with = "codestream")]
    pub codestream: Codestream,
    pub element: u32,
}

/// A codestream as the description gives it (`Codestream::to_facts`).
fn codestream<S: Serializer>(c: &Codestream, s: S) -> Result<S::Ok, S::Error> {
    c.to_facts().serialize(s)
}

/// An object of the product: its key and size, whether a folder marker, and whether its bytes are
/// held.
#[derive(Clone, Debug, Serialize)]
pub struct Object {
    pub key: String,
    pub size: u64,
    pub marker: bool,
    pub held: bool,
}

/// The parser's batches of reads, and the band readers' requests.
#[derive(Clone, Debug, Serialize)]
pub struct Reads {
    pub batches: u64,
    pub band_reads: u64,
}
