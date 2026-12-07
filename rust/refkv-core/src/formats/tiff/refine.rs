//! What a refinement of TIFF adds to the TIFF parser (a profile whose registry `chosen_by` is
//! `tiff`, such as NDPI or QPTIFF): its test of a file, and how the parser reads a file it claims.
//! A refinement's test of a file looks at two points of its first bytes: before they are read as
//! a TIFF header ([`Refine::claims_header`]), then at the first IFD the header names
//! ([`Refine::claims_first_ifd`]). The refinement's detector (its `Profile`'s
//! `crate::formats::File::probe`) is that test, which the chooser (`crate::run::choose`) asks
//! before TIFF's; the parser of a run that names the refinement ([`Named`]) asks it too, and
//! rejects a file it does not claim. The parser of a TIFF run asks no refinement.
//!
//! A refined file is read by the same rounds as a TIFF, with the refinement's tables and source
//! model (`src/formats/<m>/schema.json`), in the IFD layout it names ([`Ifds`]), and has none of a
//! TIFF's structures (OME-XML, a Micro-Manager header, an ImageJ hyperstack, an Aperio
//! description). A refinement may describe the file itself ([`Refine::describe_file`], NDPI's),
//! keep what it reads of the layout's bytes for its stored arrays ([`Refine::keep`]), and give its
//! images' samples and units ([`Refine::stream_samples`], [`Refine::units_of_image`]). Its hooks
//! read the parse through the container's API (the `pub(crate)` readings of `Tiff`, `Ifd` and
//! `Ent`), and its plan is its own, made with TIFF's plan's `Src` (`plan.rs`).

use crate::array::{Chain, Grid, Row};
use crate::error::Res;
use crate::infra::fed::{Fed, Word};
use crate::parsed::Refined;

use super::description::{ByteOrder, Entry};
use super::stored::Image;
use super::{Tiff, Typed, WINDOW};

/// The file a refinement's own description describes, which TIFF's plan reads as a file
/// ([`Refine::view`]): its header and its IFDs.
pub struct View<'a> {
    pub byte_order: ByteOrder,
    pub bigtiff: bool,
    pub size: u64,
    pub ifds: Vec<ViewIfd<'a>>,
}

/// An IFD of a [`View`]: where it is, its element, its tags, and the element of its tiles.
pub struct ViewIfd<'a> {
    pub offset: u64,
    pub element: u32,
    pub tags: &'a [Entry<Typed>],
    pub tiles: Option<u32>,
}

/// Where a refinement's test of a file stands: decided, or the ranges to read first.
pub use crate::formats::Claim;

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
        (o, WINDOW.min(self.size.saturating_sub(o)))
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
        (o, WINDOW.min(self.size.saturating_sub(o)).max(self.sizes().0))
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

/// A table's values `low` with its high table's `high`, where it has one: `low[i] + high[i] ×
/// 2^32`, saturating at 2^64 − 1 (an offset that large is outside every strip, which the source
/// model rejects, as it rejects the exact value).
pub fn combine(low: Vec<u64>, high: Option<&[u64]>) -> Vec<u64> {
    match high {
        None => low,
        Some(h) => low
            .iter()
            .zip(h)
            .map(|(&s, &x)| x.checked_mul(1 << 32).and_then(|x| s.checked_add(x)).unwrap_or(u64::MAX))
            .collect(),
    }
}

/// Where a refinement's description of a file stands (`Refine::describe_file`).
pub enum Described {
    /// the file is described as a TIFF's, with the member the refinement adds to each IFD
    Tiff,
    /// the refinement's own description of the file
    Own(Refined),
    /// the ranges to read first
    Need(Vec<(u64, u64)>),
}

/// What a refinement keeps of the bytes the layout read (`Refine::keep`), past them, as its own
/// type, which `Tiff::kept` takes back.
pub type Kept = Box<dyn std::any::Any + Send + Sync>;

/// A refinement of TIFF, which its module's `Refinement` implements.
pub trait Refine: Sync {
    /// Whether the file is the refinement's by its first bytes, before they are read as a TIFF
    /// header. A file it claims is read in its layout ([`Refine::ifds`]) and with its source model
    /// from the header on (the header's checks too), and its test at the first IFD does not run.
    fn claims_header(&self, h: &Header<'_>) -> Claim {
        let _ = h;
        Claim::No
    }
    /// Whether the file is the refinement's by its first IFD, once its test at the header did
    /// not claim it.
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
    /// A tag of the table whose values the layout reads for every IFD it uses: TIFF's, unless the
    /// refinement's layout reads others.
    fn used(&self, tag: u16) -> bool {
        super::is_used(tag)
    }
    /// A scalar tag of that table, whose first value is read: TIFF's, unless the refinement's
    /// layout reads others.
    fn scalar(&self, tag: u16) -> bool {
        super::is_scalar(tag)
    }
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
    /// The refinement's own description of the file `t` (formats/ndpi/spec.md §7.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#71-the-description>, say),
    /// once the layout has read the bytes it needs: TIFF's, unless the refinement describes the
    /// file itself. An error is the file's rejection.
    fn describe_file(&self, t: &Tiff) -> Res<Described> {
        let _ = t;
        Ok(Described::Tiff)
    }
    /// The refinement's own description `d` of a file, with the elements of each IFD of its tree
    /// (`tiles`: each one's tiles and strips, in the tree's order), which the IR has once the
    /// parse is done. A refinement that describes a file itself ([`Described::Own`]) gives it;
    /// for another, an internal error, as for [`Refine::remap_description`] and
    /// [`Refine::view`], so that none of the three is left out unnoticed.
    fn finish_description(&self, d: &Refined, tiles: &[(Option<u32>, Option<u32>)]) -> Res<Refined> {
        let _ = (d, tiles);
        Err(crate::error::Error::internal("a refinement's own description it does not finish"))
    }
    /// The refinement's own description `d` of a file of an image across files (formats/tiff/spec.md §7.4
    /// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#74-several-files>), with each
    /// IR element it names the store IR's (`at`, from the file IR's).
    fn remap_description(&self, d: &Refined, at: &dyn Fn(u32) -> u32) -> Res<Refined> {
        let _ = (d, at);
        Err(crate::error::Error::internal("a refinement's own description it does not remap"))
    }
    /// The file the refinement's own description `d` describes, as TIFF's plan reads a file: its
    /// header and IFDs.
    fn view<'a>(&self, d: &'a Refined) -> Res<View<'a>> {
        let _ = d;
        Err(crate::error::Error::internal("a refinement's description that TIFF's plan cannot read"))
    }
    /// What the refinement keeps of the bytes the layout of `t` read, which the parser holds no
    /// longer once the layout is done, for its images' descriptions (`Tiff::kept`), or a budget's
    /// refusal of what it reads.
    fn keep(&self, t: &Tiff) -> crate::error::Res<Option<Kept>> {
        let _ = t;
        Ok(None)
    }
    /// The samples of IFD `k`'s image and their bits, where its streams hold other samples than
    /// its fields say (NDPI's JPEG XR streams): the streams' are the image's. An image that has
    /// them is coded as a whole by its streams' codec (`stored.rs`): one plane, no predictor,
    /// and the JPEG XR codec for compression 22610.
    fn stream_samples(&self, t: &Tiff, k: usize) -> Option<(u64, u64)> {
        let _ = (t, k);
        None
    }
    /// The chain, grid and rows of IFD `k`'s image `im` (spec/stored-array.md §7
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>), where the
    /// refinement cuts its units otherwise than its table lists them (NDPI's restart intervals);
    /// None where the image's units are its table's, as a TIFF's.
    fn units_of_image(&self, t: &Tiff, k: usize, im: &Image) -> Option<(Chain, (Grid, Vec<Row>))> {
        let _ = (t, k, im);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::combine;

    #[test]
    fn high_words_combine_and_saturate() {
        assert_eq!(combine(vec![5, 6], None), vec![5, 6]);
        assert_eq!(combine(vec![5, 6], Some(&[0, 1])), vec![5, 6 + (1 << 32)]);
        assert_eq!(combine(vec![5, u64::MAX - 1], Some(&[1 << 32, 1])), vec![u64::MAX, u64::MAX]);
    }
}

/// The name of a refinement's profile, for the parser of a run that names it ([`Named`]).
pub trait Name {
    const NAME: &'static str;
}

/// The parser of a run that names the refinement `R`: the TIFF parser fixed to `R`
/// (`Tiff::refinement_run`), which rejects a file `R` does not claim (its source model's
/// `claimed`) and reads one it claims as `R`'s.
pub struct Named<R: Name>(Res<Tiff>, std::marker::PhantomData<R>);

impl<R: Name> crate::Parser for Named<R> {
    type Description = super::description::Description;
    fn new(size: u64) -> Self {
        Named(Tiff::refinement_run(size, R::NAME), std::marker::PhantomData)
    }
    fn step(&mut self) -> Res<crate::parse::step::Step> {
        match &mut self.0 {
            Ok(t) => t.step(),
            Err(e) => Err(e.clone()),
        }
    }
    fn feed(&mut self, offset: u64, data: Vec<u8>) {
        if let Ok(t) = &mut self.0 {
            t.feed(offset, data);
        }
    }
    fn finish(self) -> Res<crate::parsed::Parsed<Self::Description>> {
        self.0?.finish()
    }
    fn limits(&mut self, limits: &crate::limits::Limits) -> Res<()> {
        match &mut self.0 {
            Ok(t) => crate::Parser::limits(t, limits),
            Err(_) => Ok(()),
        }
    }
}
