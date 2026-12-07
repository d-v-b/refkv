//! The NumPy projection (formats/npy/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#4-the-hierarchy>) from a valid
//! IR and the parser's description of the file: a root group with the source metadata, and an
//! array per presented NPY array (a `.npy` file's `array`, a `.npz` archive's members).
//!
//! What an array is comes from what the IR describes, not from decisions the parser made for
//! this output: its shape, its order and its data are its stored array's
//! (spec/stored-array.md §7 <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>),
//! one unit in the chunk map; its data type, byte order and fill value are read here from its
//! header's `descr`, the array's declaration
//! (§3 <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#3-data-types>). Its chunks
//! are cut from its `data`
//! element as conventions §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#7-source-values-as-arrays> cuts
//! contiguous values of its stored shape; a deflated member's one chunk, its deflate stream as
//! a gzip member (formats/npy/spec.md §8.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#84-chunks>).

use crate::error::Error;

use super::{contiguous, Copied};
use crate::ir::Ir;
use crate::formats::npy::check_presented;
use crate::formats::npy::description::{Description, Own, PresentedArray};
use crate::formats::npy::header::{self, Header};
use crate::project::data_type::{self, Dtype};
use crate::out::{array_json, declared_group, grid_chunks, Chunk, Chunking, Out, Part, GZIP_HEADER, GZIP_LEVEL, SOURCE_NODE};
use crate::project::refs::Refs;
use crate::rules;
use serde_json::{json, Map, Value as J};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

/// The most bytes of a chunk (formats/npy/spec.md §8.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#84-chunks>).
const CHUNK_BYTES: u64 = 1 << 20;

/// A presented array as its declaration and its description give it: its header, parsed, and
/// the data type its `descr` is presented as; its shape in storage order, and whether that is
/// its header's reversed; and its data, the range of the source that holds it (of what a
/// deflated member's stream inflates to).
struct Presented {
    path: String,
    header: Header,
    dtype: Dtype,
    stored: Vec<u64>,
    reversed: bool,
    data: (u64, u64),
    deflate: Option<Deflated>,
}

/// A deflated member's stream: its range of the file, the extent of the derived element whose
/// space holds the member's header and data; and its CRC-32 and the size of what it inflates to,
/// as the central directory gives them.
struct Deflated {
    stream: (u64, u64),
    crc: u32,
    size: u64,
}

/// The IR's stored arrays as the projection looks them up, built once a call: the position of
/// each description by the element that keys it, and each array's one unit's element.
struct Described {
    position: HashMap<u32, usize>,
    unit: Vec<Option<u32>>,
}

impl Described {
    fn of(ir: &Ir) -> Described {
        let stored = &ir.stored;
        let position = stored.arrays.iter().enumerate().filter(|(_, s)| s.index.is_none()).map(|(k, s)| (s.element, k)).collect();
        let mut unit = vec![None; stored.arrays.len()];
        for row in 0..stored.map.len() {
            unit[stored.map.array[row] as usize] = stored.map.element[row];
        }
        Described { position, unit }
    }
}

/// The array the description's entry `a` presents. Its shape and order are those of its stored
/// array, which `a` keys, and its data is that array's one unit: a range of the file, or, for a
/// deflated member, of what its stream inflates to, the space of the derived element its header
/// and data are in.
///
/// A description may have no grid, and so no unit, for an array the profile presents all the
/// same: one whose `descr` NumPy's own layout gives no size (`a<n>`, which the profile reads as
/// `S<n>`). The profile then reads the declaring structure for the rest (spec/stored-array.md
/// §2.3 <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#23-the-grid>): the data
/// is the `data` element beside the header, or, for an array of no elements, nothing at the
/// header's end.
fn presented(ir: &Ir, described: &Described, a: &PresentedArray) -> crate::error::Res<Presented> {
    let rules = rules::bound("npy", ir.limits());
    let path = a.path.as_str();
    let text = a.header.as_deref().ok_or_else(|| Error::internal("a presented array without its header's text"))?;
    let header = header::parse(text, rules.limit("max_rank") as usize)?;
    let dtype = data_type::of(&header::dtype(rules::of("npy"), &header.descr)?)?;
    let key = a.stored.ok_or_else(|| Error::internal("a presented array without its description's key"))?;
    let &k = described.position.get(&key).ok_or_else(|| Error::internal("a presented array without a description"))?;
    let array = &ir.stored.arrays[k];
    let stored = array.shape.clone().ok_or_else(|| Error::internal("a presented array of no extent"))?;
    // its one unit; else, where the description has no grid, the `data` element beside the header
    // (the parser emits it straight after the header, under the same parent)
    let beside = || {
        let next = key as usize + 1;
        (next < ir.len() && ir.parent[next] == ir.parent[key as usize] && ir.names.get(ir.name[next]) == "data").then_some(next as u32)
    };
    let data = match described.unit[k].or_else(beside) {
        Some(e) => (ir.start[e as usize], ir.len[e as usize]),
        None => (ir.start[key as usize] + ir.len[key as usize], 0),
    };
    // the bytes the header's shape and the declared type give, as the parser counts them (none
    // for an array of no elements, whatever its other axes): a unit of another length is not
    // this array's
    let length = if header.shape.contains(&0) {
        Some(0)
    } else {
        header.shape.iter().try_fold(dtype.item as u128, |n, &s| n.checked_mul(s as u128))
    };
    if length != Some(data.1 as u128) {
        return Err(Error::internal(format!("the array at {path} holds {} bytes, not what its header declares", data.1)));
    }
    // a deflated member: its header is in the space of the derived element that is its stream
    let space = ir.space[key as usize];
    let deflate = match (space, a.deflate) {
        (0, _) => None,
        (d, Some(f)) => Some(Deflated { stream: (ir.start[d as usize], ir.len[d as usize]), crc: f.crc, size: f.size }),
        _ => return Err(Error::internal(format!("the array at {path} is in a derived space, and its description names no stream"))),
    };
    Ok(Presented { path: path.to_string(), header, dtype, stored, reversed: array.axes.is_some(), data, deflate })
}

/// An array's shape, chunk shape and chunks (their coordinates in the array's axis order), and
/// whether its stored shape is its shape reversed (formats/npy/spec.md §4.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#43-the-arrays>).
struct Cut {
    shape: Vec<u64>,
    chunk_shape: Vec<u64>,
    chunks: Vec<(Vec<u64>, Chunk)>,
    reversed: bool,
    trailing: bool,
}

fn cut(a: &Presented, threshold: usize) -> crate::error::Res<Cut> {
    let r = a.stored.len();
    let reversed = a.reversed;
    let trailing = a.dtype.trailing;
    let mut stored = a.stored.clone();
    let mut shape: Vec<u64> = if reversed { stored.iter().rev().copied().collect() } else { stored.clone() };
    let item = match trailing {
        Some(t) => {
            stored.push(t);
            shape.push(t);
            1
        }
        None => a.dtype.item,
    };
    if let Some(d) = &a.deflate {
        // one chunk, the whole array: the deflate stream as a gzip member, the header and data
        // it inflates to (formats/npy/spec.md §8.4
        // <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#84-chunks>)
        let chunk_shape = shape.iter().map(|&s| s.max(1)).collect();
        let mut chunks = Vec::new();
        if a.data.1 > 0 {
            let mut trailer = d.crc.to_le_bytes().to_vec();
            trailer.extend_from_slice(&(d.size as u32).to_le_bytes());
            let parts = vec![Part::Lit(GZIP_HEADER.to_vec()), Part::Src(d.stream.0, d.stream.1), Part::Lit(trailer)];
            chunks.push((vec![0; shape.len()], Chunk::Ranges(parts)));
        }
        return Ok(Cut { shape, chunk_shape, chunks, reversed, trailing: trailing.is_some() });
    }
    let (grid, chunks) = grid_chunks(a.data.0, &stored, item, CHUNK_BYTES, threshold).ok_or_else(|| Error::internal("the data cannot be cut into chunks"))?;
    // the stored order's coordinates in the array's: the first r reversed, a trailing axis last
    let order = |c: Vec<u64>| -> Vec<u64> {
        if !reversed {
            return c;
        }
        let mut v: Vec<u64> = c[..r].iter().rev().copied().collect();
        v.extend_from_slice(&c[r..]);
        v
    };
    Ok(Cut { shape, chunk_shape: order(grid), chunks: chunks.into_iter().map(|(c, k)| (order(c), k)).collect(), reversed, trailing: trailing.is_some() })
}

/// refkv's plan of a file (formats/npy/spec.md §4.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#43-the-arrays>): each presented
/// array as its declaration and its stored array give it, and how it is cut into chunks.
pub struct Plan {
    arrays: Vec<(Presented, Cut)>,
}

/// The reason refkv's output gives a `.npz` member named `name` whatever else it is, if any: a
/// member whose array would be at `refkv_source`, where refkv puts the source's bytes, is
/// `reserved`, and one whose name without `.npy` is not a node name (empty, `.` or `..`, holding a
/// `/`, starting `__`, or `zarr.json`) is `name` (formats/npy/spec.md §4.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#42-an-npz-archive>).
/// python/tests/test_rebuild_npy.py rebuilds the output with the public tools and repeats this rule.
fn left_out(name: &str) -> Option<&'static str> {
    let k = name.strip_suffix(".npy")?;
    if k == SOURCE_NODE {
        Some("reserved")
    } else if k.is_empty() || k.contains('/') || k == "." || k == ".." || k.starts_with("__") || k == "zarr.json" {
        Some("name")
    } else {
        None
    }
}

/// The source metadata as refkv presents it: the description's, but for each `.npz` member that
/// refkv's output leaves out (`left_out`), which is therefore not presented, whatever the parser
/// found of it: its reason is the output's, and it has no header.
fn own(description: &Description) -> Cow<'_, Own> {
    let Own::Npz { members } = &description.own else { return Cow::Borrowed(&description.own) };
    if !members.iter().any(|m| left_out(&m.name).is_some()) {
        return Cow::Borrowed(&description.own);
    }
    let members = members.iter().cloned().map(|mut m| {
        if let Some(r) = left_out(&m.name) {
            (m.path, m.reason, m.header) = (None, Some(r), None);
        }
        m
    }).collect();
    Cow::Owned(Own::Npz { members })
}

/// refkv's check that it presents an array of the file: of a `.npz` archive's members as it
/// presents them (`own`), with the reasons of those it leaves out (formats/npy/spec.md §8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#83-the-archive>), under the
/// caller's `limits` (those the parse kept, `crate::ir::Ir::limits`).
fn admit(description: &Description, limits: &crate::limits::Limits) -> crate::error::Res<()> {
    match own(description).as_ref() {
        Own::Npz { members } => check_presented(&rules::bound("npy", limits), members),
        Own::Npy { .. } => Ok(()),
    }
}

/// refkv's plan of the file the description describes, with `chunking`'s copy threshold: of every
/// array but those of members it leaves out (`own`). An archive of no other is rejected (`admit`).
pub fn plan(ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Plan> {
    admit(description, ir.limits())?;
    let described = Described::of(ir);
    // a presented array's path is its member's name without `.npy`
    let arrays = description.arrays.iter().filter(|a| left_out(&format!("{}.npy", a.path)).is_none()).map(|a| {
        let a = presented(ir, &described, a)?;
        let c = cut(&a, chunking.copy_threshold)?;
        Ok((a, c))
    }).collect::<crate::error::Res<Vec<_>>>()?;
    Ok(Plan { arrays })
}

/// The source's ranges of the edge chunks the projection copies (§8.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#84-chunks>).
pub fn reads(plan: &Plan) -> Vec<(u64, u64)> {
    plan.arrays.iter().flat_map(|(_, c)| contiguous::copy_reads(&c.chunks)).collect()
}

/// An array's `zarr.json` (§4.3 <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#43-the-arrays>).
fn array_doc(a: &Presented, c: &Cut) -> J {
    let r = a.stored.len();
    let mut codecs = Vec::new();
    if c.reversed {
        let mut order: Vec<usize> = (0..r).rev().collect();
        if c.trailing {
            order.push(r);
        }
        codecs.push(json!({"name": "transpose", "configuration": {"order": order}}));
    }
    codecs.push(match a.dtype.little {
        Some(l) => json!({"name": "bytes", "configuration": {"endian": if l { "little" } else { "big" }}}),
        None => json!({"name": "bytes"}),
    });
    if a.deflate.is_some() {
        // the data's offset in what the stream inflates to
        codecs.push(json!({"name": "refkv.skip", "configuration": {"length": a.data.0}}));
        codecs.push(json!({"name": "gzip", "configuration": {"level": GZIP_LEVEL}}));
    }
    let mut dims: Vec<String> = (0..r).map(|k| format!("dim_{k}")).collect();
    if c.trailing {
        dims.push("byte".into());
    }
    let dims: Vec<&str> = dims.iter().map(String::as_str).collect();
    let mut doc = array_json(&c.shape, "", json!(c.chunk_shape), J::Array(codecs), &dims);
    doc["data_type"] = a.dtype.zarr.clone();
    doc["fill_value"] = a.dtype.fill.clone();
    doc
}

pub fn project(ir: &Ir, description: &Description, plan: Plan, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    let (arrays, cuts): (Vec<Presented>, Vec<Cut>) = plan.arrays.into_iter().unzip();
    let mut out = Out::new(url);
    let own = own(description);
    let metadata = serde_json::to_value(&own).map_err(Error::internal)?;
    out.json("zarr.json", &declared_group(Map::new(), "npy", Some(url), Some(metadata)));
    let mut summary = Vec::new();
    for (a, c) in arrays.iter().zip(&cuts) {
        let path = &a.path;
        out.json(&format!("{path}/zarr.json"), &array_doc(a, c));
        summary.push(json!({
            "path": path, "dataType": a.dtype.zarr, "shape": c.shape,
            "order": if a.header.fortran_order { "F" } else { "C" },
            "chunkShape": c.chunk_shape, "chunks": c.chunks.len(),
        }));
    }
    let mut zeros = contiguous::Zeros::of(cuts.iter().flat_map(|c| c.chunks.iter()));
    let mut refs = Refs::new(ir, out);
    for (a, c) in arrays.iter().zip(cuts) {
        let path = &a.path;
        // a chunk of rank 0 is `<path>/c` (formats/npy/spec.md §8.4
        // <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#84-chunks>)
        let prefix = if c.shape.is_empty() { format!("{path}/c") } else { format!("{path}/c/") };
        contiguous::emit(&mut refs, c.chunks, copied, &[&prefix], |k| k, &mut zeros)?;
    }
    let mut out = refs.out;
    let mut unpresented: BTreeMap<&str, u64> = BTreeMap::new();
    if let Own::Npz { members } = own.as_ref() {
        for r in members.iter().filter_map(|m| m.reason) {
            *unpresented.entry(r).or_default() += 1;
        }
    }
    out.summary = json!({"kind": own.kind(), "arrays": summary, "unpresented": unpresented});
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = Plan;
    fn plan(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Self::Plan> {
        plan(ir, description, chunking)
    }
    fn admit(&self, ir: &Ir, description: &Description, _: &Chunking) -> crate::error::Res<()> {
        admit(description, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &Copied, chunking: &Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, description, plan, url, copied)
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        Ok(reads(&crate::layouts::Convention::plan(self, ir, description, chunking)?))
    }
}
