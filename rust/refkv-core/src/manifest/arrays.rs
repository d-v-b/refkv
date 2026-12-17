//! The arrays table (spec/stored-array.md §4.4
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#44-the-arrays-table>): the
//! manifest's companion, a row for each stored array, units or none, in the descriptions' order,
//! with what a reader needs to assemble the array that the manifest's rows do not carry: its shape,
//! its axes in the source's order, its grid, its fill value resolved (a value, or a place as a range
//! of an object), its element size and stored type, and a name in the source's terms beside its
//! path. It joins to the manifest on (`path`, `array_index`). Held as plain columns, and made an
//! Arrow record batch only on export (the feature `arrow`); a text or bytes several rows share is
//! held once, as the manifest holds its own.

use super::{Decoded, Held, Resolver, Within, budget};
use crate::array::{AxisUnits, Edge, Fill, Param, Place, Run};
use crate::error::{Error, Res};
use crate::infra::text::from_base64;
use crate::ir::{Ir, NO_INDEX, NONE, OBJECT, source_text};
use std::collections::HashMap;

/// The arrays table's schema version, in its Arrow schema's metadata under `refkv.arrays`.
pub const ARRAYS_VERSION: &str = "0";

/// What a row is charged for itself, beyond its texts, bytes and lists: its fixed-size columns, of
/// which holding and exporting a row costs a small multiple.
pub const ROW: u64 = 128;

/// An array's fill value, resolved: the source's format's default, bytes the description gives as a
/// value (a blob), or the range of the bytes that hold it, of an object (its key's text; None: the
/// parsed source of a file IR) or, with `decoded`, of what a stream decodes to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FillAt {
    FormatDefault,
    Value(u32),
    Place { object: Option<u32>, start: u64, length: u64, decoded: Option<Decoded> },
}

/// An array's grid: its edge and whether it is sparse; its axes' units are the table's columns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridAt {
    pub edge: Edge,
    pub sparse: bool,
}

/// The arrays table as columns: a row's list values run from the previous row's end to its own.
/// Text and bytes are indices of `texts` and `blobs`.
#[derive(Clone, Debug, Default)]
pub struct Arrays {
    pub texts: Held<String>,
    pub blobs: Held<Vec<u8>>,
    pub path: Vec<u32>,
    pub array_index: Vec<Option<u64>>,
    /// the key of the object that holds the array's element, in a store IR
    pub object: Vec<Option<u32>>,
    /// the element's path below that object (below the root, in a file IR), each name the source's
    /// own text
    pub name: Vec<u32>,
    /// false where the source declares no extent
    pub shape_given: Vec<bool>,
    pub shape_end: Vec<u64>,
    pub shape_values: Vec<u64>,
    /// false where the axes are in the source's order
    pub axes_given: Vec<bool>,
    pub axes_end: Vec<u64>,
    pub axes_values: Vec<u64>,
    pub item_bits: Vec<Option<u64>>,
    pub pad_from: Vec<Option<u64>>,
    pub stored_type: Vec<Option<u32>>,
    pub grid: Vec<Option<GridAt>>,
    /// the ends of each row's axes' units: each axis's length, None for a listed axis
    pub units_end: Vec<u64>,
    pub units_length: Vec<Option<u64>>,
    /// the ends of each listed axis's runs (an axis of `Each` has none), and each run's (length,
    /// count)
    pub runs_end: Vec<u64>,
    pub runs: Vec<(u64, u64)>,
    pub fill: Vec<Option<FillAt>>,
}

impl Arrays {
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

/// The key of the object that holds element `e`, as a text, and `e`'s path below it (below the
/// root, in a file IR, or where `e` is in no object), each full name that the IR made from a text
/// of the source (ending in `~` and with a name index, design/IR.md §1
/// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#1-elements>) given as that text.
fn named(r: &mut Resolver, e: u32) -> Res<(Option<u32>, String)> {
    let ir = r.ir;
    let (mut at, mut parts, mut object) = (e, Vec::new(), None);
    while at != 0 && at != NONE && (at as usize) < ir.len() && parts.len() < ir.len() {
        let i = at as usize;
        if ir.store && ir.kind[i] == OBJECT {
            object = Some(match r.objects.get(&at) {
                Some(&k) => k,
                None => {
                    let k = r.texts.add(ir.key(at))?;
                    r.objects.insert(at, k);
                    k
                }
            });
            break;
        }
        let (name, nidx) = (ir.names.get(ir.name[i]), ir.nidx[i]);
        parts.push(if name.ends_with('~') && nidx != NO_INDEX { source_text(name, nidx) } else { ir.name_of(at) });
        at = ir.parent[i];
    }
    parts.reverse();
    Ok((object, parts.join("/")))
}

/// A fill value given at a place, resolved as the manifest resolves a codec's place: the range of
/// its bytes, of an object or of what a stream decodes to.
fn place(r: &mut Resolver, p: &Place) -> Res<FillAt> {
    match p {
        Place::Extent { object, offset, length } => {
            let object = object.as_ref().map(|k| r.texts.add(k.clone())).transpose()?;
            Ok(FillAt::Place { object, start: *offset, length: *length, decoded: None })
        }
        Place::Element { element, member, range } => {
            let (start, length) = r.extent(*element, *member, *range)?;
            Ok(match r.within(*element)? {
                Within::Object(object) => FillAt::Place { object, start, length, decoded: None },
                Within::Decoded(d) => FillAt::Place { object: None, start, length, decoded: Some(d) },
            })
        }
    }
}

/// The arrays table of an IR's descriptions. An internal error for a description the checks would
/// refuse (a fill value that is not base64), or a fill's place the manifest could not resolve (in a
/// derived space within a derived space); a budget error past `budget` (super::budget), or the
/// limit `arrays` the caller sets (`crate::limits`).
pub fn arrays(ir: &Ir) -> Res<Arrays> {
    arrays_within(ir, ir.limits().or("arrays", budget(ir)))
}

/// The arrays table of an IR's descriptions, charged at most `limit`: `ROW` for each row, each text
/// each time it is made, held once or not (an element's path and name once for the element, a
/// stored type once for each row; an object's key and a fill place's texts once for each distinct
/// text), each fill value's bytes each time they are decoded, and eight for each value of its lists. A row is charged at its end, so the table overshoots its
/// limit by one row at most before the refusal.
pub(crate) fn arrays_within(ir: &Ir, limit: u64) -> Res<Arrays> {
    let stored = &ir.stored;
    let mut r = Resolver { ir, texts: Held::default(), blobs: Held::default(), objects: HashMap::new(), streams: HashMap::new(), shared: HashMap::new() };
    let mut out = Arrays::default();
    // each element's path, object and name, made once however many arrays it declares
    let mut elements: HashMap<u32, (u32, Option<u32>, u32)> = HashMap::new();
    let mut spent = 0u64;
    for (ai, a) in stored.arrays.iter().enumerate() {
        let known = (a.element as usize) < ir.len();
        let (path, object, name) = match elements.get(&a.element) {
            Some(&e) => e,
            None => {
                let path = if known { ir.path(a.element) } else { String::new() };
                let keys = r.texts.bytes;
                let (object, name) = if known { named(&mut r, a.element)? } else { (None, String::new()) };
                // a key is charged as the held texts grow: the walk makes it once for each object
                spent = spent.saturating_add((path.len() + name.len()) as u64).saturating_add(r.texts.bytes - keys);
                let e = (r.texts.add(path)?, object, r.texts.add(name)?);
                elements.insert(a.element, e);
                e
            }
        };
        out.path.push(path);
        out.array_index.push(a.index);
        out.object.push(object);
        out.name.push(name);
        out.shape_given.push(a.shape.is_some());
        out.shape_values.extend(a.shape.iter().flatten());
        out.shape_end.push(out.shape_values.len() as u64);
        out.axes_given.push(a.axes.is_some());
        out.axes_values.extend(a.axes.iter().flatten().map(|&x| u64::from(x)));
        out.axes_end.push(out.axes_values.len() as u64);
        out.item_bits.push(a.item_bits);
        out.pad_from.push(a.pad_from.map(u64::from));
        let stored_type = a.stored_type.as_ref().map(crate::stored_type::StoredType::to_text);
        spent = spent.saturating_add(stored_type.as_ref().map_or(0, |t| t.len() as u64));
        out.stored_type.push(stored_type.map(|t| r.texts.add(t)).transpose()?);
        out.grid.push(a.grid.as_ref().map(|g| GridAt { edge: g.edge, sparse: g.sparse.is_some() }));
        for units in a.grid.iter().flat_map(|g| &g.axes) {
            match units {
                AxisUnits::Each(n) => out.units_length.push(Some(*n)),
                AxisUnits::List(runs) => {
                    out.units_length.push(None);
                    out.runs.extend(runs.iter().map(|r| match *r {
                        Run::One(n) => (n, 1),
                        Run::Repeat(n, c) => (n, c),
                    }));
                }
            }
            out.runs_end.push(out.runs.len() as u64);
        }
        out.units_end.push(out.units_length.len() as u64);
        out.fill.push(match a.fill() {
            None => None,
            Some(Fill::FormatDefault) => Some(FillAt::FormatDefault),
            Some(Fill::Given(Param::Value(v))) => {
                let bytes = v.as_str().and_then(from_base64).ok_or_else(|| {
                    let what = if known { format!("{:?}", ir.path(a.element)) } else { format!("array {ai}") };
                    Error::internal(format!("the arrays table: the fill value of {what} is not a base64 string"))
                })?;
                spent = spent.saturating_add(bytes.len() as u64);
                Some(FillAt::Value(r.blobs.add(bytes)?))
            }
            Some(Fill::Given(Param::Source(p))) => {
                let keys = r.texts.bytes;
                let at = place(&mut r, p)?;
                spent = spent.saturating_add(r.texts.bytes - keys);
                Some(at)
            }
        });
        let lists = a.shape.as_ref().map_or(0, Vec::len)
            + a.axes.as_ref().map_or(0, Vec::len)
            + a.grid.as_ref().map_or(0, |g| 2 * g.axes.len() + g.axes.iter().map(|u| if let AxisUnits::List(runs) = u { 2 * runs.len() } else { 0 }).sum::<usize>());
        spent = spent.saturating_add(ROW).saturating_add(8 * lists as u64);
        if spent > limit {
            return Err(Error::over("arrays", format!("the arrays table: more than {limit} bytes (rows, texts, fill values and lists)")));
        }
    }
    out.texts = r.texts;
    out.blobs = r.blobs;
    Ok(out)
}

#[cfg(feature = "arrow")]
pub mod arrow {
    //! The arrays table as one Arrow record batch (spec/stored-array.md §4.4
    //! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#44-the-arrays-table>), its text
    //! and bytes views of one copy of each value, as the manifest's are.

    use super::{ARRAYS_VERSION, Arrays, FillAt};
    use crate::array::Edge;
    use crate::manifest::arrow::{column, decoded_fields, decoded_struct, list, offsets, viewed};
    use arrow_array::types::{BinaryViewType, StringViewType};
    use arrow_array::{ArrayRef, BooleanArray, LargeListArray, RecordBatch, StructArray, UInt64Array};
    use arrow_buffer::NullBuffer;
    use arrow_schema::{ArrowError, DataType, Field, Fields, Schema};
    use std::collections::HashMap;
    use std::sync::Arc;

    fn run_fields() -> Fields {
        Fields::from(vec![Field::new("length", DataType::UInt64, false), Field::new("count", DataType::UInt64, false)])
    }

    fn axis_fields() -> Fields {
        Fields::from(vec![
            Field::new("length", DataType::UInt64, true),
            Field::new("runs", list(DataType::Struct(run_fields()), false), true),
        ])
    }

    fn grid_fields() -> Fields {
        Fields::from(vec![
            Field::new("units", list(DataType::Struct(axis_fields()), false), true),
            Field::new("edge", DataType::Utf8View, true),
            Field::new("sparse", DataType::Boolean, true),
        ])
    }

    fn place_fields() -> Fields {
        Fields::from(vec![
            Field::new("object", DataType::Utf8View, true),
            Field::new("start", DataType::UInt64, true),
            Field::new("length", DataType::UInt64, true),
            Field::new("decoded_from", DataType::Struct(decoded_fields()), true),
        ])
    }

    fn fill_fields() -> Fields {
        Fields::from(vec![
            Field::new("format_default", DataType::Boolean, true),
            Field::new("value", DataType::BinaryView, true),
            Field::new("place", DataType::Struct(place_fields()), true),
        ])
    }

    /// The arrays table's schema, with the metadata `refkv.arrays`, the schema's version.
    pub fn schema() -> Schema {
        let fields = vec![
            Field::new("path", DataType::Utf8View, false),
            Field::new("array_index", DataType::UInt64, true),
            Field::new("object", DataType::Utf8View, true),
            Field::new("name", DataType::Utf8View, false),
            Field::new("shape", list(DataType::UInt64, false), true),
            Field::new("axes", list(DataType::UInt64, false), true),
            Field::new("item_bits", DataType::UInt64, true),
            Field::new("pad_from", DataType::UInt64, true),
            Field::new("stored_type", DataType::Utf8View, true),
            Field::new("grid", DataType::Struct(grid_fields()), true),
            Field::new("fill", DataType::Struct(fill_fields()), true),
        ];
        Schema::new_with_metadata(fields, HashMap::from([("refkv.arrays".to_string(), ARRAYS_VERSION.to_string())]))
    }

    fn nulls(valid: impl Iterator<Item = bool>) -> Option<NullBuffer> {
        let v: Vec<bool> = valid.collect();
        v.iter().any(|x| !x).then(|| NullBuffer::from(v))
    }

    /// A list column of `values`, a row's from the previous row's end to its own; null where `valid`
    /// is false.
    fn listed(field: &DataType, ends: &[u64], values: ArrayRef, valid: impl Iterator<Item = bool>) -> Result<ArrayRef, ArrowError> {
        let DataType::LargeList(f) = field else { unreachable!() };
        Ok(Arc::new(LargeListArray::try_new(f.clone(), offsets(ends)?, values, nulls(valid))?))
    }

    /// The arrays table as one record batch.
    pub fn batch(t: &Arrays) -> Result<RecordBatch, ArrowError> {
        let schema = Arc::new(schema());
        let texts = viewed(t.texts.values.iter().map(|s| s.as_bytes()))?;
        let blobs = viewed(t.blobs.values.iter().map(Vec::as_slice))?;
        let text = |ids: &mut dyn Iterator<Item = Option<u32>>| column::<StringViewType>(&texts, ids);
        let u64s = |v: &[u64]| -> ArrayRef { Arc::new(UInt64Array::from(v.to_vec())) };
        let field = |k: usize| schema.field(k).data_type().clone();
        // the grid: each axis's units, and the edge and sparseness, all null under a null grid
        let runs = StructArray::try_new(
            run_fields(),
            vec![u64s(&t.runs.iter().map(|r| r.0).collect::<Vec<_>>()), u64s(&t.runs.iter().map(|r| r.1).collect::<Vec<_>>())],
            None,
        )?;
        let runs_type = DataType::LargeList(Arc::new(Field::new("item", DataType::Struct(run_fields()), false)));
        let axes = StructArray::try_new(
            axis_fields(),
            vec![
                Arc::new(UInt64Array::from(t.units_length.clone())),
                listed(&runs_type, &t.runs_end, Arc::new(runs), t.units_length.iter().map(Option::is_none))?,
            ],
            None,
        )?;
        let units_type = DataType::LargeList(Arc::new(Field::new("item", DataType::Struct(axis_fields()), false)));
        let grid_valid = || t.grid.iter().map(Option::is_some);
        let grid = StructArray::try_new(
            grid_fields(),
            vec![
                listed(&units_type, &t.units_end, Arc::new(axes), grid_valid())?,
                edges(t),
                Arc::new(BooleanArray::from(t.grid.iter().map(|g| g.map(|g| g.sparse)).collect::<Vec<_>>())),
            ],
            nulls(grid_valid()),
        )?;
        // the fill: exactly one of `format_default` (true), `value` and `place` under a fill
        let fill_valid = || t.fill.iter().map(Option::is_some);
        let place_of = |f: &Option<FillAt>| match *f {
            Some(FillAt::Place { object, start, length, decoded }) => Some((object, start, length, decoded)),
            _ => None,
        };
        let place = StructArray::try_new(
            place_fields(),
            vec![
                text(&mut t.fill.iter().map(|f| place_of(f).and_then(|p| p.0)))?,
                Arc::new(UInt64Array::from(t.fill.iter().map(|f| place_of(f).map(|p| p.1)).collect::<Vec<_>>())),
                Arc::new(UInt64Array::from(t.fill.iter().map(|f| place_of(f).map(|p| p.2)).collect::<Vec<_>>())),
                decoded_struct(&texts, &t.fill.iter().map(|f| place_of(f).and_then(|p| p.3)).collect::<Vec<_>>())?,
            ],
            nulls(t.fill.iter().map(|f| place_of(f).is_some())),
        )?;
        let fill = StructArray::try_new(
            fill_fields(),
            vec![
                Arc::new(BooleanArray::from(t.fill.iter().map(|f| f.map(|f| f == FillAt::FormatDefault)).collect::<Vec<_>>())),
                column::<BinaryViewType>(&blobs, t.fill.iter().map(|f| match *f {
                    Some(FillAt::Value(k)) => Some(k),
                    _ => None,
                }))?,
                Arc::new(place),
            ],
            nulls(fill_valid()),
        )?;
        let columns: Vec<ArrayRef> = vec![
            text(&mut t.path.iter().map(|&k| Some(k)))?,
            Arc::new(UInt64Array::from(t.array_index.clone())),
            text(&mut t.object.iter().copied())?,
            text(&mut t.name.iter().map(|&k| Some(k)))?,
            listed(&field(4), &t.shape_end, u64s(&t.shape_values), t.shape_given.iter().copied())?,
            listed(&field(5), &t.axes_end, u64s(&t.axes_values), t.axes_given.iter().copied())?,
            Arc::new(UInt64Array::from(t.item_bits.clone())),
            Arc::new(UInt64Array::from(t.pad_from.clone())),
            text(&mut t.stored_type.iter().copied())?,
            Arc::new(grid),
            Arc::new(fill),
        ];
        RecordBatch::try_new(schema, columns)
    }

    /// Each row's grid's edge, `full` or `short`, null under a null grid.
    fn edges(t: &Arrays) -> ArrayRef {
        Arc::new(arrow_array::StringViewArray::from(
            t.grid
                .iter()
                .map(|g| {
                    g.map(|g| match g.edge {
                        Edge::Full => "full",
                        Edge::Short => "short",
                    })
                })
                .collect::<Vec<_>>(),
        ))
    }
}
