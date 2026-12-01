//! The transforms of derived elements (design/IR.md §2
//! <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>): every one a
//! parser emits, by name, and the reader of a whole file that one of them decodes.


use serde_json::Value as J;
use std::io::Read;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Transform {
    /// ND2: a compressed LV record (a 12-byte header, then a zlib stream)
    Nd2LvZlib,
    /// ND2: an XML variant chunk (its bytes, as UTF-8 text)
    XmlVariant,
    /// CZI: a compressed attachment (`Zip-Comp`, `ZIP`), whose space holds nothing
    Gzip,
    /// A zip entry's raw deflate stream. SAFE's (an XML document of a `.SAFE.zip`) has a space
    /// that holds nothing. NumPy's (a deflated `.npz` member) gives a `prefix` in its form, the
    /// bytes at the start of what it inflates to that hold its values (the member's preamble and
    /// header), which a validator inflates again
    Deflate,
    /// FITS: a whole file of gzip members, whose space holds the file it decodes to
    Gunzip,
    /// FITS: a whole file of bzip2 streams, whose space holds the file it decodes to
    Bunzip2,
}

impl Transform {
    /// Every transform; `index` keeps it complete (each variant at its index).
    pub const ALL: [Transform; 6] =
        [Transform::Nd2LvZlib, Transform::XmlVariant, Transform::Gzip, Transform::Deflate, Transform::Gunzip, Transform::Bunzip2];

    pub fn index(self) -> usize {
        match self {
            Transform::Nd2LvZlib => 0,
            Transform::XmlVariant => 1,
            Transform::Gzip => 2,
            Transform::Deflate => 3,
            Transform::Gunzip => 4,
            Transform::Bunzip2 => 5,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Transform::Nd2LvZlib => "nd2-lv-zlib",
            Transform::XmlVariant => "xml-variant",
            Transform::Gzip => "gzip",
            Transform::Deflate => "deflate",
            Transform::Gunzip => "gunzip",
            Transform::Bunzip2 => "bunzip2",
        }
    }

    /// The `prefix` of a form (design/IR.md §2
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>): the
    /// bytes at the start of a `deflate` element's derived bytes that hold its values.
    pub fn prefix(form: &J) -> Option<u64> {
        form.get("prefix").and_then(J::as_u64)
    }

    /// The bytes a whole file of gzip members (`Gunzip`) or bzip2 streams decodes to, as they
    /// decode; any other transform reads as nothing, since no file is one.
    pub fn reader<'a, R: Read + Send + Sync + 'a>(self, raw: R) -> Box<dyn Read + Send + Sync + 'a> {
        match self {
            Transform::Gunzip => Box::new(flate2::read::MultiGzDecoder::new(raw)),
            Transform::Bunzip2 => Box::new(bzip2::read::MultiBzDecoder::new(raw)),
            _ => Box::new(std::io::empty()),
        }
    }
}
