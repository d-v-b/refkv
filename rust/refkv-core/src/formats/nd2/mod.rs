//! A sans-IO parser of ND2 files into the IR (formats/nd2/spec.md, formats/nd2/spec.md):
//! it never reads; it asks for batches of ranges (`step`), is given their bytes
//! (`feed`), and holds them only until the step that uses them.
//!
//! Rounds: (1) the signature and the tail; (2) the chunk map's header; (3) its
//! data; (4) every chunk's 16-byte header, in one batch; (5) the three chunks the
//! convention reads, and `CustomDataVar|CustomDataV2_0!`; (6) the chunks the
//! source metadata decodes, within its budget. The schema (`src/formats/nd2/schema.json`) is
//! checked after round 5: a file that fails is rejected there, and nowhere else in the parser. Its
//! `convention_constraints` are refkv's convention's, which its plan checks (`plan::admit`).

use crate::error::Error;

use crate::ir::check;
use crate::ir::transform::Transform;
use crate::ir::*;
use lv::Decoded;
use schema::FrameHead;
use serde_json::{json, Value as J};
use crate::infra::text::utf8_or_latin1;
use crate::infra::xml;
use crate::infra::fed::{Fed, Overlap, Word};
use std::collections::HashMap;
use crate::parse::step::Step;
use crate::rules::{self, Bound};

pub mod description;
mod stored;
pub mod lv;
pub mod schema;

pub const FILE_SIGNATURE: &[u8] = b"ND2 FILE SIGNATURE CHUNK NAME01!";
pub const MAP_SIGNATURE: &[u8] = b"ND2 CHUNK MAP SIGNATURE 0000001!";
pub const FILEMAP_NAME: &[u8] = b"ND2 FILEMAP SIGNATURE NAME 0001!";
pub const DECLARATIONS: &[u8] = b"CustomDataVar|CustomDataV2_0!";
const PROFILE: [&[u8]; 3] = [
    b"ImageAttributesLV!",
    b"ImageMetadataLV!",
    b"ImageMetadataSeqLV|0!",
];
const STREAMS: [&str; 8] = [
    "AcqTimesCache",
    "AcqTimes2Cache",
    "X",
    "Y",
    "Z",
    "Z1",
    "Z2",
    "AcqFramesCache",
];
const HEADER: &str = "{magic:<u4,name_length:<u4,data_length:<u8}";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Start,
    Head,
    MapHeader,
    MapName,
    MapData,
    Heads,
    Profile,
    Meta,
    Done,
}

/// How a chunk's data was decoded for the source metadata.
enum Tree {
    Lv(Decoded),
    Xml(xml::El),
}

pub struct Nd2 {
    size: u64,
    phase: Phase,
    asked: Vec<(u64, u64)>,
    got: Fed,
    pub ir: Ir,
    map: (u64, u32, u64), // offset, name length, data length
    /// the map's chunks, in map order: (name, offset of its last record)
    chunks: Vec<(Vec<u8>, u64)>,
    index: HashMap<Vec<u8>, usize>,
    heads: Vec<Option<(u32, u32, u64)>>,
    profile: [Option<Decoded>; 3],
    facts: Option<schema::Facts>,
    trees: HashMap<usize, Tree>,
    /// the chunks the source metadata decodes, in map order: (chunk, element,
    /// records and byte-array bytes: a lower bound of its JSON's size)
    decoded: Vec<(usize, u32, u64)>,
    used: u64,
    declared: Vec<(String, &'static str, usize)>,
    /// the struct of each chunk the convention reads, and the element of its data, for the
    /// stored arrays (`stored.rs`)
    declaring: [(Option<u32>, Option<u32>); 3],
    pub requests: u64,
    pub requested: u64,
    /// the model's rules, bound to the caller's limits (`Nd2::limits`)
    rules: Bound,
}

/// `ImageDataSeq|<f>!` with f decimal without leading zeros, at most 20 digits: f.
fn frame_index(name: &[u8]) -> Option<u128> {
    let d = name.strip_prefix(b"ImageDataSeq|")?.strip_suffix(b"!")?;
    if d.is_empty()
        || d.len() > 20
        || !d.iter().all(|c| c.is_ascii_digit())
        || (d.len() > 1 && d[0] == b'0')
    {
        return None;
    }
    Some(d.iter().fold(0u128, |a, &c| a * 10 + (c - b'0') as u128))
}

fn is_family(name: &[u8]) -> bool {
    let Some(rest) = name
        .strip_prefix(b"CustomDataSeq|")
        .and_then(|r| r.strip_suffix(b"!"))
    else {
        return false;
    };
    let Some(bar) = rest.iter().rposition(|&c| c == b'|') else {
        return false;
    };
    let (mid, d) = (&rest[..bar], &rest[bar + 1..]);
    !mid.is_empty()
        && !d.is_empty()
        && d.iter().all(|c| c.is_ascii_digit())
        && (d.len() == 1 || d[0] != b'0')
}

fn lv_named(name: &[u8]) -> bool {
    name.ends_with(b"LV!") || name.windows(3).any(|w| w == b"LV|")
}

fn max_safe() -> u64 {
    (1 << 53) - 1
}

impl Nd2 {
    pub fn new(size: u64) -> Self {
        Nd2 {
            size,
            phase: Phase::Start,
            asked: Vec::new(),
            got: Fed::new(Overlap::Replace),
            ir: {
                // the records the convention's decode limits allow: its own chunks' and
                // the source metadata's (each LV record is at least 3 bytes)
                let mut ir = Ir::new(size);
                if let Some(b) = ir.budget.as_mut() {
                    let model = rules::defaults("nd2");
                    b.grow("records", model.limit_u64("profile_records").saturating_add(model.limit_u64("source_bytes") / 3));
                }
                ir
            },
            map: (0, 0, 0),
            chunks: Vec::new(),
            index: HashMap::new(),
            heads: Vec::new(),
            profile: [None, None, None],
            facts: None,
            trees: HashMap::new(),
            decoded: Vec::new(),
            used: 0,
            declared: Vec::new(),
            declaring: [(None, None); 3],
            requests: 0,
            requested: 0,
            rules: rules::defaults("nd2"),
        }
    }

    /// The levels of LV records a decode reads, and the bytes a profile chunk's compressed record
    /// inflates to (the budgets `nd2.lv_depth` and `nd2.inflate`, at the caller's values; a raised
    /// value past a u32's or u64's range saturates).
    fn within(&self, inflate: Option<u64>, budget: Option<&'static str>) -> lv::Within {
        lv::Within { inflate, budget, depth: u32::try_from(self.rules.limit_u64("lv_depth")).unwrap_or(u32::MAX) }
    }

    /// The levels of LV records the source metadata decodes a chunk to (the budget `nd2.lv_depth`,
    /// as the profile's), and the bytes its compressed record inflates to (`inflate`, what is left
    /// of the budget `nd2.source_bytes`) (formats/nd2/spec.md §5.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>).
    fn source_within(&self, inflate: u64) -> lv::Within {
        self.within(Some(inflate), Some("nd2.source_bytes"))
    }

    /// The source metadata's budget of bytes, `nd2.source_bytes`, the caller's value.
    fn source_bytes(&self) -> u64 {
        self.rules.limit_u64("source_bytes")
    }

    /// The refusal of a chunk of the source metadata whose bytes, and what its compressed LV
    /// record inflates to, take the chunks past the budget `nd2.source_bytes`.
    fn over_source_bytes(&self) -> Error {
        Error::over("nd2.source_bytes", format!("the source metadata's chunks take more than {} bytes", self.source_bytes()))
    }

    /// An XML variant chunk's document, read within the budget `nd2.xml_depth`: None where the
    /// chunk is not one.
    fn xml_variant(&self, data: &[u8]) -> crate::error::Res<Option<xml::El>> {
        let most = self.rules.limit_u64("xml_depth");
        xml::variant(data, usize::try_from(most).unwrap_or(usize::MAX))
            .map_err(|xml::TooDeep| Error::over("nd2.xml_depth", format!("XML variant elements nested more than {most} deep")))
    }

    /// The bytes of a requested range (or of part of one).
    fn bytes(&self, o: u64, n: u64) -> crate::error::Res<&[u8]> {
        // the range may lie in a merged response that starts before a smaller one
        self.got.get(o, n).ok_or_else(|| Error::internal(format!("bytes [{o}, {}) were not read", o + n)))
    }

    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        self.got.feed(offset, data);
    }

    fn ask(&mut self, ranges: Vec<(u64, u64)>) -> Step {
        let ranges: Vec<(u64, u64)> = ranges.into_iter().filter(|r| r.1 > 0).collect();
        self.requests += ranges.len() as u64;
        self.requested += ranges.iter().map(|r| r.1).sum::<u64>();
        self.asked = ranges.clone();
        Step::Read(ranges)
    }

    fn outside(&self, o: u64, n: u64) -> bool {
        o.checked_add(n).is_none_or(|e| e > self.size)
    }

    /// The next batch of ranges to read, having used what was fed.
    pub fn step(&mut self) -> crate::error::Res<Step> {
        for &(o, n) in &self.asked {
            self.bytes(o, n)?;
        }
        let r = self.advance();
        if r.is_err() {
            self.got.clear();
        }
        r
    }

    fn advance(&mut self) -> crate::error::Res<Step> {
        let size = self.size;
        match self.phase {
            Phase::Start => {
                if size < 112 {
                    return Err(Error::rejected("not an ND2 file (too short for its signature chunk)"));
                }
                self.phase = Phase::Head;
                Ok(self.ask(vec![(0, 112), (size - 40, 40)]))
            }
            Phase::Head => {
                let h = self.bytes(0, 112)?.to_vec();
                let (magic, n, d) = (u32::le_at(&h, 0), u32::le_at(&h, 4), u64::le_at(&h, 8));
                if magic != schema::limit("chunk_magic") as u32 {
                    return Err(Error::rejected("no ND2 chunk at 0"));
                }
                if &h[16..48] != FILE_SIGNATURE || n != 32 || d != 64 {
                    return Err(Error::rejected("not an ND2 file (bad signature chunk)"));
                }
                let ver = &h[48..112];
                let digits: Vec<u8> = ver
                    .iter()
                    .skip(3)
                    .take_while(|c| c.is_ascii_digit())
                    .copied()
                    .collect();
                let ok = ver.starts_with(b"Ver")
                    && !digits.is_empty()
                    && ver.get(3 + digits.len()) == Some(&b'.');
                let major = digits
                    .iter()
                    .fold(0u128, |a, &c| (a * 10 + (c - b'0') as u128).min(1 << 64));
                if !ok || major < 3 {
                    return Err(Error::rejected(format!("unsupported ND2 version {:?}",
                        String::from_utf8_lossy(&ver[..8])
                    )));
                }
                let tail = self.bytes(size - 40, 40)?.to_vec();
                if &tail[..32] != MAP_SIGNATURE {
                    return Err(Error::rejected("no ND2 chunk map signature"));
                }
                let m = u64::le_at(&tail, 32);
                let ir = &mut self.ir;
                let s = ir.struct_(0, "signature", NO_INDEX, 0, Some((0, 112)))?;
                ir.value(s, "header", NO_INDEX, HEADER, 0, (0, 16), Some(&h[..16]))?;
                ir.value(
                    s,
                    "name",
                    NO_INDEX,
                    "ascii[32]",
                    0,
                    (16, 32),
                    Some(&h[16..48]),
                )?;
                ir.value(
                    s,
                    "data",
                    NO_INDEX,
                    "ascii[64]",
                    0,
                    (48, 64),
                    Some(&h[48..112]),
                )?;
                ir.value(
                    0,
                    "tail",
                    NO_INDEX,
                    "{signature:ascii[32],offset:<u8}",
                    0,
                    (size - 40, 40),
                    Some(&tail),
                )?;
                if m > max_safe() {
                    return Err(Error::rejected(format!("chunk offset {m} is too large")));
                }
                if self.outside(m, 16) {
                    return Err(Error::rejected(format!("read of [{m}, {}) outside the {size}-byte file",
                        m + 16
                    )));
                }
                self.map.0 = m;
                self.phase = Phase::MapHeader;
                let n = (16 + 64).min(size - m);
                Ok(self.ask(vec![(m, n)]))
            }
            Phase::MapHeader | Phase::MapName => {
                let m = self.map.0;
                let h = self.bytes(m, 16)?.to_vec();
                let (magic, n, d) = (u32::le_at(&h, 0), u32::le_at(&h, 4), u64::le_at(&h, 8));
                if magic != schema::limit("chunk_magic") as u32 {
                    return Err(Error::rejected(format!("no ND2 chunk at {m}")));
                }
                if d > max_safe() {
                    return Err(Error::rejected("chunk length too large"));
                }
                if self.outside(m + 16, n as u64) {
                    return Err(Error::rejected("the chunk map's name lies outside the file"));
                }
                if self.bytes(m + 16, n as u64).is_err() {
                    self.phase = Phase::MapName;
                    return Ok(self.ask(vec![(m + 16, n as u64)]));
                }
                let name = self.bytes(m + 16, n as u64)?;
                let name = name.split(|&c| c == 0).next().unwrap_or(&[]);
                if name != FILEMAP_NAME {
                    return Err(Error::rejected("bad ND2 chunk map chunk"));
                }
                if self.outside(m + 16 + n as u64, d) {
                    return Err(Error::rejected("the chunk map's data lies outside the file"));
                }
                self.map = (m, n, d);
                self.phase = Phase::MapData;
                Ok(self.ask(vec![(m + 16 + n as u64, d)]))
            }
            Phase::MapData => self.map_data(),
            Phase::Heads => self.heads_done(),
            Phase::Profile => self.profile_done(),
            Phase::Meta => {
                self.meta_done()?;
                self.phase = Phase::Done;
                self.got.clear();
                Ok(Step::Done)
            }
            Phase::Done => Ok(Step::Done),
        }
    }

    fn map_data(&mut self) -> crate::error::Res<Step> {
        let (m, n, d) = self.map;
        let start = m + 16 + n as u64;
        let data = self.bytes(start, d)?.to_vec();
        let head = self.bytes(m, 16)?.to_vec();
        let name = self.bytes(m + 16, n as u64)?.to_vec();
        let mut records: Vec<(usize, usize)> = Vec::new(); // (name start, record end) of each record
        let mut pos = 0usize;
        let end_at;
        loop {
            let Some(e) = data[pos..].iter().position(|&c| c == b'!').map(|k| pos + k) else {
                return Err(Error::rejected("unterminated ND2 chunk map"));
            };
            let cname = &data[pos..e + 1];
            if cname == MAP_SIGNATURE {
                end_at = (pos, e + 1);
                break;
            }
            if e + 17 > data.len() {
                return Err(Error::rejected("truncated ND2 chunk map record"));
            }
            let offset = u64::le_at(&data, e + 1);
            match self.index.get(cname) {
                Some(&k) => self.chunks[k].1 = offset,
                None => {
                    self.index.insert(cname.to_vec(), self.chunks.len());
                    self.chunks.push((cname.to_vec(), offset));
                }
            }
            records.push((pos, e + 17));
            pos = e + 17;
        }
        let ir = &mut self.ir;
        let s = ir.struct_(0, "map", NO_INDEX, 0, Some((m, 16 + n as u64 + d)))?;
        ir.value(s, "header", NO_INDEX, HEADER, 0, (m, 16), Some(&head))?;
        ir.value(
            s,
            "name",
            NO_INDEX,
            &format!("bytes[{n}]"),
            0,
            (m + 16, n as u64),
            Some(&name),
        )?;
        for (i, &(a, b)) in records.iter().enumerate() {
            let k = b - a - 16;
            ir.value(
                s,
                "records/",
                i as u64,
                &format!("{{name:bytes[{k}],offset:<u8,size:<u8}}"),
                0,
                (start + a as u64, (b - a) as u64),
                Some(&data[a..b]),
            )?;
        }
        ir.value(
            s,
            "end",
            NO_INDEX,
            "bytes[32]",
            0,
            (start + end_at.0 as u64, 32),
            Some(&data[end_at.0..end_at.1]),
        )?;
        let rest = d - end_at.1 as u64;
        if rest > 0 {
            ir.value(
                s,
                "rest",
                NO_INDEX,
                &format!("bytes[{rest}]"),
                0,
                (start + end_at.1 as u64, rest),
                None,
            )?;
        }
        self.got.clear();
        let size = self.size;
        let ranges: Vec<(u64, u64)> = self
            .chunks
            .iter()
            .filter(|c| c.1 <= size.saturating_sub(16))
            .map(|c| (c.1, 16))
            .collect();
        self.phase = Phase::Heads;
        Ok(self.ask(ranges))
    }

    /// A chunk's data (offset, length), when its header lies within the file, has
    /// the magic, and its data lies within the file (the chunk takes part).
    fn data_of(&self, k: usize) -> Option<(u64, u64)> {
        let (magic, n, d) = self.heads[k]?;
        if magic != schema::limit("chunk_magic") as u32 {
            return None;
        }
        let start = self.chunks[k].1 + 16 + n as u64;
        if start.checked_add(d).is_none_or(|e| e > self.size) {
            return None;
        }
        Some((start, d))
    }

    fn heads_done(&mut self) -> crate::error::Res<Step> {
        let size = self.size;
        let mut heads = Vec::with_capacity(self.chunks.len());
        for (_, o) in &self.chunks {
            heads.push(if *o <= size.saturating_sub(16) {
                let h = self.bytes(*o, 16)?;
                Some((u32::le_at(h, 0), u32::le_at(h, 4), u64::le_at(h, 8)))
            } else {
                None
            });
        }
        self.heads = heads;
        self.got.clear();
        // the three chunks the convention reads: their headers MUST be chunk headers
        let mut ranges = Vec::new();
        if !self.index.contains_key(PROFILE[0]) {
            return Err(Error::rejected("no ImageAttributesLV! chunk"));
        }
        for name in PROFILE {
            let Some(&k) = self.index.get(name) else {
                continue;
            };
            let o = self.chunks[k].1;
            if o > max_safe() {
                return Err(Error::rejected(format!("chunk offset {o} is too large")));
            }
            let Some((magic, n, d)) = self.heads[k] else {
                return Err(Error::rejected(format!("read of [{o}, {}) outside the {size}-byte file",
                    o.saturating_add(16)
                )));
            };
            if magic != schema::limit("chunk_magic") as u32 {
                return Err(Error::rejected(format!("no ND2 chunk at {o}")));
            }
            if d > max_safe() {
                return Err(Error::rejected("chunk length too large"));
            }
            if self.outside(o + 16, n as u64) || self.outside(o + 16 + n as u64, d) {
                return Err(Error::rejected(format!("chunk {} lies outside the file", utf8_or_latin1(name))));
            }
            ranges.push((o + 16 + n as u64, d));
        }
        if let Some(&k) = self.index.get(DECLARATIONS) {
            if let Some((s, d)) = self.data_of(k) {
                if d > self.source_bytes() {
                    return Err(self.over_source_bytes());
                }
                if d > 0 {
                    ranges.push((s, d));
                }
            }
        }
        self.phase = Phase::Profile;
        Ok(self.ask(ranges))
    }

    fn frame_heads(&self) -> Vec<FrameHead> {
        let mut out = Vec::new();
        for (k, (name, o)) in self.chunks.iter().enumerate() {
            if let Some(f) = frame_index(name) {
                if f < u64::MAX as u128 {
                    out.push(FrameHead {
                        f: f as u64,
                        offset: *o,
                        head: self.heads[k],
                    });
                }
            }
        }
        out
    }

    fn profile_done(&mut self) -> crate::error::Res<Step> {
        let most = self.rules.limit_u64("profile_records");
        let mut room = i64::try_from(most).unwrap_or(i64::MAX);
        let within = self.within(Some(self.rules.limit_u64("inflate")), Some("nd2.inflate"));
        for (i, name) in PROFILE.iter().enumerate() {
            let Some(&k) = self.index.get(*name) else {
                continue;
            };
            let (_, n, d) = self.heads[k].unwrap();
            let start = self.chunks[k].1 + 16 + n as u64;
            let data = self.bytes(start, d)?;
            let a = lv::decode(data, within, false, Some(&mut room));
            match a.result {
                Ok(dec) => self.profile[i] = Some(dec),
                Err(lv::LvErr::TooLarge) => {
                    return Err(Error::over("nd2.profile_records", format!("the profile's chunks hold more than {most} LV records and byte-array bytes")));
                }
                Err(lv::LvErr::Over(e)) => return Err(e),
                Err(e) => return Err(Error::Rejected(e.message())),
            }
        }
        let frames = self.frame_heads();
        fn view(d: &Option<Decoded>) -> Option<(&[lv::Rec], &[u8])> {
            d.as_ref()
                .map(|x| (x.records.as_slice(), x.bytes.as_slice()))
        }
        let facts = schema::check_nd2(
            &self.rules,
            view(&self.profile[0]),
            view(&self.profile[1]),
            view(&self.profile[2]),
            &frames,
            self.size,
        )?;
        self.facts = Some(facts);
        // the source metadata: the declarations first (their bytes within the budget, which the
        // read of them checked)
        let budget = self.source_bytes();
        if let Some(&k) = self.index.get(DECLARATIONS) {
            if let Some((s, d)) = self.data_of(k) {
                if d > 0 {
                    let el = self.xml_variant(self.bytes(s, d)?)?;
                    self.used += d;
                    if let Some(el) = el {
                        self.declared = xml::declared_streams(&el);
                        self.trees.insert(k, Tree::Xml(el));
                    }
                }
            }
        }
        // what the source metadata will decode, within its budget (a lower bound of what it
        // spends: the bytes it inflates are not known yet, so that a chunk past the budget here is
        // past it when it is decoded)
        let mut est = self.used;
        let mut ranges = Vec::new();
        for k in self.candidates() {
            let Some((s, d)) = self.data_of(k) else {
                continue;
            };
            if self.chunks[k].0 == DECLARATIONS {
                continue;
            }
            // the profile's chunks, decoded within its budgets, charge nothing
            if d == 0 || PROFILE.contains(&self.chunks[k].0.as_slice()) {
                continue;
            }
            if est.saturating_add(d) > budget {
                return Err(self.over_source_bytes());
            }
            est += d;
            ranges.push((s, d));
        }
        self.got.clear();
        self.phase = Phase::Meta;
        Ok(self.ask(ranges))
    }

    /// The chunks the source metadata would decode, in map order (formats/nd2/spec.md §5
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#5-source-metadata>):
    /// not frames, families or streams, not empty, and not named like an earlier chunk.
    fn candidates(&self) -> Vec<usize> {
        let n_frames = self.facts.as_ref().map(|f| f.frames).unwrap_or(0.0);
        let mut streams: Vec<Vec<u8>> = STREAMS
            .iter()
            .map(|s| format!("CustomData|{s}!").into_bytes())
            .collect();
        for (sid, _, _) in &self.declared {
            if !STREAMS.contains(&sid.as_str()) {
                streams.push(format!("CustomData|{sid}!").into_bytes());
            }
        }
        let mut texts = std::collections::HashSet::new();
        let mut out = Vec::new();
        for (k, (name, _)) in self.chunks.iter().enumerate() {
            if frame_index(name).is_some_and(|f| (f as f64) < n_frames) {
                continue;
            }
            let Some((_, d)) = self.data_of(k) else {
                continue;
            };
            let is_frame = name.starts_with(b"ImageDataSeq|");
            let text = utf8_or_latin1(name);
            if d == 0
                || is_frame
                || texts.contains(&text)
                || is_family(name)
                || streams.contains(name)
            {
            } else if lv_named(name)
                || name.starts_with(b"CustomDataVar|")
                || name.starts_with(b"CustomData|")
            {
                out.push(k);
            }
            if !is_frame {
                texts.insert(text);
            }
        }
        out
    }

    /// What the source metadata decodes of chunk `k` (a candidate, in map order), within its
    /// budgets, and whether it decodes; its bytes are dropped once used. A chunk past a budget
    /// refuses the input; one that is not what it is decoded as stays bytes.
    fn sm_decode(&mut self, k: usize) -> crate::error::Res<(Option<Tree>, bool)> {
        let budget = self.source_bytes();
        let (s, d) = self.data_of(k).unwrap();
        if self.chunks[k].0 == DECLARATIONS {
            let t = self.trees.remove(&k);
            let ok = t.is_some();
            return Ok((t, ok));
        }
        // a profile's chunk: its decode, within the profile's budgets, which charges nothing
        // (formats/nd2/spec.md §5.1
        // <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>)
        if let Some(p) = PROFILE
            .iter()
            .position(|n| *n == self.chunks[k].0.as_slice())
        {
            let dec = self.profile[p].take();
            let ok = d > 0 && dec.is_some();
            return Ok((dec.map(Tree::Lv), ok));
        }
        if self.used.saturating_add(d) > budget {
            return Err(self.over_source_bytes());
        }
        let data = self
            .got
            .take(s)
            .ok_or_else(|| Error::internal(format!("bytes [{s}, {}) were not read", s + d)))?;
        let name = &self.chunks[k].0;
        if name.starts_with(b"CustomDataVar|") {
            self.used += d;
            return Ok(match self.xml_variant(&data)? {
                Some(el) => (Some(Tree::Xml(el)), true),
                None => (None, false),
            });
        }
        // its records, at least 3 bytes each, are held within its bytes' budget and the IR's records
        let a = lv::decode(&data, self.source_within(budget - self.used - d), !lv_named(name), None);
        self.used += d + a.inflated.unwrap_or(0);
        Ok(match a.result {
            Ok(dec) => (Some(Tree::Lv(dec)), true),
            Err(lv::LvErr::TooLarge) => return Err(Error::internal("an LV decode with no room past its room")),
            // what is left of the budget, which a compressed record inflates past
            Err(lv::LvErr::Over(e)) if e.limit() == Some("nd2.source_bytes") => return Err(self.over_source_bytes()),
            Err(lv::LvErr::Over(e)) => return Err(e),
            // not what it is decoded as: its bytes
            Err(lv::LvErr::Rejected(_) | lv::LvErr::Lossy(_)) => (None, false),
        })
    }

    /// The chunks in map order, each decoded (when the source metadata decodes
    /// it) and emitted at once, then the frames.
    fn meta_done(&mut self) -> crate::error::Res<()> {
        let candidates: std::collections::HashSet<usize> = self.candidates().into_iter().collect();
        let size = self.size;
        let chunks_el = self.ir.struct_(0, "chunks", NO_INDEX, 0, None)?;
        let is_frame = |name: &[u8]| frame_index(name).is_some_and(|f| f < u64::MAX as u128);
        // the chunks' names (formats/nd2/source-model.md
        // <https://github.com/d-v-b/refkv/blob/main/formats/nd2/source-model.md#elements>): their
        // texts, unique among `chunks`' children
        let texts: Vec<String> = self.chunks.iter().filter(|c| !is_frame(&c.0)).map(|c| utf8_or_latin1(&c.0)).collect();
        let mut names = source_names(&texts, &[]).into_iter();
        let mut frames: Vec<(u64, usize)> = Vec::new();
        for k in 0..self.chunks.len() {
            if is_frame(&self.chunks[k].0) {
                let f = frame_index(&self.chunks[k].0).unwrap_or_default();
                frames.push((f as u64, k));
                continue;
            }
            let (name, nidx) = names.next().ok_or_else(|| Error::internal("a chunk without a name"))?;
            let (tree, sm) = if candidates.contains(&k) {
                self.sm_decode(k)?
            } else {
                // not decoded for the source metadata; the convention's own chunks keep their tree
                let p = PROFILE
                    .iter()
                    .position(|p| *p == self.chunks[k].0.as_slice());
                (
                    p.and_then(|p| self.profile[p].take())
                        .map(Tree::Lv)
                        .or_else(|| self.trees.remove(&k)),
                    false,
                )
            };
            let o = self.chunks[k].1;
            let Some((magic, n, d)) = self.heads[k] else {
                self.ir.struct_(chunks_el, &name, nidx, 0, None)?;
                continue;
            };
            let s = self.chunk(chunks_el, &name, nidx, o, magic, n, d)?;
            let read = PROFILE.iter().position(|p| *p == self.chunks[k].0.as_slice());
            if let Some(p) = read {
                self.declaring[p].0 = Some(s);
            }
            if magic != schema::limit("chunk_magic") as u32 {
                continue;
            }
            let start = o + 16 + n as u64;
            let len = d.min(size.saturating_sub(start.min(size)));
            if len == 0 {
                continue;
            }
            let spent = match &tree {
                Some(Tree::Lv(dec)) => dec.spent,
                _ => 0,
            };
            let el = match tree {
                Some(Tree::Lv(dec)) if dec.compressed => {
                    let form = Form::Derived { transform: Transform::Nd2LvZlib, skip: Some(12), prefix: None, size: Some(dec.bytes.len() as u64) };
                    let e = self.ir.derived(s, "lv", 0, (start, len), &form)?;
                    lv::emit(&mut self.ir, e, e, 0, &dec.bytes, &dec.records)?;
                    Some(e)
                }
                Some(Tree::Lv(dec)) => {
                    let e = self.ir.struct_(s, "lv", NO_INDEX, 0, Some((start, len)))?;
                    lv::emit(&mut self.ir, e, 0, start, &dec.bytes, &dec.records)?;
                    Some(e)
                }
                Some(Tree::Xml(el)) => {
                    let e = self.ir.derived(
                        s,
                        "xml",
                        0,
                        (start, len),
                        &Form::derived(Transform::XmlVariant),
                    )?;
                    let (name, nidx) = source_names(&[&el.name], &[]).remove(0);
                    emit_xml(&mut self.ir, e, e, &el, &name, nidx)?;
                    Some(e)
                }
                None => {
                    self.ir.value(
                        s,
                        "data",
                        NO_INDEX,
                        &format!("bytes[{len}]"),
                        0,
                        (start, len),
                        None,
                    )?;
                    None
                }
            };
            if let Some(p) = read {
                self.declaring[p].1 = el;
            }
            if let (Some(e), true) = (el, sm) {
                self.decoded.push((k, e, spent));
            }
        }
        self.got.clear();
        frames.sort();
        self.emit_frames(&frames)?;
        Ok(())
    }

    /// A chunk's struct, header and name (within the file); its data is the caller's.
    #[allow(clippy::too_many_arguments)]
    fn chunk(
        &mut self,
        parent: u32,
        name: &str,
        nidx: u64,
        o: u64,
        magic: u32,
        n: u32,
        d: u64,
    ) -> Res<u32> {
        let size = self.size;
        let ok = magic == schema::limit("chunk_magic") as u32;
        let end = if ok {
            (o as u128 + 16 + n as u128 + d as u128).min(size as u128) as u64
        } else {
            o + 16
        };
        let s = self.ir.struct_(parent, name, nidx, 0, Some((o, end - o)))?;
        let head = [
            magic.to_le_bytes().as_slice(),
            n.to_le_bytes().as_slice(),
            d.to_le_bytes().as_slice(),
        ]
        .concat();
        self.ir
            .value(s, "header", NO_INDEX, HEADER, 0, (o, 16), Some(&head))?;
        if ok {
            let nl = (n as u64).min(size - o - 16);
            if nl > 0 {
                self.ir.value(
                    s,
                    "name",
                    NO_INDEX,
                    &format!("bytes[{nl}]"),
                    0,
                    (o + 16, nl),
                    None,
                )?;
            }
        }
        Ok(s)
    }

    fn emit_frames(&mut self, frames: &[(u64, usize)]) -> Res<()> {
        let size = self.size;
        let facts = self.facts.as_ref().unwrap();
        let (h, wb, r, compressed, n_frames) = (
            facts.height,
            facts.width_bytes,
            facts.row,
            facts.compressed,
            facts.frames,
        );
        // in the file's terms: its bits per component in memory, and a compressed frame's
        // compression; the data type and codecs are an output's (design/IR.md §2
        // <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>)
        let bits = facts.bpc;
        let (width, comp) = (facts.width, facts.comp);
        let form = |codec: Option<J>, part: RecipePart| Form::data(Some(json!({"shape": [h, width, comp], "bits": bits})), codec, vec![part]);
        let pixels_form = (!compressed).then(|| {
            form(None, if wb == r { RecipePart::Src { offset: 0, length: Some(h * r) } } else { RecipePart::Rows { offset: 0, stride: wb, length: r, count: h } })
        });
        let parent = self.ir.struct_(0, "frames", NO_INDEX, 0, None)?;
        let mut prev: Option<u32> = None;
        for &(f, k) in frames {
            let o = self.chunks[k].1;
            let Some((magic, n, d)) = self.heads[k] else {
                self.ir.struct_(parent, "", f, 0, None)?;
                prev = None;
                continue;
            };
            let s = self.chunk(parent, "", f, o, magic, n, d)?;
            let ok = magic == schema::limit("chunk_magic") as u32;
            let start = o + 16 + n as u64;
            if ok && (f as f64) < n_frames {
                // a placed frame: valid by the schema
                self.ir
                    .value(s, "timestamp", NO_INDEX, "<f8", 0, (start, 8), None)?;
                let px = start + 8;
                if compressed {
                    let form = form(Some(json!({"compression": "zlib"})), RecipePart::Src { offset: 0, length: Some(d - 8) });
                    self.ir.data(s, "pixels", NO_INDEX, 0, (px, d - 8), &form)?;
                } else {
                    let len = (h * wb).min(size - px);
                    self.ir.data(
                        s,
                        "pixels",
                        NO_INDEX,
                        0,
                        (px, len),
                        pixels_form.as_ref().unwrap(),
                    )?;
                    let rest = d - 8 - h * wb;
                    let at = px + h * wb;
                    if rest > 0 && at < size {
                        let rest = rest.min(size - at);
                        self.ir.value(
                            s,
                            "trailing",
                            NO_INDEX,
                            &format!("bytes[{rest}]"),
                            0,
                            (at, rest),
                            None,
                        )?;
                    }
                }
            } else if ok {
                let len = d.min(size.saturating_sub(start.min(size)));
                if len > 0 {
                    self.ir.value(
                        s,
                        "data",
                        NO_INDEX,
                        &format!("bytes[{len}]"),
                        0,
                        (start, len),
                        None,
                    )?;
                }
            }
            match prev {
                Some(p) if self.ir.fold(p, s) => {}
                _ => prev = Some(s),
            }
        }
        Ok(())
    }

    /// The IR, finished (aliases and gaps), with its frames described (`stored.rs`), and the
    /// parser's description of the file.
    pub fn finish(mut self) -> crate::error::Res<crate::parsed::Parsed<description::Description>> {
        if self.phase != Phase::Done {
            return Err(Error::internal("the parse is not done"));
        }
        check::finish(&mut self.ir)?;
        let read = self.facts.take().unwrap();
        let frame = stored::Frame {
            height: read.height,
            width: read.width,
            components: read.comp,
            bits: read.bpc,
            width_bytes: read.width_bytes,
            row: read.row,
            compressed: read.compressed,
        };
        let key = self.declaring[0].0.ok_or_else(|| Error::internal("no ImageAttributesLV! chunk in the IR"))?;
        // the chunks that say what a sample is: the attributes, and the picture's planes
        let declarations: Vec<u32> = [self.declaring[0].1, self.declaring[2].1].into_iter().flatten().collect();
        let stored = stored::described(&self.ir, &frame, read.frames as u64, key, &declarations)?;
        self.ir.describe(stored)?;
        // the description (formats/nd2/spec.md §7.5
        // <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#75-the-description>), with
        // the chunks the IR holds decoded for the source metadata
        let facts = description::Description {
            attributes: read.attributes,
            loops: read.loops.iter().map(description::Loop::of).collect(),
            picture: read.picture,
            chunks: self
                .decoded
                .iter()
                .map(|&(k, element, records)| description::Chunk { name: self.chunks[k].0.clone(), element, records })
                .collect(),
        };
        let stats = crate::parsed::ParseStats { requests: Some(self.requests), requested: Some(self.requested), rounds: None };
        Ok(crate::parsed::Parsed { ir: self.ir, description: facts, stats })
    }
}

/// Emits XML element `el` under `parent` as `name` (with `nidx`); its children are
/// named by their tags, made unique among siblings by `source_names` (formats/nd2/source-model.md
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/source-model.md#elements>).
fn emit_xml(ir: &mut Ir, parent: u32, space: u32, el: &xml::El, name: &str, nidx: u64) -> Res<()> {
    match &el.value {
        Some((rt, v, span)) => {
            let ty = match rt {
                Some(r) => format!("xml:{r}"),
                None => "xml".to_string(),
            };
            ir.value(
                parent,
                name,
                nidx,
                &ty,
                space,
                (span.0 as u64, (span.1 - span.0) as u64),
                Some(v.as_bytes()),
            )?;
        }
        None => {
            let s = ir.struct_(
                parent,
                name,
                nidx,
                space,
                Some((el.span.0 as u64, (el.span.1 - el.span.0) as u64)),
            )?;
            let tags: Vec<&str> = el.children.iter().map(|c| c.name.as_str()).collect();
            for (c, (cname, cidx)) in el.children.iter().zip(source_names(&tags, &[])) {
                // a level of the document: its depth is the caller's limit's (`infra::deep`)
                crate::infra::deep::grow(|| emit_xml(ir, s, space, c, &cname, cidx))?;
            }
        }
    }
    Ok(())
}

impl Nd2 {
    /// The caller's limits on the IR it builds (`crate::Parser::limits`).
    pub fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.ir.limit(limits)?;
        self.rules = rules::bound("nd2", limits);
        // the IR's records grew by the profile's records and the source metadata's at the model's
        // values (`Nd2::new`): by those the caller allows more
        let model = rules::defaults("nd2");
        let more = self.rules.limit_u64("profile_records").saturating_sub(model.limit_u64("profile_records"))
            .saturating_add(self.rules.limit_u64("source_bytes").saturating_sub(model.limit_u64("source_bytes")) / 3);
        if let Some(b) = self.ir.budget.as_mut() {
            b.grow("records", more);
        }
        Ok(())
    }
}

crate::parser!(Nd2, description::Description);

/// The ND2 profile's file run (formats/nd2/spec.md).
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = description::Description;
    /// The chunk magic `DA CE BE 0A`.
    fn detect(&self, head: &[u8]) -> bool {
        head.len() >= 4 && head[..4] == [0xda, 0xce, 0xbe, 0x0a]
    }
    fn parser(&self, size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::of::<Nd2>(size)
    }
    /// It takes exactly the ranges it asked for.
    fn whole(&self) -> bool {
        false
    }
}
