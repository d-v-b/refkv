//! The transforms of derived elements (design/IR.md §2
//! <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>): every one a
//! parser emits, by name, and the reader of a whole file that one of them decodes.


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
