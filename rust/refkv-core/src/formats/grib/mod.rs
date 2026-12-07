//! A sans-IO parser of GRIB edition 2 files (formats/grib/spec.md, the profile's §8
//! <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#8-grib-profile>) as a store run
//! ([`crate::parse::store::StoreParser`]) whose objects are the GRIB file and, when one exists beside it,
//! its index: NOAA's `<file>.idx` or ECMWF's `<stem>.index`, probed by key (design/IR.md §4
//! <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>). The GRIB file, whose
//! messages the chunks reference, is described in place; an index, which no chunk references, is
//! held.
//!
//! **Batches.** The probe of the index keys; the GRIB file's first window, the index read whole and
//! the GRIB file's last 4 bytes; then, with an index, the head of every message it lists, at once,
//! each from 4 bytes before the message so that it holds the previous message's end; without one
//! (or once the index and the file disagree), one window at a time from where the last message
//! ended. Then the sections a head did not hold (a long section 2, 3 or 4, the header of a section
//! after a long bitmap). The index is a hint: every message is read and checked whichever way its
//! offset was found, so the output is the same with or without it. The schema
//! (`src/formats/grib/schema.json`) holds every check, in the profile's order.

use crate::error::Error;

pub mod codec;
pub mod description;
pub mod meta;
pub mod sections;
mod stored;

use crate::infra::fed::{Fed, Overlap};
use crate::infra::json;
use crate::ir::{Form, GAP, Ir, NO_INDEX, Res, key_name};
use crate::rules::{self, Bound, flag, num, text};
use crate::parse::store::{StoreParser, StoreStep};
use meta::{Grid, Ident, Product};
use sections::{END, INDICATOR, Section};
use serde_json::{Value as J, json};
use std::collections::BTreeMap;

/// The window read at a message's start when its offset is known from an index.
const HEAD: u64 = 1 << 14;
/// The window read at the next message's start when walking the file.
const WALK: u64 = 1 << 16;
/// The bytes of padding read first, in which the next message is looked for: a padding longer than
/// them, which the budget `grib.max_padding` may allow, is read on, each window twice the last.
const PADDING_READ: u64 = 4100;

/// Whether a file's first bytes are a GRIB edition 2 message's: `GRIB`, then edition 2 at
/// octet 8 (formats/grib/spec.md §8.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#81-choosing-the-profile>).
pub fn detect(head: &[u8]) -> bool {
    head.len() >= 8 && &head[..4] == b"GRIB" && head[7] == 2
}

/// The index keys probed beside the file named `key` (formats/grib/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#82-finding-the-messages>):
/// `<key>.idx`, and, when `key` ends in `.grib2`, `.grb2`, `.grib` or `.grb`, the key with that
/// suffix replaced by `.index`.
pub fn index_keys(key: &str) -> Vec<String> {
    let mut out = vec![format!("{key}.idx")];
    for s in [".grib2", ".grb2", ".grib", ".grb"] {
        if let Some(stem) = key.strip_suffix(s).filter(|x| !x.is_empty() && !x.ends_with('/')) {
            out.push(format!("{stem}.index"));
            break;
        }
    }
    out
}

/// How an index's JSON line is read: its numbers as `json::parse` takes them, each finite in
/// binary64 (an integer's digits kept), a repeated member's last value kept.
const FINITE: crate::infra::deep::Rules = crate::infra::deep::Rules { numbers: crate::infra::deep::Numbers::Finite, once: false };

/// The message offsets an index lists, sorted and each once, or None when it is neither form:
/// NOAA's lines `n:offset:…` (`n.k:offset:…` for the fields of a message of several, each at the
/// message's offset), or ECMWF's JSON lines with `_offset`, each read as deep as it nests within the
/// caller's `json_depth` (`limits`): a line past it refuses the input, naming the limit.
fn index_offsets(b: &[u8], limits: &crate::limits::Limits) -> Res<Option<Vec<u64>>> {
    let Ok(t) = std::str::from_utf8(b) else { return Ok(None) };
    // a line's depth, the caller's to bound; its bytes are the index's (`grib.max_index`)
    let mut within = json::Within::of(limits);
    within.bytes = u64::MAX;
    let mut out = Vec::new();
    for line in t.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let o = if line.starts_with('{') {
            // read once; a line past the depth refuses whatever else is wrong with it
            let v = match json::parse_binary64_deep(line, &within, FINITE) {
                Err(e) if e.limit().is_some() => return Err(e),
                Err(_) => return Ok(None),
                Ok(v) => v,
            };
            let o = v.get("_offset").and_then(J::as_u64);
            crate::infra::deep::drop_json(v);
            o
        } else {
            // `n`, or `n.k` for the k-th field of a message of several
            let mut f = line.split(':');
            let n = f.next().unwrap_or_default();
            let (m, k) = n.split_once('.').unwrap_or((n, "1"));
            (m.parse::<u64>().is_ok() && k.parse::<u64>().is_ok()).then(|| f.next()?.parse::<u64>().ok()).flatten()
        };
        let Some(o) = o else { return Ok(None) };
        out.push(o);
    }
    out.sort_unstable();
    out.dedup();
    Ok((!out.is_empty()).then_some(out))
}

/// A message, read: its offset and length, its discipline, its sections, and the bytes of its
/// sections 1 to 5 and of section 6's first 6 octets, by section.
#[derive(Clone, Debug)]
struct Message {
    start: u64,
    length: u64,
    discipline: u8,
    head: Vec<u8>,
    sections: Vec<Section>,
    bytes: Vec<Vec<u8>>,
}

/// What reading a message from the bytes fed gives.
enum Scan {
    Need(Vec<(u64, u64)>),
    Done(Message),
    /// no `GRIB` at the offset
    NotGrib,
}

/// The bytes of a section this profile reads: sections 1 to 5 whole, section 6's first 6 octets
/// (its bitmap indicator), section 7's header.
fn wanted(s: &Section) -> u64 {
    match s.number {
        6 => s.length.min(6),
        7 => 5,
        _ => s.length,
    }
}

/// Reads the message at `start` of a file of `size` bytes from `fed`.
fn scan(rules: &Bound, fed: &Fed, start: u64, size: u64) -> Res<Scan> {
    let Some(head) = fed.get(start, INDICATOR.min(size - start)) else { return Ok(Scan::Need(vec![(start, HEAD.min(size - start))])) };
    if head.len() < 4 || &head[..4] != b"GRIB" {
        return Ok(Scan::NotGrib);
    }
    let (edition, length) = if head.len() as u64 == INDICATOR { (head[7], sections::uint(head, 8, 8)) } else { (0, 0) };
    rules.check("indicator", rules::env([("at", num(start as f64)), ("edition", num(edition)), ("whole", flag(head.len() as u64 == INDICATOR)),
                                        ("length", num(length as f64)), ("end", num(size as f64))]))?;
    let ind = sections::indicator(head)?;
    let mut need = Vec::new();
    let tail = start + length - 4;
    match fed.get(tail, 4) {
        Some(e) => rules.check("end", rules::env([("at", num(start as f64)), ("ok", flag(e == END))]))?,
        None => need.push((tail, 4)),
    }
    // the sections, as far as their headers are fed
    let mut secs = Vec::new();
    let mut pos = start + INDICATOR;
    while pos < tail {
        let Some(h) = fed.get(pos, 5) else {
            need.push((pos, HEAD.min(tail - pos)));
            break;
        };
        let (n, number) = (sections::uint(h, 0, 4), h[4]);
        rules.check("section", rules::env([("at", num(start as f64)), ("offset", num((pos - start) as f64)), ("number", num(number)),
                                          ("length", num(n as f64)), ("room", num((tail - pos) as f64))]))?;
        secs.push(Section { number, offset: pos - start, length: n });
        pos += n;
    }
    let mut bytes = Vec::new();
    for s in &secs {
        let w = wanted(s);
        if s.number != 7 && s.number != 6 {
            rules.check("section_size", rules::env([("at", num(start as f64)), ("number", num(s.number)), ("length", num(s.length as f64))]))?;
        }
        match fed.get(start + s.offset, w) {
            Some(b) => bytes.push(b.to_vec()),
            None => need.push((start + s.offset, w)),
        }
    }
    if !need.is_empty() {
        return Ok(Scan::Need(need));
    }
    if let Err(problem) = sections::fields(&secs) {
        rules.check("order", rules::env([("at", num(start as f64)), ("problem", text(&problem.to_string()))]))?;
    }
    Ok(Scan::Done(Message { start, length, discipline: ind.discipline, head: head.to_vec(), sections: secs, bytes }))
}

/// A field of a message, interpreted (formats/grib/spec.md §2
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#2-the-source>).
#[derive(Clone, Debug)]
struct Field {
    message: usize,
    discipline: u8,
    index: usize,
    ident: Ident,
    grid: Grid,
    product: Product,
    packing: meta::Packing,
    bitmap: u8,
    reason: Option<&'static str>,
    /// the field's sections 1 to 7 as a message of its own would hold them, as (offset, length)
    /// in the file: a reused bitmap's section 6 in place of its own (formats/grib/spec.md §8.5
    /// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#85-chunks>)
    parts: Vec<(u64, u64)>,
    /// the message holds this field alone
    single: bool,
    /// the key of the description of its values (spec/stored-array.md §7
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): its
    /// message's element, and its index among the arrays the message declares
    declared_by: (u32, u64),
    /// the index, among them, of the bitmap that says which points its values are
    mask: Option<u64>,
}

/// The fields of message `m` (its index `i`), each with what of it the parser does not interpret, if any
/// (formats/grib/spec.md §2.6
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#26-what-is-not-presented>).
fn fields_of(rules: &Bound, i: usize, m: &Message) -> Res<Vec<Field>> {
    let body = |s: Option<Section>| -> &[u8] {
        let k = s.and_then(|s| m.sections.iter().position(|x| *x == s)).unwrap_or(0);
        &m.bytes[k]
    };
    let mut out = Vec::new();
    let mut last_bitmap: Option<Section> = None;
    let all = sections::fields(&m.sections)?;
    let single = all.len() == 1;
    for (k, f) in all.into_iter().enumerate() {
        let ident = meta::ident(body(f.s1));
        // a Gaussian grid's parallels past the budget max_parallels refuse the input, once nothing
        // else of the field rejects it: raised, the budget would read it in full
        let grid = meta::grid(body(f.s3), rules.limit_u64("max_parallels"));
        let over = grid.as_ref().err().filter(|e| e.limit().is_some());
        let packing = meta::packing(body(f.s5));
        let bitmap = meta::bitmap(body(f.s6));
        let problem = [ident.as_ref().err(), grid.as_ref().err().filter(|_| over.is_none()), packing.as_ref().err(), bitmap.as_ref().err()].into_iter().flatten().next();
        if let Some(p) = problem {
            rules.check("order", rules::env([("at", num(m.start as f64)), ("problem", text(&p.to_string()))]))?;
        }
        let (ident, packing, bitmap) = (ident?, packing?, bitmap?);
        let product = meta::product(body(f.s4), ident.reference);
        if let Err(p) = &product {
            rules.check("order", rules::env([("at", num(m.start as f64)), ("problem", text(&p.to_string()))]))?;
        }
        let product = product?;
        let grid = grid?;
        // what of the field's grid and product the parser does not interpret, if anything; the
        // convention's own reasons are its plan's (`project::grib::plan`)
        let reason = grid.reason.or(product.reason);
        if bitmap == 0 {
            last_bitmap = f.s6;
        }
        let s6 = if bitmap == 254 { last_bitmap.or(f.s6) } else { f.s6 };
        let parts = [f.s1, f.s2, f.s3, f.s4, f.s5, s6, f.s7].into_iter().flatten().map(|x| (m.start + x.offset, x.length)).collect();
        out.push(Field { message: i, discipline: m.discipline, index: k, ident, grid, product, packing, bitmap, reason, parts, single, declared_by: (0, 0), mask: None });
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Probe,
    Head,
    Messages,
    Done,
}

pub struct Grib {
    rules: Bound,
    phase: Phase,
    ir: Option<Ir>,
    keys: Vec<(String, u64)>,
    elems: Vec<u32>,
    fed: Fed,
    /// the index objects found, and their bytes once read
    indexes: Vec<(usize, Option<Vec<u8>>)>,
    /// the offsets the index lists, while the file agrees with it
    listed: Option<Vec<u64>>,
    /// the object of the index whose offsets `listed` holds
    used: Option<usize>,
    /// the messages read, by offset, and the gaps between them
    messages: BTreeMap<u64, Message>,
    gaps: Vec<(u64, u64)>,
    /// where the next message starts: the end of the messages read in order from the start
    pos: u64,
    asked: Vec<(usize, u64, u64)>,
    batches: u64,
    /// the keys the listing ignored, which the store reader recorded (`StoreParser::ignored`)
    ignored: Vec<String>,
}

impl Grib {
    pub fn new(ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> Res<Grib> {
        if keys.len() != 1 || keys[0].0.contains('/') {
            return Err(Error::rejected(format!("a GRIB run starts from the GRIB file alone, not {} objects", keys.len())));
        }
        Ok(Grib {
            rules: rules::defaults("grib"), phase: Phase::Probe, ir: Some(ir), keys: keys.to_vec(), elems: objects,
            fed: Fed::new(Overlap::MergeKeep), indexes: Vec::new(), listed: None, used: None, messages: BTreeMap::new(),
            gaps: Vec::new(), pos: 0, asked: Vec::new(), batches: 0, ignored: Vec::new(),
        })
    }

    fn size(&self) -> u64 {
        self.keys[0].1
    }

    /// Sets the index aside, where the file disagrees with it (formats/grib/spec.md §8.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#82-finding-the-messages>): the
    /// run walks the file from here, and the messages read at the offsets it listed from `from` on
    /// are read again if the walk reaches them.
    fn set_aside(&mut self, from: u64) {
        self.listed = None;
        self.messages.retain(|&s, _| s < from);
    }

    /// Advances over the messages read in order from `pos`, and the padding between them: the
    /// reads that the next ones need, or none when the file is read to its end.
    fn advance_messages(&mut self) -> Res<Vec<(u64, u64)>> {
        let size = self.size();
        loop {
            if self.pos >= size {
                return Ok(Vec::new());
            }
            if let Some(m) = self.messages.get(&self.pos) {
                let (start, end) = (self.pos, self.pos.saturating_add(m.length));
                // an offset the index lists inside this message is one where the file and the index
                // disagree, whether or not it was read yet (the first listed past its start, the
                // offsets being sorted)
                if self.listed.as_ref().is_some_and(|l| l.get(l.partition_point(|&o| o <= start)).is_some_and(|&o| o < end)) {
                    self.set_aside(start + 1);
                }
                self.pos = end;
                continue;
            }
            // the offsets still to read: those an index lists, or the next one
            let starts: Vec<u64> = match &self.listed {
                Some(l) if l.contains(&self.pos) => l.iter().copied().filter(|&s| s >= self.pos && !self.messages.contains_key(&s)).collect(),
                _ => {
                    if self.listed.is_some() {
                        self.set_aside(self.pos);
                    }
                    vec![self.pos]
                }
            };
            let mut need = Vec::new();
            for s in starts {
                // a listed offset past here that is not a message the profile reads, within the
                // caller's limits: the walk says whether the run reaches it, and rejects the input
                // (or refuses it, past a budget) only if it does
                let scanned = match scan(&self.rules, &self.fed, s, size) {
                    Err(_) if s != self.pos => {
                        self.set_aside(self.pos);
                        need.clear();
                        break;
                    }
                    r => r?,
                };
                match scanned {
                    Scan::Need(r) => need.extend(r.into_iter().map(|(o, n)| {
                        // a head from 4 bytes before, for the previous message's end
                        if o == s && s >= 4 { (s - 4, n + 4) } else { (o, n) }
                    })),
                    Scan::Done(m) => {
                        self.messages.insert(s, m);
                    }
                    Scan::NotGrib if s == self.pos => {
                        // padding: bytes before the next message, or after the last, looked through
                        // up to the budget max_padding (and the next message's 4 bytes), in a window
                        // of PADDING_READ bytes and then, past it, each window twice the last
                        let most = self.rules.limit_u64("max_padding").saturating_add(4).min(size - s);
                        let (mut read, mut window) = (0u64, PADDING_READ.min(most));
                        let at = loop {
                            let Some(b) = self.fed.get(s, window) else { break Err(window) };
                            let from = read.saturating_sub(3) as usize;
                            if let Some(p) = b[from..].windows(4).position(|w| w == b"GRIB") {
                                break Ok(Some((from + p) as u64));
                            }
                            if window == most {
                                break Ok(None);
                            }
                            (read, window) = (window, window.saturating_mul(2).min(most));
                        };
                        let at = match at {
                            Ok(at) => at,
                            Err(window) => {
                                need.push((s + read, window - read));
                                continue;
                            }
                        };
                        // no message within them: the file must end there
                        let gap = at.unwrap_or(size - s);
                        self.rules.check("padding", rules::env([("at", num(s as f64)), ("length", num(gap as f64)), ("found", flag(at.is_some() || most == size - s))]))?;
                        self.gaps.push((s, gap));
                        self.set_aside(s);
                        self.pos = s + gap;
                        need.clear();
                        break;
                    }
                    // an offset the index lists that is not a message's: the index is set aside
                    Scan::NotGrib => {
                        self.set_aside(self.pos);
                        need.clear();
                        break;
                    }
                }
            }
            if !need.is_empty() {
                return Ok(need);
            }
        }
    }

    /// The IR (formats/grib/source-model.md
    /// <https://github.com/d-v-b/refkv/blob/main/formats/grib/source-model.md#elements>) and the facts.
    fn emit(&mut self) -> Res<description::Description> {
        let mut ir = self.ir.take().ok_or_else(|| Error::internal("no IR"))?;
        let file = self.elems[0];
        ir.describe_in_place(file)?;
        let mut fields = Vec::new();
        let mut reached: Vec<stored::Reached> = Vec::new();
        let mut claimed: Vec<(u64, u64)> = self.gaps.clone();
        for (i, m) in self.messages.values().enumerate() {
            let s = ir.struct_(file, "messages/", i as u64, 0, Some((m.start, m.length)))?;
            ir.value(s, "indicator", NO_INDEX, "{magic:ascii[4],reserved:bytes[2],discipline:u1,edition:u1,length:>u8}", 0,
                     (m.start, INDICATOR), Some(&m.head))?;
            let mut found = fields_of(&self.rules, i, m)?;
            let mut field = 0usize;
            // what the message's arrays are described from (`stored.rs`): the elements of the
            // sections 3, 5 and 6 in effect, the arrays the message has declared so far, and the
            // last bitmap among them, with its element where the section holds one
            let (mut s3, mut s5, mut s6) = (None, None, None);
            let mut arrays = 0u64;
            let mut bitmap: Option<(u64, Option<u32>)> = None;
            for (j, (x, b)) in m.sections.iter().zip(&m.bytes).enumerate() {
                let at = (m.start + x.offset, x.length);
                match x.number {
                    7 => {
                        let f = &mut found[field];
                        let geometry = json!({"points": f.grid.points, "values": f.packing.values});
                        let form = Form::whole(Some(geometry), Some(json!({"packing": f.packing.template, "field": field})));
                        let s7 = ir.data(s, "sections/", j as u64, 0, at, &form)?;
                        let (Some(s3), Some((s5, packing)), Some(s6)) = (s3, s5.take(), s6.take()) else {
                            return Err(Error::internal("a GRIB field without its sections 3, 5 and 6"));
                        };
                        // its own bitmap, or under 254 the last before it
                        let mask = bitmap.filter(|_| matches!(f.bitmap, 0 | 254));
                        f.declared_by = (s, arrays);
                        f.mask = mask.map(|m| m.0);
                        reached.push(stored::Reached::Field(stored::Field {
                            message: s, index: arrays, s3, s5, s6, s7, mask: mask.and_then(|m| m.1), indicator: f.bitmap,
                            rows: stored::rows(&f.grid), points: f.grid.points, packing, data: x.length,
                        }));
                        arrays += 1;
                        field += 1;
                    }
                    6 => {
                        let (header, bits) = if x.length > 6 {
                            let t = ir.struct_(s, "sections/", j as u64, 0, Some(at))?;
                            let header = ir.value(t, "header", NO_INDEX, "{length:>u4,number:u1,indicator:u1}", 0, (at.0, 6), Some(b))?;
                            let form = Form::whole(Some(json!({"bits": (x.length - 6) * 8})), Some(json!({"bitmap": "msb first"})));
                            (header, Some((ir.data(t, "bitmap", NO_INDEX, 0, (at.0 + 6, x.length - 6), &form)?, x.length - 6)))
                        } else {
                            (ir.value(s, "sections/", j as u64, "{length:>u4,number:u1,indicator:u1}", 0, at, Some(b))?, None)
                        };
                        s6 = Some(header);
                        // a bitmap (indicator 0) is an array of its own, before its field's
                        if found[field].bitmap == 0 {
                            let Some(s3) = s3 else { return Err(Error::internal("a GRIB bitmap without its section 3")) };
                            reached.push(stored::Reached::Bitmap(stored::Bitmap { message: s, index: arrays, s3, header, bits, points: found[field].grid.points }));
                            bitmap = Some((arrays, bits.map(|b| b.0)));
                            arrays += 1;
                        }
                    }
                    _ => {
                        let typ = if x.length == 5 { "{length:>u4,number:u1}".to_string() } else { format!("{{length:>u4,number:u1,body:bytes[{}]}}", x.length - 5) };
                        let e = ir.value(s, "sections/", j as u64, &typ, 0, at, Some(b))?;
                        match x.number {
                            3 => s3 = Some(e),
                            5 => s5 = Some((e, b.clone())),
                            _ => {}
                        }
                    }
                }
            }
            let end = m.start + m.length - 4;
            ir.value(s, "end", NO_INDEX, "ascii[4]", 0, (end, 4), Some(END))?;
            claimed.push((m.start, m.length));
            fields.extend(found);
        }
        // the gaps (formats/grib/source-model.md
        // <https://github.com/d-v-b/refkv/blob/main/formats/grib/source-model.md#elements>): padding
        for &(o, n) in &self.gaps {
            ir.add(GAP, file, "gaps/", o, "", 0, Some((o, n)))?;
        }
        claimed.sort_unstable();
        // every index read is held: the archive's mirror keeps its bytes
        for (k, b) in &self.indexes {
            let Some(b) = b else { continue };
            ir.value(self.elems[*k], "text", NO_INDEX, &format!("ascii[{}]", b.len()), 0, (0, b.len() as u64), Some(b))?;
        }
        // the index whose offsets the run read the messages at, when the file agreed with it
        let index = match (&self.listed, self.used) {
            (Some(_), Some(k)) => Some(self.keys[k].0.clone()),
            _ => None,
        };
        ir.sort_values();
        crate::ir::check::finish(&mut ir)?;
        // the bitmaps and the fields, described from the finished IR (`stored.rs`)
        let stored = stored::described(&reached)?;
        ir.describe(stored)?;
        self.ir = Some(ir);
        let messages = self.messages.values().map(|m| (m.start, m.length)).collect();
        // each grid once: a reduced grid's list of rows may be long, and so may the list of fields
        let mut grids = description::Grids::default();
        for f in &fields {
            let key = f.grid.key.iter().map(|x| format!("{x:02x}")).collect::<String>();
            grids.insert(key, || f.grid.clone());
        }
        let fields = fields.iter().map(field_of).collect();
        Ok(description::Description {
            file_key: self.keys[0].0.clone(),
            index_key: index,
            messages,
            fields,
            grids,
            reads: description::Reads { batches: self.batches },
            ignored: self.ignored.clone(),
        })
    }
}

/// A field as the description gives it (formats/grib/spec.md §8.7
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#87-the-description>).
fn field_of(f: &Field) -> description::Field {
    let discipline = f.discipline;
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let p = &f.product;
    description::Field {
        message: f.message,
        field: f.index,
        reference: f.ident.reference,
        centre: f.ident.centre,
        discipline,
        identity: format!("{discipline:02x}.{}.{}", hex(&f.ident.key), hex(&p.key)),
        grid: hex(&f.grid.key),
        product: p.template,
        category: p.category,
        number: p.number,
        surfaces: [(p.first.kind, p.first.value), (p.second.kind, p.second.value)],
        step: p.step,
        member: p.member,
        statistic: p.statistic,
        qualifier: p.qualifier.clone(),
        packing: f.packing.template,
        bitmap: f.bitmap,
        single: f.single,
        parts: f.parts.clone(),
        // the key of the description of its values (`declared_by`, the element of its message, and
        // `array`, its index among the arrays the message declares), and the index of the bitmap
        // that places them, if any
        element: f.declared_by.0,
        array: f.declared_by.1,
        mask: f.mask,
        values: f.packing.values,
        unread: f.reason,
    }
}

/// A grid as the description gives it: its template, shape, scanning mode, Earth and projection.
pub(crate) fn grid_json(g: &Grid) -> J {
    let earth = match g.earth {
        Some(meta::Earth::Sphere(r)) => json!({"radius": r}),
        Some(meta::Earth::Ellipsoid { a, inverse_flattening }) => json!({"a": a, "inverse_flattening": inverse_flattening}),
        None => J::Null,
    };
    let projection = match &g.projection {
        Some(meta::Projection::LatLon { lat0, lon0, dlat, dlon }) => json!({"kind": "latlon", "lat0": lat0, "lon0": lon0, "dlat": dlat, "dlon": dlon}),
        Some(meta::Projection::Rotated { lat0, lon0, dlat, dlon, pole_lat, pole_lon, angle }) =>
            json!({"kind": "rotated", "lat0": lat0, "lon0": lon0, "dlat": dlat, "dlon": dlon, "pole_lat": pole_lat, "pole_lon": pole_lon, "angle": angle}),
        Some(meta::Projection::Gaussian { lon0, dlon, rows }) => json!({"kind": "gaussian", "lon0": lon0, "dlon": dlon, "rows": gaussian_json(rows)}),
        Some(meta::Projection::Polar { lat0, lon0, lad, lov, dx, dy, south }) =>
            json!({"kind": "polar", "lat0": lat0, "lon0": lon0, "lad": lad, "lov": lov, "dx": dx, "dy": dy, "south": south}),
        Some(meta::Projection::Mercator { lat0, lon0, lad, dx, dy }) => json!({"kind": "mercator", "lat0": lat0, "lon0": lon0, "lad": lad, "dx": dx, "dy": dy}),
        Some(meta::Projection::Reduced { rows, lon0, counts }) => {
            let rows = match rows {
                meta::ReducedRows::Gaussian(r) => gaussian_json(r),
                meta::ReducedRows::Regular { lat0, dlat } => json!({"lat0": lat0, "dlat": dlat}),
            };
            json!({"kind": "reduced", "rows": rows, "lon0": lon0, "counts": counts})
        }
        Some(meta::Projection::Unstructured { grid, reference, uuid }) => {
            let hex: String = uuid.iter().map(|x| format!("{x:02x}")).collect();
            json!({"kind": "unstructured", "grid": grid, "reference": reference, "uuid": hex})
        }
        Some(meta::Projection::Lambert { lat0, lon0, lad, lov, dx, dy, latin1, latin2, south }) =>
            json!({"kind": "lambert", "lat0": lat0, "lon0": lon0, "lad": lad, "lov": lov, "dx": dx, "dy": dy, "latin1": latin1, "latin2": latin2, "south": south}),
        None => J::Null,
    };
    json!({"template": g.template, "points": g.points, "nx": g.nx, "ny": g.ny, "scan": g.scan, "earth": earth, "projection": projection})
}

/// A Gaussian grid's rows, as facts.
fn gaussian_json(r: &meta::GaussianRows) -> J {
    json!({"parallels": r.parallels, "first": r.first, "step": r.step})
}

impl StoreParser for Grib {
    /// The caller's limits, which its rules are bound to; its IR is the run's, which the run
    /// limits, and it runs no file parser.
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.rules = rules::bound("grib", limits);
        Ok(())
    }
    fn step(&mut self) -> Res<StoreStep> {
        loop {
            self.asked.clear();
            match self.phase {
                Phase::Probe => {
                    self.phase = Phase::Head;
                    self.batches += 1;
                    return Ok(StoreStep::Probe(index_keys(&self.keys[0].0)));
                }
                Phase::Head => {
                    let size = self.size();
                    self.rules.check("file", rules::env([("size", num(size as f64))]))?;
                    // every index found that is not empty, whole, within the budget max_index
                    let max = self.rules.limit_u64("max_index");
                    for (k, _) in &self.indexes {
                        let n = self.keys[*k].1;
                        if n > max {
                            return Err(Error::over("grib.max_index", format!("{}: an index of {n} bytes is longer than {max}", self.keys[*k].0)));
                        }
                        if n > 0 {
                            self.asked.push((*k, 0, n));
                        }
                    }
                    self.asked.push((0, 0, WALK.min(size)));
                    if size > WALK {
                        self.asked.push((0, size - 4, 4));
                    }
                    self.phase = Phase::Messages;
                }
                Phase::Messages => {
                    if self.listed.is_none() && self.messages.is_empty() && self.pos == 0 {
                        // the first index, in probe order, whose offsets start at 0 and lie within the file
                        let size = self.size();
                        let mut found = None;
                        for (k, b) in &self.indexes {
                            let Some(b) = b.as_deref() else { continue };
                            let listed = index_offsets(b, self.rules.limits()).map_err(|e| json::keyed(e, &self.keys[*k].0))?;
                            if let Some(l) = listed.filter(|l| l.first() == Some(&0) && l.iter().all(|&o| o < size)) {
                                found = Some((*k, l));
                                break;
                            }
                        }
                        (self.used, self.listed) = found.map_or((None, None), |(k, l)| (Some(k), Some(l)));
                    }
                    let need = self.advance_messages()?;
                    if need.is_empty() {
                        let n = self.messages.len();
                        self.rules.check("messages", rules::env([("count", num(n as f64))]))?;
                        self.phase = Phase::Done;
                        return Ok(StoreStep::Done);
                    }
                    let size = self.size();
                    let mut need: Vec<(u64, u64)> = need.into_iter().map(|(o, n)| (o, n.min(size - o))).collect();
                    // walking, a window rather than a head: the messages after it may be in it. A
                    // window is at least the read it stands for, which may be longer (a section
                    // past 64 KiB), or the read never ends
                    if self.listed.is_none() {
                        need = need.into_iter().map(|(o, n)| if n >= HEAD { (o, n.max(WALK).min(size - o)) } else { (o, n) }).collect();
                    }
                    self.asked.extend(need.into_iter().map(|(o, n)| (0, o, n)));
                }
                Phase::Done => return Ok(StoreStep::Done),
            }
            if !self.asked.is_empty() {
                self.batches += 1;
                return Ok(StoreStep::Read(self.asked.clone()));
            }
        }
    }

    fn feed(&mut self, object: usize, offset: u64, data: &[u8]) {
        if object == 0 {
            self.fed.feed(offset, data.to_vec());
        } else if let Some(x) = self.indexes.iter_mut().find(|x| x.0 == object) {
            x.1 = Some(data.to_vec());
        }
    }

    /// Every key it probes is an index file, which a GRIB file may be without
    /// (formats/grib/spec.md §8.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#82-finding-the-messages>).
    fn optional(&self, _key: &str) -> bool {
        true
    }

    fn found(&mut self, key: &str, index: usize, size: Option<u64>) -> Res<Option<u32>> {
        let Some(size) = size else { return Ok(None) };
        let ir = self.ir.as_mut().ok_or_else(|| Error::internal("no IR"))?;
        let mut parent = 0u32;
        let mut from = 0;
        for (at, _) in key.match_indices('/') {
            let (n, x) = key_name(&key[from..at], false);
            parent = ir.struct_(parent, &n, x, 0, None)?;
            from = at + 1;
        }
        let (n, x) = key_name(&key[from..], false);
        let e = ir.object(parent, &n, x, size)?;
        if index != self.keys.len() {
            return Err(Error::internal("a found object out of order"));
        }
        self.keys.push((key.to_string(), size));
        self.elems.push(e);
        self.indexes.push((index, None));
        Ok(Some(e))
    }

    fn ignored(&mut self, keys: &[String]) {
        self.ignored = keys.to_vec();
    }

    fn finish(mut self: Box<Self>) -> crate::error::Res<(Ir, Box<dyn crate::parsed::AnyDescription>)> {
        if self.phase != Phase::Done {
            return Err(Error::internal("the parse is not done"));
        }
        let facts = self.emit()?;
        Ok((self.ir.take().unwrap(), Box::new(facts)))
    }
}

/// A GRIB file's run: zarrified as a store run of the `grib` store format, with its index when
/// one is beside it (formats/grib/spec.md §8
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#8-grib-profile>), never as a
/// file run: `Format::sniff` names it so that a host sends the file to
/// [`crate::run::store::StoreRun`].
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = description::Description;
    /// `GRIB` at byte 0 and edition 2 (`detect`).
    fn detect(&self, head: &[u8]) -> bool {
        detect(head)
    }
    fn parser(&self, _size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::refused("a GRIB file is zarrified as a store run, with its index")
    }
}

/// The parser of the profile's store run (`StoreFormat`; crate::formats).
pub fn store_parser(ir: crate::ir::Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> crate::ir::Res<Box<dyn crate::parse::store::StoreParser>> {
    Ok(Box::new(Grib::new(ir, objects, keys)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`index_offsets`] within the default limits.
    fn offsets(b: &[u8]) -> Option<Vec<u64>> {
        index_offsets(b, &crate::limits::Limits::default()).unwrap()
    }

    #[test]
    fn index_keys_and_offsets() {
        assert_eq!(index_keys("gfs.t00z.pgrb2.0p25.f006"), vec!["gfs.t00z.pgrb2.0p25.f006.idx"]);
        assert_eq!(index_keys("a/b-fc.grib2"), vec!["a/b-fc.grib2.idx", "a/b-fc.index"]);
        assert_eq!(offsets(b"1:0:d=2026102900:PRMSL:mean sea level:6 hour fcst:\n2:1003:d=x\n"), Some(vec![0, 1003]));
        assert_eq!(offsets(b"{\"_offset\": 10, \"_length\": 5}\n{\"_offset\": 0, \"_length\": 10}\n"), Some(vec![0, 10]));
        assert_eq!(offsets(b"1:0:d=x\n2.1:50:d=x\n2.2:50:d=x\n3:90:d=x\n"), Some(vec![0, 50, 90]));
        assert_eq!(offsets(b"not an index"), None);
        // a line with a number not finite in binary64, or serde_json's number token: no index
        assert_eq!(offsets(b"{\"_offset\": 0, \"x\": 1e400}\n"), None);
        assert_eq!(offsets(b"{\"_offset\": 0, \"x\": {\"$serde_json::private::Number\": \"1\"}}\n"), None);
        // an exponent of -0 is a number
        assert_eq!(offsets(b"{\"_offset\": 7, \"x\": 1e-0}\n"), Some(vec![7]));
        // a line as deep as it nests within `json_depth`, past serde_json's 128 levels too
        let deep = |n: usize| format!("{{\"_offset\": 0, \"x\": {}1{}}}\n", "[".repeat(n), "]".repeat(n)).into_bytes();
        assert_eq!(offsets(&deep(200)), Some(vec![0]));
        let raised = crate::limits::Limits::new([("json_depth", 1 << 20)]).unwrap();
        assert_eq!(index_offsets(&deep(5_000), &raised).unwrap(), Some(vec![0]));
    }

    #[test]
    fn an_index_line_past_json_depth_refuses() {
        let line = format!("{{\"_offset\": 0, \"x\": {}1{}}}\n", "[".repeat(300), "]".repeat(300));
        assert_eq!(index_offsets(line.as_bytes(), &crate::limits::Limits::default()),
                   Err(Error::over("json_depth", "JSON nests more than 256 deep")));
    }

    /// A line nested deeper than `json_depth` refuses, naming the limit, whatever else it holds
    /// before the depth: an integer of 400 digits, whose binary64 value is not finite. Raised, the
    /// line is no index's, as a line with a number not finite in binary64 is not.
    #[test]
    fn an_index_line_past_json_depth_refuses_whatever_else_it_holds() {
        std::thread::Builder::new().stack_size(2 << 20).spawn(|| {
            let line = format!("{{\"_offset\": 0, \"big\": 1{}, \"x\": {}1{}}}\n", "0".repeat(400), "[".repeat(20_000), "]".repeat(20_000));
            assert_eq!(index_offsets(line.as_bytes(), &crate::limits::Limits::default()),
                       Err(Error::over("json_depth", "JSON nests more than 256 deep")));
            let raised = crate::limits::Limits::new([("json_depth", 1 << 62)]).unwrap();
            assert_eq!(index_offsets(line.as_bytes(), &raised), Ok(None));
        }).unwrap().join().unwrap();
    }
}

/// The profile's store run: the format (`crate::formats::Store`).
pub struct Store;

impl crate::formats::Store for Store {
    type Description = description::Description;
    fn parser(&self, ir: crate::ir::Ir, objects: Vec<u32>, keys: &[(String, u64)])
              -> crate::ir::Res<Box<dyn crate::parse::store::StoreParser>> {
        store_parser(ir, objects, keys)
    }
}
