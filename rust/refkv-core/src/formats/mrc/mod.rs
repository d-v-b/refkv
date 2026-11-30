//! A sans-IO parser of MRC2014 files (CCP4 maps, image stacks, volumes and volume stacks)
//! into the IR (spec/zarrify/mrc.md §8
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#8-mrc-profile>, and the
//! source model of design/source-models/mrc.md <https://github.com/d-v-b/refkv/blob/main/design/source-models/mrc.md>).
//!
//! One round: the 1024-byte header. The schema (`src/formats/mrc/schema.json`) holds every check, in
//! the profile's order. The IR is the header (one record value), the extended header
//! (one opaque value, when the file has one; never read), the data (one `data` element)
//! and a gap for the bytes after it.
//!
//! A file gzipped whole (§8.4
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#84-gzipped-files>) takes other
//! rounds: the start of the stream, inflated as far as the header, and its trailer. Its IR is one
//! `data` element, the whole file; the header is in the description, as the file's bytes do not
//! show it.
//!
//! The parser returns the IR and a description of the file (spec/zarrify/mrc.md §8.5
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#85-the-description>), and
//! describes the file's array as the file stores it (spec/stored-array.md §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>; `mrc/stored.rs`),
//! keyed by its header, or a gzipped file's stream.

use crate::error::Error;

use crate::infra::fed::Fed;
use crate::infra::gz;
use crate::ir::*;
use crate::run::step::Step;
use crate::infra::record::{Field, Header};
use crate::rules::{self, Rules, num, text};
use crate::run::sans;
use serde_json::json;

pub mod description;
mod stored;

use description::{Data, Description, Elements, Gzip};

/// The header's length.
pub const HEADER: u64 = 1024;
/// IMOD's stamp (`IMOD` as a little-endian i32) at byte 152 of the header, and its flags at
/// 156, whose bit 0 says a mode 0 file's bytes are signed when set and unsigned when clear.
pub const IMOD_STAMP: usize = 152;
pub const IMOD_FLAGS: usize = 156;
pub const IMOD: i64 = 1146047817;
/// The bit of IMOD's flags that says the origin is stored inverted from IMOD's own sign, which
/// makes it the standard's.
pub const IMOD_INVERTED_ORIGIN: i64 = 4;
/// The NVERSION values that declare the MRC standard: 10 times its year plus a version, from 2014.
/// IMOD's own test ends at the current year plus 2; a fixed end keeps the output the same whenever
/// a file is zarrified, and still leaves out the values old SerialEM files hold there.
pub const NVERSION_STANDARD: std::ops::Range<i64> = 20140..21000;

/// The header's fields (`i4`, `f4`, `u1`, `b` for opaque bytes, `c` for text, or `l` for the
/// ten 80-byte labels), in the standard's order
/// (spec/zarrify/mrc.md §2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#2-the-header>).
pub const FIELDS: [Field; 30] = [
    ("nx", 0, "i4", 1), ("ny", 4, "i4", 1), ("nz", 8, "i4", 1), ("mode", 12, "i4", 1),
    ("nxstart", 16, "i4", 1), ("nystart", 20, "i4", 1), ("nzstart", 24, "i4", 1),
    ("mx", 28, "i4", 1), ("my", 32, "i4", 1), ("mz", 36, "i4", 1),
    ("cella", 40, "f4", 3), ("cellb", 52, "f4", 3),
    ("mapc", 64, "i4", 1), ("mapr", 68, "i4", 1), ("maps", 72, "i4", 1),
    ("dmin", 76, "f4", 1), ("dmax", 80, "f4", 1), ("dmean", 84, "f4", 1),
    ("ispg", 88, "i4", 1), ("nsymbt", 92, "i4", 1),
    ("extra1", 96, "b", 8), ("exttyp", 104, "c", 4), ("nversion", 108, "i4", 1), ("extra2", 112, "b", 84),
    ("origin", 196, "f4", 3), ("map", 208, "c", 4), ("machst", 212, "u1", 4),
    ("rms", 216, "f4", 1), ("nlabl", 220, "i4", 1), ("label", 224, "l", 10),
];

/// Whether a file's first bytes are an MRC file's (spec/zarrify.md §1.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): `MAP` at 208.
pub fn detect(head: &[u8]) -> bool {
    head.len() >= 212 && &head[208..211] == b"MAP"
}

/// The 1024-byte header at the start of `raw`, in the byte order its machine stamp gives
/// (0x11: big-endian; else little-endian).
pub fn header(raw: &[u8]) -> Header<'_> {
    Header { raw: &raw[..HEADER as usize], little: raw[212] != 0x11, fields: &FIELDS }
}

/// The position of a file's first value along x, y and z: `origin`, negated in a file whose
/// origin has IMOD's sign (spec/zarrify/mrc.md §4.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#42-scales-units-and-position>).
/// Adding 0 makes a stored or negated zero `0`, not `-0`.
pub fn position(h: &Header) -> Vec<f64> {
    let stamped = h.number(IMOD_STAMP, "i4").i() == IMOD;
    let standard = NVERSION_STANDARD.contains(&h.get("nversion").i());
    let imod_sign = stamped && h.number(IMOD_FLAGS, "i4").i() & IMOD_INVERTED_ORIGIN == 0 && !standard;
    h.values("origin").iter().map(|v| if imod_sign { -v.f() } else { v.f() } + 0.0).collect()
}

/// The Zarr data type of a file's values (spec/zarrify/mrc.md §3
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#3-data-types>), the profile's table
/// of modes. In a file with IMOD's stamp, mode 0 is unsigned unless bit 0 of IMOD's flags is set ("1
/// = bytes are stored as signed (the default as of IMOD 4.9)", imodFlags in
/// <https://bio3d.colorado.edu/imod/doc/mrc_format.txt>) or NVERSION declares the standard (the same
/// document: "the best way to indicate that a byte file is signed").
pub fn data_type(h: &Header) -> &'static str {
    let code = h.get("mode").i();
    let imod_unsigned = code == 0
        && h.number(IMOD_STAMP, "i4").i() == IMOD
        && h.number(IMOD_FLAGS, "i4").i() & 1 == 0
        && !NVERSION_STANDARD.contains(&h.get("nversion").i());
    let spec = &rules::of("mrc").table("modes")[code.to_string()];
    if imod_unsigned { "uint8" } else { spec["dtype"].as_str().unwrap_or("int8") }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Start,
    Head,
    Gzip,
    Done,
}

pub struct Mrc {
    size: u64,
    phase: Phase,
    fed: Fed,
    ir: Ir,
    rules: &'static Rules,
    /// a gzipped file's reads
    gzip: Option<gz::Reader>,
    facts: Option<Description>,
    /// what the array's description is built from, at finish (`stored.rs`)
    reached: Option<stored::Reached>,
}

impl Mrc {
    pub fn new(size: u64) -> Self {
        Mrc { size, phase: Phase::Start, fed: Fed::default(), ir: Ir::new(size), rules: rules::of("mrc"), gzip: None, facts: None, reached: None }
    }

    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        self.fed.feed(offset, data);
    }

    pub fn step(&mut self) -> crate::error::Res<Step> {
        match self.phase {
            Phase::Start => {
                self.phase = Phase::Head;
                Ok(Step::Read(vec![(0, self.size.min(HEADER))]))
            }
            Phase::Head => {
                let got = self.fed.get(0, self.size.min(HEADER)).ok_or_else(|| Error::internal("no header"))?.to_vec();
                if gz::is_member(&got) {
                    self.gzip = Some(gz::Reader::new(self.size));
                    self.phase = Phase::Gzip;
                    return self.step();
                }
                self.head(&got, None)?;
                self.phase = Phase::Done;
                Ok(Step::Done)
            }
            Phase::Gzip => {
                let reader = self.gzip.as_mut().ok_or_else(|| Error::internal("no gzip reader"))?;
                let inflated = match reader.inflate(&self.fed, HEADER) {
                    Ok(inflated) => inflated,
                    Err(reads) => return Ok(reads),
                };
                self.head(&inflated.bytes, Some(inflated.isize))?;
                self.phase = Phase::Done;
                Ok(Step::Done)
            }
            Phase::Done => Ok(Step::Done),
        }
    }

    /// The header and its checks (spec/zarrify/mrc.md §8.1
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#81-header>), then the
    /// elements of the header, the extended header and the data. `got` is the file's first bytes,
    /// or those a gzipped file's stream holds, with its trailer's size (§8.4
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#84-gzipped-files>): a
    /// stream's size is checked against the trailer, so no file's size bounds the data.
    fn head(&mut self, got: &[u8], isize: Option<u32>) -> Res<()> {
        if !detect(got) {
            return Err(Error::rejected("not an MRC file"));
        }
        let size = if isize.is_some() { self.rules.limit("max_safe") } else { self.size as f64 };
        self.rules.check("file", rules::env([("size", num(if isize.is_some() { got.len() as f64 } else { self.size as f64 }))]))?;
        let stamp = &got[212..216];
        let shown = stamp.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
        self.rules.check("byte_order", rules::env([("stamp", num(stamp[0] as f64)), ("shown", text(&shown))]))?;
        let h = header(got);
        let mut dims = [0i64; 3];
        for (k, name) in ["nx", "ny", "nz"].iter().enumerate() {
            let d = h.get(name).i();
            self.rules.check("dimension", rules::env([("name", text(name)), ("size", num(d as f64))]))?;
            dims[k] = d;
        }
        let code = h.get("mode").i();
        self.rules.check("mode", rules::env([("code", num(code as f64))]))?;
        let spec = &self.rules.table("modes")[code.to_string()];
        let bytes = spec["bytes"].as_u64().unwrap_or(1);
        let nsymbt = h.get("nsymbt").i();
        self.rules.check("extended_header", rules::env([("nsymbt", num(nsymbt as f64)), ("size", num(size))]))?;
        let (ispg, mz) = (h.get("ispg").i(), h.get("mz").i());
        if ispg >= 401 {
            self.rules.check(
                "volume_stack",
                rules::env([("ispg", num(ispg as f64)), ("nz", num(dims[2] as f64)), ("mz", num(mz as f64))]),
            )?;
        }
        // a packed mode's rows each start on a byte (spec/zarrify/mrc.md §3
        // <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#3-data-types>)
        let bits = spec["bits"].as_u64();
        let row = bits.map_or((dims[0] as u128).saturating_mul(bytes as u128), |k| (dims[0] as u128).saturating_mul(k as u128).div_ceil(8));
        let total = dims[1..].iter().fold(row, |a, &s| a.saturating_mul(s as u128));
        let offset = HEADER + nsymbt as u64;
        self.rules.check(
            "data_size",
            rules::env([
                ("total", num(total as f64)),
                ("total_shown", text(&total.to_string())),
                ("offset", num(offset as f64)),
                ("size", num(size)),
            ]),
        )?;
        let endian = if h.little { "little" } else { "big" };
        // what the array's description is built from, once its key and its data are elements
        let reached = |element: u32, data: u32, gzip: Option<u64>| stored::Reached {
            element,
            data,
            dims: dims.map(|d| d as u64),
            mode: code,
            item_bits: bits.unwrap_or(bytes * 8),
            packed: bits.is_some(),
            gzip,
        };
        // its type as the header's mode gives it, not an output's data type, which is its
        // projection's (design/source-models/mrc.md <https://github.com/d-v-b/refkv/blob/main/design/source-models/mrc.md>)
        let geometry = match bits {
            Some(k) => json!({"mode": code, "samples": 1, "bits": k}),
            None => json!({"mode": code, "samples": 1}),
        };
        if let Some(isize) = isize {
            let stream = offset as u128 + total;
            self.rules.check(
                "gzip_stream",
                rules::env([
                    ("stream", num(gz::recorded(stream) as f64)),
                    ("stream_shown", text(&stream.to_string())),
                    ("isize", num(isize as f64)),
                ]),
            )?;
            if let Some(k) = bits {
                self.rules.check("gzip_packed", rules::env([("nx", num(dims[0] as f64)), ("bits", num(k as f64))]))?;
            }
            let form = json!({"geometry": geometry,
                              "codec": {"encoding": "gzip", "endian": endian, "skip": offset},
                              "recipe": [["src", 0, null]]});
            let data = self.ir.data(0, "data", NO_INDEX, 0, (0, self.size), &form.to_string())?;
            // the key of the array's description is the stream
            self.reached = Some(reached(data, data, Some(offset)));
            let gzip = Gzip { skip: offset, head: h.raw.to_vec() };
            self.facts = Some(describe(&h, (offset, total as u64), Elements { header: None, extended: None, data }, Some(gzip)));
            return Ok(());
        }
        let header = self.ir.value(0, "header", NO_INDEX, &h.record_type(), 0, (0, HEADER), Some(h.raw))?;
        let extended = if nsymbt > 0 {
            Some(self.ir.value(0, "extended", NO_INDEX, &format!("bytes[{nsymbt}]"), 0, (HEADER, nsymbt as u64), None)?)
        } else {
            None
        };
        let form = json!({"geometry": geometry, "codec": {"endian": endian}, "recipe": [["src", 0, null]]});
        let data = self.ir.data(0, "data", NO_INDEX, 0, (offset, total as u64), &form.to_string())?;
        // the key of the array's description is the header
        self.reached = Some(reached(header, data, None));
        self.facts = Some(describe(&h, (offset, total as u64), Elements { header: Some(header), extended, data }, None));
        Ok(())
    }

    /// The finished IR, with the file's array described (`stored.rs`), and the description of the
    /// file (§8.5 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#85-the-description>).
    pub fn finish(self) -> crate::error::Res<crate::parsed::Parsed<Description>> {
        let facts = self.facts.ok_or_else(|| Error::internal("the parse is not done"))?;
        let mut parsed = sans::finish(self.phase == Phase::Done, self.ir, facts, Default::default())?;
        if let Some(reached) = &self.reached {
            let (arrays, chains, map) = stored::described(reached)?;
            parsed.ir.describe(arrays, chains, map)?;
        }
        Ok(parsed)
    }
}

crate::parser!(Mrc, Description);

/// The description of the file (spec/zarrify/mrc.md §8.5
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#85-the-description>): its byte
/// order, every field of its header as the root's source metadata gives them, the data's range
/// (in what a gzipped file's stream inflates to), a gzipped file's stream, and the ids of its IR
/// elements. It holds none of the output's decisions: no data type, kind, axes or voxel size.
fn describe(h: &Header, (offset, bytes): (u64, u64), elements: Elements, gzip: Option<Gzip>) -> Description {
    Description {
        byte_order: if h.little { "little" } else { "big" },
        header: crate::project::header_json(h),
        data: Data { offset, bytes },
        elements,
        gzip,
    }
}

/// The MRC profile's file run (spec/zarrify/mrc.md).
pub struct Profile;

impl crate::run::FileProfile for Profile {
    type Description = Description;
    type Plan = crate::project::mrc::Plan;
    fn plan(&self, ir: &Ir, description: &Description, chunking: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        crate::project::mrc::plan(ir, description, chunking)
    }
    /// `MAP` at byte 208 (`detect`).
    fn detect(&self, head: &[u8]) -> bool {
        detect(head)
    }
    /// An MRC file gzipped whole (§8.4
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/mrc.md#84-gzipped-files>).
    fn detect_gzipped(&self, inflated: &[u8]) -> bool {
        detect(inflated)
    }
    fn parser(&self, size: u64) -> crate::run::AnyParser {
        crate::run::AnyParser::of::<Mrc>(size)
    }
    fn project(&self, ir: &Ir, description: &Description, url: &str, copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        crate::run::FileProfile::project_layouts(self, ir, description, url, copied, None, chunking)
    }
    /// The dataset layout (`mrc-dataset`) is written unless `layouts` leaves it out.
    fn project_layouts(&self, ir: &Ir, description: &Description, url: &str, copied: &crate::project::Copied,
                       layouts: Option<&[String]>, chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        let plan = crate::run::FileProfile::plan(self, ir, description, chunking)?;
        crate::project::mrc::project(ir, description, plan, url, copied, layouts)
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &crate::out::Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        Ok(crate::project::mrc::reads(&crate::run::FileProfile::plan(self, ir, description, chunking)?))
    }
}
