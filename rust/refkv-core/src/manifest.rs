//! The manifest (spec/stored-array.md §4.3
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#43-the-manifest>): the chunk map
//! resolved into the terms of the sources, a row for each of its rows, in its order. Each row says
//! which array and unit it is, where in the array the unit lies, the codecs that decode it, with
//! their parameters' places resolved, and its bytes, as ranges of objects and bytes the IR holds,
//! or as ranges of what a stream decodes to. A reader needs no element, run member, chain position
//! or skip mask to use it. Held as plain columns, and made an Arrow record batch only on export
//! (the feature `arrow`).
//!
//! A value many rows share (an array's path and stored type, a codec's name, label and parameters,
//! an object's key, a recipe's shared bytes) is held once, and rows name it by index, so that the
//! manifest grows with the chunk map's rows and the input's own size, not their product; the Arrow
//! export keeps that, as views of one copy of each value.

use crate::array::{AxisUnits, Codec, Column, Edge, Param, Place, Run, StoredArray};
use crate::error::{Error, Res};
use crate::ir::form::{Form, RecipePart};
use crate::ir::{Ir, ALIAS, DERIVED, NONE, OBJECT};
use serde_json::{Map, Value as J, json};
use std::collections::HashMap;
use std::hash::Hash;

pub mod arrays;

/// The manifest's schema version, in its Arrow schema's metadata under `refkv.manifest`.
pub const MANIFEST_VERSION: &str = "0";

/// The most runs a recipe part of rows may have where they don't meet: the limit refkv's output
/// puts on such a part (`project::refs`, which asserts that the two are equal), kept here by its
/// own name so that the manifest needs no output module.
pub const MAX_RUNS: usize = 65519;

/// Values held once: each distinct value at most once, named by its index. A caller adds a value
/// once for each thing it is of (an array, a codec of a chain, an object), not once a row.
#[derive(Clone, Debug, Default)]
pub struct Held<T> {
    pub values: Vec<T>,
    index: HashMap<T, u32>,
    /// the values' bytes, summed
    pub bytes: u64,
}

impl<T: Clone + Eq + Hash + AsRef<[u8]>> Held<T> {
    fn add(&mut self, v: T) -> Res<u32> {
        if let Some(&k) = self.index.get(&v) {
            return Ok(k);
        }
        let k = u32::try_from(self.values.len()).map_err(|_| Error::internal("the manifest: more than 2^32 distinct values"))?;
        self.bytes = self.bytes.saturating_add(v.as_ref().len() as u64);
        self.index.insert(v.clone(), k);
        self.values.push(v);
        Ok(k)
    }
}

/// A part of a unit's bytes: a range of an object (its key's text; None: the parsed source of a
/// file IR, or, in a derived space, what the stream decodes to), or bytes the IR holds (a blob).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Range { object: Option<u32>, start: u64, length: u64 },
    Data(u32),
}

/// The stream a unit in a derived space is decoded from: the derived element's bytes in its
/// object, and its form's transform (a text), skip and size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decoded {
    pub object: Option<u32>,
    pub start: u64,
    pub length: u64,
    pub transform: u32,
    pub skip: Option<u64>,
    pub size: Option<u64>,
}

/// The manifest as columns: row k's list values run from the previous row's end to its own. Text
/// and bytes are indices of `texts` and `blobs`.
#[derive(Clone, Debug, Default)]
pub struct Manifest {
    pub texts: Held<String>,
    pub blobs: Held<Vec<u8>>,
    pub path: Vec<u32>,
    pub array_index: Vec<Option<u64>>,
    /// the ends of each row's `coords`, `origin`, `shape` and `unit_shape`, which share them
    pub axes_end: Vec<u64>,
    pub coords: Vec<u64>,
    pub origin: Vec<u64>,
    pub shape: Vec<u64>,
    pub unit_shape: Vec<u64>,
    /// each row's codecs, a text: a JSON array, held once for each chain and the codecs it skips
    pub codecs: Vec<u32>,
    /// each row's unit parameters, a JSON object by the position of their codec in its `codecs`
    pub unit_parameters: Vec<Option<String>>,
    pub stored_type: Vec<Option<u32>>,
    pub item_bits: Vec<Option<u64>>,
    pub pad_from: Vec<Option<u64>>,
    pub parts_end: Vec<u64>,
    pub parts: Vec<Part>,
    pub decoded_from: Vec<Option<Decoded>>,
    pub nbytes: Vec<u64>,
}

impl Manifest {
    pub fn len(&self) -> usize {
        self.path.len()
    }

    pub fn is_empty(&self) -> bool {
        self.path.is_empty()
    }

    /// A text's value.
    pub fn text(&self, k: u32) -> &str {
        &self.texts.values[k as usize]
    }
}

fn part_length(blobs: &Held<Vec<u8>>, p: &Part) -> u64 {
    match *p {
        Part::Range { length, .. } => length,
        Part::Data(k) => blobs.values[k as usize].len() as u64,
    }
}

/// Where an element's bytes lie: in an object (its key's text; None: the parsed source of a file
/// IR), or in what a derived element's stream decodes to.
enum Within {
    Object(Option<u32>),
    Decoded(Decoded),
}

/// What resolves a unit's places against the IR, holding each value it makes once.
struct Resolver<'a> {
    ir: &'a Ir,
    texts: Held<String>,
    blobs: Held<Vec<u8>>,
    /// each object element's key, as a text
    objects: HashMap<u32, u32>,
    /// each derived element's stream
    streams: HashMap<u32, Decoded>,
    /// each of the IR's shared bytes, as a blob
    shared: HashMap<u32, u32>,
}

impl Resolver<'_> {
    fn named(&self, e: u32) -> String {
        format!("element {e} ({:?})", self.ir.path(e))
    }

    /// `e`, or the element its alias chain ends at.
    fn target(&self, mut e: u32) -> u32 {
        for _ in 0..64 {
            if self.ir.kind[e as usize] != ALIAS {
                break;
            }
            let t = self.ir.target(e);
            if t == NONE {
                break;
            }
            e = t;
        }
        e
    }

    /// The key of the object above element `e` (above its target, for an alias), as a text; None in
    /// a file IR.
    fn object(&mut self, e: u32) -> Res<Option<u32>> {
        if !self.ir.store {
            return Ok(None);
        }
        let mut at = self.target(e);
        while at != NONE && (at as usize) < self.ir.len() {
            if self.ir.kind[at as usize] == OBJECT {
                if let Some(&k) = self.objects.get(&at) {
                    return Ok(Some(k));
                }
                let k = self.texts.add(self.ir.key(at))?;
                self.objects.insert(at, k);
                return Ok(Some(k));
            }
            at = self.ir.parent[at as usize];
        }
        Err(Error::internal(format!("the manifest: {} is in no object of the store", self.named(e))))
    }

    /// The member count and stride of the run whose subtree holds `e`.
    fn run(&self, e: u32) -> Option<(u64, u64)> {
        let mut at = e;
        while at != NONE && (at as usize) < self.ir.len() {
            if let Some(run) = self.ir.run(at) {
                return Some(run);
            }
            at = self.ir.parent[at as usize];
        }
        None
    }

    /// Where element `e`'s extent lies.
    fn within(&mut self, e: u32) -> Res<Within> {
        let d = self.ir.space[e as usize];
        if d == 0 {
            return Ok(Within::Object(self.object(e)?));
        }
        if let Some(&s) = self.streams.get(&d) {
            return Ok(Within::Decoded(s));
        }
        if self.ir.space[d as usize] != 0 {
            return Err(Error::internal(format!("the manifest: {} lies in a derived space within a derived space", self.named(e))));
        }
        let Some(Form::Derived { transform, skip, size, .. }) = self.ir.form(d) else {
            return Err(Error::internal(format!("the manifest: {} has no transform", self.named(d))));
        };
        let (transform, skip, size) = (transform.name().to_string(), *skip, *size);
        let s = Decoded {
            object: self.object(d)?,
            start: self.ir.start[d as usize],
            length: self.ir.len[d as usize],
            transform: self.texts.add(transform)?,
            skip,
            size,
        };
        self.streams.insert(d, s);
        Ok(Within::Decoded(s))
    }

    /// Element `e`'s bytes as a place gives them, no recipe applied: its extent (an alias's own), in
    /// run member `member`, or the range `range` of that.
    fn extent(&self, e: u32, member: Option<u64>, range: Option<(u64, u64)>) -> Res<(u64, u64)> {
        let past = || Error::internal(format!("the manifest: a place in {} past 2^64 bytes", self.named(e)));
        let (mut start, mut length) = (self.ir.start[e as usize], self.ir.len[e as usize]);
        if let Some(j) = member {
            let (count, stride) = self.run(e).ok_or_else(|| Error::internal(format!("the manifest: {} is in no run", self.named(e))))?;
            if j >= count {
                return Err(Error::internal(format!("the manifest: {} has no member {j} of {count}", self.named(e))));
            }
            start = j.checked_mul(stride).and_then(|d| start.checked_add(d)).ok_or_else(past)?;
        }
        if let Some((o, n)) = range {
            if o.checked_add(n).is_none_or(|end| end > length) {
                return Err(Error::internal(format!("the manifest: the range ({o}, {n}) is not within {}", self.named(e))));
            }
            (start, length) = (start.checked_add(o).ok_or_else(past)?, n);
        }
        Ok((start, length))
    }

    /// A stream's JSON object, as a place in what it decodes to names it.
    fn stream_json(&self, d: &Decoded) -> J {
        let text = |k: Option<u32>| k.map(|k| self.texts.values[k as usize].clone());
        json!({"object": text(d.object), "start": d.start, "length": d.length, "transform": text(Some(d.transform)),
               "skip": d.skip, "size": d.size})
    }

    /// A place's bytes, as a JSON object: their range, of an object or of what a stream decodes to.
    fn place(&mut self, p: &Place) -> Res<J> {
        match p {
            Place::Extent { object, offset, length } => Ok(json!({"object": object, "start": offset, "length": length})),
            Place::Element { element, member, range } => {
                let (start, length) = self.extent(*element, *member, *range)?;
                Ok(match self.within(*element)? {
                    Within::Object(object) => {
                        json!({"object": object.map(|k| self.texts.values[k as usize].clone()), "start": start, "length": length})
                    }
                    Within::Decoded(d) => json!({"object": null, "start": start, "length": length, "decoded_from": self.stream_json(&d)}),
                })
            }
        }
    }

    /// Shared bytes `k` of the IR, as a blob.
    fn shared(&mut self, k: u32) -> Res<u32> {
        if let Some(&b) = self.shared.get(&k) {
            return Ok(b);
        }
        let data = self.ir.shared.get(k as usize).ok_or_else(|| Error::internal(format!("the manifest: no shared bytes {k}")))?;
        let b = self.blobs.add(data.clone())?;
        self.shared.insert(k, b);
        Ok(b)
    }

    /// The bytes of a row whose unit an element holds, in order, and where they lie: as
    /// `Parsed.unit` (python/src/refkv/pipeline/read.py) reads them, and a recipe's parts as the
    /// projection does (`project::refs`).
    fn element_parts(&mut self, e: u32, member: Option<u64>, range: Option<(u64, u64)>) -> Res<(Vec<Part>, Within)> {
        if self.ir.kind[e as usize] == DERIVED {
            return Err(Error::internal(format!("the manifest: a unit is {}, a derived element", self.named(e))));
        }
        if self.ir.kind[e as usize] == ALIAS && self.ir.len[e as usize] == 0 {
            return Err(Error::internal(format!("the manifest: a unit is {}, an alias with no extent of its own", self.named(e))));
        }
        let within = self.within(e)?;
        let object = match &within {
            Within::Object(o) => *o,
            Within::Decoded(_) => None,
        };
        let (start, length) = self.extent(e, member, range)?;
        if range.is_some() {
            return Ok((vec![Part::Range { object, start, length }], within));
        }
        // an alias's own form, else its target's; an empty recipe is none
        let form = self.ir.form(e).or_else(|| if self.ir.kind[e as usize] == ALIAS { self.ir.form(self.target(e)) } else { None });
        let recipe = match form.and_then(Form::recipe) {
            Some(r) if !r.is_empty() => r,
            _ => return Ok((vec![Part::Range { object, start, length }], within)),
        };
        let name = self.named(e);
        let past = || Error::rejected(format!("the manifest: a recipe part of {name} past 2^64 bytes"));
        let at = |o: u64| start.checked_add(o).ok_or_else(past);
        let mut parts = Vec::with_capacity(recipe.len());
        for step in recipe {
            match *step {
                RecipePart::Src { offset, length: n } => {
                    let n = match n {
                        Some(n) => n,
                        None => length.checked_sub(offset).ok_or_else(|| Error::rejected(format!("the manifest: a recipe part past {name}")))?,
                    };
                    parts.push(Part::Range { object, start: at(offset)?, length: n });
                }
                // runs that meet are one range
                RecipePart::Rows { offset, stride, length: n, count } if count <= 1 || stride == n => {
                    if count > 0 {
                        parts.push(Part::Range { object, start: at(offset)?, length: n.checked_mul(count).ok_or_else(past)? });
                    }
                }
                RecipePart::Rows { offset, stride, length: n, count } => {
                    if count > MAX_RUNS as u64 {
                        return Err(Error::rejected(format!("the manifest: a recipe part of {name} with {count} runs, more than a reference payload holds")));
                    }
                    let first = at(offset)?;
                    for k in 0..count {
                        let s = k.checked_mul(stride).and_then(|d| first.checked_add(d)).ok_or_else(past)?;
                        parts.push(Part::Range { object, start: s, length: n });
                    }
                }
                RecipePart::Shared(k) => parts.push(Part::Data(self.shared(k)?)),
            }
        }
        Ok((parts, within))
    }
}

/// A codec's label: its name, or a `source` codec's `<format>:<id>`, followed by ` (<name>)` where
/// it has a name.
pub fn label(codec: &Codec) -> String {
    if codec.name != "source" {
        return codec.name.clone();
    }
    let text = |k: &str| match codec.parameters.get(k) {
        Some(Param::Value(J::String(s))) => Some(s.clone()),
        Some(Param::Value(J::Null)) | None => None,
        Some(Param::Value(v)) => Some(crate::infra::deep::to_text(v)),
        Some(Param::Source(_)) => Some("?".to_string()),
    };
    let base = format!("{}:{}", text("format").unwrap_or_else(|| "?".into()), text("id").unwrap_or_else(|| "?".into()));
    match text("name") {
        Some(name) => format!("{base} ({name})"),
        None => base,
    }
}

/// The units of a `List` axis that share a length: the first one's coordinate and origin, their
/// length and how many there are.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Listed {
    first: u64,
    origin: u64,
    len: u64,
    count: u64,
}

/// Along each axis of an array of `shape` cut by `grid`, where each unit starts and the length
/// stored for it, computed from the coordinate: a `List` axis's by its runs, which may stand for
/// any number of units.
enum Axis {
    Each { n: u64, len: u64, full: bool },
    List(Vec<Listed>),
}

impl Axis {
    fn of(units: &AxisUnits, len: u64, edge: Edge) -> Axis {
        match units {
            AxisUnits::Each(n) => Axis::Each { n: *n, len, full: edge == Edge::Full },
            AxisUnits::List(runs) => {
                let (mut listed, mut first, mut origin) = (Vec::with_capacity(runs.len()), 0u64, 0u64);
                for r in runs {
                    let (len, count) = match *r {
                        Run::One(n) => (n, 1),
                        Run::Repeat(n, c) => (n, c),
                    };
                    if count == 0 {
                        continue;
                    }
                    listed.push(Listed { first, origin, len, count });
                    // past 2^64: the units after are past the grid
                    let Some(next) = first.checked_add(count).zip(len.checked_mul(count).and_then(|s| origin.checked_add(s))) else {
                        break;
                    };
                    (first, origin) = next;
                }
                Axis::List(listed)
            }
        }
    }

    /// The unit at coordinate `c`: (origin, shape within the array, decoded shape).
    fn unit(&self, c: u64) -> Option<(u64, u64, u64)> {
        match self {
            Axis::Each { n, len, full } => {
                let origin = c.checked_mul(*n)?;
                let within = len.checked_sub(origin)?.min(*n);
                Some((origin, within, if *full { *n } else { within }))
            }
            Axis::List(listed) => {
                let r = listed[..listed.partition_point(|r| r.first <= c)].last()?;
                let d = c - r.first;
                if d >= r.count {
                    return None;
                }
                Some((d.checked_mul(r.len).and_then(|s| r.origin.checked_add(s))?, r.len, r.len))
            }
        }
    }
}

/// An array's facts every one of its rows shares.
struct ArrayFacts {
    path: u32,
    stored_type: Option<u32>,
    axes: Vec<Axis>,
}

fn facts(ir: &Ir, texts: &mut Held<String>, a: &StoredArray) -> Res<ArrayFacts> {
    let shape = a.shape.clone().unwrap_or_default();
    let axes = match &a.grid {
        Some(g) => g.axes.iter().zip(&shape).map(|(u, &len)| Axis::of(u, len, g.edge)).collect(),
        None => Vec::new(),
    };
    Ok(ArrayFacts {
        path: texts.add(if (a.element as usize) < ir.len() { ir.path(a.element) } else { String::new() })?,
        stored_type: a.stored_type.as_ref().map(|t| texts.add(t.to_json().to_string())).transpose()?,
        axes,
    })
}

/// The most bytes a manifest of an IR may make beyond what each row holds as the chunk map does (its
/// array, coordinates and first part, the objects' keys and the IR's shared bytes): its codecs'
/// texts, each time one is made (for each chain and codecs skipped first met), its rows' unit
/// parameters, and the parts past each row's first, 32 bytes each. That is
/// 2^26 and sixteen for each byte of the input, so that whatever the rows, their chains, the codecs
/// they skip and their recipes multiply, the manifest is bounded by the chunk map and the input.
/// It is the default of the limits `manifest` and `arrays` (`crate::limits`), which the caller sets.
pub fn budget(ir: &Ir) -> u64 {
    (1u64 << 26).saturating_add(ir.size.saturating_mul(16))
}

/// A codec of a chain, as a JSON object of the manifest's `codecs`: its name, its label, the
/// parameters that are values and those that are places, resolved.
fn codec_json(r: &mut Resolver, codec: &Codec) -> Res<J> {
    let (mut values, mut places) = (Map::new(), Map::new());
    for (name, p) in &codec.parameters {
        match p {
            Param::Value(v) => values.insert(name.clone(), crate::infra::deep::clone_json(v)),
            Param::Source(place) => places.insert(name.clone(), r.place(place)?),
        };
    }
    // moved in, not copied through `json!`: a parameter's value may be as deep as its source's
    Ok(crate::infra::deep::object([("name", json!(codec.name)), ("label", json!(label(codec))),
                                   ("parameters", J::Object(values)), ("places", J::Object(places))]))
}

/// The manifest of an IR's chunk map. An internal error for a row the checks would refuse, a unit
/// in a derived space within a derived space, or an alias with no extent of its own; Rejected for a
/// recipe past 2^64 bytes or with more runs than a reference payload holds; a budget error past
/// `budget`, or the limit `manifest` the caller sets.
pub fn manifest(ir: &Ir) -> Res<Manifest> {
    manifest_within(ir, ir.limits().or("manifest", budget(ir)))
}

/// The manifest of an IR's chunk map, of at most `limit` bytes beyond the chunk map's.
pub(crate) fn manifest_within(ir: &Ir, limit: u64) -> Res<Manifest> {
    let stored = &ir.stored;
    let map = &stored.map;
    let mut r = Resolver { ir, texts: Held::default(), blobs: Held::default(), objects: HashMap::new(), streams: HashMap::new(), shared: HashMap::new() };
    let arrays = stored.arrays.iter().map(|a| facts(ir, &mut r.texts, a)).collect::<Res<Vec<_>>>()?;
    // each codec of each chain, as JSON
    // each codec's JSON, copied and dropped a level at a time: a parameter may be as deep as its source's
    let mut codec_values: HashMap<(u32, usize), crate::infra::deep::Json> = HashMap::new();
    // each chain less the codecs a row skips, as a text
    let mut chain_texts: HashMap<(u32, u64), u32> = HashMap::new();
    // each range object's key
    let mut range_objects: HashMap<u32, u32> = HashMap::new();
    let mut out = Manifest::default();
    let mut spent = 0u64;
    for k in 0..map.len() {
        let ai = map.array[k] as usize;
        let a = stored.arrays.get(ai).ok_or_else(|| Error::internal(format!("the manifest: a row of no array {ai}")))?;
        let f = &arrays[ai];
        let named = || if (a.element as usize) < ir.len() { ir.path(a.element) } else { format!("array {ai}") };
        out.path.push(f.path);
        out.array_index.push(a.index);
        let coords = map.coords_of(k);
        if coords.len() != f.axes.len() {
            return Err(Error::internal(format!("the manifest: a row of {} with {} coordinates for {} axes", named(), coords.len(), f.axes.len())));
        }
        for (axis, &c) in f.axes.iter().zip(coords) {
            let (origin, within, unit) = axis.unit(c).ok_or_else(|| Error::internal(format!("the manifest: a row of {} past its grid", named())))?;
            out.coords.push(c);
            out.origin.push(origin);
            out.shape.push(within);
            out.unit_shape.push(unit);
        }
        out.axes_end.push(out.coords.len() as u64);
        // the chain, less the codecs the row skips, as one text a row of the same chain and skips shares
        let position = map.chain[k].unwrap_or(0);
        let chain_id = *a.chains.get(position as usize).ok_or_else(|| Error::internal(format!("the manifest: a row of {} names chain {position}", named())))?;
        let chain = stored.chains.get(chain_id as usize).ok_or_else(|| Error::internal(format!("the manifest: no chain {chain_id}")))?;
        let skips = map.skips[k].unwrap_or(0) & if chain.len() >= 64 { u64::MAX } else { (1u64 << chain.len()) - 1 };
        let skipped = |j: usize| j < 64 && skips & (1u64 << j) != 0;
        let text = match chain_texts.get(&(chain_id, skips)) {
            Some(&t) => t,
            None => {
                let mut list = Vec::with_capacity(chain.len());
                for (j, codec) in chain.iter().enumerate().filter(|&(j, _)| !skipped(j)) {
                    let v = match codec_values.get(&(chain_id, j)) {
                        Some(v) => v.clone(),
                        None => {
                            let v = crate::infra::deep::Json(codec_json(&mut r, codec)?);
                            codec_values.insert((chain_id, j), v.clone());
                            v
                        }
                    };
                    list.push(v);
                }
                // charged each time it is made, held once or not: making it costs its length
                let text = serde_json::to_string(&list).map_err(Error::internal)?;
                spent = spent.saturating_add(text.len() as u64);
                let t = r.texts.add(text)?;
                chain_texts.insert((chain_id, skips), t);
                t
            }
        };
        out.codecs.push(text);
        // the row's unit parameters, by their codec's position among those it does not skip
        let mut unit = Map::new();
        for u in a.unit_parameters.iter().filter(|u| u.chain == position && !skipped(u.codec as usize)) {
            let Some(codec) = chain.get(u.codec as usize) else { continue };
            let value = match map.params.get(&format!("p.{}.{}", codec.name, u.name)) {
                Some(Column::UInt64(v)) => v[k].map(J::from),
                Some(Column::Int64(v)) => v[k].map(J::from),
                Some(Column::Float64(v)) => v[k].map(J::from),
                None => None,
            };
            let before = if u.codec >= 64 { skips } else { skips & ((1u64 << u.codec) - 1) };
            let at = u.codec as usize - before.count_ones() as usize;
            if let J::Object(m) = unit.entry(at.to_string()).or_insert_with(|| J::Object(Map::new())) {
                m.insert(u.name.clone(), value.unwrap_or(J::Null));
            }
        }
        let unit = (!unit.is_empty()).then(|| J::Object(unit).to_string());
        spent = spent.saturating_add(unit.as_ref().map_or(0, |t| t.len() as u64));
        out.unit_parameters.push(unit);
        out.stored_type.push(f.stored_type);
        out.item_bits.push(a.item_bits);
        out.pad_from.push(a.pad_from.map(u64::from));
        // its bytes
        let (parts, decoded) = match (map.ranges_of(k), map.element[k]) {
            (Some(ranges), _) => {
                let mut parts = Vec::with_capacity(ranges.len());
                for x in ranges {
                    let object = match map.range_object[x] {
                        None => None,
                        Some(o) => Some(match range_objects.get(&o) {
                            Some(&t) => t,
                            None => {
                                let key = map.objects.get(o as usize).ok_or_else(|| Error::internal(format!("the manifest: no range object {o}")))?;
                                let t = r.texts.add(key.clone())?;
                                range_objects.insert(o, t);
                                t
                            }
                        }),
                    };
                    parts.push(Part::Range { object, start: map.range_offset[x], length: map.range_length[x] });
                }
                (parts, None)
            }
            (None, Some(e)) => {
                let (parts, within) = r.element_parts(e, map.member[k], map.range[k])?;
                // a recipe's parts past the first (the map's own ranges are its)
                spent = spent.saturating_add(32 * parts.len().saturating_sub(1) as u64);
                (parts, match within {
                    Within::Decoded(d) => Some(d),
                    Within::Object(_) => None,
                })
            }
            (None, None) => return Err(Error::internal(format!("the manifest: a row of {} names neither an element nor ranges", named()))),
        };
        let nbytes = parts.iter().try_fold(0u64, |n, p| n.checked_add(part_length(&r.blobs, p)));
        out.nbytes.push(nbytes.ok_or_else(|| Error::rejected(format!("the manifest: a unit of {} past 2^64 bytes", named())))?);
        if spent > limit {
            return Err(Error::over("manifest", format!("the manifest: more than {limit} bytes beyond the chunk map's (codecs, unit parameters and parts)")));
        }
        out.parts.extend(parts);
        out.parts_end.push(out.parts.len() as u64);
        out.decoded_from.push(decoded);
    }
    out.texts = r.texts;
    out.blobs = r.blobs;
    Ok(out)
}

#[cfg(feature = "arrow")]
pub mod arrow {
    //! The manifest as one Arrow record batch (spec/stored-array.md §4.3
    //! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#43-the-manifest>). Its text
    //! and bytes are views: each value the manifest holds once is in one buffer that every column
    //! naming it shares, so the batch is as large as the manifest, however many rows name a value.

    use super::{Decoded, MANIFEST_VERSION, Manifest, Part};
    use arrow_array::builder::StringViewBuilder;
    use arrow_array::types::ByteViewType;
    use arrow_array::{ArrayRef, GenericByteViewArray, LargeListArray, RecordBatch, StructArray, UInt64Array};
    use arrow_buffer::{Buffer, NullBuffer, ScalarBuffer};
    use arrow_schema::{ArrowError, DataType, Field, Fields, Schema};
    use std::collections::HashMap;
    use std::sync::Arc;

    pub(crate) fn list(t: DataType, nullable: bool) -> DataType {
        DataType::LargeList(Arc::new(Field::new("item", t, nullable)))
    }

    fn part_fields() -> Fields {
        Fields::from(vec![
            Field::new("object", DataType::Utf8View, true),
            Field::new("start", DataType::UInt64, true),
            Field::new("length", DataType::UInt64, false),
            Field::new("data", DataType::BinaryView, true),
        ])
    }

    pub(crate) fn decoded_fields() -> Fields {
        Fields::from(vec![
            Field::new("object", DataType::Utf8View, true),
            Field::new("start", DataType::UInt64, true),
            Field::new("length", DataType::UInt64, true),
            Field::new("transform", DataType::Utf8View, true),
            Field::new("skip", DataType::UInt64, true),
            Field::new("size", DataType::UInt64, true),
        ])
    }

    /// The manifest's schema, with the metadata `refkv.manifest`, the schema's version.
    pub fn schema() -> Schema {
        let fields = vec![
            Field::new("path", DataType::Utf8View, false),
            Field::new("array_index", DataType::UInt64, true),
            Field::new("coords", list(DataType::UInt64, false), false),
            Field::new("origin", list(DataType::UInt64, false), false),
            Field::new("shape", list(DataType::UInt64, false), false),
            Field::new("unit_shape", list(DataType::UInt64, false), false),
            Field::new("codecs", DataType::Utf8View, false),
            Field::new("unit_parameters", DataType::Utf8View, true),
            Field::new("stored_type", DataType::Utf8View, true),
            Field::new("item_bits", DataType::UInt64, true),
            Field::new("pad_from", DataType::UInt64, true),
            Field::new("parts", list(DataType::Struct(part_fields()), false), false),
            Field::new("decoded_from", DataType::Struct(decoded_fields()), true),
            Field::new("nbytes", DataType::UInt64, false),
        ];
        Schema::new_with_metadata(fields, HashMap::from([("refkv.manifest".to_string(), MANIFEST_VERSION.to_string())]))
    }

    pub(crate) fn offsets(ends: &[u64]) -> Result<arrow_buffer::OffsetBuffer<i64>, ArrowError> {
        let mut v = Vec::with_capacity(ends.len() + 1);
        v.push(0i64);
        for &e in ends {
            v.push(i64::try_from(e).map_err(|_| ArrowError::ComputeError("a manifest list column past 2^63 values".into()))?);
        }
        Ok(arrow_buffer::OffsetBuffer::new(v.into()))
    }

    fn u64_list(item: &DataType, ends: &[u64], values: &[u64]) -> Result<ArrayRef, ArrowError> {
        let DataType::LargeList(f) = item else { unreachable!() };
        Ok(Arc::new(LargeListArray::try_new(f.clone(), offsets(ends)?, Arc::new(UInt64Array::from(values.to_vec())), None)?))
    }

    /// Values in buffers, each once: the buffers, and each value's view (inline where it is 12 bytes
    /// or fewer, as the view layout has it).
    pub(crate) struct Viewed {
        buffers: Arc<[Buffer]>,
        views: Vec<u128>,
    }

    /// The largest buffer: a view's offset in its buffer is 32 bits.
    const BLOCK: usize = 1 << 30;

    fn view(v: &[u8], block: u32, offset: u32) -> u128 {
        let mut b = [0u8; 16];
        b[..4].copy_from_slice(&(v.len() as u32).to_le_bytes());
        if v.len() <= 12 {
            b[4..4 + v.len()].copy_from_slice(v);
        } else {
            b[4..8].copy_from_slice(&v[..4]);
            b[8..12].copy_from_slice(&block.to_le_bytes());
            b[12..].copy_from_slice(&offset.to_le_bytes());
        }
        u128::from_le_bytes(b)
    }

    pub(crate) fn viewed<'a>(values: impl Iterator<Item = &'a [u8]>) -> Result<Viewed, ArrowError> {
        let (mut buffers, mut current, mut views) = (Vec::new(), Vec::<u8>::new(), Vec::new());
        for v in values {
            if v.len() <= 12 {
                views.push(view(v, 0, 0));
                continue;
            }
            // a view's length is a 32-bit signed integer in the C data interface
            if v.len() > i32::MAX as usize {
                return Err(ArrowError::ComputeError("a manifest or arrays table value of 2^31 bytes or more".into()));
            }
            if !current.is_empty() && current.len() + v.len() > BLOCK {
                buffers.push(Buffer::from_vec(std::mem::take(&mut current)));
            }
            views.push(view(v, buffers.len() as u32, current.len() as u32));
            current.extend_from_slice(v);
        }
        if !current.is_empty() {
            buffers.push(Buffer::from_vec(current));
        }
        Ok(Viewed { buffers: buffers.into(), views })
    }

    /// A column of held values by index (None: null), viewing the one copy of each.
    pub(crate) fn column<T: ByteViewType>(held: &Viewed, ids: impl Iterator<Item = Option<u32>>) -> Result<ArrayRef, ArrowError> {
        let (mut views, mut valid) = (Vec::new(), Vec::new());
        for id in ids {
            views.push(id.map_or(0, |k| held.views[k as usize]));
            valid.push(id.is_some());
        }
        let nulls = valid.iter().any(|v| !v).then(|| NullBuffer::from(valid));
        Ok(Arc::new(GenericByteViewArray::<T>::try_new(ScalarBuffer::from(views), held.buffers.clone(), nulls)?))
    }

    /// Streams as a struct column of `decoded_from`'s fields, their texts views of `texts`; under a
    /// null stream, every field is null.
    pub(crate) fn decoded_struct(texts: &Viewed, streams: &[Option<Decoded>]) -> Result<ArrayRef, ArrowError> {
        use arrow_array::types::StringViewType;
        let d = |f: &dyn Fn(&Decoded) -> Option<u64>| -> ArrayRef {
            Arc::new(UInt64Array::from(streams.iter().map(|x| x.as_ref().and_then(f)).collect::<Vec<_>>()))
        };
        Ok(Arc::new(StructArray::try_new(
            decoded_fields(),
            vec![
                column::<StringViewType>(texts, streams.iter().map(|x| x.and_then(|x| x.object)))?,
                d(&|x| Some(x.start)),
                d(&|x| Some(x.length)),
                column::<StringViewType>(texts, streams.iter().map(|x| x.map(|x| x.transform)))?,
                d(&|x| x.skip),
                d(&|x| x.size),
            ],
            Some(NullBuffer::from(streams.iter().map(Option::is_some).collect::<Vec<bool>>())),
        )?))
    }

    /// The manifest as one record batch.
    pub fn batch(m: &Manifest) -> Result<RecordBatch, ArrowError> {
        use arrow_array::types::{BinaryViewType, StringViewType};
        let schema = Arc::new(schema());
        let field = |k: usize| schema.field(k).data_type().clone();
        let item = |k: usize| match schema.field(k).data_type() {
            DataType::LargeList(f) => f.clone(),
            _ => unreachable!(),
        };
        let texts = viewed(m.texts.values.iter().map(|t| t.as_bytes()))?;
        let blobs = viewed(m.blobs.values.iter().map(Vec::as_slice))?;
        let text = |ids: &mut dyn Iterator<Item = Option<u32>>| column::<StringViewType>(&texts, ids);
        let mut unit = StringViewBuilder::with_capacity(m.unit_parameters.len());
        for u in &m.unit_parameters {
            unit.append_option(u.as_deref());
        }
        let (mut start, mut length) = (Vec::with_capacity(m.parts.len()), Vec::with_capacity(m.parts.len()));
        for p in &m.parts {
            start.push(match *p {
                Part::Range { start, .. } => Some(start),
                Part::Data(_) => None,
            });
            length.push(super::part_length(&m.blobs, p));
        }
        let parts = StructArray::try_new(
            part_fields(),
            vec![
                text(&mut m.parts.iter().map(|p| match *p {
                    Part::Range { object, .. } => object,
                    Part::Data(_) => None,
                }))?,
                Arc::new(UInt64Array::from(start)),
                Arc::new(UInt64Array::from(length)),
                column::<BinaryViewType>(&blobs, m.parts.iter().map(|p| match *p {
                    Part::Data(k) => Some(k),
                    Part::Range { .. } => None,
                }))?,
            ],
            None,
        )?;
        let decoded = decoded_struct(&texts, &m.decoded_from)?;
        let columns: Vec<ArrayRef> = vec![
            text(&mut m.path.iter().map(|&k| Some(k)))?,
            Arc::new(UInt64Array::from(m.array_index.clone())),
            u64_list(&field(2), &m.axes_end, &m.coords)?,
            u64_list(&field(3), &m.axes_end, &m.origin)?,
            u64_list(&field(4), &m.axes_end, &m.shape)?,
            u64_list(&field(5), &m.axes_end, &m.unit_shape)?,
            text(&mut m.codecs.iter().map(|&k| Some(k)))?,
            Arc::new(unit.finish()),
            text(&mut m.stored_type.iter().copied())?,
            Arc::new(UInt64Array::from(m.item_bits.clone())),
            Arc::new(UInt64Array::from(m.pad_from.clone())),
            Arc::new(LargeListArray::try_new(item(11), offsets(&m.parts_end)?, Arc::new(parts), None)?),
            decoded,
            Arc::new(UInt64Array::from(m.nbytes.clone())),
        ];
        RecordBatch::try_new(schema, columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Units along each kind of axis: an `Each` axis's cut at the edge, at the full length under a
    /// `full` edge, and a `List` axis's as listed; none past the axis.
    #[test]
    fn places_units_along_each_axis() {
        let full = Axis::of(&AxisUnits::Each(4), 10, Edge::Full);
        assert_eq!([0, 1, 2, 3].map(|c| full.unit(c)), [Some((0, 4, 4)), Some((4, 4, 4)), Some((8, 2, 4)), None]);
        let short = Axis::of(&AxisUnits::Each(4), 10, Edge::Short);
        assert_eq!([0, 2].map(|c| short.unit(c)), [Some((0, 4, 4)), Some((8, 2, 2))]);
        let listed = Axis::of(&AxisUnits::List(vec![Run::One(3), Run::Repeat(2, 2), Run::One(1)]), 8, Edge::Short);
        assert_eq!([0, 1, 2, 3, 4].map(|c| listed.unit(c)), [Some((0, 3, 3)), Some((3, 2, 2)), Some((5, 2, 2)), Some((7, 1, 1)), None]);
        assert_eq!(full.unit(u64::MAX), None);
        // a run of 2^40 units, found by its runs alone
        let many = Axis::of(&AxisUnits::List(vec![Run::One(5), Run::Repeat(1, 1 << 40), Run::One(2)]), (1 << 40) + 7, Edge::Short);
        assert_eq!([0, 1, 1 << 39, 1 << 40, (1 << 40) + 1, (1 << 40) + 2].map(|c| many.unit(c)),
                   [Some((0, 5, 5)), Some((5, 1, 1)), Some(((1 << 39) + 4, 1, 1)), Some(((1 << 40) + 4, 1, 1)), Some(((1 << 40) + 5, 2, 2)), None]);
    }

    /// A codec's label: its name, and a `source` codec's format, id and name where it has them.
    #[test]
    fn labels_codecs() {
        let codec = |name: &str, params: &[(&str, J)]| Codec {
            name: name.into(),
            parameters: params.iter().map(|(k, v)| (k.to_string(), Param::Value(v.clone()))).collect(),
        };
        assert_eq!(label(&codec("zstd", &[("level", json!(3))])), "zstd");
        assert_eq!(label(&codec("source", &[("format", json!("tiff")), ("id", json!(7)), ("name", json!("lzw"))])), "tiff:7 (lzw)");
        assert_eq!(label(&codec("source", &[("format", json!("hdf5")), ("id", json!("x")), ("name", J::Null)])), "hdf5:x");
        assert_eq!(label(&codec("source", &[])), "?:?");
    }
}
