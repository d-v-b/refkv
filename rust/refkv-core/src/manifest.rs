//! The manifest (spec/stored-array.md §4.3
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#43-the-manifest>): the chunk map
//! resolved into the terms of the sources, a row for each of its rows, in its order. Each row says
//! which array and unit it is, where in the array the unit lies, the codecs that decode it, with
//! their parameters' places resolved, and its bytes, as ranges of objects and bytes the IR holds,
//! or as ranges of what a stream decodes to. A reader needs no element, run member, chain position
//! or skip mask to use it. Held as plain columns, and made an Arrow record batch only on export
//! (the feature `arrow`).

use crate::array::{AxisUnits, Codec, Column, Edge, Param, Place, Run, StoredArray};
use crate::error::{Error, Res};
use crate::ir::form::{Form, RecipePart};
use crate::ir::{Ir, ALIAS, DERIVED, NONE, OBJECT};
use serde_json::{Map, Value as J, json};

/// The manifest's schema version, in its Arrow schema's metadata under `refkv.manifest`.
pub const MANIFEST_VERSION: &str = "0";

/// A part of a unit's bytes: a range of an object (None: the parsed source of a file IR, or, in a
/// derived space, what the stream decodes to), or bytes the IR holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Range { object: Option<String>, start: u64, length: u64 },
    Data(Vec<u8>),
}

impl Part {
    fn length(&self) -> u64 {
        match self {
            Part::Range { length, .. } => *length,
            Part::Data(d) => d.len() as u64,
        }
    }
}

/// The stream a unit in a derived space is decoded from: the derived element's bytes in its
/// object, and its form's transform, skip and size.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    pub object: Option<String>,
    pub start: u64,
    pub length: u64,
    pub transform: String,
    pub skip: Option<u64>,
    pub size: Option<u64>,
}

/// A codec of a unit's chain: its name, its label, and its parameters as JSON, places resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub name: String,
    pub label: String,
    pub parameters: String,
}

/// The manifest as columns: row k's list values run from the previous row's end to its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Manifest {
    pub path: Vec<String>,
    pub array_index: Vec<Option<u64>>,
    /// the ends of each row's `coords`, `origin`, `shape` and `unit_shape`, which share them
    pub axes_end: Vec<u64>,
    pub coords: Vec<u64>,
    pub origin: Vec<u64>,
    pub shape: Vec<u64>,
    pub unit_shape: Vec<u64>,
    pub codecs_end: Vec<u64>,
    pub codecs: Vec<Step>,
    pub stored_type: Vec<Option<String>>,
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
}

/// Where an element's bytes lie: in an object (None: the parsed source of a file IR), or in what
/// a derived element's stream decodes to.
enum Within {
    Object(Option<String>),
    Decoded(Decoded),
}

/// What resolves a unit's places against the IR.
struct Resolver<'a> {
    ir: &'a Ir,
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

    /// The key of the object above element `e` (above its target, for an alias); None in a file IR.
    fn object(&self, e: u32) -> Res<Option<String>> {
        if !self.ir.store {
            return Ok(None);
        }
        let mut at = self.target(e);
        while at != NONE && (at as usize) < self.ir.len() {
            if self.ir.kind[at as usize] == OBJECT {
                return Ok(Some(self.ir.key(at)));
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
    fn within(&self, e: u32) -> Res<Within> {
        let d = self.ir.space[e as usize];
        if d == 0 {
            return Ok(Within::Object(self.object(e)?));
        }
        if self.ir.space[d as usize] != 0 {
            return Err(Error::internal(format!("the manifest: {} lies in a derived space within a derived space", self.named(e))));
        }
        let Some(Form::Derived { transform, skip, size, .. }) = self.ir.form(d) else {
            return Err(Error::internal(format!("the manifest: {} has no transform", self.named(d))));
        };
        Ok(Within::Decoded(Decoded {
            object: self.object(d)?,
            start: self.ir.start[d as usize],
            length: self.ir.len[d as usize],
            transform: transform.name().to_string(),
            skip: *skip,
            size: *size,
        }))
    }

    /// Element `e`'s bytes as a place gives them, no recipe applied: its extent (an alias's own), in
    /// run member `member`, or the range `range` of that.
    fn extent(&self, e: u32, member: Option<u64>, range: Option<(u64, u64)>) -> Res<(u64, u64)> {
        let (mut start, mut length) = (self.ir.start[e as usize], self.ir.len[e as usize]);
        if let Some(j) = member {
            let (count, stride) = self.run(e).ok_or_else(|| Error::internal(format!("the manifest: {} is in no run", self.named(e))))?;
            if j >= count {
                return Err(Error::internal(format!("the manifest: {} has no member {j} of {count}", self.named(e))));
            }
            start += j * stride;
        }
        if let Some((o, n)) = range {
            if o.checked_add(n).is_none_or(|end| end > length) {
                return Err(Error::internal(format!("the manifest: the range ({o}, {n}) is not within {}", self.named(e))));
            }
            (start, length) = (start + o, n);
        }
        Ok((start, length))
    }

    /// A place's bytes, as a JSON object: their range, of an object or of what a stream decodes to.
    fn place(&self, p: &Place) -> Res<J> {
        match p {
            Place::Extent { object, offset, length } => Ok(json!({"object": object, "start": offset, "length": length})),
            Place::Element { element, member, range } => {
                let (start, length) = self.extent(*element, *member, *range)?;
                Ok(match self.within(*element)? {
                    Within::Object(object) => json!({"object": object, "start": start, "length": length}),
                    Within::Decoded(d) => json!({"object": null, "start": start, "length": length, "decoded_from": decoded_json(&d)}),
                })
            }
        }
    }

    /// The bytes of a row whose unit an element holds, in order, and where they lie.
    fn element_parts(&self, e: u32, member: Option<u64>, range: Option<(u64, u64)>) -> Res<(Vec<Part>, Within)> {
        if self.ir.kind[e as usize] == DERIVED {
            return Err(Error::internal(format!("the manifest: a unit is {}, a derived element", self.named(e))));
        }
        let within = self.within(e)?;
        let object = match &within {
            Within::Object(o) => o.clone(),
            Within::Decoded(_) => None,
        };
        let (start, length) = self.extent(e, member, None)?;
        if let Some((o, n)) = range {
            let (start, length) = self.extent(e, member, Some((o, n)))?;
            return Ok((vec![Part::Range { object, start, length }], within));
        }
        // an alias's own form, else its target's
        let form = self.ir.form(e).or_else(|| if self.ir.kind[e as usize] == ALIAS { self.ir.form(self.target(e)) } else { None });
        let Some(recipe) = form.and_then(Form::recipe) else {
            return Ok((vec![Part::Range { object, start, length }], within));
        };
        let mut parts = Vec::with_capacity(recipe.len());
        for step in recipe {
            match *step {
                RecipePart::Src { offset, length: n } => {
                    let n = match n {
                        Some(n) => n,
                        None => length.checked_sub(offset).ok_or_else(|| Error::internal(format!("the manifest: a recipe past {}", self.named(e))))?,
                    };
                    parts.push(Part::Range { object: object.clone(), start: start + offset, length: n });
                }
                RecipePart::Rows { offset, stride, length: n, count } => {
                    for k in 0..count {
                        parts.push(Part::Range { object: object.clone(), start: start + offset + k * stride, length: n });
                    }
                }
                RecipePart::Shared(k) => {
                    let data = self.ir.shared.get(k as usize).ok_or_else(|| Error::internal(format!("the manifest: no shared bytes {k}")))?;
                    parts.push(Part::Data(data.clone()));
                }
            }
        }
        Ok((parts, within))
    }
}

fn decoded_json(d: &Decoded) -> J {
    json!({"object": d.object, "start": d.start, "length": d.length, "transform": d.transform, "skip": d.skip, "size": d.size})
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
        Some(Param::Value(v)) => Some(v.to_string()),
        Some(Param::Source(_)) => Some("?".to_string()),
    };
    let base = format!("{}:{}", text("format").unwrap_or_else(|| "?".into()), text("id").unwrap_or_else(|| "?".into()));
    match text("name") {
        Some(name) => format!("{base} ({name})"),
        None => base,
    }
}

/// Along each axis of an array of `shape` cut by `grid`, where each unit starts and the length
/// stored for it: a `List` axis's units listed, an `Each` axis's computed from the coordinate.
enum Axis {
    Each { n: u64, len: u64, full: bool },
    List { starts: Vec<u64>, lengths: Vec<u64> },
}

impl Axis {
    fn of(units: &AxisUnits, len: u64, edge: Edge) -> Axis {
        match units {
            AxisUnits::Each(n) => Axis::Each { n: *n, len, full: edge == Edge::Full },
            AxisUnits::List(runs) => {
                let (mut starts, mut lengths, mut at) = (Vec::new(), Vec::new(), 0u64);
                for r in runs {
                    let (n, c) = match *r {
                        Run::One(n) => (n, 1),
                        Run::Repeat(n, c) => (n, c),
                    };
                    for _ in 0..c {
                        starts.push(at);
                        lengths.push(n);
                        at += n;
                    }
                }
                Axis::List { starts, lengths }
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
            Axis::List { starts, lengths } => {
                let k = usize::try_from(c).ok()?;
                Some((*starts.get(k)?, lengths[k], lengths[k]))
            }
        }
    }
}

/// An array's facts every one of its rows shares.
struct ArrayFacts {
    path: String,
    stored_type: Option<String>,
    axes: Vec<Axis>,
}

fn facts(ir: &Ir, a: &StoredArray) -> ArrayFacts {
    let shape = a.shape.clone().unwrap_or_default();
    let axes = match &a.grid {
        Some(g) => g.axes.iter().zip(&shape).map(|(u, &len)| Axis::of(u, len, g.edge)).collect(),
        None => Vec::new(),
    };
    ArrayFacts {
        path: if (a.element as usize) < ir.len() { ir.path(a.element) } else { String::new() },
        stored_type: a.stored_type.as_ref().map(|t| t.to_json().to_string()),
        axes,
    }
}

/// The manifest of an IR's chunk map. An internal error for a row the checks would refuse, or a
/// unit in a derived space within a derived space.
pub fn manifest(ir: &Ir) -> Res<Manifest> {
    let stored = &ir.stored;
    let map = &stored.map;
    let r = Resolver { ir };
    let arrays: Vec<ArrayFacts> = stored.arrays.iter().map(|a| facts(ir, a)).collect();
    let mut out = Manifest::default();
    for k in 0..map.len() {
        let ai = map.array[k] as usize;
        let a = stored.arrays.get(ai).ok_or_else(|| Error::internal(format!("the manifest: a row of no array {ai}")))?;
        let f = &arrays[ai];
        out.path.push(f.path.clone());
        out.array_index.push(a.index);
        let coords = map.coords_of(k);
        if coords.len() != f.axes.len() {
            return Err(Error::internal(format!("the manifest: a row of {} with {} coordinates for {} axes", f.path, coords.len(), f.axes.len())));
        }
        for (axis, &c) in f.axes.iter().zip(coords) {
            let (origin, within, unit) = axis.unit(c).ok_or_else(|| Error::internal(format!("the manifest: a row of {} past its grid", f.path)))?;
            out.coords.push(c);
            out.origin.push(origin);
            out.shape.push(within);
            out.unit_shape.push(unit);
        }
        out.axes_end.push(out.coords.len() as u64);
        // the chain, less the codecs the row skips, each with its parameters and the row's unit parameters
        let position = map.chain[k].unwrap_or(0);
        let chain_id = *a.chains.get(position as usize).ok_or_else(|| Error::internal(format!("the manifest: a row of {} names chain {position}", f.path)))?;
        let chain = stored.chains.get(chain_id as usize).ok_or_else(|| Error::internal(format!("the manifest: no chain {chain_id}")))?;
        let skips = map.skips[k].unwrap_or(0);
        for (j, codec) in chain.iter().enumerate() {
            if j < 64 && skips & (1u64 << j) != 0 {
                continue;
            }
            let mut parameters = Map::new();
            for (name, p) in &codec.parameters {
                parameters.insert(name.clone(), match p {
                    Param::Value(v) => v.clone(),
                    Param::Source(place) => r.place(place)?,
                });
            }
            for u in a.unit_parameters.iter().filter(|u| u.chain == position && u.codec as usize == j) {
                let value = match map.params.get(&format!("p.{}.{}", codec.name, u.name)) {
                    Some(Column::UInt64(v)) => v[k].map(J::from),
                    Some(Column::Int64(v)) => v[k].map(J::from),
                    Some(Column::Float64(v)) => v[k].map(J::from),
                    None => None,
                };
                parameters.insert(u.name.clone(), value.unwrap_or(J::Null));
            }
            out.codecs.push(Step { name: codec.name.clone(), label: label(codec), parameters: J::Object(parameters).to_string() });
        }
        out.codecs_end.push(out.codecs.len() as u64);
        out.stored_type.push(f.stored_type.clone());
        // its bytes
        let (parts, decoded) = match (map.ranges_of(k), map.element[k]) {
            (Some(ranges), _) => {
                let parts = ranges
                    .map(|x| Part::Range {
                        object: map.range_object[x].map(|o| map.objects[o as usize].clone()),
                        start: map.range_offset[x],
                        length: map.range_length[x],
                    })
                    .collect();
                (parts, None)
            }
            (None, Some(e)) => {
                let (parts, within) = r.element_parts(e, map.member[k], map.range[k])?;
                (parts, match within {
                    Within::Decoded(d) => Some(d),
                    Within::Object(_) => None,
                })
            }
            (None, None) => return Err(Error::internal(format!("the manifest: a row of {} names neither an element nor ranges", f.path))),
        };
        out.nbytes.push(parts.iter().map(Part::length).sum());
        out.parts.extend(parts);
        out.parts_end.push(out.parts.len() as u64);
        out.decoded_from.push(decoded);
    }
    Ok(out)
}

#[cfg(feature = "arrow")]
pub mod arrow {
    //! The manifest as one Arrow record batch (spec/stored-array.md §4.3
    //! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#43-the-manifest>).

    use super::{MANIFEST_VERSION, Manifest, Part};
    use arrow_array::{ArrayRef, LargeBinaryArray, LargeListArray, RecordBatch, StringArray, StructArray, UInt64Array};
    use arrow_schema::{ArrowError, DataType, Field, Fields, Schema};
    use std::collections::HashMap;
    use std::sync::Arc;

    fn list(t: DataType, nullable: bool) -> DataType {
        DataType::LargeList(Arc::new(Field::new("item", t, nullable)))
    }

    fn codec_fields() -> Fields {
        Fields::from(vec![
            Field::new("name", DataType::Utf8, false),
            Field::new("label", DataType::Utf8, false),
            Field::new("parameters", DataType::Utf8, false),
        ])
    }

    fn part_fields() -> Fields {
        Fields::from(vec![
            Field::new("object", DataType::Utf8, true),
            Field::new("start", DataType::UInt64, true),
            Field::new("length", DataType::UInt64, false),
            Field::new("data", DataType::LargeBinary, true),
        ])
    }

    fn decoded_fields() -> Fields {
        Fields::from(vec![
            Field::new("object", DataType::Utf8, true),
            Field::new("start", DataType::UInt64, false),
            Field::new("length", DataType::UInt64, false),
            Field::new("transform", DataType::Utf8, false),
            Field::new("skip", DataType::UInt64, true),
            Field::new("size", DataType::UInt64, true),
        ])
    }

    /// The manifest's schema, with the metadata `refkv.manifest`, the schema's version.
    pub fn schema() -> Schema {
        let fields = vec![
            Field::new("path", DataType::Utf8, false),
            Field::new("array_index", DataType::UInt64, true),
            Field::new("coords", list(DataType::UInt64, false), false),
            Field::new("origin", list(DataType::UInt64, false), false),
            Field::new("shape", list(DataType::UInt64, false), false),
            Field::new("unit_shape", list(DataType::UInt64, false), false),
            Field::new("codecs", list(DataType::Struct(codec_fields()), false), false),
            Field::new("stored_type", DataType::Utf8, true),
            Field::new("parts", list(DataType::Struct(part_fields()), false), false),
            Field::new("decoded_from", DataType::Struct(decoded_fields()), true),
            Field::new("nbytes", DataType::UInt64, false),
        ];
        Schema::new_with_metadata(fields, HashMap::from([("refkv.manifest".to_string(), MANIFEST_VERSION.to_string())]))
    }

    fn offsets(ends: &[u64]) -> Result<arrow_buffer::OffsetBuffer<i64>, ArrowError> {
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

    /// The manifest as one record batch.
    pub fn batch(m: &Manifest) -> Result<RecordBatch, ArrowError> {
        let schema = Arc::new(schema());
        let field = |k: usize| schema.field(k).data_type().clone();
        let item = |k: usize| match schema.field(k).data_type() {
            DataType::LargeList(f) => f.clone(),
            _ => unreachable!(),
        };
        let codecs = StructArray::try_new(
            codec_fields(),
            vec![
                Arc::new(StringArray::from(m.codecs.iter().map(|c| c.name.as_str()).collect::<Vec<_>>())),
                Arc::new(StringArray::from(m.codecs.iter().map(|c| c.label.as_str()).collect::<Vec<_>>())),
                Arc::new(StringArray::from(m.codecs.iter().map(|c| c.parameters.as_str()).collect::<Vec<_>>())),
            ],
            None,
        )?;
        let (mut object, mut start, mut length, mut data) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for p in &m.parts {
            match p {
                Part::Range { object: o, start: s, length: n } => {
                    object.push(o.as_deref());
                    start.push(Some(*s));
                    length.push(*n);
                    data.push(None);
                }
                Part::Data(d) => {
                    object.push(None);
                    start.push(None);
                    length.push(d.len() as u64);
                    data.push(Some(d.as_slice()));
                }
            }
        }
        let parts = StructArray::try_new(
            part_fields(),
            vec![
                Arc::new(StringArray::from(object)),
                Arc::new(UInt64Array::from(start)),
                Arc::new(UInt64Array::from(length)),
                Arc::new(LargeBinaryArray::from(data)),
            ],
            None,
        )?;
        let d = |f: &dyn Fn(&super::Decoded) -> Option<u64>| -> ArrayRef {
            Arc::new(UInt64Array::from(m.decoded_from.iter().map(|x| x.as_ref().map_or(Some(0), f)).collect::<Vec<_>>()))
        };
        let decoded = StructArray::try_new(
            decoded_fields(),
            vec![
                Arc::new(StringArray::from(m.decoded_from.iter().map(|x| x.as_ref().and_then(|x| x.object.as_deref())).collect::<Vec<_>>())),
                d(&|x| Some(x.start)),
                d(&|x| Some(x.length)),
                Arc::new(StringArray::from(m.decoded_from.iter().map(|x| x.as_ref().map_or("", |x| x.transform.as_str())).collect::<Vec<_>>())),
                d(&|x| x.skip),
                d(&|x| x.size),
            ],
            Some(arrow_buffer::NullBuffer::from(m.decoded_from.iter().map(Option::is_some).collect::<Vec<bool>>())),
        )?;
        let columns: Vec<ArrayRef> = vec![
            Arc::new(StringArray::from(m.path.iter().map(String::as_str).collect::<Vec<_>>())),
            Arc::new(UInt64Array::from(m.array_index.clone())),
            u64_list(&field(2), &m.axes_end, &m.coords)?,
            u64_list(&field(3), &m.axes_end, &m.origin)?,
            u64_list(&field(4), &m.axes_end, &m.shape)?,
            u64_list(&field(5), &m.axes_end, &m.unit_shape)?,
            Arc::new(LargeListArray::try_new(item(6), offsets(&m.codecs_end)?, Arc::new(codecs), None)?),
            Arc::new(StringArray::from(m.stored_type.iter().map(Option::as_deref).collect::<Vec<_>>())),
            Arc::new(LargeListArray::try_new(item(8), offsets(&m.parts_end)?, Arc::new(parts), None)?),
            Arc::new(decoded),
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
