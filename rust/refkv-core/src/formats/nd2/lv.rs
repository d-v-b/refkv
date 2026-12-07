//! The lite variant (LV) encoding of ND2 metadata chunks (formats/nd2/spec.md
//! §2.2 <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#22-lite-variant>): a
//! decoder to a tree of records with their positions, the object reading
//! the convention defines, and the records' emission as IR elements.

use crate::infra::deep::grow;
use crate::infra::text::base64;
use crate::error::Error;

use crate::infra::fed::Word;
use crate::ir::*;

const QUIET_NAN: u64 = 0x7FF8000000000000;

#[derive(Debug, Clone)]
pub enum LvVal {
    Scalar {
        typ: u8,
        raw: (usize, usize),
    },
    Str {
        units: Vec<u16>,
    },
    Bytes {
        at: usize,
        n: usize,
    },
    Level {
        count: u32,
        records: Vec<Rec>,
        table: (usize, usize),
    },
}

/// A record: as deep as a chunk nests levels (the budget `nd2.lv_depth`), so it is copied a level
/// at a time (`crate::infra::deep`) and dropped with its levels' records held in a list.
#[derive(Debug)]
pub struct Rec {
    pub start: usize,
    pub end: usize,
    pub typ: u8,
    pub k: u8,
    pub units: Vec<u16>, // the name: its units up to the first NUL
    pub val: LvVal,
}

impl Clone for Rec {
    fn clone(&self) -> Rec {
        grow(|| Rec { start: self.start, end: self.end, typ: self.typ, k: self.k, units: self.units.clone(), val: self.val.clone() })
    }
}

impl Drop for Rec {
    fn drop(&mut self) {
        let LvVal::Level { records, .. } = &mut self.val else { return };
        let mut held = std::mem::take(records);
        while let Some(mut r) = held.pop() {
            if let LvVal::Level { records, .. } = &mut r.val {
                held.append(records);
            }
        }
    }
}

#[derive(Debug)]
pub enum LvErr {
    Rejected(String),
    TooLarge,
    Lossy(String),
    /// past a budget the caller may raise (`crate::error::Error::Budget`)
    Over(Error),
}

impl LvErr {
    pub fn message(&self) -> String {
        match self {
            LvErr::Rejected(m) | LvErr::Lossy(m) => m.clone(),
            LvErr::Over(e) => e.to_string(),
            LvErr::TooLarge => {
                "LV data with more records and byte-array bytes than its budget".into()
            }
        }
    }
}

type R<T> = Result<T, LvErr>;

fn rej<T>(m: &str) -> R<T> {
    Err(LvErr::Rejected(m.to_string()))
}

pub fn well_formed(units: &[u16]) -> bool {
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        if (0xD800..=0xDBFF).contains(&u) {
            if i + 1 < units.len() && (0xDC00..=0xDFFF).contains(&units[i + 1]) {
                i += 2;
                continue;
            }
            return false;
        }
        if (0xDC00..=0xDFFF).contains(&u) {
            return false;
        }
        i += 1;
    }
    true
}

pub fn units_bytes(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|u| u.to_le_bytes()).collect()
}

/// A name's exact form (formats/nd2/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>): its text,
/// or U+0000 and the base64 of its units when it is not well-formed.
pub fn exact_name(units: &[u16]) -> String {
    if well_formed(units) {
        String::from_utf16_lossy(units)
    } else {
        format!("\0{}", base64(&units_bytes(units)))
    }
}

pub fn lossy(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

struct P<'a> {
    d: &'a [u8],
    exact: bool,
    room: Option<&'a mut i64>,
    records: u64,
    /// the levels of records it reads (`Within::depth`)
    depth: u32,
    /// the depth of the deepest records it read
    deepest: u32,
}

impl P<'_> {
    fn spend(&mut self, n: u64) -> R<()> {
        self.records += n;
        if let Some(r) = self.room.as_deref_mut() {
            *r -= n as i64;
            if *r < 0 {
                return Err(LvErr::TooLarge);
            }
        }
        Ok(())
    }

    fn records(
        &mut self,
        mut pos: usize,
        end: usize,
        count: Option<u32>,
        depth: u32,
    ) -> R<(Vec<Rec>, usize)> {
        if depth > self.depth {
            let most = self.depth;
            return Err(LvErr::Over(Error::over("nd2.lv_depth", format!("LV levels nested more than {most} deep"))));
        }
        self.deepest = self.deepest.max(depth);
        let d = self.d;
        let mut out = Vec::new();
        while pos < end && count.is_none_or(|c| (out.len() as u64) < c as u64) {
            let start = pos;
            self.spend(1)?;
            if pos + 2 > end {
                return rej("truncated LV record");
            }
            let (typ, k) = (d[pos], d[pos + 1]);
            pos += 2;
            if typ == 76 {
                return rej("compressed LV record inside a structure");
            }
            if pos + 2 * k as usize > end {
                return rej("truncated LV record name");
            }
            let mut units = Vec::new();
            for c in d[pos..pos + 2 * k as usize].chunks(2) {
                let u = u16::le_at(c, 0);
                if u == 0 {
                    break;
                }
                units.push(u);
            }
            if self.exact
                && (if units.is_empty() {
                    k != 0
                } else {
                    units.len() != k as usize - 1
                })
            {
                return Err(LvErr::Lossy(
                    "an LV name other than its units and one NUL, or k = 0 when empty".into(),
                ));
            }
            pos += 2 * k as usize;
            let take = |pos: &mut usize, n: u64| -> R<(usize, usize)> {
                if (*pos as u64).checked_add(n).is_none_or(|e| e > end as u64) {
                    return rej("truncated LV value");
                }
                let s = *pos;
                *pos += n as usize;
                Ok((s, *pos))
            };
            let val = match typ {
                1 => {
                    let r = take(&mut pos, 1)?;
                    if self.exact && d[r.0] > 1 {
                        return Err(LvErr::Lossy("an LV bool other than 0 or 1".into()));
                    }
                    LvVal::Scalar { typ, raw: r }
                }
                2..=7 => {
                    let r = take(&mut pos, if typ <= 3 { 4 } else { 8 })?;
                    if self.exact && typ == 6 {
                        let bits = u64::le_at(d, r.0);
                        let v = f64::from_bits(bits);
                        if v.is_nan() && bits != QUIET_NAN {
                            return Err(LvErr::Lossy(
                                "an LV NaN other than 0x7FF8000000000000".into(),
                            ));
                        }
                    }
                    LvVal::Scalar { typ, raw: r }
                }
                8 => {
                    let mut units = Vec::new();
                    loop {
                        let r = take(&mut pos, 2)?;
                        let u = u16::le_at(d, r.0);
                        if u == 0 {
                            break;
                        }
                        units.push(u);
                    }
                    LvVal::Str { units }
                }
                9 => {
                    let r = take(&mut pos, 8)?;
                    let n = u64::le_at(d, r.0);
                    self.spend(n)?;
                    let r = take(&mut pos, n)?;
                    LvVal::Bytes {
                        at: r.0,
                        n: r.1 - r.0,
                    }
                }
                11 => {
                    let r = take(&mut pos, 12)?;
                    let c = u32::le_at(d, r.0);
                    let length = u64::le_at(d, r.0 + 4);
                    let level_end = (start as u64).checked_add(length);
                    let Some(level_end) = level_end.filter(|&e| e <= end as u64 && e >= pos as u64)
                    else {
                        return rej("LV level length outside the data");
                    };
                    let level_end = level_end as usize;
                    // a level of the chunk: its depth is the caller's limit's (`infra::deep`)
                    let (members, after) = grow(|| self.records(pos, level_end, Some(c), depth + 1))?;
                    if members.len() as u64 != c as u64 || after != level_end {
                        return rej("LV level records do not end at its length");
                    }
                    pos = level_end;
                    let t = take(&mut pos, 8 * c as u64)?;
                    if self.exact && d[t.0..t.1].iter().any(|&b| b != 0) {
                        let mut offsets: Vec<u64> = d[t.0..t.1]
                            .chunks(8)
                            .map(|x| u64::le_at(x, 0))
                            .collect();
                        offsets.sort();
                        let mut want: Vec<u64> =
                            members.iter().map(|m| (m.start - start) as u64).collect();
                        want.sort();
                        if offsets != want {
                            return Err(LvErr::Lossy("an LV level whose skipped bytes are neither zero nor its offset table".into()));
                        }
                    }
                    LvVal::Level {
                        count: c,
                        records: members,
                        table: t,
                    }
                }
                _ => return rej(&format!("unknown LV record type {typ}")),
            };
            out.push(Rec {
                start,
                end: pos,
                typ,
                k,
                units,
                val,
            });
        }
        Ok((out, pos))
    }
}

/// A chunk's data, decoded: the records and the bytes they index (the data, or
/// what it inflates to).
pub struct Decoded {
    pub records: Vec<Rec>,
    pub bytes: Vec<u8>,
    pub compressed: bool,
    /// records and byte-array bytes spent
    pub spent: u64,
    /// the depth of its deepest level's records (0: the chunk's top level only)
    pub deepest: u32,
}

/// The outcome of an attempt, for the convention's budget: the bytes inflated (when the stream
/// does not inflate, those it inflated to before it stopped, at most the limit).
pub struct Attempt {
    pub inflated: Option<u64>,
    pub result: Result<Decoded, LvErr>,
}

/// What a decode may hold: the bytes a compressed record inflates to (`inflate`), with the budget
/// that limit is where it is one (`budget`), and the levels of records it reads (`depth`, the budget
/// `nd2.lv_depth`).
#[derive(Clone, Copy, Debug)]
pub struct Within {
    pub inflate: Option<u64>,
    pub budget: Option<&'static str>,
    pub depth: u32,
}

/// What a compressed record's zlib stream inflates to, within `limit` bytes: past it, the record is
/// refused, a budget's refusal where the limit is the `budget` named. A stream that does not
/// inflate gives, with its error, the bytes it inflated to before it stopped.
pub fn inflate(data: &[u8], limit: Option<u64>, budget: Option<&'static str>) -> Result<Vec<u8>, (Error, u64)> {
    use miniz_oxide::inflate::stream::{InflateState, inflate as step};
    use miniz_oxide::{DataFormat, MZFlush, MZStatus};
    let mut st = InflateState::new_boxed(DataFormat::Zlib);
    let cap = limit.map(|l| l.saturating_add(1)).unwrap_or(u64::MAX);
    let mut out: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut input = &data[12..];
    loop {
        let r = step(&mut st, input, &mut buf, MZFlush::None);
        input = &input[r.bytes_consumed..];
        out.extend_from_slice(&buf[..r.bytes_written]);
        if out.len() as u64 >= cap {
            let what = format!("compressed LV data inflates to more than {} bytes", limit.unwrap());
            let made = out.len() as u64;
            return Err((match budget {
                Some(name) => Error::over(name, what),
                None => Error::rejected(what),
            }, made));
        }
        match r.status {
            Ok(MZStatus::StreamEnd) => {
                if !input.is_empty() {
                    return Err((Error::rejected("compressed LV data does not end with its zlib stream"), out.len() as u64));
                }
                return Ok(out);
            }
            Ok(_) => {
                if r.bytes_consumed == 0 && r.bytes_written == 0 {
                    return Err((Error::rejected("compressed LV data does not end with its zlib stream"), out.len() as u64));
                }
            }
            Err(e) => {
                if matches!(e, miniz_oxide::MZError::Buf) && input.is_empty() {
                    return Err((Error::rejected("compressed LV data does not end with its zlib stream"), out.len() as u64));
                }
                return Err((Error::rejected(format!("invalid zlib stream in compressed LV data: {e:?}")), out.len() as u64));
            }
        }
    }
}

/// decode_lv of the convention: a compressed record inflates within `within`'s limit, and its
/// records nest within its levels; with `exact`, data its JSON would not keep is Lossy; `room` is
/// shared and spent.
pub fn decode(data: &[u8], within: Within, exact: bool, room: Option<&mut i64>) -> Attempt {
    let limit = within.inflate;
    let mut inflated = None;
    let (bytes, compressed) = if data.first() == Some(&76) {
        if data.len() < 12 {
            return Attempt {
                inflated,
                result: rej("truncated compressed LV record"),
            };
        }
        match inflate(data, limit, within.budget) {
            Ok(inner) => {
                inflated = Some(inner.len() as u64);
                if inner.first() == Some(&0x4c) {
                    return Attempt {
                        inflated,
                        result: rej("compressed LV data inside compressed LV data"),
                    };
                }
                (inner, true)
            }
            Err((m, made)) => {
                inflated = Some(limit.map(|l| l.min(made)).unwrap_or(made));
                return Attempt {
                    inflated,
                    result: Err(match m {
                        e @ Error::Budget(..) => LvErr::Over(e),
                        e => LvErr::Rejected(e.to_string()),
                    }),
                };
            }
        }
    } else {
        (data.to_vec(), false)
    };
    let mut p = P {
        d: &bytes,
        exact,
        room,
        records: 0,
        depth: within.depth,
        deepest: 0,
    };
    let result = p
        .records(0, bytes.len(), None, 0)
        .map(|(records, _)| (records, p.records, p.deepest));
    Attempt {
        inflated,
        result: result.map(|(records, spent, deepest)| Decoded {
            records,
            bytes,
            compressed,
            spent,
            deepest,
        }),
    }
}

// ---- reading (formats/nd2/spec.md §2.2
// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#22-lite-variant>): objects, lists
// and scalars

#[derive(Clone, Copy)]
pub struct Node<'a> {
    pub rec: Option<&'a Rec>, // None: a chunk's top level
    pub top: &'a [Rec],
    pub bytes: &'a [u8],
}

pub enum Read<'a> {
    Object(Vec<(String, Node<'a>)>), // members by lossy name: first position, last value
    List(Vec<Node<'a>>),
    Bytes(&'a [u8]),
    Scalar(u8, &'a [u8]),
    Str(String),
}

impl<'a> Node<'a> {
    pub fn top(records: &'a [Rec], bytes: &'a [u8]) -> Self {
        Node {
            rec: None,
            top: records,
            bytes,
        }
    }

    fn of(&self, r: &'a Rec) -> Node<'a> {
        Node {
            rec: Some(r),
            top: self.top,
            bytes: self.bytes,
        }
    }

    pub fn read(&self) -> Read<'a> {
        let recs: &'a [Rec] = match self.rec {
            None => self.top,
            Some(r) => match &r.val {
                LvVal::Level { records, .. } => {
                    if !records.is_empty() && records.iter().all(|m| m.units.is_empty()) {
                        return Read::List(records.iter().map(|m| self.of(m)).collect());
                    }
                    records
                }
                LvVal::Scalar { typ, raw } => return Read::Scalar(*typ, &self.bytes[raw.0..raw.1]),
                LvVal::Str { units } => return Read::Str(lossy(units)),
                LvVal::Bytes { at, n } => return Read::Bytes(&self.bytes[*at..at + n]),
            },
        };
        let mut members: Vec<(String, Node<'a>)> = Vec::new();
        let mut index: std::collections::HashMap<String, usize> = Default::default();
        for m in recs {
            let name = lossy(&m.units);
            match index.get(&name) {
                Some(&k) => members[k].1 = self.of(m),
                None => {
                    index.insert(name.clone(), members.len());
                    members.push((name, self.of(m)));
                }
            }
        }
        Read::Object(members)
    }
}

/// A scalar's value as binary64 (types 2-6), or None.
pub fn scalar_number(typ: u8, raw: &[u8]) -> Option<f64> {
    Some(match typ {
        2 => i32::from_le_bytes(raw.try_into().ok()?) as f64,
        3 => u32::from_le_bytes(raw.try_into().ok()?) as f64,
        4 => i64::from_le_bytes(raw.try_into().ok()?) as f64,
        5 => u64::from_le_bytes(raw.try_into().ok()?) as f64,
        6 => f64::from_le_bytes(raw.try_into().ok()?),
        _ => return None,
    })
}

/// A scalar's value as a flag (types 1-5), or None.
pub fn scalar_flag(typ: u8, raw: &[u8]) -> Option<bool> {
    match typ {
        1..=5 => Some(raw.iter().any(|&b| b != 0)),
        _ => None,
    }
}

// ---- emission

fn record_type(r: &Rec, bytes: &[u8]) -> String {
    let head = format!("lv:u1,k:u1,name:bytes[{}]", 2 * r.k as usize);
    match &r.val {
        LvVal::Scalar { typ, .. } => {
            let v = match typ {
                1 => "u1",
                2 => "<i4",
                3 => "<u4",
                4 => "<i8",
                5 | 7 => "<u8",
                _ => "<f8",
            };
            format!("{{{head},v:{v}}}")
        }
        LvVal::Str { units } => format!("{{{head},v:utf16[{}]}}", 2 * units.len() + 2),
        LvVal::Bytes { n, .. } => format!("{{{head},n:<u8,v:bytes[{n}]}}"),
        LvVal::Level { .. } => {
            let _ = bytes;
            format!("{{{head},count:<u4,length:<u8}}")
        }
    }
}

/// Emits `records` (whose positions index `bytes`, which start at `base` in `space`)
/// under `parent`: a scalar as one value element (the whole record), a level as a
/// struct with its `header`, its records and its skipped `table`. Each record is
/// named by its name as JSON (§5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>), made unique
/// among its siblings by
/// [`source_names`] (formats/nd2/source-model.md
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/source-model.md#elements>).
pub fn emit(
    ir: &mut Ir,
    parent: u32,
    space: u32,
    base: u64,
    bytes: &[u8],
    records: &[Rec],
) -> Res<()> {
    emit_in(ir, parent, space, base, bytes, records, &[])
}

/// A level's fixed children, whose names its records do not take.
const LEVEL_FIXED: [&str; 2] = ["header", "table"];

fn emit_in(
    ir: &mut Ir,
    parent: u32,
    space: u32,
    base: u64,
    bytes: &[u8],
    records: &[Rec],
    fixed: &[&str],
) -> Res<()> {
    let texts: Vec<String> = records.iter().map(|r| exact_name(&r.units)).collect();
    let names = source_names(&texts, fixed);
    for (r, (name, nidx)) in records.iter().zip(names) {
        let ext = (base + r.start as u64, (r.end - r.start) as u64);
        match &r.val {
            LvVal::Level {
                count,
                records: members,
                table,
            } => {
                let s = ir.struct_(parent, &name, nidx, space, Some(ext))?;
                let hn = 2 + 2 * r.k as usize + 12;
                ir.value(
                    s,
                    "header",
                    NO_INDEX,
                    &record_type(r, bytes),
                    space,
                    (ext.0, hn as u64),
                    Some(&bytes[r.start..r.start + hn]),
                )?;
                grow(|| emit_in(ir, s, space, base, bytes, members, &LEVEL_FIXED))?;
                if *count > 0 {
                    ir.value(
                        s,
                        "table",
                        NO_INDEX,
                        &format!("bytes[{}]", table.1 - table.0),
                        space,
                        (base + table.0 as u64, (table.1 - table.0) as u64),
                        None,
                    )?;
                }
            }
            _ => {
                ir.value(
                    parent,
                    &name,
                    nidx,
                    &record_type(r, bytes),
                    space,
                    ext,
                    Some(&bytes[r.start..r.end]),
                )?;
            }
        }
    }
    Ok(())
}
