//! A sans-IO parser of NumPy files into the IR (formats/npy/spec.md §8
//! <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#8-numpy-profile>, and the
//! source model of formats/npy/source-model.md <https://github.com/d-v-b/refkv/blob/main/formats/npy/source-model.md>):
//! a `.npy` file, one NPY array, or a `.npz` archive, a ZIP file of them.
//!
//! Rounds: the file's first 4096 bytes, which hold a `.npy` file's preamble and header (the
//! rest of a longer header in a second round); or, for a `.npz` archive, its end records, its
//! ZIP64 records, its central directory, each member's local header with a window after it,
//! which holds a stored `.npy` member's preamble and header, and the rest of a longer one; a
//! deflated member's window is the start of its stream, which is inflated as far as its header
//! (more of the stream in later rounds, when the header needs it). The schema
//! (`src/formats/npy/schema.json`) holds every check, in the profile's order.
//!
//! The parser describes the arrays it reaches as the source stores them (spec/stored-array.md
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md>): a `.npy` file's, and each
//! `.npz` member's whose header it read, keyed by its `header` element. A deflated member's
//! header and data lie in what its stream inflates to: they are elements of its derived element's
//! space, and its array's one unit is its `data` element there.

use crate::error::Error;

pub mod description;
pub mod header;

use crate::array::{AxisUnits, Chain, ChunkMap, Edge, Grid, Place, Row, StoredArray};
use crate::expr::V;
use crate::infra::fed::{Fed, Overlap, uint};
use crate::infra::gz::inflate_prefix;
use crate::ir::transform::Transform;
use crate::ir::*;
use crate::parse::step::Step;
use crate::rules::{self, Rules, flag, int, num, text};
use crate::parse::sans::{self, Asked};
use crate::infra::zip::{self, DEFLATE_FORM};
use description::{Description, Own, PresentedArray};
use header::{Dtype, Header};
use serde_json::{Value as J, json};
use std::collections::HashSet;

pub const MAGIC: &[u8; 6] = b"\x93NUMPY";
/// The first read, and the window read after each candidate member's local header.
const WINDOW: u64 = 4096;

/// Whether a file's first bytes are a `.npy` file's (formats/npy/spec.md §8.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#81-signature>).
fn is_npy(head: &[u8]) -> bool {
    head.len() >= 6 && &head[..6] == MAGIC
}

/// Whether they are a `.npz` archive's: a ZIP local file header whose file name, within them,
/// ends with `.npy`.
fn is_npz(head: &[u8]) -> bool {
    if head.len() < 30 || &head[..4] != zip::LOCAL {
        return false;
    }
    let n = uint(head, 26, 2, true) as usize;
    head.len() >= 30 + n && head[30..30 + n].ends_with(b".npy")
}

pub fn detect(head: &[u8]) -> bool {
    is_npy(head) || is_npz(head)
}

/// An NPY array's preamble, header and data, as far as they were read and checked: the reason
/// it is not presented, when one of its checks failed (a `.npz` member's; a `.npy` file's
/// failure rejects the input).
#[derive(Clone, Debug, Default)]
struct Array {
    /// where its preamble starts
    base: u64,
    preamble: Vec<u8>,
    version: (u8, u8),
    /// the header's offset and length, and its bytes, when it lies within the limit
    at: u64,
    n: u64,
    raw: Option<Vec<u8>>,
    header: Option<Header>,
    dtype: Option<Dtype>,
    /// the data's offset and length, when presented
    data: Option<(u64, u64)>,
    reason: Option<&'static str>,
}

/// One step of reading an NPY array from the bytes fed.
enum Read {
    /// the bytes it needs next
    Need(u64, u64),
    Done(Array),
}

/// Reads the NPY array a deflated member `e` holds from the start of its stream, inflating its
/// compressed bytes fed from `e.ds` (formats/npy/spec.md §8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#83-the-archive>): the array,
/// its offsets those of the inflated stream, whose data must end it; or the compressed bytes it
/// needs next. A stream that ends or breaks before its header does, or whose header ends past
/// `max_inflated_header`, is the reason `header`.
fn read_deflated(rules: &Rules, fed: &Fed, e: &zip::Entry) -> crate::error::Res<Read> {
    let have = fed.reach(e.ds).min(e.ds + e.cs) - e.ds;
    let compressed = fed.get(e.ds, have).unwrap_or(&[]);
    let mut want = 12;
    loop {
        let (bytes, more) = inflate_prefix(compressed, want.min(e.us));
        let got = bytes.len() as u64;
        let mut inflated = Fed::new(Overlap::MergeKeep);
        inflated.feed(0, bytes);
        match read(rules, &inflated, 0, e.us, false)? {
            Read::Need(o, len) if rules.check("inflated_header", rules::env([("end", num((o + len) as f64))])).is_err() => {
                return Ok(Read::Done(Array { reason: Some("header"), ..Array::default() }));
            }
            Read::Need(o, len) if got >= want.min(e.us) && o + len > want => want = o + len,
            Read::Need(..) if more && have < e.cs => return Ok(Read::Need(e.ds + have, (e.cs - have).min(have.max(WINDOW)))),
            Read::Need(..) => return Ok(Read::Done(Array { reason: Some("header"), ..Array::default() })),
            Read::Done(mut a) => {
                if let (None, Some((offset, total))) = (a.reason, a.data) {
                    let r = rules.check("inflated_size", rules::env([("offset", num(offset as f64)), ("total", num(total as f64)), ("size", num(e.us as f64))]));
                    if r.is_err() {
                        a.reason = Some("size");
                        a.data = None;
                    }
                }
                return Ok(Read::Done(a));
            }
        }
    }
}

/// Reads the NPY array at `base` of a file or member ending at `limit` from `fed`, checking
/// each role: a failed check is the array's reason (`strict`: the input's rejection).
fn read(rules: &Rules, fed: &Fed, base: u64, limit: u64, strict: bool) -> crate::error::Res<Read> {
    let mut a = Array { base, ..Array::default() };
    let size = limit - base;
    let first = size.min(12);
    let Some(pre) = fed.get(base, first) else { return Ok(Read::Need(base, first)) };
    let fail = |a: &mut Array, why: &'static str, r: crate::error::Res<()>| -> crate::error::Res<bool> {
        match r {
            Ok(()) => Ok(false),
            Err(e) if strict => Err(e),
            Err(_) => {
                a.reason = Some(why);
                Ok(true)
            }
        }
    };
    let magic = pre.len() >= 6 && &pre[..6] == MAGIC;
    let (major, minor) = (pre.get(6).copied().unwrap_or(0), pre.get(7).copied().unwrap_or(0));
    let r = rules.check("preamble", rules::env([("size", num(size as f64)), ("magic", flag(magic)), ("major", num(major)), ("minor", num(minor))]));
    if fail(&mut a, "header", r)? {
        return Ok(Read::Done(a));
    }
    let p: u64 = if major == 1 { 10 } else { 12 };
    a.preamble = pre[..p as usize].to_vec();
    a.version = (major, minor);
    a.n = uint(pre, 8, if major == 1 { 2 } else { 4 }, true);
    a.at = base + p;
    let r = rules.check("header", rules::env([("start", num(a.at as f64)), ("length", num(a.n as f64)), ("end", num(limit as f64))]));
    if fail(&mut a, "header", r)? {
        return Ok(Read::Done(a));
    }
    let Some(raw) = fed.get(a.at, a.n) else { return Ok(Read::Need(a.at, a.n)) };
    a.raw = Some(raw.to_vec());
    // versions 1 and 2 are ISO 8859-1, every byte a character; version 3 is UTF-8
    let decoded: Option<String> = if major == 3 { std::str::from_utf8(raw).ok().map(str::to_string) } else { Some(raw.iter().map(|&b| b as char).collect()) };
    let r = rules.check("text", rules::env([("utf8", flag(decoded.is_some()))]));
    if fail(&mut a, "header", r)? {
        return Ok(Read::Done(a));
    }
    let parsed = header::parse(&decoded.unwrap_or_default(), rules.limit("max_rank") as usize);
    let problem = parsed.as_ref().err().map_or(V::Absent, |e| text(&e.to_string()));
    let r = rules.check("literal", rules::env([("problem", problem)]));
    if fail(&mut a, "header", r)? {
        return Ok(Read::Done(a));
    }
    let h = parsed.unwrap();
    let t = header::dtype(rules, &h.descr);
    a.header = Some(h.clone());
    let problem = t.as_ref().err().map_or(V::Absent, |e| text(&e.to_string()));
    let r = rules.check("data_type", rules::env([("shown", text(&h.descr.repr())), ("problem", problem)]));
    if fail(&mut a, "datatype", r)? {
        return Ok(Read::Done(a));
    }
    let t = t.unwrap();
    let total = h.shape.iter().fold(Some(t.item as u128), |acc, &s| acc.and_then(|x| x.checked_mul(s as u128)));
    let offset = a.at + a.n;
    let r = rules.check("data_size", rules::env([
        ("total", total.and_then(|b| i128::try_from(b).ok()).map_or(num(f64::INFINITY), int)),
        ("total_shown", text(&total.map_or("more than 2^128".to_string(), |b| b.to_string()))),
        ("offset", num(offset as f64)),
        ("end", num(limit as f64)),
    ]));
    if fail(&mut a, "size", r)? {
        return Ok(Read::Done(a));
    }
    a.data = Some((offset, total.unwrap() as u64));
    a.dtype = Some(t);
    Ok(Read::Done(a))
}

impl Array {
    /// Its NPY header as source metadata (formats/npy/spec.md §5.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#51-the-root>), once its
    /// header is read.
    fn header_json(&self) -> Option<J> {
        let h = self.header.as_ref()?;
        Some(json!({
            "version": [self.version.0, self.version.1],
            "descr": h.descr.json(),
            "fortran_order": h.fortran_order,
            "shape": h.shape,
            "offset": self.at + self.n,
        }))
    }

    /// Its elements under `parent`, in `space` (0: the file; a deflated member's derived
    /// element: what its stream inflates to): the preamble, the header and the data (presented,
    /// and not empty); the header's and the data's ids, and, when its header was read, what the
    /// description of its array is built from.
    fn emit(&self, ir: &mut Ir, parent: u32, space: u32) -> crate::error::Res<(Option<u32>, Option<Reached>)> {
        let p = self.preamble.len() as u64;
        let ty = if p == 10 { "{magic:bytes[6],major:u1,minor:u1,header_length:<u2}" } else { "{magic:bytes[6],major:u1,minor:u1,header_length:<u4}" };
        ir.value(parent, "preamble", NO_INDEX, ty, space, (self.base, p), Some(&self.preamble))?;
        let mut header = None;
        if self.n > 0 {
            header = Some(ir.value(parent, "header", NO_INDEX, &format!("ascii[{}]", self.n), space, (self.at, self.n), self.raw.as_deref())?);
        }
        let reached = match (header, &self.header) {
            (Some(element), Some(h)) => Some(Reached {
                header: element,
                data: None,
                shape: h.shape.clone(),
                fortran_order: h.fortran_order,
                item: header::item_size(&h.descr),
                presented: self.reason.is_none() && self.data.is_some() && self.dtype.is_some(),
            }),
            _ => None,
        };
        let (Some((o, b)), Some(_), Some(_)) = (self.data, &self.dtype, &self.header) else { return Ok((None, reached)) };
        if b == 0 {
            return Ok((None, reached));
        }
        // its recipe alone: its type, order and shape are its header's, and an output's data type
        // and codec are its projection's (design/IR.md §2
        // <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>)
        let data = ir.data(parent, "data", NO_INDEX, space, (o, b), &Form::bytes())?;
        Ok((Some(data), reached.map(|r| Reached { data: Some(data), ..r })))
    }

    /// Its header's text: versions 1 and 2 are ISO 8859-1, every byte a character; version 3
    /// is UTF-8.
    fn text(&self) -> Option<String> {
        let raw = self.raw.as_deref()?;
        if self.version.0 == 3 {
            std::str::from_utf8(raw).ok().map(str::to_string)
        } else {
            Some(raw.iter().map(|&b| b as char).collect())
        }
    }

    /// What the description says of it as an array the profile presents at `path`
    /// (formats/npy/spec.md §4.3
    /// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#43-the-arrays>): its header's
    /// text, which declares its type, order and shape, and `stored`, the key of its stored
    /// array's description (its `header` element), which gives its shape and its data. A deflated
    /// member's `header` and data are elements of what its stream inflates to; its `deflate` is
    /// what its central directory entry says of that: its CRC-32 and its size.
    fn entry(&self, path: &str, stored: Option<u32>, deflated: Option<&zip::Entry>) -> PresentedArray {
        let deflate = deflated.map(|e| description::Deflate { crc: e.crc, size: e.us });
        PresentedArray { path: path.to_string(), header: self.text(), stored, deflate }
    }

    /// The form of a deflated member's derived element, once its header was read (conventions
    /// design/IR.md §2 <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>):
    /// its `prefix`, where its header ends in what its stream inflates to, which holds the values
    /// the view shows; and, when its array is presented, so that its elements claim every byte,
    /// the `size` of what the stream inflates to.
    fn deflated_form(&self, e: &zip::Entry) -> Form {
        let whole = self.reason.is_none() && self.data.is_some() && self.dtype.is_some();
        Form::Derived { transform: Transform::Deflate, skip: None, prefix: Some((self.at + self.n) as u64), size: whole.then_some(e.us) }
    }
}

/// What a stored array's description is built from, at finish (spec/stored-array.md §2
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#2-the-description>): its
/// `header` element, which declares it, its `data` element (presented, and not empty), its
/// header's shape and order, the size of an element of its `descr`, whether or not it is
/// presented (None for one that has none, an object array's), and whether its data is presented.
#[derive(Clone, Debug)]
struct Reached {
    header: u32,
    data: Option<u32>,
    shape: Vec<u64>,
    fortran_order: bool,
    item: Option<u64>,
    presented: bool,
}

/// The descriptions of the arrays reached, in order, with the chain table and the chunk map: a
/// presented array is one unit, its data element (a deflated member's, in the space its stream
/// inflates to, which is the IR's transform and no codec), stored as is (chain 0, empty), its storage order
/// a Fortran-order array's axes reversed; NumPy defines no fill value. An array whose data is not
/// presented has no grid, nor, by the general fallback, has one whose element's bits pass 2^64
/// (an array of no elements may be of such a type).
fn described(reached: &[Reached]) -> crate::error::Res<(Vec<StoredArray>, Vec<Chain>, ChunkMap)> {
    let mut arrays = Vec::with_capacity(reached.len());
    let mut map = ChunkMap::default();
    for (k, a) in reached.iter().enumerate() {
        let r = a.shape.len();
        let reversed = a.fortran_order && r >= 2;
        let shape: Vec<u64> = if reversed { a.shape.iter().rev().copied().collect() } else { a.shape.clone() };
        let item_bits = a.item.and_then(|i| i.checked_mul(8));
        let presented = a.presented && item_bits.is_some();
        // one unit of the whole array: an axis of length 0 has none, and declares no length
        let grid = presented.then(|| Grid {
            axes: shape.iter().map(|&n| if n == 0 { AxisUnits::List(Vec::new()) } else { AxisUnits::Each(n) }).collect(),
            edge: Edge::Short,
            sparse: None,
        });
        if let (true, Some(d)) = (presented, a.data) {
            map.push(Row { array: k as u32, coords: vec![0; r], element: Some(d), ..Row::default() })?;
        }
        arrays.push(StoredArray {
            element: a.header,
            index: None,
            declarations: vec![Place::Element { element: a.header, member: None, range: None }],
            axes: reversed.then(|| (0..r as u32).rev().collect()),
            shape: Some(shape),
            item_bits,
            pad_from: None,
            chains: if presented { vec![0] } else { Vec::new() },
            grid,
            unit_parameters: Vec::new(),
        });
    }
    let chains = if arrays.iter().any(|a| a.grid.is_some()) { vec![Vec::new()] } else { Vec::new() };
    Ok((arrays, chains, map))
}

/// A member of a `.npz` archive: its entry, its array's path when presented, else its reason
/// (formats/npy/spec.md §4.2 <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#42-an-npz-archive>).
struct Member {
    path: Option<String>,
    reason: Option<&'static str>,
    array: Option<Array>,
    /// still to be read
    pending: bool,
}

/// The path of a member named `name`, or why it has none.
fn member_path(name: &str) -> Result<String, &'static str> {
    let k = name.strip_suffix(".npy").ok_or("not_npy")?;
    if k.is_empty() || k.contains('/') || k == "." || k == ".." || k.starts_with("__") || k == "zarr.json" {
        return Err("name");
    }
    Ok(k.to_string())
}

/// The check that a `.npz` archive has a presented member, one with a path, which names each
/// other's reason (formats/npy/spec.md §8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#83-the-archive>): the parser's, of
/// the members as the source has them, and refkv's plan's, of those it presents.
pub(crate) fn check_presented(members: &[description::Member]) -> crate::error::Res<()> {
    let count = members.iter().filter(|m| m.path.is_some()).count();
    let reasons: Vec<String> = members.iter().filter_map(|m| {
        let short: String = m.name.chars().take(200).collect();
        m.reason.map(|r| format!("{short} ({r})"))
    }).collect();
    rules::of("npy").check("arrays", rules::env([("count", num(count as f64)), ("reasons", text(&reasons.join(", ")))]))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Start,
    Head,
    NpyRest,
    ZipTail,
    ZipLocator,
    ZipRecord,
    ZipCd,
    ZipLocal,
    ZipNpy,
    Done,
}

pub struct Npy {
    size: u64,
    phase: Phase,
    fed: Fed,
    ir: Ir,
    rules: &'static Rules,
    asked: Asked,
    facts: Option<Description>,
    array: Option<Array>,
    end: zip::End,
    entries: Vec<zip::Entry>,
    members: Vec<Member>,
    tail: Vec<u8>,
    cd: Vec<u8>,
    record: Option<Vec<u8>>,
    locator: Option<Vec<u8>>,
    /// the arrays reached, described at finish
    reached: Vec<Reached>,
}

impl Npy {
    pub fn new(size: u64) -> Self {
        Npy {
            size, phase: Phase::Start, fed: Fed::new(Overlap::MergeKeep), ir: Ir::new(size), rules: rules::of("npy"),
            asked: Asked::default(), facts: None, array: None, end: zip::End::default(), entries: Vec::new(),
            members: Vec::new(), tail: Vec::new(), cd: Vec::new(), record: None, locator: None, reached: Vec::new(),
        }
    }

    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        self.fed.feed(offset, data);
    }

    fn got(&self, o: u64, n: u64) -> crate::error::Res<Vec<u8>> {
        self.fed.get(o, n).map(<[u8]>::to_vec).ok_or_else(|| Error::internal("a read was not fed"))
    }

    pub fn step(&mut self) -> crate::error::Res<Step> {
        let n = self.size;
        let reads = match self.phase {
            Phase::Start => {
                self.phase = Phase::Head;
                vec![(0, n.min(WINDOW))]
            }
            Phase::Head => {
                let head = self.got(0, n.min(WINDOW))?;
                if is_npy(&head) {
                    self.phase = Phase::NpyRest;
                    return self.step();
                }
                if !is_npz(&head) {
                    return Err(Error::rejected("not a NumPy file: neither an NPY preamble nor a ZIP archive of .npy members"));
                }
                if n == 0 {
                    return Err(Error::rejected("not a zip file: no end of central directory record"));
                }
                self.phase = Phase::ZipTail;
                let t = n.min(zip::MAX_TAIL);
                vec![(n - t, t)]
            }
            Phase::NpyRest => match read(self.rules, &self.fed, 0, n, true)? {
                Read::Need(o, len) => vec![(o, len)],
                Read::Done(a) => {
                    self.array = Some(a);
                    return self.done();
                }
            },
            Phase::ZipTail => {
                let t = n.min(zip::MAX_TAIL);
                self.tail = self.got(n - t, t)?;
                self.end = zip::eocd(self.rules, &self.tail, n)?;
                match self.end.zip64 {
                    Some((loc, _)) => {
                        self.phase = Phase::ZipLocator;
                        vec![(loc, 20)]
                    }
                    None => self.ask_cd()?,
                }
            }
            Phase::ZipLocator => {
                let loc = self.end.eocd - 20;
                let b = self.got(loc, 20)?;
                let rec = zip::zip64_locator(&b, &self.end)?;
                self.locator = Some(b);
                self.end.zip64 = Some((loc, rec));
                self.phase = Phase::ZipRecord;
                vec![(rec, 56)]
            }
            Phase::ZipRecord => {
                let rec = self.end.zip64.map_or(0, |z| z.1);
                let b = self.got(rec, 56)?;
                zip::zip64_record(self.rules, &b, &mut self.end, rec)?;
                self.record = Some(b);
                self.ask_cd()?
            }
            Phase::ZipCd => {
                let (o, len) = (self.end.cd_offset, self.end.cd_size);
                self.cd = if len == 0 { Vec::new() } else { self.got(o, len)? };
                self.entries = zip::central_directory(self.rules, &self.cd, &self.end)?;
                self.members()?
            }
            Phase::ZipLocal => {
                let cd_offset = self.end.cd_offset;
                for e in self.entries.iter_mut() {
                    let head = self.fed.get(e.lho, 30).ok_or_else(|| Error::internal("no local header"))?.to_vec();
                    zip::local_header(&head, e, cd_offset)?;
                }
                let all: Vec<usize> = (0..self.entries.len()).collect();
                zip::disjoint(&self.entries, &all)?;
                self.phase = Phase::ZipNpy;
                return self.step();
            }
            Phase::ZipNpy => {
                // the local headers' names, which the view shows
                let mut need: Vec<(u64, u64)> = self.entries.iter().map(|e| (e.lho + 30, e.local_nn))
                    .filter(|&(o, len)| len > 0 && !self.fed.has(o, len)).collect();
                for (m, e) in self.members.iter_mut().zip(&self.entries) {
                    if !m.pending {
                        continue;
                    }
                    let r = if e.method == 8 { read_deflated(self.rules, &self.fed, e)? } else { read(self.rules, &self.fed, e.ds, e.ds + e.cs, false)? };
                    match r {
                        Read::Need(o, len) => need.push((o, len)),
                        Read::Done(a) => {
                            m.pending = false;
                            m.reason = a.reason;
                            if a.reason.is_some() {
                                m.path = None;
                            }
                            m.array = Some(a);
                        }
                    }
                }
                if need.is_empty() {
                    return self.done();
                }
                need
            }
            Phase::Done => return Ok(Step::Done),
        };
        Ok(self.asked.ask(reads))
    }

    fn ask_cd(&mut self) -> crate::error::Res<Vec<(u64, u64)>> {
        let end = zip::cd_end(&self.end);
        if self.end.cd_offset.checked_add(self.end.cd_size) != Some(end) {
            return Err(Error::rejected("a zip file's central directory does not end where its end records start"));
        }
        self.phase = Phase::ZipCd;
        Ok(if self.end.cd_size > 0 { vec![(self.end.cd_offset, self.end.cd_size)] } else { Vec::new() })
    }

    /// The members' checks and paths (formats/npy/spec.md §8.3
    /// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#83-the-archive>), and the
    /// reads of their local headers, with a window for a member whose header is to be read.
    fn members(&mut self) -> crate::error::Res<Vec<(u64, u64)>> {
        let cd_offset = self.end.cd_offset;
        let mut names = HashSet::new();
        let mut reads = Vec::new();
        for e in &self.entries {
            let short: String = e.name.chars().take(200).collect();
            self.rules.check("member", rules::env([("name", text(&short)), ("unique", flag(names.insert(e.name.clone()))),
                ("method", num(e.method as f64)), ("same_size", flag(e.cs == e.us))]))?;
            let (path, mut reason) = match member_path(&e.name) {
                Ok(p) => (Some(p), None),
                Err(r) => (None, Some(r)),
            };
            if reason.is_none() && e.method != 0 && e.method != 8 {
                reason = Some("method");
            }
            if e.lho.checked_add(30).is_none_or(|x| x > cd_offset) {
                return Err(Error::rejected("a zip entry's local header is beyond the entries"));
            }
            let pending = reason.is_none();
            let window = 30 + e.nn + e.ne + if pending { WINDOW } else { 0 };
            reads.push((e.lho, window.min(cd_offset - e.lho)));
            self.members.push(Member { path: if pending { path } else { None }, reason, array: None, pending });
        }
        self.phase = Phase::ZipLocal;
        Ok(reads)
    }

    /// The archive's elements (formats/npy/source-model.md
    /// <https://github.com/d-v-b/refkv/blob/main/formats/npy/source-model.md>) and the facts.
    fn done(&mut self) -> crate::error::Res<Step> {
        self.phase = Phase::Done;
        // the arrays the profile presents, each with the key of its description
        // (spec/stored-array.md §2.1
        // <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#21-keys>), its `header`
        // element
        let mut arrays = Vec::new();
        let own = if let Some(a) = self.array.take() {
            let (_, reached) = a.emit(&mut self.ir, 0, 0)?;
            arrays.push(a.entry("array", reached.as_ref().map(|r| r.header), None));
            self.reached.extend(reached);
            Own::Npy { array: a.header_json() }
        } else {
            let raw = zip::Records { tail: &self.tail, cd: &self.cd, record: self.record.as_deref(), locator: self.locator.as_deref() };
            zip::emit_records(&mut self.ir, self.size, &self.end, &self.entries, &raw)?;
            let mut members = Vec::new();
            for (i, (m, e)) in self.members.iter().zip(&self.entries).enumerate() {
                let name = self.fed.get(e.lho + 30, e.local_nn).map(<[u8]>::to_vec);
                let s = zip::emit_local(&mut self.ir, i as u64, e, name.as_deref())?;
                let read = m.array.as_ref().filter(|a| a.raw.is_some() && (e.method == 0 || e.method == 8));
                let mut key = None;
                if e.cs > 0 {
                    match read {
                        Some(a) if e.method == 0 => {
                            let d = self.ir.struct_(s, "data", NO_INDEX, 0, Some((e.ds, e.cs)))?;
                            let (_, reached) = a.emit(&mut self.ir, d, 0)?;
                            key = reached.as_ref().map(|r| r.header);
                            self.reached.extend(reached);
                        }
                        // a deflated member whose header was read: its preamble, header and data
                        // are elements of what its stream inflates to, its derived space
                        Some(a) => {
                            let d = self.ir.derived(s, "data", 0, (e.ds, e.cs), &a.deflated_form(e))?;
                            let (_, reached) = a.emit(&mut self.ir, d, d)?;
                            key = reached.as_ref().map(|r| r.header);
                            self.reached.extend(reached);
                        }
                        // one whose header was not: its stream, which holds nothing
                        None if e.method == 8 => {
                            self.ir.derived(s, "data", 0, (e.ds, e.cs), &DEFLATE_FORM)?;
                        }
                        None => {
                            self.ir.value(s, "data", NO_INDEX, &format!("bytes[{}]", e.cs), 0, (e.ds, e.cs), None)?;
                        }
                    }
                }
                let mut j = description::Member {
                    name: e.name.clone(), method: e.method, size: e.us, compressed_size: e.cs, path: None, reason: None, header: None,
                };
                match (&m.path, m.reason) {
                    (Some(p), None) => {
                        j.path = Some(p.clone());
                        arrays.push(m.array.as_ref().unwrap().entry(p, key, (e.method == 8).then_some(e)));
                    }
                    (_, r) => j.reason = Some(r.unwrap_or("header")),
                }
                j.header = m.array.as_ref().and_then(Array::header_json);
                members.push(j);
            }
            check_presented(&members)?;
            Own::Npz { members }
        };
        // the description: the source metadata (`own`), and the arrays presented. It holds none
        // of the output's decisions but those: a data type, a chunk and a codec are the plan's
        // (src/formats/npy/project.rs), from the header's text and the stored arrays
        self.facts = Some(Description { own, arrays });
        Ok(Step::Done)
    }

    /// The finished IR, with the arrays it reaches described, and the facts.
    pub fn finish(self) -> crate::error::Res<crate::parsed::Parsed<Description>> {
        let facts = self.facts.ok_or_else(|| Error::internal("the parse is not done"))?;
        let mut parsed = sans::finish(self.phase == Phase::Done, self.ir, facts, self.asked.stats())?;
        let (arrays, chains, map) = described(&self.reached)?;
        parsed.ir.describe(arrays, chains, map)?;
        Ok(parsed)
    }
}

crate::parser!(Npy, Description);

/// The NumPy profile's file run (formats/npy/spec.md).
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = Description;
    /// `\x93NUMPY` at byte 0, or a ZIP local header naming a `.npy` member (`detect`).
    fn detect(&self, head: &[u8]) -> bool {
        detect(head)
    }
    fn parser(&self, size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::of::<Npy>(size)
    }
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::npy::Plan;
    fn plan(&self, ir: &Ir, description: &Description, chunking: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        crate::project::npy::plan(ir, description, chunking)
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        crate::project::npy::project(ir, description, plan, url, copied)
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &crate::out::Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        Ok(crate::project::npy::reads(&crate::layouts::Convention::plan(self, ir, description, chunking)?))
    }
}
