//! The QPTIFF profile (formats/qptiff/spec.md): an Akoya QPTIFF is a TIFF, which the TIFF
//! parser reads as QPTIFF's (src/formats/tiff/); its projection is project.rs.

use crate::formats::tiff::refine::{Claim, FirstIfd};
use crate::formats::tiff::Refine as _;

use crate::infra::fed::Word;
use crate::infra::xml::{self, Ev};
use crate::parsed::Refined;
use serde::Serialize;

/// The QPTIFF profile's file run (formats/qptiff/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#7-qptiff-profile>): its
/// detector, which the chooser asks before TIFF's (the registry's `sniff` order), is the QPTIFF
/// test, and its parser the TIFF parser fixed to QPTIFF, which rejects a file the test does not
/// claim.
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = crate::formats::tiff::description::Description;
    /// The QPTIFF test ([`Refinement::claims_first_ifd`]) at the first IFD that a classic or
    /// BigTIFF header, in either byte order, names. A file with no such header is not claimed.
    fn probe(&self, p: &crate::formats::Probe<'_>) -> Claim {
        let h = p.head;
        let le = match h.get(..2) {
            Some(b"II") => true,
            Some(b"MM") => false,
            _ => return Claim::No,
        };
        if h.len() < 8 {
            return Claim::No;
        }
        let (big, offset) = match u16::at(h, 2, le) {
            42 => (false, u32::at(h, 4, le) as u64),
            43 if h.len() >= 16 && u16::at(h, 4, le) == 8 && u16::at(h, 6, le) == 0 => (true, u64::at(h, 8, le)),
            _ => return Claim::No,
        };
        Refinement.claims_first_ifd(&FirstIfd { offset, le, big, size: p.size, fed: p.fed })
    }
    fn parser(&self, size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::of::<crate::formats::tiff::refine::Named<Refinement>>(size)
    }
}

/// What a `PerkinElmer-QPI-ImageDescription` says (`qpi_description`): the root element's direct
/// children ImageType, Name, Color and SlideID (the first of each), references decoded and
/// white space trimmed.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Qpi {
    pub image_type: Option<String>,
    pub name: Option<String>,
    pub color: Option<String>,
    pub slide_id: Option<String>,
}

impl crate::parsed::Description for Qpi {}

impl Qpi {
    /// Whether its ImageType is `image_type`.
    pub fn is(&self, image_type: &str) -> bool {
        self.image_type.as_deref() == Some(image_type)
    }
}

/// The ImageDescription text `x` as a QPI description, or None when it has no
/// `PerkinElmer-QPI-ImageDescription` start tag. Read with the tag scan of
/// formats/tiff/spec.md §3 <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#3-ome-xml>,
/// tracking depth: an element nested deeper than the root's children (a ScanProfile's `Name`)
/// is not read. A child's text runs from its start tag to the next tag, skipped sections
/// removed.
fn qpi_description(x: &str) -> Option<Qpi> {
    let mut out: Option<Qpi> = None;
    let mut depth: i64 = -1;
    let mut pending: Option<(&str, usize)> = None;
    let mut skips: Vec<(usize, usize)> = Vec::new();
    for ev in xml::scan(x) {
        let t = match ev {
            Ev::Skip(a, b) => {
                if pending.is_some() {
                    skips.push((a, b));
                }
                continue;
            }
            Ev::Tag(t) => t,
        };
        if let Some((name, from)) = pending.take() {
            let mut s = String::new();
            let mut pos = from;
            for &(a, b) in &skips {
                if a >= pos && b <= t.start {
                    s.push_str(&x[pos..a]);
                    pos = b;
                }
            }
            s.push_str(&x[pos..t.start]);
            skips.clear();
            let v = xml::decode_refs(&s).trim_matches([' ', '\t', '\r', '\n']).to_string();
            if let Some(q) = out.as_mut() {
                let slot = match name {
                    "ImageType" => &mut q.image_type,
                    "Name" => &mut q.name,
                    "Color" => &mut q.color,
                    _ => &mut q.slide_id,
                };
                if slot.is_none() {
                    *slot = Some(v);
                }
            }
        }
        if depth < 0 {
            if !t.is_end && t.name == "PerkinElmer-QPI-ImageDescription" {
                out = Some(Qpi::default());
                if t.self_closing {
                    break;
                }
                depth = 0;
            }
            continue;
        }
        if t.is_end {
            if depth == 0 {
                break;
            }
            depth -= 1;
            continue;
        }
        if depth == 0 && !t.self_closing && matches!(t.name, "ImageType" | "Name" | "Color" | "SlideID") {
            pending = Some((t.name, t.end));
        }
        if !t.self_closing {
            depth += 1;
        }
    }
    out
}

/// The tags of QPTIFF's table (formats/qptiff/spec.md §2
/// <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#2-the-source>): TIFF's, with
/// the position tags.
const TABLE: [u16; 26] = [
    256, 257, 258, 259, 262, 266, 270, 273, 277, 278, 279, 282, 283, 284, 286, 287, 296, 317, 322, 323, 324, 325, 330, 339, 347,
    530,
];
const SCALARS: [u16; 16] = [256, 257, 259, 262, 266, 277, 278, 282, 283, 284, 286, 287, 296, 317, 322, 323];
/// What a QPTIFF's Software tag starts with (formats/qptiff/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#7-qptiff-profile>).
const QPI_SOFTWARE: &[u8] = b"PerkinElmer-QPI";

/// The QPTIFF refinement of TIFF (its registry `chosen_by` is `tiff`): a TIFF whose first IFD's
/// Software starts with `PerkinElmer-QPI`, read as a TIFF with QPTIFF's table and source model.
pub struct Refinement;

impl crate::formats::tiff::refine::Name for Refinement {
    const NAME: &'static str = "qptiff";
}

impl crate::formats::tiff::Refine for Refinement {
    /// The QPTIFF test (formats/qptiff/spec.md §7
    /// <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#7-qptiff-profile>): the
    /// first IFD's Software tag (305), ASCII, whose value starts with `PerkinElmer-QPI`. Asks for
    /// the bytes it needs (the IFD's count and entries, then the value's first 15 bytes).
    fn claims_first_ifd(&self, f: &FirstIfd<'_>) -> Claim {
        let o = f.offset;
        let (cs, es, fs) = f.sizes();
        if !f.within(o, cs) {
            return Claim::No;
        }
        let Some(c) = f.fed.get(o, cs) else { return Claim::Need(vec![f.window(o)]) };
        let Some(n) = f.count(c).checked_mul(es) else { return Claim::No };
        if !f.within(o + cs, n) {
            return Claim::No;
        }
        let Some(body) = f.fed.get(o + cs, n) else { return Claim::Need(vec![(o + cs, n)]) };
        let Some(raw) = body.chunks_exact(es as usize).find(|e| u16::at(e, 0, f.le) == 305) else { return Claim::No };
        let (typ, count) = (u16::at(raw, 2, f.le), f.word(raw, 4));
        let want = QPI_SOFTWARE.len() as u64;
        if typ != 2 || count < want {
            return Claim::No; // a longer value than the field holds: never in line
        }
        let off = f.word(raw, 4 + fs as usize);
        if !f.within(off, want) {
            return Claim::No;
        }
        match f.fed.get(off, want) {
            None => Claim::Need(vec![(off, want)]),
            Some(b) if b == QPI_SOFTWARE => Claim::Yes,
            Some(_) => Claim::No,
        }
    }
    fn ifd_member(&self) -> Option<&'static str> {
        Some("qpi")
    }
    /// The IFD's QPI description, from its ImageDescription (`qpi_description`).
    fn describe_ifd(&self, text: Option<&str>) -> Option<Refined> {
        text.and_then(qpi_description).map(Refined::new)
    }
    fn table(&self, tag: u16) -> bool {
        TABLE.contains(&tag)
    }
    fn used(&self, tag: u16) -> bool {
        TABLE.contains(&tag) && tag != 270 && tag != 330
    }
    fn scalar(&self, tag: u16) -> bool {
        SCALARS.contains(&tag)
    }
}
