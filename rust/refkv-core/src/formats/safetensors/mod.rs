//! A sans-IO parser of safetensors files into the IR (formats/safetensors/spec.md §8
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#8-safetensors-profile>,
//! and the source model
//! (formats/safetensors/source-model.md
//! <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/source-model.md#the-file-ir>): an 8-byte
//! header length, a JSON header naming each tensor's data type, shape and range, and the buffer
//! of the tensors' data.
//!
//! Rounds: the file's first 64 KiB, which hold the length and, in every file surveyed, the
//! header; then the rest of a longer header. No tensor's data is read. The schema
//! (`src/formats/safetensors/schema.json`) holds every check, in the profile's order.
//!
//! The parser describes every tensor of the header as the file stores it (spec/stored-array.md §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>), presented or
//! not, keyed by its `header` element (`stored`).

use crate::error::Error;

pub mod description;
pub mod plan;
pub mod store;
mod stored;

use crate::infra::fed::{Fed, Overlap, uint};
use crate::ir::*;
use crate::run::step::Step;
use crate::rules::{self, Rules, flag, num, text};
use crate::run::sans::{self, Asked};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value as J};

/// The header's member that is not a tensor.
const METADATA: &str = "__metadata__";

/// Whether a file's first bytes are a safetensors file's (formats/safetensors/spec.md §8.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#81-signature>): a
/// header length from 2 to the library's limit, then `{` and a JSON string, `}` or whitespace.
pub fn detect(head: &[u8]) -> bool {
    if head.len() < 10 {
        return false;
    }
    let n = uint(head, 0, 8, true);
    (2..=100_000_000).contains(&n) && head[8] == b'{' && matches!(head[9], b'"' | b'}' | b' ' | b'\t' | b'\n' | b'\r')
}

/// A JSON value whose objects have no member twice ("Duplicate keys are disallowed", the
/// format), their members in the order written.
struct Strict(J);

impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(StrictVisitor).map(Strict)
    }
}

struct StrictVisitor;

impl<'de> Visitor<'de> for StrictVisitor {
    type Value = J;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_bool<E>(self, v: bool) -> Result<J, E> {
        Ok(J::Bool(v))
    }
    fn visit_i64<E>(self, v: i64) -> Result<J, E> {
        Ok(J::from(v))
    }
    fn visit_u64<E>(self, v: u64) -> Result<J, E> {
        Ok(J::from(v))
    }
    fn visit_f64<E>(self, v: f64) -> Result<J, E> {
        Ok(serde_json::Number::from_f64(v).map_or(J::Null, J::Number))
    }
    fn visit_str<E>(self, v: &str) -> Result<J, E> {
        Ok(J::String(v.to_string()))
    }
    fn visit_string<E>(self, v: String) -> Result<J, E> {
        Ok(J::String(v))
    }
    fn visit_unit<E>(self) -> Result<J, E> {
        Ok(J::Null)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<J, A::Error> {
        let mut v = Vec::new();
        while let Some(Strict(x)) = seq.next_element()? {
            v.push(x);
        }
        Ok(J::Array(v))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<J, A::Error> {
        let mut m = Map::new();
        while let Some(k) = map.next_key::<String>()? {
            // serde_json's arbitrary_precision hands a number that is no i64 or u64 (a float, an
            // integer past 64 bits) as a map of this one member, its literal
            if m.is_empty() && k == crate::infra::json::NUMBER_TOKEN {
                let literal: String = map.next_value()?;
                return crate::infra::json::number_text(&literal).ok_or_else(|| de::Error::custom("number out of range"));
            }
            if m.contains_key(&k) {
                let short: String = k.chars().take(200).collect();
                return Err(de::Error::custom(format!("the member {short:?} appears twice")));
            }
            let Strict(v) = map.next_value()?;
            m.insert(k, v);
        }
        Ok(J::Object(m))
    }
}

/// The header's JSON, each object's members once, or why it is none. A string that is serde_json's
/// number token, which it reads as a number in an object's first key, is refused. The value is
/// `json::parse_binary64`'s (`-0` as −0.0, which serde_json with arbitrary_precision reads as 0):
/// `Strict` checks the members.
fn parse_header(t: &str) -> crate::error::Res<J> {
    if crate::infra::json::has_number_token(t) {
        return Err(Error::rejected(format!("it has the string {:?}, which this parser cannot read", crate::infra::json::NUMBER_TOKEN)));
    }
    serde_json::from_str::<Strict>(t).map_err(|e| Error::Rejected(e.to_string()))?;
    crate::infra::json::parse_binary64(t).ok_or_else(|| Error::rejected("number out of range"))
}

/// A tensor of the header, in its order: its entry's members.
struct Tensor {
    name: String,
    dtype: String,
    shape: Vec<u64>,
    offsets: (u64, u64),
    extra: Map<String, J>,
}

/// An integer from 0 to 2^53 − 1, as the header writes `shape` and `data_offsets`.
fn safe_int(v: &J) -> Option<u64> {
    v.as_u64().filter(|&x| x <= (1 << 53) - 1)
}

/// A tensor of the header's member `name`, `value`, or what is wrong with its entry.
fn entry(name: &str, value: &J) -> Result<Tensor, &'static str> {
    let J::Object(m) = value else { return Err("is not an object") };
    let dtype = m.get("dtype").and_then(J::as_str).ok_or("has no dtype string")?;
    let shape: Option<Vec<u64>> = m.get("shape").and_then(J::as_array).and_then(|a| a.iter().map(safe_int).collect());
    let shape = shape.ok_or("has no shape of integers from 0 to 2^53 - 1")?;
    let offsets: Option<Vec<u64>> = m.get("data_offsets").and_then(J::as_array).and_then(|a| a.iter().map(safe_int).collect());
    let offsets = offsets.filter(|o| o.len() == 2).ok_or("has no data_offsets of two integers from 0 to 2^53 - 1")?;
    let extra = m.iter().filter(|(k, _)| !matches!(k.as_str(), "dtype" | "shape" | "data_offsets")).map(|(k, v)| (k.clone(), v.clone())).collect();
    Ok(Tensor { name: name.to_string(), dtype: dtype.to_string(), shape, offsets: (offsets[0], offsets[1]), extra })
}

/// The bytes of a file the first read takes: its length and, in every file surveyed, its header.
pub fn first_read(rules: &Rules) -> u64 {
    rules.limit("first_read") as u64
}

/// The header's length `N`, from the first 8 bytes `first` of a file of `size` bytes, checked
/// against the library's limit and the file (formats/safetensors/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#82-checks>).
pub fn header_length(rules: &Rules, size: u64, first: &[u8]) -> crate::error::Res<u64> {
    rules.check("length", rules::env([("size", num(size as f64))]))?;
    let n = uint(first, 0, 8, true);
    rules.check("header", rules::env([("length", num(n as f64)), ("size", num(size as f64))]))?;
    Ok(n)
}

/// A checked header: its length and bytes, its `__metadata__`, its tensors in the header's order,
/// and their order in the buffer.
pub struct Header {
    n: u64,
    raw: Vec<u8>,
    metadata: Option<J>,
    tensors: Vec<Tensor>,
    order: Vec<usize>,
}

/// The header `raw`, of `n` bytes, of a file of `size` bytes, read by the profile's checks in
/// their order (formats/safetensors/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#82-checks>).
pub fn check(r: &Rules, size: u64, n: u64, raw: Vec<u8>) -> crate::error::Res<Header> {
    let header = std::str::from_utf8(&raw).ok();
    r.check("text", rules::env([("utf8", flag(header.is_some())), ("brace", flag(raw.first() == Some(&b'{')))]))?;
    let parsed = parse_header(header.unwrap_or_default());
    let problem = parsed.as_ref().err().map_or(crate::expr::V::Absent, |e| text(&e.to_string()));
    r.check("json", rules::env([("problem", problem)]))?;
    let Ok(J::Object(members)) = parsed else { return Err(Error::internal("the header is not an object")) };
    let metadata = members.get(METADATA).cloned();
    if let Some(m) = &metadata {
        let strings = m.as_object().is_some_and(|o| o.values().all(J::is_string));
        r.check("metadata", rules::env([("strings", flag(strings))]))?;
    }
    let short = |s: &str| -> String { s.chars().take(200).collect() };
    let mut tensors = Vec::new();
    for (name, value) in members.iter().filter(|(k, _)| k.as_str() != METADATA) {
        let t = entry(name, value);
        let problem = t.as_ref().err().map_or(crate::expr::V::Absent, |e| text(e));
        r.check("entry", rules::env([("name", text(&short(name))), ("problem", problem)]))?;
        tensors.push(t.map_err(Error::rejected)?);
    }
    for t in &tensors {
        let known = r.entry("types", &t.dtype).is_some();
        r.check("data_type", rules::env([("name", text(&short(&t.name))), ("dtype", text(&t.dtype)), ("known", flag(known))]))?;
    }
    // the offsets and sizes in data_offsets order, ties in the header's (the sort is stable)
    let mut order: Vec<usize> = (0..tensors.len()).collect();
    order.sort_by_key(|&i| tensors[i].offsets);
    let mut start = 0u64;
    for &i in &order {
        let t = &tensors[i];
        let (begin, end) = t.offsets;
        r.check("offsets", rules::env([("name", text(&short(&t.name))), ("begin", num(begin as f64)), ("end", num(end as f64)), ("start", num(start as f64))]))?;
        start = end;
        let k = r.entry("types", &t.dtype).and_then(|e| e["bits"].as_u64()).unwrap_or(8) as u128;
        let bits = t.shape.iter().try_fold(k, |acc, &s| acc.checked_mul(s as u128));
        let shape = format!("[{}]", t.shape.iter().map(u64::to_string).collect::<Vec<_>>().join(", "));
        let length = end - begin;
        r.check("size", rules::env([
            ("name", text(&short(&t.name))), ("dtype", text(&t.dtype)), ("shape", text(&shape)),
            ("whole", flag(bits.is_none_or(|b| b % 8 == 0))),
            ("bits", text(&bits.map_or("more than 2^128".into(), |b| b.to_string()))),
            ("same", flag(bits == Some(length as u128 * 8))),
            ("bytes", text(&bits.map_or("more than 2^125".into(), |b| (b / 8).to_string()))),
            ("length", num(length as f64)),
        ]))?;
    }
    r.check("buffer", rules::env([("end", num(start as f64)), ("buffer", num((size - 8 - n) as f64))]))?;
    Ok(Header { n, raw, metadata, tensors, order })
}

impl Header {
    /// What each tensor's description is built from, in the header's order, before its data has
    /// an element: where the header writes its `dtype`, its shape, its element's bits and its
    /// data's range of the file.
    fn reached(&self, r: &Rules) -> crate::error::Res<Vec<stored::Tensor>> {
        let spans = stored::dtype_spans(&self.raw, METADATA).filter(|s| s.len() == self.tensors.len());
        let spans = spans.ok_or_else(|| Error::internal("the header's dtype values were not found"))?;
        let tensor = |(t, dtype): (&Tensor, (u64, u64))| {
            let bits = r.entry("types", &t.dtype).and_then(|e| e["bits"].as_u64()).ok_or_else(|| Error::internal("an unknown data type"))?;
            let at = (8 + self.n + t.offsets.0, t.offsets.1 - t.offsets.0);
            Ok(stored::Tensor { dtype, shape: t.shape.clone(), bits, at, element: None })
        };
        self.tensors.iter().zip(spans).map(tensor).collect()
    }

    /// Its elements under `parent` (the IR's root, or a store's object described in place),
    /// at offsets from the file's start: the length, the header, and every tensor's data, in the
    /// buffer's order; the description of the header with them (formats/safetensors/spec.md §8.5
    /// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#85-the-description>);
    /// and what the tensors' descriptions are built from, keyed by the `header` element, a
    /// tensor's index its position in the header (spec/stored-array.md §2.1
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#21-keys>).
    fn emit(&self, r: &Rules, ir: &mut Ir, parent: u32) -> crate::error::Res<(description::Description, stored::Tensors)> {
        let (n, tensors) = (self.n, &self.tensors);
        let length = ir.value(parent, "length", NO_INDEX, "<u8", 0, (0, 8), Some(&n.to_le_bytes()))?;
        // a checked header is an object, of two bytes at least
        let header = ir.value(parent, "header", NO_INDEX, &format!("ascii[{n}]"), 0, (8, n), Some(&self.raw))?;
        let mut data = vec![None; tensors.len()];
        for &i in &self.order {
            let t = &tensors[i];
            let (begin, end) = t.offsets;
            if end == begin {
                continue;
            }
            // its recipe alone: its type and shape are its header entry's, and an output's data
            // type and codec are its projection's (design/IR.md §2
            // <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>)
            data[i] = Some(ir.data(parent, "tensors/", i as u64, 0, (8 + n + begin, end - begin), r#"{"recipe":[["src",0,null]]}"#)?);
        }
        let description = self.describe(description::Elements { length, header, tensors: data.clone() });
        let mut reached = self.reached(r)?;
        for (t, d) in reached.iter_mut().zip(data) {
            t.element = d;
        }
        Ok((description, stored::Tensors { key: header, tensors: reached }))
    }

    /// The description of the header (formats/safetensors/spec.md §8.5
    /// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#85-the-description>):
    /// its length, its `__metadata__`, and each tensor in the header's order as its entry gives it,
    /// with none of an output's decisions; with `elements`, the IR's elements of the length, the
    /// header and each tensor's data, where the parser emitted them.
    fn describe(&self, elements: description::Elements) -> description::Description {
        let tensors = self.tensors.iter().map(|t| description::Tensor {
            name: t.name.clone(), dtype: t.dtype.clone(), shape: t.shape.clone(), data_offsets: [t.offsets.0, t.offsets.1],
            extra: (!t.extra.is_empty()).then(|| t.extra.clone()),
        }).collect();
        description::Description { header_length: self.n, metadata: self.metadata.clone(), tensors, elements }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Start,
    Head,
    Done,
}

pub struct Safetensors {
    size: u64,
    phase: Phase,
    fed: Fed,
    ir: Ir,
    rules: &'static Rules,
    asked: Asked,
    description: Option<description::Description>,
    /// the header's tensors, described at finish
    reached: Option<stored::Tensors>,
}

impl Safetensors {
    pub fn new(size: u64) -> Self {
        Safetensors {
            size, phase: Phase::Start, fed: Fed::new(Overlap::MergeKeep), ir: Ir::new(size), rules: rules::of("safetensors"),
            asked: Asked::default(), description: None, reached: None,
        }
    }

    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        self.fed.feed(offset, data);
    }

    pub fn step(&mut self) -> crate::error::Res<Step> {
        let size = self.size;
        let reads = match self.phase {
            Phase::Start => {
                self.phase = Phase::Head;
                vec![(0, size.min(first_read(self.rules)))]
            }
            Phase::Head => {
                let n = header_length(self.rules, size, self.fed.get(0, 8.min(size)).unwrap_or(&[]))?;
                match self.fed.get(8, n) {
                    Some(raw) => {
                        let header = check(self.rules, size, n, raw.to_vec())?;
                        self.phase = Phase::Done;
                        let (description, reached) = header.emit(self.rules, &mut self.ir, 0)?;
                        self.reached = Some(reached);
                        self.description = Some(description);
                        return Ok(Step::Done);
                    }
                    None => {
                        let have = self.fed.reach(8).max(8);
                        vec![(have, 8 + n - have)]
                    }
                }
            }
            Phase::Done => return Ok(Step::Done),
        };
        Ok(self.asked.ask(reads))
    }

    /// The finished IR, with the tensors it reaches described, and the description of the file
    /// (formats/safetensors/spec.md §8.5
    /// <https://github.com/d-v-b/refkv/blob/main/formats/safetensors/spec.md#85-the-description>),
    /// from which the projection makes refkv's plan (`plan.rs`).
    pub fn finish(self) -> crate::error::Res<crate::parsed::Parsed<description::Description>> {
        let description = self.description.ok_or_else(|| Error::internal("the parse is not done"))?;
        let mut parsed = sans::finish(self.phase == Phase::Done, self.ir, description, self.asked.stats())?;
        let (arrays, chains, map) = stored::described(self.reached.as_slice())?;
        parsed.ir.describe(arrays, chains, map)?;
        Ok(parsed)
    }
}

crate::parser!(Safetensors, description::Description);

/// The safetensors profile's file run (formats/safetensors/spec.md).
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = description::Description;
    /// A header length, then `{"` (`detect`).
    fn detect(&self, head: &[u8]) -> bool {
        detect(head)
    }
    fn parser(&self, size: u64) -> crate::run::FileParser<Self::Description> {
        crate::run::FileParser::of::<Safetensors>(size)
    }
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = description::Description;
    type Plan = plan::Plan;
    fn plan(&self, _: &crate::ir::Ir, description: &description::Description, _: &crate::out::Chunking) -> crate::error::Res<plan::Plan> {
        plan::plan(description)
    }
    fn write(&self, ir: &crate::ir::Ir, description: &description::Description, url: &str, copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        let planned = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        crate::project::safetensors::project(ir, &planned, url, copied, chunking)
    }
    fn reads(&self, ir: &crate::ir::Ir, description: &description::Description, chunking: &crate::out::Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        let planned = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        crate::project::safetensors::reads(&planned, chunking)
    }
}

/// The parser of the profile's store run (`StoreFormat`; crate::run::store).
pub fn store_parser(ir: crate::ir::Ir, objects: Vec<u32>, keys: &[(String, u64)], _chunking: &crate::out::Chunking) -> crate::ir::Res<Box<dyn crate::run::store::StoreParser>> {
    Ok(Box::new(store::SafetensorsStore::new(ir, objects, keys)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::out::to_text;

    /// A header's numbers as serde_json reads them without arbitrary_precision, but for an
    /// integer literal, which keeps every digit: a float, in an entry's other members too.
    #[test]
    fn a_header_s_numbers_are_numbers() {
        let text = r#"{"t":{"dtype":"F32","shape":[1],"data_offsets":[0,4],"scale":0.50,"e":1E2,"big":18446744073709551616,"n":-3,"z":-0}}"#;
        let j = parse_header(text).unwrap();
        assert_eq!(to_text(&j), r#"{"t":{"dtype":"F32","shape":[1],"data_offsets":[0,4],"scale":0.5,"e":100.0,"big":18446744073709551616,"n":-3,"z":-0.0}}"#);
        let t = entry("t", &j["t"]).unwrap();
        assert_eq!(t.extra["scale"], serde_json::json!(0.5));
    }

    /// A number out of binary64's range is no JSON the header may hold.
    #[test]
    fn a_number_out_of_range_is_refused() {
        let e = parse_header(r#"{"t":{"x":1e400}}"#).err().unwrap();
        assert!(e.to_string().starts_with("number out of range"), "{e}");
    }

    /// An object whose key is serde_json's number token, which it would read as a number, is
    /// refused.
    #[test]
    fn the_number_token_is_refused() {
        let e = parse_header(r#"{"t":{"$serde_json::private::Number":"0.5"}}"#).err().unwrap();
        assert!(e.to_string().contains("$serde_json::private::Number"), "{e}");
    }
}

/// The profile's store run: the format (`crate::formats::Store`) and refkv's convention of it
/// (`crate::layouts::Convention`).
pub struct Store;

impl crate::formats::Store for Store {
    type Description = description::StoreDescription;
    fn parser(&self, ir: crate::ir::Ir, objects: Vec<u32>, keys: &[(String, u64)], chunking: &crate::out::Chunking)
              -> crate::ir::Res<Box<dyn crate::run::store::StoreParser>> {
        store_parser(ir, objects, keys, chunking)
    }
}

/// refkv's convention of the profile's stores (`crate::layouts::Convention`).
pub struct StoreConvention;

impl crate::layouts::Convention for StoreConvention {
    type Description = description::StoreDescription;
    type Plan = plan::StorePlan;
    fn plan(&self, ir: &crate::ir::Ir, description: &description::StoreDescription, _: &crate::out::Chunking) -> crate::error::Res<plan::StorePlan> {
        plan::plan_store(description, &crate::project::safetensors::listing(ir))
    }
    fn write(&self, ir: &crate::ir::Ir, description: &description::StoreDescription, url: &str, _: &crate::project::Copied,
               chunking: &crate::out::Chunking) -> crate::error::Res<crate::out::Out> {
        let planned = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        crate::project::safetensors::project_store(ir, &planned, url)
    }
}
