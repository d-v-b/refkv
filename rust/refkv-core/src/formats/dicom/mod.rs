//! A sans-IO parser of DICOM Part 10 files into the IR (formats/dicom/spec.md): it never
//! reads; it asks for batches of ranges (`step`), is given their bytes (`feed`), and holds
//! them until it is done.
//!
//! Rounds: (1) the first 64 KiB; (2) the **scan** of the File Meta Information and the
//! dataset to Pixel Data, in windows that double from 64 KiB to 16 MiB while the walk keeps
//! to the bytes after the last one, skipping values of more than 64 KiB that are not
//! sequences; (3) the profile (formats/dicom/spec.md §7
//! <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#7-dicom-profile>), which
//! checks the schema (`src/formats/dicom/schema.json`) and reads the pixel data's structure: the Basic
//! Offset Table, then the frames' item headers an Extended Offset Table names (one batch), or
//! the fragments' item headers, those the Basic Offset Table predicts in one batch; then the
//! frames' first two bytes for a JPEG with three samples, or a lossless JPEG frame's markers
//! up to its first SOS, from its first 512 bytes, as a JPEG-LS frame's are, or an RLE frame's
//! header, or a JPEG 2000 or HTJ2K frame's SIZ; (4) the scan of the elements after
//! Pixel Data; then the root's source metadata (`json.rs`) and the IR are built from what
//! was read.

use crate::error::Error;

pub mod description;
pub mod elements;
pub mod json;
mod stored;

use crate::infra::fed::Word;
use crate::ir::*;
use crate::parse::step::Step;
use crate::rules::{self, Bound, Rules, Vars, flag, num, text};
use crate::parse::sans;
use crate::infra::text::{is_decimal, latin1};
use description::{Attributes, Description, Elements, Eot, Nested, PixelData, Span, Structure};
use elements::*;
use json::{dictionary_vr, is_integer, is_text, numeric, Pixel, Translator, EOT_TAGS, MAX_TEXT, PADDING};
use crate::stored_type::{Order, StoredType};
use serde_json::{json, Value as J};
use std::collections::{HashMap, HashSet};

const FIRST: u64 = 1 << 16;
const MAX_WINDOW: u64 = 1 << 24;
/// The bytes of a lossless JPEG frame read at once for its markers up to the first SOS, which
/// writers keep within a few hundred bytes (more are read when they are not).
const LOSSLESS_HEAD: u64 = 512;
/// The bytes of an RLE frame's header read: its number of segments and first offset.
const RLE_HEAD: u64 = 8;
/// The most bytes of an element the IR holds (the view shows at most 1024).
const HOLD: u64 = 1 << 10;
/// The most times the root's translation and the IR's walk, which the scan prepares, start
/// again for bytes they missed (each start walks the whole dataset again). The scan and
/// the profile need no such bound: each of their rounds asks for bytes not yet fed, and
/// `step` fails when a range asked for was not fed.
const MAX_RETRIES: u32 = 64;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Start,
    Scan,
    Profile,
    After,
    Translate,
    Done,
}

// ---- the scan: the bytes the walks will need, read in windows

#[derive(Clone, Debug)]
enum Frame {
    Meta { pos: u64 },
    Data { pos: u64, end: u64, defined: bool, enc: Enc, depth: u32, top: bool, after: bool },
    Seq { pos: u64, end: Option<u64>, limit: u64, enc: Enc, depth: u32 },
    Frag { pos: u64, limit: u64, little: bool },
}

struct Slot {
    f: Frame,
    /// a sequence of defined length: a structure that breaks a rule inside it is its bytes
    tolerant: bool,
    /// its parent goes on where it ends
    resume: bool,
}

enum Act {
    Next,
    Push(Slot),
    Complete(u64),
    Stop,
}

/// Whether an element of defined length may be a sequence that the walks enter, and in which
/// encoding (formats/dicom/spec.md §5
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#5-source-metadata>).
fn sequence_encoding(el: &El, enc: Enc) -> Option<Enc> {
    if !enc.explicit || el.vr_is("UN") {
        (dictionary_vr(el.tag) == Some("SQ")).then_some(if enc.explicit { IMPLICIT_LE } else { enc })
    } else {
        el.vr_is("SQ").then_some(enc)
    }
}

/// The first string value of a value: split at 5C, without leading and trailing 20 and 00.
fn first_string(v: &[u8]) -> &[u8] {
    let p = v.split(|&c| c == b'\\').next().unwrap_or(&[]);
    let mut s = 0;
    let mut e = p.len();
    while e > s && (p[e - 1] == b' ' || p[e - 1] == 0) {
        e -= 1;
    }
    while s < e && (p[s] == b' ' || p[s] == 0) {
        s += 1;
    }
    &p[s..e]
}

/// A transfer syntax's (encoding, codec), from the schema's table.
pub fn syntax(rules: &Rules, uid: &[u8]) -> Option<(Enc, &'static str)> {
    let s = rules.table("syntaxes").get(latin1(uid))?;
    let codec = match s["codec"].as_str()? {
        "jpeg" => "jpeg",
        "ljpeg" => "ljpeg",
        "jpeg2k" => "jpeg2k",
        "dicomrle" => "dicomrle",
        "jpegls" => "jpegls",
        "htj2k" => "htj2k",
        _ => "native",
    };
    Some((Enc { explicit: s["explicit"].as_bool()?, little: s["little"].as_bool()? }, codec))
}

// ---- the profile's attributes (formats/dicom/spec.md §2.2
// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#22-attributes>)

struct Vals<'a> {
    b: &'a Bytes,
    ds: Option<&'a Dataset>,
    rules: &'a Bound,
}

impl<'a> Vals<'a> {
    fn element(&self, tag: u32, vr: &str) -> R<Option<El>> {
        let Some(w) = self.ds.and_then(|d| d.get(&tag)) else { return Ok(None) };
        let el = w.el;
        if el.length == 0 {
            return Ok(None);
        }
        let mut env = rules::env([
            ("tag", text(&tag_name(tag))),
            ("vr", el.vr.map(|v| text(vr_str(&v))).unwrap_or(crate::expr::V::Absent)),
            ("expected", text(vr)),
            ("undefined", flag(el.undefined())),
        ]);
        check(&self.rules, "attribute", &mut env)?;
        Ok(Some(el))
    }

    fn whole(&self, el: &El, n: u64) -> R<()> {
        let mut env = rules::env([("tag", text(&tag_name(el.tag))), ("whole", flag(el.length as u64 % n == 0)), ("n", num(n as f64))]);
        check(&self.rules, "whole_values", &mut env)
    }

    fn integer(&self, tag: u32, vr: &str) -> R<Option<u64>> {
        let Some(el) = self.element(tag, vr)? else { return Ok(None) };
        if vr == "US" {
            self.whole(&el, 2)?;
            Ok(Some(self.b.u16(el.value, el.little)? as u64))
        } else {
            self.whole(&el, 4)?;
            Ok(Some(self.b.u32(el.value, el.little)? as u64))
        }
    }

    /// A lookup table descriptor (formats/dicom/spec.md §4.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#41-the-palette>): its first
    /// three values, of VR US or SS, the second signed for SS; None when it has fewer.
    fn descriptor(&self, tag: u32) -> R<Option<[i64; 3]>> {
        let vr = if self.ds.and_then(|d| d.get(&tag)).is_some_and(|w| w.el.vr_is("SS")) { "SS" } else { "US" };
        let Some(el) = self.element(tag, vr)? else { return Ok(None) };
        self.whole(&el, 2)?;
        if el.length < 6 {
            return Ok(None);
        }
        let at = |k: u64| self.b.u16(el.value + 2 * k, el.little);
        let first = if vr == "SS" { at(1)? as i16 as i64 } else { at(1)? as i64 };
        Ok(Some([at(0)? as i64, first, at(2)? as i64]))
    }

    /// A lookup table's element, of VR OW or OB.
    fn table(&self, tag: u32) -> R<Option<El>> {
        let vr = if self.ds.and_then(|d| d.get(&tag)).is_some_and(|w| w.el.vr_is("OB")) { "OB" } else { "OW" };
        self.element(tag, vr)
    }

    fn integers64(&self, tag: u32) -> R<Option<Vec<u64>>> {
        let Some(el) = self.element(tag, "OV")? else { return Ok(None) };
        self.whole(&el, 8)?;
        let raw = self.b.get(el.value, el.length as u64)?;
        let v: Vec<u64> = raw
            .chunks(8)
            .map(|c| u64::at(c, 0, el.little))
            .collect();
        let largest = v.iter().copied().max().unwrap_or(0);
        let mut env = rules::env([("tag", text(&tag_name(tag))), ("largest", num(largest as f64))]);
        // the comparison as integers: an f64 rounds 2^53 down to 2^53 - 1 + 1 alike
        if largest > (1u64 << 53) - 1 {
            env.insert("largest", num(f64::INFINITY));
        }
        check(&self.rules, "integers64", &mut env)?;
        Ok(Some(v))
    }

    fn tag(&self, tag: u32) -> R<Option<u32>> {
        let Some(el) = self.element(tag, "AT")? else { return Ok(None) };
        self.whole(&el, 4)?;
        Ok(Some((self.b.u16(el.value, el.little)? as u32) << 16 | self.b.u16(el.value + 2, el.little)? as u32))
    }

    fn strings(&self, tag: u32, vr: &str) -> R<Option<Vec<&'a [u8]>>> {
        let Some(el) = self.element(tag, vr)? else { return Ok(None) };
        let raw = self.b.get(el.value, el.length as u64)?;
        Ok(Some(raw.split(|&c| c == b'\\').map(|p| first_string(p)).collect()))
    }

    fn string(&self, tag: u32, vr: &str) -> R<Option<&'a [u8]>> {
        Ok(self.strings(tag, vr)?.map(|v| v[0]))
    }

    /// Number of Frames: its integer, or +-infinity past 16 digits.
    fn integer_string(&self, tag: u32) -> R<Option<f64>> {
        let Some(value) = self.string(tag, "IS")? else { return Ok(None) };
        let mut env = rules::env([
            ("tag", text(&tag_name(tag))),
            ("value", text(&format!("b'{}'", value.escape_ascii()))),
            ("integer", flag(is_integer(value))),
        ]);
        check(&self.rules, "integer_string", &mut env)?;
        let negative = value[0] == b'-';
        let digits = std::str::from_utf8(value).unwrap().trim_start_matches(['+', '-']).trim_start_matches('0');
        let m = if digits.len() > 16 { f64::INFINITY } else if digits.is_empty() { 0.0 } else { digits.parse::<u64>().unwrap() as f64 };
        Ok(Some(if negative { -m } else { m }))
    }

    fn decimals(&self, tag: u32) -> R<Option<Vec<Option<f64>>>> {
        let Some(values) = self.strings(tag, "DS")? else { return Ok(None) };
        Ok(Some(
            values
                .iter()
                .map(|v| {
                    if !is_decimal(v) {
                        return None;
                    }
                    std::str::from_utf8(v).ok()?.parse::<f64>().ok().filter(|x| x.is_finite())
                })
                .collect(),
        ))
    }
}

fn check<'a>(rules: &'a Bound, role: &str, env: &mut Vars<'a>) -> R<()> {
    rules.check(role, env).map_err(Fail::Reject)
}

fn opt(v: Option<u64>) -> crate::expr::V {
    v.map(|x| num(x as f64)).unwrap_or(crate::expr::V::Absent)
}

/// The image and its pixel data's layout, as the profile reads them.
#[derive(Clone, Debug)]
/// A PALETTE COLOR image's lookup tables (formats/dicom/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#41-the-palette>).
pub struct Palette {
    pub entries: u64,
    pub first_mapped: i64,
    pub bits: u64,
    /// the bytes of an entry
    pub cell: u64,
    /// the red, green and blue tables' first bytes
    pub tables: [u64; 3],
    /// the red, green and blue tables' elements
    pub els: [El; 3],
}

/// The stored type of a sample of `bits` bits, Bits Allocated (formats/dicom/stored-arrays.md
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/stored-arrays.md>): an integer, signed
/// where Pixel Representation is 1, in the byte order `order` where it has more than 8 bits. None
/// for a size the profile does not read, and for a signed sample of 1 bit, which it does not read
/// either: of Bits Allocated 1, Pixel Representation must be 0 (formats/dicom/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#3-the-image>).
pub fn sample_type(bits: u64, signed: bool, order: Order) -> Option<StoredType> {
    match (bits, signed) {
        (1, true) => None,
        (1 | 8 | 16 | 32, _) => StoredType::int(bits, signed, Some(order)),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct Image {
    pub start: u64,
    pub enc: Enc,
    pub codec: &'static str,
    pub syntax: String,
    pub pixel: El,
    pub spp: u64,
    pub planar_native: bool,
    pub n: u64,
    /// whether the dataset has a Number of Frames, which declares the frames' axis
    pub frames_declared: bool,
    pub rows: u64,
    pub columns: u64,
    pub bits_allocated: u64,
    pub bits_stored: u64,
    pub signed: bool,
    pub photometric: String,
    pub eot: Option<Vec<u64>>,
    pub eotl: Option<Vec<u64>>,
    pub palette: Option<Palette>,
    /// the attributes the profile reads of the image, as it reads them (the description's
    /// `attributes`)
    pub read: Attributes,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    /// where Pixel Data ends
    pub end: u64,
    /// native: a stored element's size, a frame's, or for 1-bit frames that do not all start on
    /// a byte the whole data's (formats/dicom/spec.md §7.5
    /// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>)
    pub frame_size: u64,
    /// native: the stored elements, the frames, or that one
    pub stored: u64,
    /// native: the bytes past the frames, (offset, length)
    pub extra: Option<(u64, u64)>,
    /// encapsulated: the items (item offset, data offset, data length), the Basic Offset
    /// Table's first; where the sequence's delimiter is
    pub items: Vec<(u64, u64, u32)>,
    pub delimiter: Option<u64>,
    /// the fragments of frame f are bounds[f]..bounds[f + 1] (after the Basic Offset Table)
    pub bounds: Vec<u64>,
    /// Extended Offset Table: the frames' (offset, length) of their data, whether their
    /// item headers precede them, and the members of the bytes between their items
    pub eot: Option<(Vec<(u64, u64)>, bool, Vec<(u64, u64)>)>,
    pub offset_table: bool,
    pub multiple: bool,
}

/// The fragment walk of the top-level Pixel Data, kept across rounds.
#[derive(Default)]
struct Chain {
    pos: u64,
    items: Vec<(u64, u64, u32)>,
    end: Option<u64>,
}

pub struct Dicom {
    size: u64,
    phase: Phase,
    b: Bytes,
    rules: Bound,
    stack: Vec<Slot>,
    syntax: Option<Vec<u8>>,
    top_tags: HashSet<u32>,
    window: u64,
    last_end: u64,
    want: Vec<(u64, u64)>,
    /// the last batch asked for: each must be fed before the next step
    asked: Vec<(u64, u64)>,
    image: Option<Image>,
    layout: Option<Layout>,
    chain: Option<Chain>,
    retries: u32,
    pub ir: Ir,
    facts: Option<Description>,
    /// what the parse asked for
    pub counts: sans::Asked,
    pub held_max: u64,
}

/// The DICOM model's rules, for what no caller's limit reaches: its tables and roles. A check is
/// of the rules bound to the caller's limits (`rules::bound`).
pub fn rules() -> &'static Rules {
    rules::of("dicom")
}

impl Dicom {
    pub fn new(size: u64) -> Self {
        Dicom {
            size,
            phase: Phase::Start,
            b: Bytes::new(size),
            rules: rules::defaults("dicom"),
            stack: Vec::new(),
            syntax: None,
            top_tags: HashSet::new(),
            window: FIRST,
            last_end: 0,
            want: Vec::new(),
            asked: Vec::new(),
            image: None,
            layout: None,
            chain: None,
            retries: 0,
            ir: Ir::new(size),
            facts: None,
            counts: sans::Asked::default(),
            held_max: 0,
        }
    }

    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        self.b.feed(offset, data);
        self.held_max = self.held_max.max(self.b.held());
    }

    fn ask(&mut self, r: Vec<(u64, u64)>) -> Step {
        let step = self.counts.ask(r);
        if let Step::Read(r) = &step {
            self.asked = r.clone();
        }
        step
    }

    /// A window at `o` for a walk that missed `n` bytes there: doubling while the walk
    /// keeps to the bytes after the last window.
    fn window_at(&mut self, o: u64, n: u64) -> (u64, u64) {
        self.window = if o == self.last_end { (self.window * 2).min(MAX_WINDOW) } else { FIRST };
        let end = (o + n.max(self.window)).min(self.size);
        self.last_end = end;
        (o, end - o)
    }

    /// Asks for what a walk missed (and what it said it will want), or fails.
    fn missed(&mut self, o: u64, n: u64) -> crate::error::Res<Step> {
        if self.phase == Phase::Translate {
            self.retries += 1;
            if self.retries > MAX_RETRIES {
                return Err(Error::internal("the DICOM parser asked for bytes too many times"));
            }
        }
        let mut r = std::mem::take(&mut self.want);
        if !self.b.has(o, n) && o.saturating_add(n) <= self.size {
            let w = self.window_at(o, n);
            r.push(w);
        }
        r.retain(|&(a, m)| !self.b.has(a, m));
        if r.is_empty() {
            return Err(Error::internal(format!("the DICOM parser missed bytes it was fed ({o}, {n})")));
        }
        Ok(self.ask(r))
    }

    pub fn step(&mut self) -> crate::error::Res<Step> {
        // every range asked for was fed: so each round reads bytes not yet fed, and ends
        if let Some(&(o, n)) = self.asked.iter().find(|&&(o, n)| !self.b.has(o, n)) {
            return Err(Error::internal(format!("the range ({o}, {n}) was asked for and not fed")));
        }
        self.asked.clear();
        loop {
            match self.phase {
                Phase::Start => {
                    let mut env = rules::env([("size", num(self.size as f64)), ("magic", flag(true))]);
                    if self.size < 132 {
                        check(&self.rules, "file", &mut env).map_err(fail_text)?;
                    }
                    self.phase = Phase::Scan;
                    self.stack.push(Slot { f: Frame::Meta { pos: 132 }, tolerant: false, resume: false });
                    self.last_end = FIRST.min(self.size);
                    return Ok(self.ask(vec![(0, FIRST.min(self.size))]));
                }
                Phase::Scan | Phase::After => match self.scan() {
                    Err(Fail::Miss(o, n)) => return self.missed(o, n),
                    Err(Fail::Reject(m) | Fail::Hard(m)) => return Err(m),
                    Ok(()) => {
                        self.phase = if self.phase == Phase::Scan { Phase::Profile } else { Phase::Translate };
                    }
                },
                Phase::Profile => match self.profile() {
                    Err(Fail::Miss(o, n)) => return self.missed(o, n),
                    Err(Fail::Reject(m) | Fail::Hard(m)) => return Err(m),
                    Ok(()) => {
                        let lay = self.layout.as_ref().unwrap();
                        let enc = self.image.as_ref().unwrap().enc;
                        self.stack.push(Slot {
                            f: Frame::Data { pos: lay.end, end: self.size, defined: false, enc, depth: 0, top: true, after: true },
                            tolerant: false,
                            resume: false,
                        });
                        self.phase = Phase::After;
                    }
                },
                Phase::Translate => {
                    let mark = self.ir.mark();
                    match self.build() {
                        Err(Fail::Miss(o, n)) => {
                            self.ir.rollback(mark);
                            return self.missed(o, n);
                        }
                        Err(Fail::Reject(m) | Fail::Hard(m)) => return Err(m),
                        Ok(()) => {
                            self.phase = Phase::Done;
                            return Ok(Step::Done);
                        }
                    }
                }
                Phase::Done => return Ok(Step::Done),
            }
        }
    }

    // ---- the scan

    fn scan(&mut self) -> R<()> {
        loop {
            let Some(slot) = self.stack.last() else { return Ok(()) };
            let f = slot.f.clone();
            let act = match self.scan_one(&f) {
                Ok(a) => a,
                Err(Fail::Reject(_)) => {
                    // back to the sequence of defined length the failure is inside, if any
                    loop {
                        match self.stack.pop() {
                            Some(s) if s.tolerant => break,
                            Some(_) => {}
                            None => return Ok(()),
                        }
                    }
                    continue;
                }
                Err(m) => return Err(m),
            };
            match act {
                Act::Next => {}
                Act::Push(s) => self.stack.push(s),
                Act::Complete(p) => {
                    let s = self.stack.pop().unwrap();
                    if s.resume {
                        if let Some(parent) = self.stack.last_mut() {
                            match &mut parent.f {
                                Frame::Data { pos, .. } | Frame::Seq { pos, .. } => *pos = p,
                                _ => {}
                            }
                        }
                    }
                }
                Act::Stop => {
                    self.stack.clear();
                    return Ok(());
                }
            }
        }
    }

    fn set_pos(&mut self, p: u64) {
        match &mut self.stack.last_mut().unwrap().f {
            Frame::Meta { pos } | Frame::Data { pos, .. } | Frame::Seq { pos, .. } | Frame::Frag { pos, .. } => *pos = p,
        }
    }

    fn scan_one(&mut self, f: &Frame) -> R<Act> {
        let size = self.size;
        match *f {
            Frame::Meta { pos } => {
                if pos + 2 > size || self.b.u16(pos, true)? != 2 {
                    let Some((enc, _)) = self.syntax.as_deref().and_then(|s| syntax(rules(), s)) else { return Ok(Act::Stop) };
                    self.stack.pop();
                    return Ok(Act::Push(Slot {
                        f: Frame::Data { pos, end: size, defined: false, enc, depth: 0, top: true, after: false },
                        tolerant: false,
                        resume: false,
                    }));
                }
                let el = self.b.header(pos, size, EXPLICIT_LE)?;
                if el.undefined() || el.end() > size {
                    return Ok(Act::Stop);
                }
                if el.length as u64 <= MAX_TEXT {
                    let v = self.b.get(el.value, el.length as u64)?;
                    if el.tag == 0x0002_0010 && self.syntax.is_none() {
                        self.syntax = Some(first_string(v).to_vec());
                    }
                }
                self.set_pos(el.end());
                Ok(Act::Next)
            }
            Frame::Data { pos, end, defined, enc, depth, top, after } => {
                if defined && pos == end {
                    return Ok(Act::Complete(pos));
                }
                if pos >= end {
                    return Ok(Act::Stop);
                }
                let el = match self.b.header(pos, end, enc) {
                    Err(Fail::Reject(_)) if after => return Ok(Act::Stop),
                    r => r?,
                };
                if el.tag >> 16 == 0xFFFE {
                    if el.tag == ITEM_END && !defined && !top && el.length == 0 {
                        return Ok(Act::Complete(el.value));
                    }
                    return if top { Ok(Act::Stop) } else { reject("unexpected item tag") };
                }
                if top && !after && el.tag == PIXEL_DATA {
                    self.top_tags.insert(el.tag);
                    return Ok(Act::Stop);
                }
                if after && self.top_tags.contains(&el.tag) {
                    return Ok(Act::Stop);
                }
                if el.undefined() {
                    if enc.explicit && !el.vr_is("SQ") && !el.vr_is("UN") && !(el.tag == PIXEL_DATA && (el.vr_is("OB") || el.vr_is("OW"))) {
                        return reject("undefined length");
                    }
                    if top {
                        self.top_tags.insert(el.tag);
                    }
                    let f = if el.tag == PIXEL_DATA {
                        Frame::Frag { pos: el.value, limit: end, little: enc.little }
                    } else {
                        let inner = if el.vr_is("UN") { IMPLICIT_LE } else { enc };
                        Frame::Seq { pos: el.value, end: None, limit: end, enc: inner, depth }
                    };
                    return Ok(Act::Push(Slot { f, tolerant: false, resume: true }));
                }
                if el.end() > end {
                    return reject("past its container");
                }
                let n = el.length as u64;
                let inner = sequence_encoding(&el, enc);
                if inner.is_none() && (n <= MAX_TEXT || (top && EOT_TAGS.contains(&el.tag))) {
                    self.b.get(el.value, n)?;
                }
                if top {
                    self.top_tags.insert(el.tag);
                }
                self.set_pos(el.end());
                match inner {
                    Some(inner) if n > 0 => Ok(Act::Push(Slot {
                        f: Frame::Seq { pos: el.value, end: Some(el.end()), limit: end, enc: inner, depth },
                        tolerant: true,
                        resume: false,
                    })),
                    _ => Ok(Act::Next),
                }
            }
            Frame::Seq { pos, end, limit, enc, depth } => {
                let container = end.unwrap_or(limit);
                if end == Some(pos) {
                    return Ok(Act::Complete(pos));
                }
                let el = self.b.header(pos, container, enc)?;
                if end.is_none() && el.tag == SEQUENCE_END && el.length == 0 {
                    return Ok(Act::Complete(el.value));
                }
                // within a sequence of defined length, or after Pixel Data, whose failure the scan
                // reads around, the fixed levels; else the caller's, which the profile's walk
                // refuses the input past
                let soft = self.stack.iter().any(|s| s.tolerant || matches!(s.f, Frame::Data { after: true, .. }));
                let most = if soft { SOFT_DEPTH } else { most_depth(&self.rules) };
                if soft && el.tag == ITEM {
                    soft_past(depth, most_depth(&self.rules))?;
                }
                if el.tag != ITEM || depth >= most {
                    return reject("expected an item");
                }
                if el.undefined() {
                    return Ok(Act::Push(Slot {
                        f: Frame::Data { pos: el.value, end: container, defined: false, enc, depth: depth + 1, top: false, after: false },
                        tolerant: false,
                        resume: true,
                    }));
                }
                if el.end() > container {
                    return reject("past its container");
                }
                self.set_pos(el.end());
                Ok(Act::Push(Slot {
                    f: Frame::Data { pos: el.value, end: el.end(), defined: true, enc, depth: depth + 1, top: false, after: false },
                    tolerant: false,
                    resume: false,
                }))
            }
            Frame::Frag { pos, limit, little } => match fragment(&self.b, pos, limit, little)? {
                Frag::End(e) => Ok(Act::Complete(e)),
                Frag::Item(n) => {
                    self.set_pos(pos + 8 + n as u64);
                    Ok(Act::Next)
                }
            },
        }
    }

    // ---- the profile (formats/dicom/spec.md §7
    // <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#7-dicom-profile>)

    fn profile(&mut self) -> R<()> {
        if self.image.is_none() {
            self.image = Some(self.attributes()?);
        }
        let img = self.image.clone().unwrap();
        let layout = self.pixel_layout(&img)?;
        self.frames_check(&img, &layout)?;
        self.layout = Some(layout);
        Ok(())
    }

    fn attributes(&self) -> R<Image> {
        let b = &self.b;
        let size = self.size;
        let r = &self.rules;
        let magic = size >= 132 && b.get(128, 4)? == b"DICM";
        check(r, "file", &mut rules::env([("size", num(size as f64)), ("magic", flag(magic))]))?;
        let walker = Walker { b, depth: most_depth(r) };
        let (meta, start) = walker.meta()?;
        let uid = Vals { b, ds: Some(&meta), rules: r }.string(0x0002_0010, "UI")?;
        check(r, "transfer_syntax", &mut rules::env([("syntax", uid.map(|u| text(&latin1(u))).unwrap_or(crate::expr::V::Absent))]))?;
        let (enc, codec) = syntax(rules(), uid.unwrap()).unwrap();
        let (top, _) = walker.dataset(start, size, false, enc, 0, true)?;
        let pixel = top[&PIXEL_DATA].el;
        let measures = top
            .get(&0x5200_9229)
            .and_then(|s| s.items.as_ref())
            .and_then(|i| i.first())
            .and_then(|i| i.get(&0x0028_9110))
            .and_then(|p| p.items.as_ref())
            .and_then(|i| i.first());
        let v = Vals { b, ds: Some(&top), rules: r };
        let m = Vals { b, ds: measures, rules: r };
        let sop_class = v.string(0x0008_0016, "UI")?;
        let organization = v.string(0x0020_9311, "CS")?;
        let spp = v.integer(0x0028_0002, "US")?;
        let photometric = v.string(0x0028_0004, "CS")?;
        let planar = v.integer(0x0028_0006, "US")?;
        let frames = v.integer_string(0x0028_0008)?;
        let rows = v.integer(0x0028_0010, "US")?;
        let columns = v.integer(0x0028_0011, "US")?;
        let bits_allocated = v.integer(0x0028_0100, "US")?;
        let bits_stored = v.integer(0x0028_0101, "US")?;
        let high_bit = v.integer(0x0028_0102, "US")?;
        let representation = v.integer(0x0028_0103, "US")?;
        let center = v.decimals(0x0028_1050)?;
        let width = v.decimals(0x0028_1051)?;
        let intercept = v.decimals(0x0028_1052)?;
        let slope = v.decimals(0x0028_1053)?;
        let total_columns = v.integer(0x0048_0006, "UL")?;
        let total_rows = v.integer(0x0048_0007, "UL")?;
        let optical_paths = v.integer(0x0048_0302, "UL")?;
        let focal_planes = v.integer(0x0048_0303, "UL")?;
        let eot = v.integers64(0x7FE0_0001)?;
        let eotl = v.integers64(0x7FE0_0002)?;
        let increment = v.tag(0x0028_0009)?;
        let frame_time = v.decimals(0x0018_1063)?;
        check(r, "pixel_vr", &mut rules::env([("vr", pixel.vr.map(|x| text(vr_str(&x))).unwrap_or(crate::expr::V::Absent))]))?;
        let mut fg = Vec::new();
        for tag in [0x0028_0030, 0x0018_0088] {
            let in_item = m.decimals(tag)?;
            let at_top = v.decimals(tag)?;
            fg.push(in_item.or(at_top));
        }

        // the attributes as the profile reads them (the description's `attributes`, formats/dicom/spec.md §7.8
        // <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#78-the-description>)
        let texts = |v: Option<&[u8]>| v.map(latin1);
        let mut fg = fg.into_iter();
        let read = Attributes {
            sop_class_uid: texts(sop_class), dimension_organization_type: texts(organization),
            samples_per_pixel: spp, photometric_interpretation: texts(photometric), planar_configuration: planar,
            number_of_frames: frames, rows, columns,
            bits_allocated, bits_stored, high_bit, pixel_representation: representation,
            window_center: center, window_width: width, rescale_intercept: intercept, rescale_slope: slope,
            total_pixel_matrix_columns: total_columns, total_pixel_matrix_rows: total_rows,
            number_of_optical_paths: optical_paths, total_pixel_matrix_focal_planes: focal_planes,
            frame_increment_pointer: increment.map(tag_key), frame_time,
            pixel_spacing: fg.next().flatten(), spacing_between_slices: fg.next().flatten(),
        };

        // formats/dicom/spec.md §3 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#3-the-image>
        let n = frames.unwrap_or(1.0);
        let key = format!("{codec}/{}", spp.map(|s| s.to_string()).unwrap_or_default());
        let mut env = rules::env([
            ("spp", opt(spp)),
            ("photometric", photometric.map(|p| text(&latin1(p))).unwrap_or(crate::expr::V::Absent)),
            ("rows", opt(rows)),
            ("columns", opt(columns)),
            ("bits_allocated", opt(bits_allocated)),
            ("bits_stored", opt(bits_stored)),
            ("representation", opt(representation)),
            ("planar", opt(planar)),
            ("n", num(n)),
            ("high_bit", opt(high_bit)),
            ("codec", text(codec)),
        ]);
        env.insert("key", text(&key));
        check(r, "image", &mut env)?;
        let palette = if photometric == Some(b"PALETTE COLOR".as_slice()) { palette_tables(&v, bits_allocated.unwrap())? } else { None };
        let (spp, rows, columns) = (spp.unwrap(), rows.unwrap(), columns.unwrap());
        let (bits_allocated, bits_stored, representation) = (bits_allocated.unwrap(), bits_stored.unwrap(), representation.unwrap());
        let photometric = latin1(photometric.unwrap());
        let n = n as u64;
        let whole_slide = sop_class.is_some_and(|s| s == self.rules.table("whole_slide").as_str().unwrap().as_bytes());
        if whole_slide {
            let across = total_columns.map(|w| w.div_ceil(columns));
            let down = total_rows.map(|h| h.div_ceil(rows));
            let tiles = across.zip(down).is_some_and(|(a, d)| (a as u128) * (d as u128) == n as u128);
            let mut env = rules::env([
                ("organization", organization.map(|o| text(&latin1(o))).unwrap_or(crate::expr::V::Absent)),
                ("width", opt(total_columns)),
                ("height", opt(total_rows)),
                ("optical_paths", opt(optical_paths)),
                ("focal_planes", opt(focal_planes)),
                ("n", num(n as f64)),
                ("across", opt(across)),
                ("down", opt(down)),
                ("tiles", flag(tiles)),
                ("bits_allocated", num(bits_allocated as f64)),
            ]);
            check(r, "whole_slide", &mut env)?;
        }

        Ok(Image {
            start,
            enc,
            codec,
            syntax: latin1(uid.unwrap()),
            pixel,
            spp,
            planar_native: codec == "native" && spp == 3 && planar == Some(1),
            n,
            frames_declared: frames.is_some(),
            rows,
            columns,
            bits_allocated,
            bits_stored,
            signed: representation == 1,
            photometric,
            eot,
            eotl,
            palette,
            read,
        })
    }

    /// The pixel data's layout (formats/dicom/spec.md §7.5
    /// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>).
    fn pixel_layout(&mut self, img: &Image) -> R<Layout> {
        let r = &self.rules;
        let size = self.size;
        let pixel = img.pixel;
        let n = img.n;
        let frame_bits = img.rows * img.columns * img.spp * img.bits_allocated;
        let frame_size = frame_bits.div_ceil(8);
        let mut lay = Layout { frame_size, stored: n, ..Default::default() };
        if img.codec == "native" {
            let within = !pixel.undefined() && pixel.end() <= size;
            // 1-bit frames follow each other without padding: when one does not start on a byte,
            // the frames are not cut apart
            let whole = img.bits_allocated == 1 && !frame_bits.is_multiple_of(8);
            let needed = if whole { (n as u128 * frame_bits as u128).div_ceil(8) } else { n as u128 * frame_size as u128 };
            let enough = pixel.length as u128 >= needed;
            let mut env = rules::env([
                ("undefined", flag(pixel.undefined())),
                ("within", flag(within)),
                ("length", num(pixel.length as f64)),
                ("size", num(size as f64)),
                ("n", num(n as f64)),
                ("frame_size", num(frame_size as f64)),
                ("enough", flag(enough)),
                ("ow8_big", flag(!img.enc.little && img.bits_allocated == 8 && pixel.vr_is("OW"))),
                ("ow1_big", flag(!img.enc.little && img.bits_allocated == 1 && pixel.vr_is("OW"))),
            ]);
            check(r, "native", &mut env)?;
            lay.end = pixel.end();
            let needed = needed as u64;
            if whole {
                lay.frame_size = needed;
                lay.stored = 1;
            }
            let extra = pixel.length as u64 - needed;
            if extra > 1 || (extra == 1 && self.b.get(lay.end - 1, 1)? != [0]) {
                lay.extra = Some((pixel.value + needed, extra));
            }
            return Ok(lay);
        }
        let within = pixel.value + 8 <= size;
        let (tag, bot_length) = if pixel.undefined() && within {
            ((self.b.u16(pixel.value, true)? as u32) << 16 | self.b.u16(pixel.value + 2, true)? as u32, self.b.u32(pixel.value + 4, true)?)
        } else {
            (0, 0)
        };
        let mut env = rules::env([
            ("defined", flag(!pixel.undefined())),
            ("within", flag(within)),
            ("item", flag(tag == ITEM && bot_length != UNDEFINED && bot_length % 4 == 0)),
        ]);
        check(r, "encapsulated", &mut env)?;
        let q = pixel.value + 8 + bot_length as u64;
        let (eot, eotl) = (img.eot.clone(), img.eotl.clone());
        if eot.is_some() || eotl.is_some() {
            let counts = eot.as_ref().is_some_and(|e| e.len() as u64 == n) && eotl.as_ref().is_some_and(|e| e.len() as u64 == n);
            let mut env = rules::env([("both", flag(eot.is_some() && eotl.is_some())), ("counts", flag(counts)), ("bot_length", num(bot_length as f64))]);
            check(r, "extended_offset_table", &mut env)?;
            let (eot, eotl) = (eot.unwrap(), eotl.unwrap());
            let data: Vec<(u64, u64)> = (0..n as usize).map(|f| (q + eot[f] + 8, eotl[f])).collect();
            for &(o, m) in &data {
                check(r, "range", &mut rules::env([("start", num(o as f64)), ("end", num((o + m) as f64)), ("size", num(size as f64))]))?;
            }
            // each frame's 8 bytes before its data: one batch
            self.want = data.iter().map(|&(o, _)| (o - 8, 8)).filter(|&(o, m)| !self.b.has(o, m)).collect();
            if let Some(&(o, m)) = self.want.first() {
                return Err(Fail::Miss(o, m));
            }
            let headers = data.iter().all(|&(o, m)| {
                let h = self.b.get(o - 8, 8).unwrap();
                h[..4] == [0xFE, 0xFF, 0x00, 0xE0] && u32::le_at(h, 4) as u64 == m
            });
            let mut spans: Vec<(u64, u64)> = data.iter().map(|&(o, m)| (o - 8, 8 + m)).collect();
            spans.sort_unstable();
            let disjoint = spans.windows(2).all(|w| w[0].0 + w[0].1 <= w[1].0);
            check(r, "extended_frames", &mut rules::env([("disjoint", flag(disjoint))]))?;
            let mut items: Vec<(u64, u64)> = data.iter().map(|&(o, m)| if headers { (o - 8, 8 + m) } else { (o, m) }).collect();
            items.sort_unstable();
            let mut members = Vec::new();
            let mut end = q;
            for &(o, m) in &items {
                members.push((end, o.saturating_sub(end)));
                end = end.max(o + m);
            }
            if end + 8 <= size {
                let h = self.b.get(end, 8)?;
                if h == [0xFE, 0xFF, 0xDD, 0xE0, 0, 0, 0, 0] {
                    lay.delimiter = Some(end);
                    end += 8;
                }
            }
            lay.end = end;
            lay.eot = Some((data, headers, members));
            return Ok(lay);
        }
        // the fragments' item headers, kept across rounds
        let chain = self.chain.get_or_insert_with(|| Chain { pos: pixel.value, ..Default::default() });
        while chain.end.is_none() {
            match fragment(&self.b, chain.pos, size, true) {
                Ok(Frag::End(e)) => chain.end = Some(e),
                Ok(Frag::Item(m)) => {
                    chain.items.push((chain.pos, chain.pos + 8, m));
                    chain.pos += 8 + m as u64;
                }
                Err(Fail::Miss(o, m)) => {
                    // the headers the Basic Offset Table predicts, with the window at the walk
                    let mut want = Vec::new();
                    if bot_length > 0 && self.b.has(pixel.value + 8, bot_length as u64) {
                        let raw = self.b.get(pixel.value + 8, bot_length as u64).unwrap();
                        for c in raw.chunks(4) {
                            let p = q + u32::le_at(c, 0) as u64;
                            if p > chain.pos && p + 8 <= size && !self.b.has(p, 8) {
                                want.push((p, 8));
                            }
                        }
                    } else if bot_length > 0 && bot_length as u64 <= MAX_WINDOW && pixel.value + 8 + bot_length as u64 <= size {
                        want.push((pixel.value + 8, bot_length as u64));
                    }
                    self.want = want;
                    return Err(Fail::Miss(o, m));
                }
                Err(e) => return Err(e),
            }
        }
        let items: Vec<(u64, u64, u32)> = chain.items.clone();
        let chain_end = chain.end.unwrap();
        let frags = &items[1..];
        let bot: Vec<u64> = if bot_length > 0 {
            self.b.get(pixel.value + 8, bot_length as u64)?.chunks(4).map(|c| u32::le_at(c, 0) as u64).collect()
        } else {
            Vec::new()
        };
        let position: HashMap<u64, usize> = frags.iter().enumerate().map(|(i, &(p, _, _))| (p - q, i)).collect();
        let increasing = bot.first() == Some(&0) && bot.windows(2).all(|w| w[0] < w[1]);
        let mut env = rules::env([
            ("count", num(frags.len() as f64)),
            ("offsets", num(bot.len() as f64)),
            ("n", num(n as f64)),
            ("increasing", flag(increasing)),
            ("positions", flag(bot.iter().all(|o| position.contains_key(o)))),
        ]);
        check(r, "fragments", &mut env)?;
        let bounds: Vec<u64> = if !bot.is_empty() {
            bot.iter().map(|o| position[o] as u64).chain([frags.len() as u64]).collect()
        } else if frags.len() as u64 == n {
            (0..=n).collect()
        } else {
            vec![0, frags.len() as u64]
        };
        lay.multiple = bounds.windows(2).any(|w| w[1] - w[0] > 1);
        lay.offset_table = !bot.is_empty();
        lay.items = items;
        lay.delimiter = Some(chain_end - 8);
        lay.end = chain_end;
        lay.bounds = bounds;
        Ok(lay)
    }

    /// Checks encapsulated frames: that their ranges hold data and lie within the file, that a JPEG
    /// with three samples starts with its SOI, and the codec's own role, where it has one.
    fn frames_check(&mut self, img: &Image, lay: &Layout) -> R<()> {
        let r = &self.rules;
        if img.codec == "native" {
            return Ok(());
        }
        let adobe = img.codec == "jpeg" && img.spp == 3;
        let frames = frame_ranges(img, lay);
        if adobe {
            self.want = frames.iter().filter_map(|f| f.first()).filter(|&&(o, m)| m > 2 && !self.b.has(o, 2)).map(|&(o, _)| (o, 2)).collect();
            if let Some(&(o, m)) = self.want.first() {
                return Err(Fail::Miss(o, m));
            }
        }
        for (f, ranges) in frames.iter().enumerate() {
            let first = ranges.first().map_or(0, |x| x.1);
            let soi = adobe && first > 2 && self.b.get(ranges[0].0, 2)? == [0xFF, 0xD8];
            let mut env = rules::env([
                ("f", num(f as f64)),
                ("ranges", num(ranges.len() as f64)),
                ("adobe", flag(adobe)),
                ("first", num(first as f64)),
                ("soi", flag(soi)),
            ]);
            check(r, "frame", &mut env)?;
        }
        for &(o, m) in frames.iter().flatten() {
            check(r, "range", &mut rules::env([("start", num(o as f64)), ("end", num((o + m) as f64)), ("size", num(self.size as f64))]))?;
        }
        match img.codec {
            "ljpeg" => self.lossless_check(img, &frames, "lossless_frame")?,
            "jpegls" => self.lossless_check(img, &frames, "jpegls_frame")?,
            "dicomrle" => self.rle_check(img, &frames)?,
            "jpeg2k" if img.photometric == "YBR_FULL_422" => {
                let subsampled = frames.first().map_or(Ok(false), |f| half_width_chroma(&self.b, f))?;
                check(&self.rules, "ybr_422_frame", &mut rules::env([("subsampled", flag(subsampled))]))?;
                self.j2k_check(img, &frames)?;
            }
            "jpeg2k" | "htj2k" => self.j2k_check(img, &frames)?,
            _ => {}
        }
        Ok(())
    }

    /// Each RLE frame's number of segments and first offset, read for every frame at once.
    fn rle_check(&mut self, img: &Image, frames: &[Vec<(u64, u64)>]) -> R<()> {
        let mut heads = Vec::with_capacity(frames.len());
        let mut want = Vec::new();
        for ranges in frames {
            match Stream::new(&self.b, ranges).get(0, RLE_HEAD) {
                Ok(h) => heads.push(h),
                Err(Fail::Miss(o, n)) => want.push((o, n)),
                Err(e) => return Err(e),
            }
        }
        if let Some(&(o, m)) = want.first() {
            self.want = want;
            return Err(Fail::Miss(o, m));
        }
        let expected = img.spp * (img.bits_allocated / 8);
        for (f, h) in heads.iter().enumerate() {
            let word = |k: usize| h.as_ref().map_or(0, |b| u32::from_le_bytes([b[k], b[k + 1], b[k + 2], b[k + 3]]));
            let mut env = rules::env([
                ("f", num(f as f64)),
                ("header", flag(h.is_some())),
                ("segments", num(word(0) as f64)),
                ("expected", num(expected as f64)),
                ("first", num(word(4) as f64)),
            ]);
            check(&self.rules, "rle_frame", &mut env)?;
        }
        Ok(())
    }

    /// Each JPEG 2000 or HTJ2K frame's SIZ, as far as the components of a pixel, read for every
    /// frame at once: its components' sign and precision against the attributes. A frame that is a
    /// JP2 file is not checked.
    fn j2k_check(&mut self, img: &Image, frames: &[Vec<(u64, u64)>]) -> R<()> {
        let mut heads = Vec::with_capacity(frames.len());
        let mut want = Vec::new();
        for ranges in frames {
            match j2k_head(&self.b, ranges, img.spp) {
                Ok(h) => heads.push(h),
                Err(Fail::Miss(o, n)) => want.push((o, n)),
                Err(e) => return Err(e),
            }
        }
        if let Some(&(o, m)) = want.first() {
            self.want = want;
            return Err(Fail::Miss(o, m));
        }
        for (f, h) in heads.iter().enumerate() {
            let k = h.unwrap_or_default();
            if k.jp2 {
                continue;
            }
            let mut env = rules::env([
                ("f", num(f as f64)),
                ("header", flag(h.is_some())),
                ("components", num(k.components as f64)),
                ("precision", num(k.precision as f64)),
                ("least", num(k.least as f64)),
                ("stream_signed", flag(k.signed)),
                ("mixed", flag(k.mixed)),
                ("spp", num(img.spp as f64)),
                ("bits_allocated", num(img.bits_allocated as f64)),
                ("signed", flag(img.signed)),
            ]);
            check(&self.rules, "j2k_frame", &mut env)?;
        }
        Ok(())
    }

    /// Each lossless JPEG or JPEG-LS frame's markers up to its first SOS, checked by the role
    /// `role`: read for every frame at once, its first `LOSSLESS_HEAD` bytes, and then from where
    /// a walk stops, until every walk ends.
    fn lossless_check(&mut self, img: &Image, frames: &[Vec<(u64, u64)>], role: &str) -> R<()> {
        let mut heads = Vec::with_capacity(frames.len());
        let mut want = Vec::new();
        for ranges in frames {
            match lossless_head(&self.b, ranges) {
                Ok(h) => heads.push(h),
                Err(Fail::Miss(o, n)) => {
                    let end = ranges.iter().find(|&&(a, m)| a <= o && o < a + m).map_or(o + n, |&(a, m)| a + m);
                    want.push((o, n.max(LOSSLESS_HEAD.min(end - o))));
                }
                Err(e) => return Err(e),
            }
        }
        if let Some(&(o, m)) = want.first() {
            self.want = want;
            return Err(Fail::Miss(o, m));
        }
        for (f, h) in heads.iter().enumerate() {
            let h = h.unwrap_or_default();
            let mut env = rules::env([
                ("f", num(f as f64)),
                ("header", flag(heads[f].is_some())),
                ("sof", num(h.sof)),
                ("precision", num(h.precision)),
                ("components", num(h.components)),
                ("scan", num(h.scan)),
                ("predictor", num(h.predictor)),
                ("point_transform", num(h.point_transform)),
                ("restart", num(h.restart)),
                ("spp", num(img.spp as f64)),
                ("bits_allocated", num(img.bits_allocated as f64)),
                ("signed", flag(img.signed)),
                ("stream_rows", num(h.rows)),
                ("stream_columns", num(h.columns)),
                ("rows", num(img.rows as f64)),
                ("columns", num(img.columns as f64)),
                ("interleave", num(h.interleave)),
            ]);
            check(&self.rules, role, &mut env)?;
        }
        Ok(())
    }

    // ---- the root's source metadata and the IR

    fn build(&mut self) -> R<()> {
        let img = self.image.clone().unwrap();
        let lay = self.layout.clone().unwrap();
        let pixel = Pixel { end: lay.end, eot_layout: lay.eot.is_some() };
        let (model, tail) = Translator::new(&self.b, most_depth(&self.rules)).model(img.start, img.enc, &pixel)?;
        // as deep as the file: dropped a level at a time should the IR's elements stop first
        let mut model = crate::infra::deep::Json(model);
        let size = self.b.size;
        let mut e = Emit { b: &self.b, ir: &mut self.ir, depth: most_depth(&self.rules), soft: 0 };
        let pixel_el = e.file(&img, &lay, tail)?;
        let trailing = (tail < size).then(|| Span { offset: tail, bytes: size - tail });
        self.facts = Some(describe(&img, &lay, pixel_el, std::mem::take(&mut model.0), trailing));
        Ok(())
    }

    /// The finished IR, with its arrays described (`stored.rs`), and the description, whose
    /// `elements` give the stored arrays' keys: `pixel_data`, the top-level Pixel Data's element;
    /// `palette_tables`, the lookup tables' elements; and `nested`, each element that keys the
    /// Pixel Data of its items, with how many.
    pub fn finish(self) -> crate::error::Res<crate::parsed::Parsed<Description>> {
        if self.phase != Phase::Done {
            return Err(Error::internal("the parse is not done"));
        }
        let facts = self.facts.ok_or_else(|| Error::internal("the parse is not done"))?;
        let crate::parsed::Parsed { mut ir, description: mut facts, stats } = sans::finish(true, self.ir, facts, self.counts.stats())?;
        if let (Some(img), Some(lay)) = (&self.image, &self.layout) {
            let d = stored::described(&ir, img, lay)?;
            if d.pixel != facts.elements.pixel_data {
                return Err(Error::internal("the Pixel Data's stored array is keyed by another element"));
            }
            facts.elements.palette_tables = Some(d.palette.clone().unwrap_or_default());
            facts.elements.nested = Some(d.nested.iter().map(|&(element, count)| Nested { element, count }).collect());
            ir.describe(d.stored)?;
        }
        Ok(crate::parsed::Parsed { ir, description: facts, stats })
    }
}

fn fail_text(f: Fail) -> Error {
    match f {
        Fail::Reject(m) | Fail::Hard(m) => m,
        Fail::Miss(o, n) => Error::internal(format!("missed ({o}, {n})")),
    }
}

/// What a lossless JPEG frame's markers up to its first SOS give (formats/dicom/spec.md §7.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>).
#[derive(Clone, Copy, Default, Debug)]
struct LosslessHead {
    sof: u8,
    precision: u8,
    components: u8,
    rows: u16,
    columns: u16,
    scan: u8,
    predictor: u8,
    interleave: u8,
    point_transform: u8,
    restart: u16,
}

/// The red, green and blue tables' descriptors and elements (formats/dicom/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#41-the-palette>); None for a
/// segmented palette, whose entries are commands, which stays in the mirror.
fn palette_tables(v: &Vals, bits_allocated: u64) -> R<Option<Palette>> {
    if (0..3).any(|k| v.ds.is_some_and(|d| d.contains_key(&(0x0028_1221 + k)))) {
        return Ok(None);
    }
    let mut descriptors = [None; 3];
    let mut tables = [None; 3];
    for k in 0..3 {
        descriptors[k] = v.descriptor(0x0028_1101 + k as u32)?;
        tables[k] = v.table(0x0028_1201 + k as u32)?;
    }
    let [entries, first_mapped, bits] = descriptors[0].unwrap_or([0, 0, 0]);
    let entries = if entries == 0 { 1 << 16 } else { entries as u64 };
    let length = tables[0].map_or(0, |t: El| t.length as u64);
    let mut env = rules::env([
        ("bits_allocated", num(bits_allocated as f64)),
        ("described", flag(descriptors.iter().all(Option::is_some))),
        ("alike", flag(descriptors[1] == descriptors[0] && descriptors[2] == descriptors[0])),
        ("bits", num(bits as f64)),
        ("entries", num(entries as f64)),
        ("tables", flag(tables.iter().all(Option::is_some))),
        ("same_length", flag(tables.iter().all(|t| t.is_some_and(|t| t.length as u64 == length)))),
        ("length", num(length as f64)),
    ]);
    check(v.rules, "palette", &mut env)?;
    Ok(Some(Palette {
        entries,
        first_mapped,
        bits: bits as u64,
        cell: if length >= 2 * entries { 2 } else { 1 },
        tables: [tables[0].unwrap().value, tables[1].unwrap().value, tables[2].unwrap().value],
        els: [tables[0].unwrap(), tables[1].unwrap(), tables[2].unwrap()],
    }))
}

/// Whether a JPEG 2000 frame's SIZ gives three components, the second and third of half the
/// first's width and its height, which a decoder upsamples and converts to RGB
/// (formats/dicom/spec.md §7.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>, JPEG 2000).
fn half_width_chroma(b: &Bytes, ranges: &[(u64, u64)]) -> R<bool> {
    let Some(h) = Stream::new(b, ranges).get(0, 51)? else { return Ok(false) };
    Ok(h[..4] == [0xFF, 0x4F, 0xFF, 0x51] && h[40..42] == [0, 3] && h[43..45] == [1, 1] && h[46..48] == [2, 1] && h[49..51] == [2, 1])
}

/// What a JPEG 2000 codestream's SIZ says of its first components: their number (`Csiz`), the
/// greatest and the least precision of those of a pixel, and whether one of them is signed, and
/// whether their signs differ; or that the frame is a JP2 file, whose SIZ is not read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct J2kHead {
    jp2: bool,
    components: u64,
    precision: u64,
    least: u64,
    signed: bool,
    mixed: bool,
}

/// A JP2 file's signature box (ISO/IEC 15444-1 I.5.1), its first 12 bytes.
const JP2_SIGNATURE: [u8; 12] = [0, 0, 0, 0x0C, 0x6A, 0x50, 0x20, 0x20, 0x0D, 0x0A, 0x87, 0x0A];

/// A JPEG 2000 frame's head: a JP2 file where its stream starts with the signature box, or else
/// the SIZ of the codestream its first `42 + 3 * spp` bytes start, of its first `spp` components
/// (ISO/IEC 15444-1 A.5.1: `Ssiz`, a component's sign in its high bit and its precision less one
/// in the others); None where it starts neither, or its stream ends before those bytes.
fn j2k_head(b: &Bytes, ranges: &[(u64, u64)], spp: u64) -> R<Option<J2kHead>> {
    let s = Stream::new(b, ranges);
    let jp2 = Some(J2kHead { jp2: true, ..J2kHead::default() });
    // a stream that ends before the SIZ's bytes was held to its end, its first 12 among them
    let Some(h) = s.get(0, 42 + 3 * spp)? else { return Ok(s.get(0, 12)?.filter(|h| h[..] == JP2_SIGNATURE).and(jp2)) };
    if h[..12] == JP2_SIGNATURE {
        return Ok(jp2);
    }
    if h[..4] != [0xFF, 0x4F, 0xFF, 0x51] {
        return Ok(None);
    }
    let ssiz: Vec<u8> = (0..spp as usize).map(|i| h[42 + 3 * i]).collect();
    let precisions = || ssiz.iter().map(|s| (s & 0x7F) as u64 + 1);
    Ok(Some(J2kHead {
        jp2: false,
        components: u16::from_be_bytes([h[40], h[41]]) as u64,
        precision: precisions().max().unwrap_or(0),
        least: precisions().min().unwrap_or(0),
        signed: ssiz.iter().any(|s| s & 0x80 != 0),
        mixed: ssiz.iter().any(|s| s & 0x80 != ssiz[0] & 0x80),
    }))
}

/// A frame's stream, which runs through its ranges in order.
struct Stream<'a> {
    b: &'a Bytes,
    ranges: &'a [(u64, u64)],
    /// where each range starts in the stream
    starts: Vec<u64>,
}

impl<'a> Stream<'a> {
    /// The stream of `ranges`, none of them empty.
    fn new(b: &'a Bytes, ranges: &'a [(u64, u64)]) -> Self {
        let starts = ranges.iter().scan(0, |at, &(_, m)| Some(std::mem::replace(at, *at + m))).collect();
        Stream { b, ranges, starts }
    }

    /// `n` bytes of the stream from `k`: None past its end, or Miss for the first range's bytes
    /// not held.
    fn get(&self, k: u64, n: u64) -> R<Option<Vec<u8>>> {
        let mut out = Vec::with_capacity(n as usize);
        let first = self.starts.partition_point(|&s| s <= k).saturating_sub(1);
        for (&(o, m), &start) in self.ranges[first..].iter().zip(&self.starts[first..]) {
            if out.len() as u64 == n {
                break;
            }
            let skip = k.saturating_sub(start);
            if skip >= m {
                continue;
            }
            let take = (m - skip).min(n - out.len() as u64);
            out.extend_from_slice(self.b.get(o + skip, take)?);
        }
        Ok((out.len() as u64 == n).then_some(out))
    }
}

/// A lossless JPEG frame's markers, from its SOI up to its first SOS: None when its stream
/// does not start with SOI, or ends, or has a byte other than a marker's where one is due,
/// before an SOS that follows a frame header. Fill bytes (FF) before a marker are skipped,
/// and so are markers without a length (TEM, RSTn) and the segments not read.
fn lossless_head(b: &Bytes, ranges: &[(u64, u64)]) -> R<Option<LosslessHead>> {
    let stream = Stream::new(b, ranges);
    let at = |k: u64, n: u64| stream.get(k, n);
    if at(0, 2)?.as_deref() != Some(&[0xFF, 0xD8]) {
        return Ok(None);
    }
    let mut h = LosslessHead::default();
    let mut k = 2;
    loop {
        let Some(m) = at(k, 2)? else { return Ok(None) };
        match m[..] {
            [0xFF, 0xFF] => {
                k += 1;
                continue;
            }
            [0xFF, 0x01] | [0xFF, 0xD0..=0xD7] => {
                k += 2;
                continue;
            }
            [0xFF, 0xD8 | 0xD9] | [0xFF, 0x00] => return Ok(None),
            [0xFF, _] => {}
            _ => return Ok(None),
        }
        let Some(l) = at(k + 2, 2)? else { return Ok(None) };
        let length = u16::from_be_bytes([l[0], l[1]]) as u64;
        let body = |n: u64| if length >= 2 + n { at(k + 4, n) } else { Ok(None) };
        match m[1] {
            0xC0..=0xCF | 0xF7 if !matches!(m[1], 0xC4 | 0xC8 | 0xCC) => {
                let Some(v) = body(6)? else { return Ok(None) };
                (h.sof, h.precision, h.components) = (m[1], v[0], v[5]);
                h.rows = u16::from_be_bytes([v[1], v[2]]);
                h.columns = u16::from_be_bytes([v[3], v[4]]);
            }
            0xDD => {
                let Some(v) = body(2)? else { return Ok(None) };
                h.restart = u16::from_be_bytes([v[0], v[1]]);
            }
            0xDA => {
                let Some(v) = body(1)? else { return Ok(None) };
                let ns = v[0] as u64;
                let Some(v) = body(1 + 2 * ns + 3)? else { return Ok(None) };
                if h.sof == 0 {
                    return Ok(None);
                }
                h.scan = v[0];
                h.predictor = v[1 + 2 * ns as usize];
                h.interleave = v[2 + 2 * ns as usize];
                h.point_transform = v[3 + 2 * ns as usize] & 0x0F;
                return Ok(Some(h));
            }
            _ => {}
        }
        k += 2 + length;
    }
}

/// Each frame's ranges of data (`description::frame_ranges`).
fn frame_ranges(img: &Image, lay: &Layout) -> Vec<Vec<(u64, u64)>> {
    description::frame_ranges(lay.eot.as_ref().map(|e| &e.0[..]), &lay.items, &lay.bounds, img.n)
}

/// The description of the file (formats/dicom/spec.md §7.8
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#78-the-description>): its transfer
/// syntax, the attributes the profile reads of the image as it reads them, a palette's tables, the
/// pixel data's structure, and the id of its element (`build` adds the file in the DICOM JSON Model
/// and its trailing bytes). It holds none of the output's decisions: no axes, shape, chunks, data
/// type, scales, units, window or root source metadata.
fn describe(img: &Image, lay: &Layout, pixel: u32, dicom_json: J, trailing: Option<Span>) -> Description {
    let structure = if img.codec == "native" {
        Structure::Native {
            frame_size: lay.frame_size,
            stored: lay.stored,
            extra: lay.extra.map(|(offset, bytes)| Span { offset, bytes }),
        }
    } else {
        Structure::Encapsulated {
            items: lay.items.clone(),
            offset_table: lay.offset_table,
            bounds: lay.bounds.clone(),
            delimiter: lay.delimiter,
            extended_offset_table: lay.eot.as_ref().map(|(frames, headers, members)| Eot {
                frames: frames.clone(),
                headers: *headers,
                skips: members.iter().any(|m| m.1 > 0),
            }),
        }
    };
    Description {
        transfer_syntax: img.syntax.clone(),
        explicit: img.enc.explicit,
        little: img.enc.little,
        compression: img.codec,
        attributes: img.read.clone(),
        palette: img.palette.as_ref().map(|p| description::Palette {
            entries: p.entries, first_mapped: p.first_mapped, bits: p.bits, cell: p.cell, tables: p.tables,
        }),
        pixel_data: PixelData {
            vr: img.pixel.vr.map(|v| vr_str(&v).to_string()),
            offset: img.pixel.value,
            length: img.pixel.length,
            end: lay.end,
            encapsulated: img.codec != "native",
            structure,
        },
        elements: Elements { pixel_data: pixel, palette_tables: None, nested: None },
        dicom_json: crate::infra::deep::Json(dicom_json),
        trailing,
    }
}

// ---- the IR (formats/dicom/spec.md §5
// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#5-source-metadata>)

fn order(little: bool) -> &'static str {
    if little { "<" } else { ">" }
}

/// The fields of an element's header, as a record type's (without braces).
fn header_fields(el: &El, enc: Enc) -> String {
    let e = order(enc.little);
    match el.vr {
        Some(v) if is_long(&v) => format!("group:{e}u2,element:{e}u2,vr:ascii[2],reserved:{e}u2,length:{e}u4"),
        Some(_) => format!("group:{e}u2,element:{e}u2,vr:ascii[2],length:{e}u2"),
        None => format!("group:{e}u2,element:{e}u2,length:{e}u4"),
    }
}

fn is_long(v: &Vr) -> bool {
    LONG_VRS.contains(&vr_str(v))
}

/// The type of an element's value of `n` bytes, by its VR.
fn value_type(vr: &str, n: u64, little: bool) -> String {
    let e = order(little);
    if is_text(vr) {
        return format!("cstr[{n}]");
    }
    if vr == "AT" && n % 4 == 0 {
        return format!("{e}u2[{},2]", n / 4);
    }
    if let Some((_, s)) = numeric(vr) {
        if n % s == 0 {
            let code = match vr {
                "FL" => "f4",
                "FD" => "f8",
                "SL" => "i4",
                "SS" => "i2",
                "UL" => "u4",
                "US" => "u2",
                "SV" => "i8",
                _ => "u8",
            };
            return format!("{e}{code}[{}]", n / s);
        }
    }
    format!("bytes[{n}]")
}

fn hard(e: Error) -> Fail {
    Fail::Hard(e)
}

struct Emit<'a> {
    b: &'a Bytes,
    ir: &'a mut Ir,
    /// the levels of items it walks into (`most_depth`)
    depth: u32,
    /// the sequences it emits that are their bytes should they break a rule, around the one it
    /// emits, and the elements after Pixel Data: within them, items nest to `SOFT_DEPTH`
    soft: u32,
}

impl Emit<'_> {
    fn hold(&self, o: u64, n: u64) -> R<Option<&[u8]>> {
        if n > HOLD {
            return Ok(None);
        }
        self.b.get(o, n).map(Some)
    }

    fn value(&mut self, parent: u32, name: &str, nidx: u64, ty: &str, o: u64, n: u64) -> R<u32> {
        let raw = self.hold(o, n)?.map(|r| r.to_vec());
        self.ir.value(parent, name, nidx, ty, 0, (o, n), raw.as_deref()).map_err(hard)
    }

    /// An item or delimiter header (`{group,element,length}`).
    fn mark_value(&mut self, parent: u32, name: &str, nidx: u64, at: u64, little: bool) -> R<u32> {
        let e = order(little);
        self.value(parent, name, nidx, &format!("{{group:{e}u2,element:{e}u2,length:{e}u4}}"), at, 8)
    }

    /// An element of defined length as one value: its header and `v`.
    fn record(&mut self, parent: u32, name: &str, nidx: u64, el: &El, enc: Enc, vr: &str, little: bool) -> R<u32> {
        let n = el.length as u64;
        let ty = format!("{{{},v:{}}}", header_fields(el, enc), value_type(vr, n, little));
        self.value(parent, name, nidx, &ty, el.at, el.end() - el.at)
    }

    /// The whole file: the root's children; the top-level Pixel Data's struct.
    fn file(&mut self, img: &Image, lay: &Layout, tail: u64) -> R<u32> {
        let size = self.b.size;
        self.value(0, "preamble", NO_INDEX, "bytes[128]", 0, 128)?;
        self.value(0, "magic", NO_INDEX, "ascii[4]", 128, 4)?;
        if img.start > 132 {
            let m = self.ir.struct_(0, "meta", NO_INDEX, 0, Some((132, img.start - 132))).map_err(hard)?;
            self.dataset(m, 132, img.start, true, EXPLICIT_LE, 0)?;
        }
        let d = self.ir.struct_(0, "dataset", NO_INDEX, 0, Some((img.start, tail - img.start))).map_err(hard)?;
        let enc = img.enc;
        let mut names = Names::default();
        let mut pos = img.start;
        let pixel;
        loop {
            let el = self.b.header(pos, size, enc)?;
            if el.tag == PIXEL_DATA {
                pixel = self.pixel(d, img, lay)?;
                break;
            }
            let eot_layout = lay.eot.is_some() && EOT_TAGS.contains(&el.tag) && !names.present.contains(&el.tag);
            pos = self.named(d, &el, enc, size, 0, &mut names, eot_layout)?;
        }
        pos = lay.end;
        // after Pixel Data, the elements the source metadata read within the fixed levels
        self.soft += 1;
        while pos < tail {
            let el = self.b.header(pos, size, enc)?;
            pos = self.named(d, &el, enc, size, 0, &mut names, false)?;
        }
        self.soft -= 1;
        if let Some((o, n)) = lay.extra {
            self.value(0, "pixel_extra", NO_INDEX, &format!("bytes[{n}]"), o, n)?;
        }
        if let Some((_, _, members)) = &lay.eot {
            if members.iter().any(|m| m.1 > 0) {
                let s = self.ir.struct_(0, "pixel_unreferenced", NO_INDEX, 0, None).map_err(hard)?;
                for (k, &(o, n)) in members.iter().enumerate() {
                    if n > 0 {
                        self.value(s, "", k as u64, &format!("bytes[{n}]"), o, n)?;
                    }
                }
            }
        }
        if tail < size {
            self.value(0, "trailing", NO_INDEX, &format!("bytes[{}]", size - tail), tail, size - tail)?;
        }
        Ok(pixel)
    }

    /// The element `el` of a dataset, named by its tag (a later one of a tag, under
    /// `duplicates/<k>`); where the next element starts.
    #[allow(clippy::too_many_arguments)]
    fn named(&mut self, parent: u32, el: &El, enc: Enc, end: u64, depth: u32, names: &mut Names, layout: bool) -> R<u64> {
        let key = tag_key(el.tag);
        let (p, name, nidx) = if el.tag == PADDING {
            names.pads += 1;
            if names.pads == 1 { (parent, key, NO_INDEX) } else { (parent, format!("{key}~"), names.pads - 1) }
        } else if names.present.contains(&el.tag) {
            let s = self.ir.struct_(parent, "duplicates/", names.dups, 0, None).map_err(hard)?;
            names.dups += 1;
            (s, key, NO_INDEX)
        } else {
            (parent, key, NO_INDEX)
        };
        let next = if layout { self.record(p, &name, nidx, el, enc, "OV", el.little).map(|_| el.end())? } else { self.element(p, &name, nidx, el, enc, end, depth)? };
        if el.tag != PADDING {
            names.present.insert(el.tag);
        }
        Ok(next)
    }

    #[allow(clippy::too_many_arguments)]
    fn element(&mut self, parent: u32, name: &str, nidx: u64, el: &El, enc: Enc, end: u64, depth: u32) -> R<u64> {
        if el.undefined() {
            if enc.explicit && !el.vr_is("SQ") && !el.vr_is("UN") && !(el.tag == PIXEL_DATA && (el.vr_is("OB") || el.vr_is("OW"))) {
                return reject(format!("undefined length with VR {}", el.vr_text()));
            }
            let s = self.ir.struct_(parent, name, nidx, 0, Some((el.at, 0))).map_err(hard)?;
            self.value(s, "header", NO_INDEX, &format!("{{{}}}", header_fields(el, enc)), el.at, el.value - el.at)?;
            let pos = if el.tag == PIXEL_DATA {
                self.fragments(s, el.value, end, enc.little, None)?
            } else {
                let inner = if el.vr_is("UN") { IMPLICIT_LE } else { enc };
                self.sequence(s, el.value, None, end, inner, depth)?
            };
            self.ir.len[s as usize] = pos - el.at;
            return Ok(pos);
        }
        if el.end() > end {
            return reject(format!("the element at {} runs past its container", el.value));
        }
        let (vr, little) = if !enc.explicit || el.vr_is("UN") {
            (dictionary_vr(el.tag).unwrap_or("UN").to_string(), enc.little || el.vr_is("UN"))
        } else {
            (el.vr_text(), enc.little)
        };
        if el.tag != PADDING {
            if let Some(inner) = sequence_encoding(el, enc) {
                let mark = self.ir.mark();
                self.soft += 1;
                let walked = (|| -> R<()> {
                    let s = self.ir.struct_(parent, name, nidx, 0, Some((el.at, el.end() - el.at))).map_err(hard)?;
                    self.value(s, "header", NO_INDEX, &format!("{{{}}}", header_fields(el, enc)), el.at, el.value - el.at)?;
                    self.sequence(s, el.value, Some(el.end()), end, inner, depth)?;
                    Ok(())
                })();
                self.soft -= 1;
                match walked {
                    Ok(()) => return Ok(el.end()),
                    Err(Fail::Reject(_)) => {
                        self.ir.rollback(mark);
                        self.record(parent, name, nidx, el, enc, "SQ", little)?;
                        return Ok(el.end());
                    }
                    Err(f) => return Err(f),
                }
            }
        }
        self.record(parent, name, nidx, el, enc, &vr, little)?;
        Ok(el.end())
    }

    /// A dataset's elements from `pos` into `parent`; where it ends.
    fn dataset(&mut self, parent: u32, mut pos: u64, end: u64, defined: bool, enc: Enc, depth: u32) -> R<u64> {
        let mut names = Names::default();
        loop {
            if defined && pos == end {
                return Ok(pos);
            }
            let el = self.b.header(pos, end, enc)?;
            if el.tag >> 16 == 0xFFFE {
                if el.tag == ITEM_END && !defined && el.length == 0 {
                    self.mark_value(parent, "end", NO_INDEX, pos, enc.little)?;
                    return Ok(el.value);
                }
                return reject(format!("unexpected item tag at {pos}"));
            }
            pos = self.named(parent, &el, enc, end, depth, &mut names, false)?;
        }
    }

    /// A sequence's items into its struct `s`; where it ends. Items of one shape at one
    /// stride fold into a run.
    fn sequence(&mut self, s: u32, mut pos: u64, end: Option<u64>, limit: u64, enc: Enc, depth: u32) -> R<u64> {
        let container = end.unwrap_or(limit);
        let mut i = 0u64;
        let mut prev: Option<u32> = None;
        loop {
            if end == Some(pos) {
                return Ok(pos);
            }
            let el = self.b.header(pos, container, enc)?;
            if end.is_none() && el.tag == SEQUENCE_END && el.length == 0 {
                self.mark_value(s, "end", NO_INDEX, pos, enc.little)?;
                return Ok(el.value);
            }
            // within a sequence that is its bytes should it break a rule, the fixed levels; else the
            // caller's, which the profile's walk refused the input past
            let most = if self.soft > 0 { SOFT_DEPTH } else { self.depth };
            if self.soft > 0 && el.tag == ITEM {
                soft_past(depth, self.depth)?;
            }
            if el.tag != ITEM || depth >= most {
                return reject(format!("expected an item at {pos}"));
            }
            let item = self.ir.struct_(s, "", i, 0, Some((pos, 0))).map_err(hard)?;
            self.mark_value(item, "header", NO_INDEX, pos, enc.little)?;
            // a level of the file: its depth is the caller's limit's (`infra::deep`)
            let next = if el.undefined() {
                crate::infra::deep::grow(|| self.dataset(item, el.value, container, false, enc, depth + 1))?
            } else {
                if el.end() > container {
                    return reject(format!("the item at {pos} runs past its container"));
                }
                crate::infra::deep::grow(|| self.dataset(item, el.value, el.end(), true, enc, depth + 1))?;
                el.end()
            };
            self.ir.len[item as usize] = next - pos;
            match prev {
                Some(p) if self.ir.fold(p, item) => {}
                _ => prev = Some(item),
            }
            pos = next;
            i += 1;
        }
    }

    /// A fragment sequence's items into `s` (the first, the Basic Offset Table, as
    /// `offset_table`); the top-level Pixel Data's fragments are data (`form`).
    fn fragments(&mut self, s: u32, mut pos: u64, limit: u64, little: bool, data: Option<&Form>) -> R<u64> {
        let e = order(little);
        let mut j: Option<u64> = None;
        loop {
            match fragment(self.b, pos, limit, little)? {
                Frag::End(end) => {
                    self.mark_value(s, "end", NO_INDEX, pos, little)?;
                    return Ok(end);
                }
                Frag::Item(m) => {
                    let m = m as u64;
                    match j {
                        None => {
                            let t = self.ir.struct_(s, "offset_table", NO_INDEX, 0, Some((pos, 8 + m))).map_err(hard)?;
                            self.mark_value(t, "header", NO_INDEX, pos, little)?;
                            if m > 0 {
                                let ty = if m % 4 == 0 { format!("{e}u4[{}]", m / 4) } else { format!("bytes[{m}]") };
                                self.value(t, "offsets", NO_INDEX, &ty, pos + 8, m)?;
                            }
                            j = Some(0);
                        }
                        Some(k) => {
                            self.mark_value(s, "fragment_headers/", k, pos, little)?;
                            if m > 0 {
                                match data {
                                    Some(form) => {
                                        self.ir.data(s, "fragments/", k, 0, (pos + 8, m), form).map_err(hard)?;
                                    }
                                    None => {
                                        self.value(s, "fragments/", k, &format!("bytes[{m}]"), pos + 8, m)?;
                                    }
                                }
                            }
                            j = Some(k + 1);
                        }
                    }
                    pos += 8 + m;
                }
            }
        }
    }

    /// The top-level Pixel Data.
    fn pixel(&mut self, d: u32, img: &Image, lay: &Layout) -> R<u32> {
        let el = img.pixel;
        let s = self.ir.struct_(d, &tag_key(PIXEL_DATA), NO_INDEX, 0, Some((el.at, lay.end - el.at))).map_err(hard)?;
        self.value(s, "header", NO_INDEX, &format!("{{{}}}", header_fields(&el, img.enc)), el.at, el.value - el.at)?;
        // the codec in the file's terms, its Transfer Syntax UID: the Zarr codec that decodes it
        // is an output's decision (design/IR.md §2
        // <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>)
        let codec = json!({"transfer_syntax": img.syntax});
        let geometry = json!({"rows": img.rows, "columns": img.columns, "samples": img.spp, "bits_allocated": img.bits_allocated,
            "pixel_representation": u8::from(img.signed), "photometric": img.photometric});
        let form = Form::whole(Some(geometry), Some(codec));
        if img.codec == "native" {
            let f = lay.frame_size;
            let first = self.ir.data(s, "frames/", 0, 0, (el.value, f), &form).map_err(hard)?;
            if lay.stored > 1 {
                let at = self.ir.runs.partition_point(|x| x.0 < first);
                self.ir.runs.insert(at, (first, lay.stored, f));
                if let Some(b) = self.ir.budget.as_mut() {
                    b.spent_elements += lay.stored - 1;
                    if b.spent_elements > b.elements {
                        return Err(hard(Error::over("elements", format!("more than {} IR elements", b.elements))));
                    }
                }
            }
            let extra = el.length as u64 - lay.stored * f;
            if extra == 1 && lay.extra.is_none() {
                self.value(s, "padding", NO_INDEX, "bytes[1]", el.end() - 1, 1)?;
            }
            return Ok(s);
        }
        match &lay.eot {
            None => {
                self.fragments(s, el.value, self.b.size, true, Some(&form))?;
            }
            Some((data, headers, _)) => {
                let t = self.ir.struct_(s, "offset_table", NO_INDEX, 0, Some((el.value, 8))).map_err(hard)?;
                self.mark_value(t, "header", NO_INDEX, el.value, true)?;
                for (f, &(o, m)) in data.iter().enumerate() {
                    if *headers {
                        self.mark_value(s, "fragment_headers/", f as u64, o - 8, true)?;
                    }
                    self.ir.data(s, "fragments/", f as u64, 0, (o, m), &form).map_err(hard)?;
                }
                if let Some(p) = lay.delimiter {
                    self.mark_value(s, "end", NO_INDEX, p, true)?;
                }
            }
        }
        Ok(s)
    }
}

#[derive(Default)]
struct Names {
    present: HashSet<u32>,
    dups: u64,
    pads: u64,
}

impl Dicom {
    /// The caller's limits on the IR it builds (`crate::Parser::limits`).
    pub fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.ir.limit(limits)?;
        self.rules = rules::bound("dicom", limits);
        Ok(())
    }
}

crate::parser!(Dicom, Description);

/// The DICOM profile's file run (formats/dicom/spec.md).
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = Description;
    /// `DICM` after the 128-byte preamble (tested first: a dual-personality file's preamble may
    /// hold a TIFF header).
    fn detect(&self, head: &[u8]) -> bool {
        head.len() >= 132 && &head[128..132] == b"DICM"
    }
    fn parser(&self, size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::of::<Dicom>(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sample is an integer of Bits Allocated, signed as Pixel Representation says, with a byte
    /// order of more than 8 bits.
    #[test]
    fn a_sample_is_an_integer_of_bits_allocated() {
        let int = |bits, signed, order| Some(StoredType::Int { bits, signed, order });
        assert_eq!(sample_type(1, false, Order::Big), int(1, false, None));
        assert_eq!(sample_type(8, true, Order::Big), int(8, true, None));
        assert_eq!(sample_type(16, false, Order::Big), int(16, false, Some(Order::Big)));
        assert_eq!(sample_type(32, true, Order::Little), int(32, true, Some(Order::Little)));
    }

    #[test]
    fn a_sample_of_a_size_the_profile_does_not_read_has_no_type() {
        assert_eq!([0, 12, 24, 64].map(|bits| sample_type(bits, false, Order::Little)), [None, None, None, None]);
    }

    #[test]
    fn a_signed_sample_of_1_bit_has_no_type() {
        assert_eq!(sample_type(1, true, Order::Little), None);
    }

    /// A stream in three ranges reads the same within a range, across them and to its end.
    #[test]
    fn a_stream_runs_through_its_ranges() {
        let mut b = Bytes::new(20);
        b.feed(0, (0..20).collect());
        let ranges = [(2, 3), (10, 1), (15, 4)]; // 2 3 4 10 15 16 17 18
        let stream = Stream::new(&b, &ranges);
        for (k, n, want) in [
            (0, 2, Some(vec![2, 3])),
            (2, 1, Some(vec![4])),
            (2, 3, Some(vec![4, 10, 15])),
            (3, 2, Some(vec![10, 15])),
            (4, 4, Some(vec![15, 16, 17, 18])),
            (5, 4, None),
            (8, 1, None),
        ] {
            assert_eq!(stream.get(k, n), Ok(want), "{k} {n}");
        }
        assert_eq!(Stream::new(&b, &[]).get(0, 1), Ok(None));
    }

    #[test]
    fn a_streams_bytes_not_held_are_missed() {
        let mut b = Bytes::new(20);
        b.feed(0, (0..5).collect());
        assert_eq!(Stream::new(&b, &[(2, 3), (10, 4)]).get(2, 3), Err(Fail::Miss(10, 2)));
    }

    /// `stream`'s head, one range, all of it held, of `spp` components.
    fn head_of(stream: Vec<u8>, spp: u64) -> R<Option<J2kHead>> {
        let n = stream.len() as u64;
        let mut b = Bytes::new(n);
        b.feed(0, stream);
        j2k_head(&b, &[(0, n)], spp)
    }

    /// A codestream's SIZ of `ssiz`, `Csiz` their number.
    fn siz(ssiz: &[u8]) -> Vec<u8> {
        let mut h = vec![0xFF, 0x4F, 0xFF, 0x51];
        h.resize(40, 0);
        h.extend((ssiz.len() as u16).to_be_bytes());
        h.extend(ssiz.iter().flat_map(|&s| [s, 1, 1]));
        h
    }

    /// A codestream's SIZ gives its components' number, precisions and signs; a JP2 file is only
    /// that.
    #[test]
    fn a_frames_head_is_its_codestreams_siz_or_a_jp2_file() {
        let head = |jp2, components, precision, least, signed, mixed| J2kHead { jp2, components, precision, least, signed, mixed };
        for (stream, spp, want) in [
            (siz(&[7]), 1, head(false, 1, 8, 8, false, false)),
            (siz(&[0x8F]), 1, head(false, 1, 16, 16, true, false)),
            (siz(&[15, 11, 11]), 3, head(false, 3, 16, 12, false, false)),
            (siz(&[7, 0x87, 7]), 3, head(false, 3, 8, 8, true, true)),
            (siz(&[7, 7, 7, 7]), 3, head(false, 4, 8, 8, false, false)),
            ([&JP2_SIGNATURE[..], &[0; 33]].concat(), 1, head(true, 0, 0, 0, false, false)),
            (JP2_SIGNATURE.to_vec(), 3, head(true, 0, 0, 0, false, false)),
        ] {
            assert_eq!(head_of(stream, spp), Ok(Some(want)), "{want:?}");
        }
    }

    #[test]
    fn a_frame_neither_a_codestream_nor_a_jp2_file_has_no_head() {
        assert_eq!([vec![0; 45], vec![0; 12]].map(|s| head_of(s, 1)), [Ok(None), Ok(None)]);
    }

    #[test]
    fn a_frame_shorter_than_its_siz_has_no_head() {
        assert_eq!([siz(&[7])[..44].to_vec(), siz(&[7, 7])].map(|s| head_of(s, 3)), [Ok(None), Ok(None)]);
    }
}
