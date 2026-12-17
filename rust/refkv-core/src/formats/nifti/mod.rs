//! A sans-IO parser of NIfTI-1 and NIfTI-2 single files into the IR (formats/nifti/spec.md §7
//! <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#7-nifti-profile>, and the
//! source model of formats/nifti/source-model.md <https://github.com/d-v-b/refkv/blob/main/formats/nifti/source-model.md#elements>).
//!
//! Rounds: (1) the first 552 bytes (the header and its extender); (2) the extension
//! chain, a window of up to 1 MiB at a time from the extension it stopped at. The
//! schema (`src/formats/nifti/schema.json`) holds every check, in the profile's order. The IR is
//! the header (one record value), the extender, each extension (one record value:
//! its `esize`, `ecode` and data, text for the text codes), the voxel data (one
//! `data` element) and gaps for the rest (padding, bytes the chain does not hold,
//! bytes after the voxels).
//!
//! A file gzipped whole (§7.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#74-gzipped-files>) takes
//! other rounds: the start of the stream, inflated as far as the header and the extension chain,
//! within the budgets `nifti.gzip_window` and `nifti.gzip_chain`, and its trailer. Its IR is one `data` element, the whole file; what the
//! stream's start holds is in the description, as the file's bytes do not show it.
//!
//! The parser describes the voxels as the source stores them (spec/stored-array.md §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>; `nifti/stored.rs`):
//! one array, one unit, added to the finished IR.

use crate::error::Error;

pub mod description;
pub(crate) mod stored;
pub mod pair;

use crate::infra::fed::{Fed, Word};
use crate::infra::gz;
use crate::ir::*;
use crate::parse::step::Step;
use crate::infra::record::{Field, Header, Num};
use crate::rules::{self, Bound, flag, num, text};
use crate::parse::sans;
use description::{Description, Elements, Extension, Gzip, Voxels};
use serde_json::json;

/// The bytes a run reads first, of the file or of a gzipped file's stream.
const HEAD: u64 = 552;
/// The bytes of the chain read at a time, of the file or first of a gzipped file's stream.
const CHAIN_BLOCK: u64 = 1 << 20;
/// The largest value the parser keeps whatever its type (`ir::SMALL_VALUE`).
const SHOWN: u64 = 1024;
/// The ecodes of text extensions: AFNI, XCEDE and CIFTI XML, comments, MRS JSON.
pub const TEXT_CODES: [i32; 5] = [4, 6, 8, 32, 44];

/// The header's fields of each version (`i2`, `i4`, `i8`, `u1`, `f4`, `f8`, or `c` for
/// text), in the standard's order (formats/nifti/spec.md §2
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#2-the-header>).
pub const NIFTI1: [Field; 43] = [
    ("sizeof_hdr", 0, "i4", 1), ("data_type", 4, "c", 10), ("db_name", 14, "c", 18), ("extents", 32, "i4", 1),
    ("session_error", 36, "i2", 1), ("regular", 38, "c", 1), ("dim_info", 39, "u1", 1), ("dim", 40, "i2", 8),
    ("intent_p1", 56, "f4", 1), ("intent_p2", 60, "f4", 1), ("intent_p3", 64, "f4", 1), ("intent_code", 68, "i2", 1),
    ("datatype", 70, "i2", 1), ("bitpix", 72, "i2", 1), ("slice_start", 74, "i2", 1), ("pixdim", 76, "f4", 8),
    ("vox_offset", 108, "f4", 1), ("scl_slope", 112, "f4", 1), ("scl_inter", 116, "f4", 1), ("slice_end", 120, "i2", 1),
    ("slice_code", 122, "u1", 1), ("xyzt_units", 123, "u1", 1), ("cal_max", 124, "f4", 1), ("cal_min", 128, "f4", 1),
    ("slice_duration", 132, "f4", 1), ("toffset", 136, "f4", 1), ("glmax", 140, "i4", 1), ("glmin", 144, "i4", 1),
    ("descrip", 148, "c", 80), ("aux_file", 228, "c", 24), ("qform_code", 252, "i2", 1), ("sform_code", 254, "i2", 1),
    ("quatern_b", 256, "f4", 1), ("quatern_c", 260, "f4", 1), ("quatern_d", 264, "f4", 1), ("qoffset_x", 268, "f4", 1),
    ("qoffset_y", 272, "f4", 1), ("qoffset_z", 276, "f4", 1), ("srow_x", 280, "f4", 4), ("srow_y", 296, "f4", 4),
    ("srow_z", 312, "f4", 4), ("intent_name", 328, "c", 16), ("magic", 344, "c", 4),
];

pub const NIFTI2: [Field; 37] = [
    ("sizeof_hdr", 0, "i4", 1), ("magic", 4, "c", 8), ("datatype", 12, "i2", 1), ("bitpix", 14, "i2", 1),
    ("dim", 16, "i8", 8), ("intent_p1", 80, "f8", 1), ("intent_p2", 88, "f8", 1), ("intent_p3", 96, "f8", 1),
    ("pixdim", 104, "f8", 8), ("vox_offset", 168, "i8", 1), ("scl_slope", 176, "f8", 1), ("scl_inter", 184, "f8", 1),
    ("cal_max", 192, "f8", 1), ("cal_min", 200, "f8", 1), ("slice_duration", 208, "f8", 1), ("toffset", 216, "f8", 1),
    ("slice_start", 224, "i8", 1), ("slice_end", 232, "i8", 1), ("descrip", 240, "c", 80), ("aux_file", 320, "c", 24),
    ("qform_code", 344, "i4", 1), ("sform_code", 348, "i4", 1), ("quatern_b", 352, "f8", 1), ("quatern_c", 360, "f8", 1),
    ("quatern_d", 368, "f8", 1), ("qoffset_x", 376, "f8", 1), ("qoffset_y", 384, "f8", 1), ("qoffset_z", 392, "f8", 1),
    ("srow_x", 400, "f8", 4), ("srow_y", 432, "f8", 4), ("srow_z", 464, "f8", 4), ("slice_code", 496, "i4", 1),
    ("xyzt_units", 500, "i4", 1), ("intent_code", 504, "i4", 1), ("intent_name", 508, "c", 16), ("dim_info", 524, "u1", 1),
    ("unused_str", 525, "c", 15),
];

/// The NIfTI version a file's first bytes select (spec/zarrify.md §1.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>), if one.
pub fn detect(head: &[u8]) -> Option<u8> {
    if head.len() < 12 {
        return None;
    }
    let sizes = [i32::le_at(head, 0), i32::be_at(head, 0)];
    if sizes.contains(&348) && head.len() >= 348 && &head[344..348] == b"n+1\0" {
        return Some(1);
    }
    if sizes.contains(&540) && &head[4..12] == b"n+2\0\r\n\x1a\n" {
        return Some(2);
    }
    None
}

/// The NIfTI version a header-and-image pair's first bytes select (magic `ni1` or `ni2`, formats/nifti/spec.md §7.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#75-header-and-image-pairs>), if one.
pub fn detect_pair(head: &[u8]) -> Option<u8> {
    if head.len() < 12 {
        return None;
    }
    let sizes = [i32::le_at(head, 0), i32::be_at(head, 0)];
    if sizes.contains(&348) && head.len() >= 348 && &head[344..348] == b"ni1\0" {
        return Some(1);
    }
    if sizes.contains(&540) && &head[4..12] == b"ni2\0\r\n\x1a\n" {
        return Some(2);
    }
    None
}

/// The header at the start of `raw` (at least its length), of the version `detect` gives, in
/// the byte order in which its first field is the header's length.
pub fn header(raw: &[u8], version: u8) -> Header<'_> {
    let length = if version == 1 { 348 } else { 540 };
    let little = i32::le_at(raw, 0) == length;
    Header { raw: &raw[..length as usize], little, fields: if version == 1 { &NIFTI1 } else { &NIFTI2 } }
}

/// What the checks of a header give (formats/nifti/spec.md §7.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#71-header>): its length, its fields, the voxels' samples, the voxel offset, and the voxel data's size;
/// and, for the voxels' description, the sizes of the header's `n` dimensions in its order and the bits of a voxel.
pub(crate) struct Checked<'a> {
    pub length: u64,
    pub h: Header<'a>,
    pub samples: u64,
    pub vox: u64,
    pub total: u128,
    pub dims: Vec<u64>,
    pub bits: u64,
}

/// The checks of the header of the given `version` at the start of `got`, of a file of `size` bytes, up to
/// the voxel offset's, which is at least `first`; `voxel_data`'s is the caller's, which knows the voxels' file.
pub(crate) fn check_header<'a>(rules: &Bound, got: &'a [u8], version: u8, size: u64, first: impl Fn(u64) -> u64) -> Res<Checked<'a>> {
    let length: u64 = if version == 1 { 348 } else { 540 };
    rules.check(
        "file",
        rules::env([("version", num(version)), ("length", num(length as f64)), ("size", num(size as f64))]),
    )?;
    let h = header(got, version);
    let dim = h.values("dim");
    let n = dim[0].i();
    rules.check("dimensions", rules::env([("n", num(n as f64))]))?;
    let mut sizes = [1i64; 8];
    for i in 1..=n as usize {
        let d = dim[i].i();
        rules.check(
            "dimension",
            rules::env([("i", num(i as f64)), ("size", num(d as f64)), ("shown", text(&d.to_string()))]),
        )?;
        sizes[i] = d;
    }
    let code = h.get("datatype").i();
    let bitpix = h.get("bitpix").i();
    rules.check("data_type", rules::env([("code", num(code as f64)), ("bitpix", num(bitpix as f64))]))?;
    let spec = &rules.table("datatypes")[code.to_string()];
    let (bits, samples) = (spec["bits"].as_u64().unwrap_or(8), spec["samples"].as_u64().unwrap_or(1));
    let (vox, integral, shown) = match h.get("vox_offset") {
        Num::Float(v) if v.is_finite() && v.fract() == 0.0 => (v, true, format!("{}", v as i128)),
        Num::Float(v) => (v, false, py_float(v)),
        Num::Int(v) => (v as f64, true, v.to_string()),
    };
    rules.check(
        "voxel_offset",
        rules::env([("vox", num(vox)), ("integral", flag(integral)), ("shown", text(&shown)), ("first", num(first(length) as f64))]),
    )?;
    let total = sizes[1..8].iter().fold(bits as u128 / 8, |a, &s| a.saturating_mul(s as u128));
    let dims = sizes[1..=n as usize].iter().map(|&s| s as u64).collect();
    Ok(Checked { length, h, samples, vox: vox as u64, total, dims, bits })
}

/// The extensions in `block`, which starts at offset `q` of the object `parent` (formats/nifti/spec.md §5
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#5-source-metadata>), the next numbered `k`:
/// the bytes of `block` it took them from, and whether the chain goes on past them. It stops at an
/// `esize` below 8 or past `end`.
pub(crate) fn chain_values(ir: &mut Ir, parent: u32, block: &[u8], q: u64, end: u64, little: bool, k: &mut u64) -> Res<(u64, bool)> {
    let e = if little { "<" } else { ">" };
    let i32_at = |at: usize| i32::at(block, at, little);
    let mut p = 0usize;
    while p + 8 <= block.len() {
        let (esize, ecode) = (i32_at(p), i32_at(p + 4));
        let at = q + p as u64;
        if esize < 8 || at + esize as u64 > end {
            return Ok((p as u64, false));
        }
        let esize = esize as u64;
        let keep = esize <= SHOWN;
        if keep && p + esize as usize > block.len() {
            break; // a shown extension past the window: the next window starts at it
        }
        let ty = match esize - 8 {
            0 => format!("{{esize:{e}i4,ecode:{e}i4}}"),
            d if TEXT_CODES.contains(&ecode) => format!("{{esize:{e}i4,ecode:{e}i4,data:cstr[{d}]}}"),
            d => format!("{{esize:{e}i4,ecode:{e}i4,data:bytes[{d}]}}"),
        };
        let raw = if keep { Some(&block[p..p + esize as usize]) } else { None };
        ir.value(parent, "extensions/", *k, &ty, 0, (at, esize), raw)?;
        *k += 1;
        p += esize as usize;
    }
    Ok((p as u64, true))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Start,
    Head,
    Gzip,
    Chain,
    Done,
}

pub struct Nifti {
    size: u64,
    phase: Phase,
    fed: Fed,
    ir: Ir,
    rules: Bound,
    little: bool,
    vox: u64,
    /// where the chain goes on, whether it does, and the next extension's index
    q: u64,
    chaining: bool,
    k: u64,
    /// a gzipped file's reads, and how much of its stream a read asks for
    gzip: Option<gz::Reader>,
    want: u64,
    facts: Option<Description>,
    /// what the voxels' description needs, kept until the IR is finished
    stored: Option<stored::Voxels>,
}

impl Nifti {
    pub fn new(size: u64) -> Self {
        Nifti {
            size,
            phase: Phase::Start,
            fed: Fed::default(),
            ir: Ir::new(size),
            rules: rules::defaults("nifti"),
            little: true,
            vox: 0,
            q: 0,
            chaining: false,
            k: 0,
            gzip: None,
            want: HEAD,
            facts: None,
            stored: None,
        }
    }

    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        self.fed.feed(offset, data);
    }

    pub fn step(&mut self) -> crate::error::Res<Step> {
        loop {
            match self.phase {
                Phase::Start => {
                    self.phase = Phase::Head;
                    return Ok(Step::Read(vec![(0, self.size.min(HEAD))]));
                }
                Phase::Head => {
                    let got = self.fed.get(0, self.size.min(HEAD)).ok_or_else(|| Error::internal("no header"))?.to_vec();
                    if detect_pair(&got).is_some() {
                        return Ok(Step::Beside);
                    }
                    if gz::is_member(&got) {
                        self.gzip = Some(gz::Reader::new(self.size, self.rules.limit_u64("gzip_window"), "nifti.gzip_window"));
                        self.phase = Phase::Gzip;
                    } else {
                        self.head(&got, None)?;
                        self.phase = Phase::Chain;
                    }
                }
                Phase::Gzip => {
                    let reader = self.gzip.as_mut().ok_or_else(|| Error::internal("no gzip reader"))?;
                    let inflated = match reader.inflate(&self.fed, self.want)? {
                        Ok(inflated) => inflated,
                        Err(reads) => return Ok(reads),
                    };
                    // more of the stream where its start asks for it, and the stream goes on
                    let want = stream_wanted(&inflated.bytes, self.rules.limit_u64("gzip_chain"))?;
                    if want > self.want && inflated.bytes.len() as u64 >= self.want {
                        self.want = want;
                        continue;
                    }
                    self.head(&inflated.bytes, Some(inflated.isize))?;
                    self.phase = Phase::Done;
                }
                Phase::Chain => {
                    if !self.chaining || self.q + 8 > self.vox {
                        self.phase = Phase::Done;
                        continue;
                    }
                    let n = CHAIN_BLOCK.min(self.vox - self.q);
                    match self.fed.get(self.q, n).map(|b| b.to_vec()) {
                        Some(block) => {
                            self.fed.clear();
                            self.chain(&block)?;
                        }
                        None => return Ok(Step::Read(vec![(self.q, n)])),
                    }
                }
                Phase::Done => return Ok(Step::Done),
            }
        }
    }

    /// The header and its checks (formats/nifti/spec.md §7.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#71-header>), then the
    /// elements of the header, the extender and the voxel data. `got` is the file's first bytes,
    /// or those a gzipped file's stream holds, with its trailer's size (§7.4
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#74-gzipped-files>): a
    /// stream's size is checked against the trailer, so no file's size bounds the voxel data.
    fn head(&mut self, got: &[u8], isize: Option<u32>) -> Res<()> {
        let version = detect(got).ok_or_else(|| Error::rejected("not a NIfTI-1 or NIfTI-2 single file"))?;
        let size = if isize.is_some() { got.len() as u64 } else { self.size };
        let Checked { length, h, samples, vox, total, dims, bits } = check_header(&self.rules, got, version, size, |length| length + 4)?;
        self.rules.check(
            "voxel_data",
            rules::env([
                ("total", num(total as f64)),
                ("vox", num(vox as f64)),
                ("size", num(if isize.is_some() { self.rules.limit("max_safe") } else { self.size as f64 })),
                ("total_shown", text(&total.to_string())),
            ]),
        )?;
        if let Some(isize) = isize {
            let stream = vox as u128 + total;
            self.rules.check(
                "gzip_stream",
                rules::env([
                    ("inflated", num(got.len() as f64)),
                    ("first", num((length + 4) as f64)),
                    ("stream", num(gz::recorded(stream) as f64)),
                    ("stream_shown", text(&stream.to_string())),
                    ("isize", num(isize as f64)),
                ]),
            )?;
            let endian = if h.little { "little" } else { "big" };
            // its type as the header's `datatype` code gives it, not an output's data type, which is
            // its projection's (design/IR.md §2
            // <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>)
            let geometry = json!({"datatype": h.get("datatype").i(), "samples": samples});
            let form = Form::whole(Some(geometry), Some(json!({"encoding": "gzip", "endian": endian, "skip": vox})));
            let voxels = self.ir.data(0, "voxels", NO_INDEX, 0, (0, self.size), &form)?;
            let extender = got[length as usize..length as usize + 4].to_vec();
            let extensions = if extender[0] != 0 { extensions_in(got, length as usize + 4, vox, h.little) } else { Vec::new() };
            // `declared_by`, the key of the voxels' description: the stream, which holds the header
            self.stored = Some(stored::Voxels { key: voxels, header: None, data: voxels, dims, bits, skip: Some(vox) });
            let stream = Gzip { skip: vox, head: got[..length as usize].to_vec(), extensions };
            self.facts = Some(describe(&h, version, Some(&extender), (vox, total as u64), Elements::Gzip { voxels }, Some(stream)));
            return Ok(());
        }
        // the extender lies within the file, before the voxel data (vox >= L + 4)
        let ext = got[length as usize..length as usize + 4].to_vec();
        let header = self.ir.value(0, "header", NO_INDEX, &h.record_type(), 0, (0, length), Some(h.raw))?;
        let extender = self.ir.value(0, "extender", NO_INDEX, "u1[4]", 0, (length, 4), Some(&ext))?;
        let endian = if h.little { "little" } else { "big" };
        // its type as the header's `datatype` code gives it, not an output's data type, which is
        // its projection's (design/IR.md §2
        // <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>)
        let geometry = json!({"datatype": h.get("datatype").i(), "samples": samples});
        let form = Form::whole(Some(geometry), Some(json!({"endian": endian})));
        let voxels = self.ir.data(0, "voxels", NO_INDEX, 0, (vox, total as u64), &form)?;
        // the extensions are found once the chain is read (`finish`)
        let elements = Elements::File { header, extender, voxels, extensions: Vec::new() };
        let description = describe(&h, version, Some(&ext), (vox, total as u64), elements, None);
        self.little = h.little;
        self.vox = vox;
        self.q = length + 4;
        self.chaining = ext[0] != 0;
        // `declared_by`, the key of the voxels' description: the header
        self.stored = Some(stored::Voxels { key: header, header: Some(header), data: voxels, dims, bits, skip: None });
        self.facts = Some(description);
        Ok(())
    }

    /// The extensions in a window of the chain from `q` (`chain_values`).
    fn chain(&mut self, block: &[u8]) -> Res<()> {
        let (took, goes_on) = chain_values(&mut self.ir, 0, block, self.q, self.vox, self.little, &mut self.k)?;
        self.chaining = goes_on;
        self.q += took;
        Ok(())
    }

    /// The finished IR, with its voxels described (`stored.rs`), and the description of the file
    /// (§7.6 <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#76-the-description>).
    pub fn finish(self) -> crate::error::Res<crate::parsed::Parsed<Description>> {
        let facts = self.facts.ok_or_else(|| Error::internal("the parse is not done"))?;
        let crate::parsed::Parsed { mut ir, description: mut facts, stats } = sans::finish(self.phase == Phase::Done, self.ir, facts, Default::default())?;
        if let Elements::File { extensions: found, .. } = &mut facts.elements {
            *found = extensions(&ir, 0);
        }
        if let Some(voxels) = &self.stored {
            let stored = stored::described(voxels)?;
            ir.describe(stored)?;
        }
        Ok(crate::parsed::Parsed { ir, description: facts, stats })
    }
}

/// How many of a gzipped file's stream's bytes its first `got` ask for (§7.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#74-gzipped-files>): its first
/// bytes, and when its extender says it has extensions, its chain, from where the chain starts to
/// where it ends or the voxel data starts. The chain is read `CHAIN_BLOCK` bytes first, then twice as many
/// as `got` holds of it, until `got` holds where it ends (and the 8 bytes after, to see that it
/// ends there); it takes at most `most` bytes, the budget `nifti.gzip_chain`: where `got` holds
/// more of it, its refusal (an extension's `esize` that reaches past what `got` holds asks for more,
/// and the stream may end first).
fn stream_wanted(got: &[u8], most: u64) -> Res<u64> {
    let Some(version) = detect(got) else { return Ok(HEAD) };
    let length = if version == 1 { 348 } else { 540 };
    if got.len() < length + 4 || got[length] == 0 {
        return Ok(HEAD);
    }
    let h = header(got, version);
    let vox = match h.get("vox_offset") {
        Num::Float(v) if v.is_finite() && v > 0.0 => v as u64,
        Num::Int(v) if v > 0 => v as u64,
        _ => return Ok(HEAD),
    };
    let start = length as u64 + 4;
    let held = (got.len() as u64).saturating_sub(start);
    let (end, more) = chain_needs(got, start, vox, h.little);
    if end.min(got.len() as u64).saturating_sub(start) > most {
        return Err(Error::over("nifti.gzip_chain", format!("the extension chain of the gzip stream takes more than {most} bytes")));
    }
    let end = end.saturating_sub(start);
    let need = if more { end + 8 } else { end };
    let chain = if need <= held { need } else { need.max(held.saturating_mul(2)).max(CHAIN_BLOCK).min(most.saturating_add(8)) };
    Ok((start + chain).min(vox).max(HEAD))
}

/// How far into a gzipped file's stream its extension chain reaches, as far as `got` shows it: from
/// `start`, each extension's header, then its `esize` bytes, until one of an `esize` less than 8 or
/// past `vox` stops it, or the voxel data starts; and whether `got` ends before the 8 bytes where
/// the next extension's header would be, which say whether the chain goes on.
fn chain_needs(got: &[u8], start: u64, vox: u64, little: bool) -> (u64, bool) {
    let mut p = start;
    while p.saturating_add(8) <= vox {
        if p + 8 > got.len() as u64 {
            return (p, true);
        }
        let esize = i32::at(got, p as usize, little);
        if esize < 8 || p + esize as u64 > vox {
            return (p, false);
        }
        p += esize as u64;
    }
    (p.min(vox), false)
}

/// The extensions of a gzipped file's chain that `got` holds, from `start`, for the root's source
/// metadata: each one's `esize` and `ecode`, and its text when a text code's of at most `SHOWN`
/// bytes. The chain stops as `Nifti::chain` says, and where `got` does.
fn extensions_in(got: &[u8], start: usize, vox: u64, little: bool) -> Vec<Extension> {
    let mut found = Vec::new();
    let mut p = start;
    while p + 8 <= got.len() {
        let (esize, ecode) = (i32::at(got, p, little), i32::at(got, p + 4, little));
        if esize < 8 || p as u64 + esize as u64 > vox {
            break;
        }
        let end = p + esize as usize;
        let text = TEXT_CODES.contains(&ecode) && esize as u64 <= SHOWN && end <= got.len();
        found.push(Extension { esize, ecode, data: text.then(|| crate::infra::text::json_text(&got[p + 8..end])) });
        p = end;
    }
    found
}

/// A binary64 as Python's `str` writes it, for messages.
fn py_float(v: f64) -> String {
    if v.is_nan() {
        "nan".into()
    } else if v.is_infinite() {
        if v > 0.0 { "inf".into() } else { "-inf".into() }
    } else {
        format!("{v}")
    }
}

impl Nifti {
    /// The caller's limits on the IR it builds (`crate::Parser::limits`).
    pub fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.ir.limit(limits)?;
        self.rules = rules::bound("nifti", limits);
        Ok(())
    }
}

crate::parser!(Nifti, Description);

/// The description of a file or a pair (formats/nifti/spec.md §7.6
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#76-the-description>): its
/// version, byte order and every field of its header as the root's source metadata gives them,
/// its extender's bytes (None for a pair's header file too short to hold one), the voxel data's
/// range (in what a gzipped file's stream inflates to), a gzipped file's stream, and the ids of
/// its IR elements. It holds none of the output's decisions: no data type, axes, scales, affine or
/// chunks.
pub(crate) fn describe(h: &Header, version: u8, extender: Option<&[u8]>, (vox, total): (u64, u64), elements: Elements, gzip: Option<Gzip>) -> Description {
    Description {
        version,
        byte_order: if h.little { "little" } else { "big" },
        header: crate::infra::record::header_json(h),
        extender: extender.map(<[u8]>::to_vec),
        voxels: Voxels { offset: vox, bytes: total },
        elements,
        gzip,
        header_key: None,
        data_key: None,
        ignored: Vec::new(),
    }
}

/// The ids of the extensions of the chain under `parent` (`extensions/<k>`), in the chain's order.
pub(crate) fn extensions(ir: &Ir, parent: u32) -> Vec<u32> {
    let mut found: Vec<(u64, u32)> =
        (0..ir.len()).filter(|&i| ir.parent[i] == parent && ir.names.get(ir.name[i]) == "extensions/").map(|i| (ir.nidx[i], i as u32)).collect();
    found.sort_unstable();
    found.into_iter().map(|(_, i)| i).collect()
}

/// The NIfTI profile's file run (formats/nifti/spec.md).
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = Description;
    /// A NIfTI-1 or NIfTI-2 single-file header (`detect`), or a pair's (`detect_pair`).
    fn detect(&self, head: &[u8]) -> bool {
        detect(head).is_some() || detect_pair(head).is_some()
    }
    /// A NIfTI file gzipped whole (§7.4
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#74-gzipped-files>).
    fn detect_gzipped(&self, inflated: &[u8]) -> bool {
        detect(inflated).is_some()
    }
    fn parser(&self, size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::of::<Nifti>(size)
    }
}

/// The parser of the profile's store run (`StoreFormat`; crate::formats).
pub fn store_parser(ir: crate::ir::Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> crate::ir::Res<Box<dyn crate::parse::store::StoreParser>> {
    Ok(Box::new(crate::formats::nifti::pair::NiftiPair::new(ir, objects, keys)?))
}

/// The profile's store run: the format (`crate::formats::Store`).
pub struct Store;

impl crate::formats::Store for Store {
    type Description = Description;
    fn parser(&self, ir: crate::ir::Ir, objects: Vec<u32>, keys: &[(String, u64)])
              -> crate::ir::Res<Box<dyn crate::parse::store::StoreParser>> {
        store_parser(ir, objects, keys)
    }
}
