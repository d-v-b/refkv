//! What a refinement of TIFF adds to the TIFF parser (a profile whose registry `chosen_by` is
//! `tiff`, such as NDPI or QPTIFF): its test of a file, and how the parser reads a file it claims.
//! The parser asks the refinements of the table `crate::formats::refinements::TIFF`, each in turn,
//! at two points of a file's first bytes: before it reads the header as TIFF's
//! ([`Refine::claims_header`]), then at the first IFD the header names
//! ([`Refine::claims_first_ifd`]). The first to claim the file is its profile; a file none claims
//! is TIFF's. The tests never reject: a file that fails one is a TIFF.
//!
//! A refined file is read by the same rounds as a TIFF, with the refinement's tables and source
//! model (`src/formats/<m>/schema.json`), in the IFD layout it names ([`Ifds`]), and has none of a
//! TIFF's structures (OME-XML, a Micro-Manager header, an ImageJ hyperstack, an Aperio
//! description).

use crate::infra::fed::{Fed, Word};

use super::WINDOW;

/// Where a refinement's test of a file stands: decided, or the ranges to read first.
pub enum Claim {
    Yes,
    No,
    Need(Vec<(u64, u64)>),
}

/// A file's first bytes, before the parser reads them as a TIFF header: up to 16 of them
/// (`head`), with whatever else the parser was given (`fed`).
pub struct Header<'a> {
    pub head: &'a [u8],
    pub size: u64,
    pub fed: &'a Fed,
}

impl Header<'_> {
    /// The bytes the parser asks for at an IFD at `o` before its entry count is known.
    pub fn window(&self, o: u64) -> (u64, u64) {
        (o, WINDOW.min(self.size - o))
    }
}

/// The first IFD of a file whose header the parser read as TIFF's: at `offset`, in the header's
/// byte order and of its size (classic or BigTIFF), with whatever the parser was given (`fed`).
pub struct FirstIfd<'a> {
    pub offset: u64,
    pub le: bool,
    pub big: bool,
    pub size: u64,
    pub fed: &'a Fed,
}

impl FirstIfd<'_> {
    /// The bytes the parser asks for at an IFD at `o` before its entry count is known.
    pub fn window(&self, o: u64) -> (u64, u64) {
        (o, WINDOW.min(self.size - o).max(self.sizes().0))
    }
    /// The size of the IFD's entry count, of an entry, and of an entry's value field.
    pub fn sizes(&self) -> (u64, u64, u64) {
        if self.big { (8, 20, 8) } else { (2, 12, 4) }
    }
    /// An entry count, at the start of `b`.
    pub fn count(&self, b: &[u8]) -> u64 {
        if self.big { u64::at(b, 0, self.le) } else { u16::at(b, 0, self.le) as u64 }
    }
    /// An offset or count of the header's size, at `at` in `b`.
    pub fn word(&self, b: &[u8], at: usize) -> u64 {
        if self.big { u64::at(b, at, self.le) } else { u32::at(b, at, self.le) as u64 }
    }
    pub fn within(&self, o: u64, n: u64) -> bool {
        o.checked_add(n).is_some_and(|e| e <= self.size)
    }
}

/// How the parser reads a refined file's IFDs.
pub enum Ifds {
    /// As a TIFF's: classic or BigTIFF, as the header says.
    Tiff,
    /// In the layout with high words (Hamamatsu's NDPI, formats/ndpi/spec.md §7
    /// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>), which the
    /// refinement claims at the header ([`Refine::claims_header`]): a classic little-endian
    /// header whose first-IFD offset is the u64 at bytes 4 to 11; each IFD a u16 entry count,
    /// 12-byte entries, a u64 next-IFD offset, then a u32 high word per entry, which extends the
    /// entry's value field (an out-of-line value is at `low + high × 2^32`, and an in-line LONG or
    /// IFD of count 1 is `low + high × 2^32`, but for the high tables). ASCII is never in line;
    /// the tree is the main chain (SubIFDs are a pointer tag's); and each strip is a whole JPEG
    /// stream, which no prefix of the IFD's own tags precedes and whose tiles the refinement's
    /// plan cuts.
    HighWords(&'static HighWords),
}

/// What the layout with high words names by tag.
pub struct HighWords {
    /// TileOffsets' and TileByteCounts' high tables, each value of which is the high 32 bits of
    /// the low table's value at its index
    pub tile_tables: [u16; 2],
    /// the tags whose values are the 32-bit values they store, not extended by their high word
    /// (the high tables)
    pub stored: &'static [u16],
}

/// A refinement of TIFF, which its module's `Refinement` implements.
pub trait Refine: Sync {
    /// Whether the file is the refinement's by its first bytes, before they are read as a TIFF
    /// header; a refinement that claims it then is read in its layout ([`Refine::ifds`]).
    fn claims_header(&self, h: &Header<'_>) -> Claim {
        let _ = h;
        Claim::No
    }
    /// Whether the file is the refinement's by its first IFD, once no refinement claimed its
    /// header.
    fn claims_first_ifd(&self, f: &FirstIfd<'_>) -> Claim {
        let _ = f;
        Claim::No
    }
    /// How the parser reads the refined file's IFDs.
    fn ifds(&self) -> Ifds {
        Ifds::Tiff
    }
    /// A tag of the table the refinement's source model checks (its `field` role).
    fn table(&self, tag: u16) -> bool;
    /// A tag of the table whose values the layout reads for every IFD it uses.
    fn used(&self, tag: u16) -> bool;
    /// A scalar tag of the table: its first value is read.
    fn scalar(&self, tag: u16) -> bool;
    /// The tags the refinement adds to TIFF's layout tags, whose values only locate the file's
    /// bytes.
    fn layout_tags(&self) -> &'static [u16] {
        &[]
    }
    /// The member the refinement adds to each IFD's description (QPTIFF's `qpi`), if any.
    fn ifd_member(&self) -> Option<&'static str> {
        None
    }
    /// That member's value of an IFD whose ASCII ImageDescription is `text` (None where it has
    /// none): the refinement's own description of the IFD, or None (null) where it has none.
    fn describe_ifd(&self, text: Option<&str>) -> Option<crate::parsed::Refined> {
        let _ = text;
        None
    }
    /// The `format` of the `source` codecs of the refined file's images (spec/stored-array.md):
    /// TIFF's, unless the refinement names its own.
    fn codecs(&self) -> Option<&'static str> {
        None
    }
}
