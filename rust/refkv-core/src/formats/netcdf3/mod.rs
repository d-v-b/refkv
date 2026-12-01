//! The sans-IO netCDF3 parser (formats/netcdf3/spec.md
//! <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md>): the classic (CDF-1),
//! 64-bit offset (CDF-2) and 64-bit data (CDF-5) formats: their dimensions, attributes and
//! variables, as the header gives them.
//!
//! The header is read from byte 0 in rounds (§7.2
//! <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#72-reading>): the first
//! 64 KiB, then a prefix at least twice as long while the header runs past what was read. Each
//! pass parses the header from its start, so a rejection never depends on the reads. The data is
//! never read.
//!
//! `finish` emits the IR: the header, the data of each fixed-size variable, and the records, and
//! describes each variable as the file stores it (spec/stored-array.md §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>; `stored.rs`);
//! beside it, the description of the file (formats/netcdf3/spec.md §7.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#77-the-description>), from
//! which the projection makes the hierarchy.

use crate::error::Error;

use crate::infra::fed::{Fed, Overlap};
use crate::formats::hdf5::types::{float_json, int_of};
use crate::ir::{Ir, NO_INDEX};
use crate::run::step::Step;
use crate::out::int_json;
use crate::rules::{self, Rules};
use crate::run::sans::Asked;
use crate::formats::hdf5::file::hex;
use crate::infra::text::{text_json, utf8_or_latin1};
use serde_json::Value as J;

pub mod description;
mod stored;

use description::{Attribute, Description, Dimension, Elements, Text, Variable};

const PROFILE: &str = "netcdf3";

// The header's tags (formats/netcdf3/spec.md §7.2
// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#72-reading>)
const NC_DIMENSION: u32 = 10;
const NC_VARIABLE: u32 = 11;
const NC_ATTRIBUTE: u32 = 12;
const NC_CHAR: u32 = 2;

/// Whether a file's first bytes are a netCDF3 file's: `CDF` and the version byte 1, 2 or 5.
pub fn detect(head: &[u8]) -> bool {
    head.len() >= 4 && &head[..3] == b"CDF" && matches!(head[3], 1 | 2 | 5)
}

/// A type of the format (formats/netcdf3/spec.md §3.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#31-data-types>), in the
/// format's terms: its name, its bytes, and how its values read.
#[derive(Clone, Copy, Debug)]
pub struct Ty {
    pub name: &'static str,
    pub bytes: u64,
    pub signed: bool,
    pub float: bool,
    /// of CDF-5 alone
    pub cdf5: bool,
}

const TYPES: [Ty; 11] = {
    const fn t(name: &'static str, bytes: u64, signed: bool, float: bool, cdf5: bool) -> Ty {
        Ty { name, bytes, signed, float, cdf5 }
    }
    [
        t("NC_BYTE", 1, true, false, false),
        t("NC_CHAR", 1, false, false, false),
        t("NC_SHORT", 2, true, false, false),
        t("NC_INT", 4, true, false, false),
        t("NC_FLOAT", 4, true, true, false),
        t("NC_DOUBLE", 8, true, true, false),
        t("NC_UBYTE", 1, false, false, true),
        t("NC_USHORT", 2, false, false, true),
        t("NC_UINT", 4, false, false, true),
        t("NC_INT64", 8, true, false, true),
        t("NC_UINT64", 8, false, false, true),
    ]
};

/// The type of `nc_type` `code`.
fn ty(code: u32) -> Option<Ty> {
    code.checked_sub(1).and_then(|i| TYPES.get(i as usize)).copied()
}

/// The type named `name` (`NC_BYTE` and so on).
pub fn named(name: &str) -> Option<Ty> {
    TYPES.iter().find(|t| t.name == name).copied()
}

impl Ty {
    /// One value of the type in `b` (its bytes, big-endian), as an attribute's value is written
    /// (formats/netcdf3/spec.md §5
    /// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#5-attributes>): an
    /// integer exact, a float as a float value.
    pub fn value(&self, b: &[u8]) -> J {
        if self.float {
            float_json(b, true)
        } else {
            int_json(int_of(b, true, self.signed))
        }
    }
}

/// A failed pass: the bytes from 0 to the offset are needed, or the file breaks a rule.
#[derive(Debug)]
enum Fail {
    Need(u64),
    Bad(crate::error::Error),
}

type R<T> = Result<T, Fail>;

fn bad<T>(m: impl Into<String>) -> R<T> {
    Err(Fail::Bad(crate::error::Error::Rejected(m.into())))
}

/// A big-endian reader of the header, over the file's first bytes `b`: a read past the file, or
/// past the header's budget, rejects; one past `b` needs more of the file.
struct Rd<'a> {
    b: &'a [u8],
    p: u64,
    size: u64,
    budget: u64,
    /// CDF-5: counts and lengths of 8 bytes
    wide: bool,
    /// CDF-2 and CDF-5: `begin` of 8 bytes
    long_offsets: bool,
}

impl<'a> Rd<'a> {
    fn bytes(&mut self, n: u64) -> R<&'a [u8]> {
        let end = self.p.checked_add(n).filter(|&e| e <= self.size).ok_or_else(|| Fail::Bad(Error::rejected("the header runs past the end of the file")))?;
        if end > self.budget {
            return Err(Fail::Bad(Error::budget(format!("the header is more than {} bytes", self.budget))));
        }
        if end > self.b.len() as u64 {
            return Err(Fail::Need(end));
        }
        let s = &self.b[self.p as usize..end as usize];
        self.p = end;
        Ok(s)
    }
    fn u32(&mut self) -> R<u32> {
        let b = self.bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> R<u64> {
        let b = self.bytes(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_be_bytes(a))
    }
    /// `NON_NEG`: `nelems`, `dim_length`, `dimid`, `vsize` and `numrecs`.
    fn size(&mut self) -> R<u64> {
        if self.wide { self.u64() } else { self.u32().map(u64::from) }
    }
    /// `OFFSET`: a variable's `begin`.
    fn offset(&mut self) -> R<u64> {
        if self.long_offsets { self.u64() } else { self.u32().map(u64::from) }
    }
    /// The padding after `n` bytes of a name or of values.
    fn pad(&mut self, n: u64) -> R<()> {
        self.bytes((4 - n % 4) % 4).map(|_| ())
    }
    /// A name: its bytes to the first NUL, as netCDF-C reads it (formats/netcdf3/spec.md §7.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#72-reading>).
    fn name(&mut self) -> R<Vec<u8>> {
        let n = self.size()?;
        let b = self.bytes(n)?;
        let name = b.split(|&c| c == 0).next().unwrap_or(&[]).to_vec();
        self.pad(n)?;
        Ok(name)
    }
    /// A list's tag and count: `Some(count)` of the list `tag`, `None` for an absent one.
    fn list(&mut self, tag: u32, what: &str) -> R<Option<u64>> {
        let (t, n) = (self.u32()?, self.size()?);
        match (t, n) {
            (t, n) if t == tag => Ok(Some(n)),
            (0, 0) => Ok(None),
            (t, n) => bad(format!("the {what} has the tag {t} and {n} elements")),
        }
    }
}

/// An attribute: its name, its type, its count and its values.
#[derive(Clone, Debug)]
struct Attr {
    name: Vec<u8>,
    code: u32,
    count: u64,
    raw: Vec<u8>,
}

#[derive(Debug)]
struct Dim {
    name: Vec<u8>,
    len: u64,
}

#[derive(Debug)]
struct Var {
    name: Vec<u8>,
    dims: Vec<usize>,
    attrs: Vec<Attr>,
    code: u32,
    /// the offset of its `nc_type` in the header
    type_at: u64,
    vsize: u64,
    begin: u64,
}

/// The header as parsed.
#[derive(Debug)]
struct Header {
    version: u8,
    /// None: the all-ones value a streaming writer leaves
    numrecs: Option<u64>,
    dims: Vec<Dim>,
    attrs: Vec<Attr>,
    vars: Vec<Var>,
    end: u64,
}

/// The attribute list of `what`, at the reader.
fn att_list(r: &mut Rd, version: u8, what: &str) -> R<Vec<Attr>> {
    let mut out = Vec::new();
    let Some(n) = r.list(NC_ATTRIBUTE, what)? else { return Ok(out) };
    for _ in 0..n {
        let name = r.name()?;
        let code = r.u32()?;
        let shown = utf8_or_latin1(&name);
        let t = ty(code).ok_or_else(|| Fail::Bad(Error::rejected(format!("the attribute {shown} has the unknown type {code}"))))?;
        if t.cdf5 && version != 5 {
            return bad(format!("the attribute {shown} has the type {code}, of CDF-5 only"));
        }
        let count = r.size()?;
        let nbytes = count.checked_mul(t.bytes).ok_or_else(|| Fail::Bad(Error::rejected("the header runs past the end of the file")))?;
        let raw = r.bytes(nbytes)?.to_vec();
        r.pad(nbytes)?;
        out.push(Attr { name, code, count, raw });
    }
    Ok(out)
}

/// The header of a file of `size` bytes, from its first bytes `b` (formats/netcdf3/spec.md §7.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#72-reading>), and the
/// header's checks of §7.4 <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#74-checks>.
fn header(b: &[u8], size: u64, budget: u64) -> R<Header> {
    if size < 4 {
        return bad("not a netCDF3 file");
    }
    let head = b.get(..4).ok_or(Fail::Need(4))?;
    if !detect(head) {
        return bad("not a netCDF3 file");
    }
    let version = head[3];
    let mut r = Rd { b, p: 4, size, budget, wide: version == 5, long_offsets: version != 1 };
    let numrecs = r.size()?;
    let streaming = if r.wide { u64::MAX } else { u32::MAX as u64 };
    let numrecs = (numrecs != streaming).then_some(numrecs);
    let mut dims = Vec::new();
    if let Some(n) = r.list(NC_DIMENSION, "dimension list")? {
        for _ in 0..n {
            let name = r.name()?;
            dims.push(Dim { name, len: r.size()? });
        }
    }
    let attrs = att_list(&mut r, version, "global attribute list")?;
    let mut vars = Vec::new();
    if let Some(n) = r.list(NC_VARIABLE, "variable list")? {
        for k in 0..n {
            let name = r.name()?;
            let rank = r.size()?;
            let mut ids = Vec::new();
            for a in 0..rank {
                let d = r.size()?;
                let Some(dim) = usize::try_from(d).ok().and_then(|i| dims.get(i)) else {
                    return bad(format!("variable {k} names the dimension {d}, of {}", dims.len()));
                };
                if a > 0 && dim.len == 0 {
                    return bad(format!("variable {k} has the unlimited dimension at axis {a}"));
                }
                ids.push(d as usize);
            }
            let attrs = att_list(&mut r, version, &format!("attribute list of variable {k}"))?;
            let type_at = r.p;
            let code = r.u32()?;
            let t = ty(code).ok_or_else(|| Fail::Bad(Error::rejected(format!("variable {k} has the unknown type {code}"))))?;
            if t.cdf5 && version != 5 {
                return bad(format!("variable {k} has the type {code}, of CDF-5 only"));
            }
            let vsize = r.size()?;
            let begin = r.offset()?;
            vars.push(Var { name, dims: ids, attrs, code, type_at, vsize, begin });
        }
    }
    Ok(Header { version, numrecs, dims, attrs, vars, end: r.p })
}

/// A variable's layout, as the profile computes it (formats/netcdf3/spec.md §7.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#72-reading>).
#[derive(Clone, Debug)]
struct Layout {
    record: bool,
    /// a fixed-size variable's bytes, or a record variable's slice
    bytes: u64,
    /// the lengths of its dimensions, a record variable's first the record count
    shape: Vec<u64>,
}

/// What the file holds where, by the checks of the data (formats/netcdf3/spec.md §7.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#74-checks>).
#[derive(Debug)]
struct Placed {
    layouts: Vec<Layout>,
    records: u64,
    recsize: u64,
    begin_rec: u64,
    /// the records element's extent, when the file has a record variable and a record
    span: Option<(u64, u64)>,
}

fn place(h: &Header, size: u64) -> R<Placed> {
    let big = |k: usize| Fail::Bad(Error::rejected(format!("variable {k} holds more than 2^64 bytes")));
    let mut layouts = Vec::with_capacity(h.vars.len());
    for (k, v) in h.vars.iter().enumerate() {
        let t = ty(v.code).ok_or_else(|| Fail::Bad(Error::internal("a variable of no type")))?;
        let lens: Vec<u64> = v.dims.iter().map(|&d| h.dims.get(d).map_or(0, |d| d.len)).collect();
        let record = lens.first() == Some(&0);
        let bytes = lens.iter().skip(record as usize).try_fold(t.bytes, |a, &n| a.checked_mul(n)).ok_or_else(|| big(k))?;
        bytes.checked_next_multiple_of(4).ok_or_else(|| big(k))?;
        layouts.push(Layout { record, bytes, shape: lens });
    }
    let recvars: Vec<usize> = (0..h.vars.len()).filter(|&k| layouts[k].record).collect();
    // the record size: the padded slices' sum, or one record variable's slice unpadded
    let recsize = match recvars.as_slice() {
        [k] => layouts[*k].bytes,
        ks => ks.iter().try_fold(0u64, |a, &k| a.checked_add(layouts[k].bytes.next_multiple_of(4))).ok_or_else(|| big(*ks.last().unwrap_or(&0)))?,
    };
    let begin_rec = recvars.iter().map(|&k| h.vars[k].begin).min().unwrap_or(0);
    let records = match h.numrecs {
        Some(n) => n,
        None if recsize == 0 => 0,
        None => size.saturating_sub(begin_rec) / recsize,
    };
    for (k, v) in h.vars.iter().enumerate() {
        let l = &layouts[k];
        if !l.record && v.begin.checked_add(l.bytes).is_none_or(|e| e > size) {
            return bad(format!("variable {k} ({} bytes at byte {}) runs past the end of the file", l.bytes, v.begin));
        }
        if !l.record && v.begin < h.end {
            return bad(format!("variable {k} begins at byte {}, inside the header of {} bytes", v.begin, h.end));
        }
    }
    for &k in &recvars {
        if h.vars[k].begin < h.end {
            return bad(format!("variable {k} begins at byte {}, inside the header of {} bytes", h.vars[k].begin, h.end));
        }
    }
    // each record's slices, by their offsets in it
    let mut slices: Vec<(u64, u64, usize)> = recvars.iter().map(|&k| (h.vars[k].begin - begin_rec, layouts[k].bytes, k)).collect();
    slices.sort_unstable();
    for (i, &(off, n, k)) in slices.iter().enumerate() {
        let next = slices.get(i + 1).map_or(recsize, |s| s.0);
        if off.checked_add(n).is_none_or(|e| e > next) {
            return bad(format!("the slices of record variable {k} overlap the next"));
        }
    }
    let mut span = None;
    if records > 0 && !recvars.is_empty() {
        let last = records - 1;
        let mut end = 0u64;
        for &k in &recvars {
            let e = last.checked_mul(recsize).and_then(|o| o.checked_add(h.vars[k].begin)).and_then(|o| o.checked_add(layouts[k].bytes));
            match e {
                Some(e) if e <= size => end = end.max(e),
                _ => return bad(format!("record {last} of variable {k} runs past the end of the file")),
            }
        }
        span = Some((begin_rec, end - begin_rec));
    }
    // no two fixed-size variables, nor one and the records, share a byte
    let mut runs: Vec<(u64, u64, Option<usize>)> =
        h.vars.iter().enumerate().filter(|(k, _)| !layouts[*k].record).map(|(k, v)| (v.begin, v.begin + layouts[k].bytes, Some(k))).collect();
    if let Some((o, n)) = span {
        runs.push((o, o + n, None));
    }
    runs.sort_unstable_by_key(|r| (r.0, r.2.map_or(0, |k| k + 1)));
    let mut far: Option<(u64, u64, Option<usize>)> = None;
    for run in runs {
        if let Some(f) = far.filter(|f| run.0 < f.1 && run.1 > run.0) {
            return match (f.2, run.2) {
                (Some(a), Some(b)) => bad(format!("variables {} and {} overlap", a.min(b), a.max(b))),
                (Some(k), None) | (None, Some(k)) => bad(format!("variable {k} and the records overlap")),
                (None, None) => Err(Fail::Bad(Error::internal("the records overlap themselves"))),
            };
        }
        if far.is_none_or(|f| run.1 > f.1) {
            far = Some(run);
        }
    }
    for l in layouts.iter_mut().filter(|l| l.record) {
        l.shape[0] = records;
    }
    Ok(Placed { layouts, records, recsize, begin_rec, span })
}

/// An attribute's values as JSON (formats/netcdf3/spec.md §5
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#5-attributes>).
fn attribute_json(a: &Attr) -> J {
    let Some(t) = ty(a.code) else { return J::Null };
    if a.code == NC_CHAR {
        let end = a.raw.iter().rposition(|&c| c != 0).map_or(0, |i| i + 1);
        return text_json(&a.raw[..end]);
    }
    let values: Vec<J> = a.raw.chunks_exact(t.bytes as usize).map(|b| t.value(b)).collect();
    if values.len() == 1 { values.into_iter().next().unwrap_or(J::Null) } else { J::Array(values) }
}

/// An attribute list as the description gives it (formats/netcdf3/spec.md §7.7
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#77-the-description>): each
/// attribute's name, type, count and value, and the bytes of one of one value.
fn attributes_json(attrs: &[Attr]) -> Vec<Attribute> {
    attrs.iter().map(|a| Attribute {
        name: Text::of(&a.name), ty: ty(a.code).map_or("", |t| t.name), count: a.count, value: attribute_json(a),
        data: (a.count == 1).then(|| hex(&a.raw)),
    }).collect()
}

/// What a finished parse holds: the header, and where its variables are.
struct Found {
    header: Header,
    placed: Placed,
}

pub struct Netcdf3 {
    size: u64,
    fed: Fed,
    rules: &'static Rules,
    asked: Asked,
    /// the bytes from 0 asked for so far
    read: u64,
    found: Option<Found>,
}

impl Netcdf3 {
    pub fn new(size: u64) -> Self {
        Netcdf3 { size, fed: Fed::new(Overlap::MergeNew), rules: rules::of(PROFILE), asked: Asked::default(), read: 0, found: None }
    }

    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        self.fed.feed(offset, data);
    }

    pub fn step(&mut self) -> crate::error::Res<Step> {
        if self.found.is_some() {
            return Ok(Step::Done);
        }
        // a file of fewer than 4 bytes holds no magic number (formats/netcdf3/spec.md §7.4
        // <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#74-checks>)
        if self.size < 4 {
            return Err(Error::rejected("not a netCDF3 file"));
        }
        let budget = self.rules.limit("header_bytes") as u64;
        if self.read == 0 {
            self.read = self.size.min(self.rules.limit("first_read") as u64);
            return Ok(self.asked.ask(vec![(0, self.read)]));
        }
        let b = self.fed.get(0, self.read).ok_or_else(|| Error::internal("the header's bytes were not fed"))?.to_vec();
        match header(&b, self.size, budget).and_then(|h| place(&h, self.size).map(|p| (h, p))) {
            Ok((header, placed)) => {
                self.found = Some(Found { header, placed });
                Ok(Step::Done)
            }
            Err(Fail::Bad(m)) => Err(m),
            Err(Fail::Need(end)) => {
                let next = end.max(self.read.saturating_mul(2)).min(self.size).min(budget);
                if next <= self.read {
                    return Err(Error::internal("the header needs no more bytes than were read"));
                }
                let from = self.read;
                self.read = next;
                Ok(self.asked.ask(vec![(from, next - from)]))
            }
        }
    }

    /// The finished IR (formats/netcdf3/source-model.md
    /// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/source-model.md>), with
    /// each variable described (`stored.rs`), and the description of the file (§7.7
    /// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#77-the-description>): its
    /// dimensions, attributes and variables as the header gives them, with none of the output's
    /// decisions (a node's name, a data type, a fill value, a chunk), which the projection makes.
    pub fn finish(self) -> crate::error::Res<crate::parsed::Parsed<Description>> {
        let Some(Found { header: h, placed: p }) = self.found else { return Err(Error::internal("the parse is not done")) };
        let mut ir = Ir::new(self.size);
        let raw = self.fed.get(0, h.end).ok_or_else(|| Error::internal("the header was not read"))?;
        let header = ir.value(0, "header", NO_INDEX, &format!("bytes[{}]", h.end), 0, (0, h.end), Some(raw))?;
        let recipe = r#"{"recipe":[["src",0,null]]}"#;
        let mut elements = vec![None; h.vars.len()];
        for (k, v) in h.vars.iter().enumerate() {
            let l = &p.layouts[k];
            if !l.record && l.bytes > 0 {
                elements[k] = Some(ir.data(0, "variables/", k as u64, 0, (v.begin, l.bytes), recipe)?);
            }
        }
        let records = match p.span {
            Some(span) => Some(ir.data(0, "records", NO_INDEX, 0, span, recipe)?),
            None => None,
        };
        let mut parsed = crate::run::sans::finish(true, ir, description(&h, &p, header), self.asked.stats())?;
        let vars: Vec<stored::Var> = h.vars.iter().enumerate().map(|(k, v)| {
            let l = &p.layouts[k];
            stored::Var {
                type_at: v.type_at,
                bits: ty(v.code).map_or(8, |t| t.bytes * 8),
                shape: l.shape.clone(),
                unit: if l.record {
                    records.map(|e| stored::Unit::Records { element: e, offset: v.begin - p.begin_rec, stride: p.recsize, slice: l.bytes })
                } else {
                    elements[k].map(stored::Unit::Whole)
                },
            }
        }).collect();
        let (arrays, chains, map) = stored::described(header, &vars)?;
        parsed.ir.describe(arrays, chains, map)?;
        Ok(parsed)
    }
}

/// The description of a file whose header `h` the IR's element `header` holds, its variables
/// placed as `p` (formats/netcdf3/spec.md §7.7
/// <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#77-the-description>).
fn description(h: &Header, p: &Placed, header: u32) -> Description {
    let dimensions = h.dims.iter().map(|d| Dimension { name: Text::of(&d.name), length: d.len }).collect();
    let variables = h.vars.iter().zip(&p.layouts).map(|(v, l)| Variable {
        name: Text::of(&v.name), dimensions: v.dims.clone(), ty: ty(v.code).map_or("", |t| t.name), record: l.record,
        shape: l.shape.clone(), begin: v.begin, vsize: v.vsize, attributes: attributes_json(&v.attrs),
    }).collect();
    Description {
        version: h.version, numrecs: h.numrecs, records: p.records, recsize: p.recsize, header: h.end,
        dimensions, attributes: attributes_json(&h.attrs), variables,
        elements: Elements { header },
    }
}

crate::parser!(Netcdf3, Description);

/// The netCDF3 profile's file run (formats/netcdf3/spec.md).
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = Description;
    /// `CDF` and the version byte 1, 2 or 5 at byte 0.
    fn detect(&self, head: &[u8]) -> bool {
        detect(head)
    }
    fn parser(&self, size: u64) -> crate::run::AnyParser {
        crate::run::AnyParser::of::<Netcdf3>(size)
    }
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::netcdf3::Plan;
    fn plan(&self, _: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        crate::project::netcdf3::plan(description)
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        crate::project::netcdf3::project(ir, &plan, url, copied, chunking)
    }
    /// The summary holds the parser's `rounds`.
    fn summary_counts(&self) -> &'static [crate::parsed::Count] {
        &[crate::parsed::Count::Rounds]
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &crate::out::Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        crate::project::netcdf3::reads(&plan, chunking)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of fewer than 4 bytes, empty included, is not a netCDF3 file.
    #[test]
    fn short_files_are_not_netcdf3() {
        for b in [&b""[..], b"C", b"CDF"] {
            assert_eq!(crate::parse_bytes::<Netcdf3>(b).err(), Some(crate::error::Error::rejected("not a netCDF3 file")), "{b:?}");
        }
    }
}
