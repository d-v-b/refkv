//! The FITS projection (formats/fits/spec.md §2
//! <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#2-hdus-and-nodes>) from a
//! valid IR: the root group with the table of HDUs and the primary header's cards, and one
//! node per HDU at the path of its index: an array for an image (its chunks cut from the
//! `data` element), a group with the arrays `rows` (a struct over the rows, or their bytes) and
//! `heap` for a table, and an empty group for an HDU without data, each declaring the convention
//! with its own cards. A compressed file's arrays have one chunk each, its whole stream.

/// The codec `refkv.fits_tiles` that decodes the chunks of a tile-compressed image this convention
/// writes (`codec.rs`, beside the parser's modules).
pub mod codec;

use crate::error::Error;

use super::{contiguous, key, Copied};
use crate::infra::fed::Word;
use crate::formats::fits::description::{Compression, Description, Descriptor, Hdu, Kind, Stream};
use crate::formats::fits::{card, image_type, parse_cards, row_type, tile_cut, Card, RowType, Value};
use self::codec::{prefix, TileRecord};
use crate::ir::Ir;
use crate::infra::json::json_size;
use crate::infra::number::int_json;
use crate::out::{array_json, blob_chunks, bytes_codec, declare_array, declared_group, grid_chunks, item_size, Chunk, Chunking, Out, Part};
use crate::rules;
use std::collections::HashMap;
use crate::project::data_type;
use crate::project::refs::Refs;
use crate::stored_type::{Logical, StoredType};
use serde_json::{json, Map, Value as J};

/// An array of an HDU with its chunks: its path, data type, shape and dimension names, the
/// element its chunks are cut from, and its cut.
pub struct Node {
    pub path: String,
    pub data_type: String,
    pub shape: Vec<u64>,
    pub dims: Vec<String>,
    pub element: Option<u32>,
    pub grid: Vec<u64>,
    pub chunks: Vec<(Vec<u64>, Chunk)>,
    /// in a compressed file, the array's bytes of what it decodes to: (offset, length)
    pub within: Option<(u64, u64)>,
    /// a table's rows as a struct (§4
    /// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#4-tables>): its data type,
    /// its fill value and whether a field has a byte order
    pub row: Option<RowStruct>,
}

/// refkv's plan of a file: each HDU's, in the file's order, made once for `reads` and once for
/// `project`.
pub struct Plan {
    pub hdus: Vec<HduPlan>,
}

/// refkv's plan of an HDU: a table's rows as a struct or why they stay bytes (None: no table, or a
/// tile-compressed image's), and its arrays with their cuts (none for a tile-compressed image,
/// whose chunks are its heap's elements, `tiled_array`).
pub struct HduPlan {
    pub row: Option<Result<RowStruct, &'static str>>,
    pub arrays: Vec<Node>,
}

/// refkv's plan of the file the description describes.
pub fn plan(ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Plan> {
    let hdus = description.hdus.iter().map(|h| hdu_plan(ir, h, &cards_of(ir, h)?, description.stream.as_ref(), chunking.copy_threshold)).collect::<crate::error::Res<_>>()?;
    Ok(Plan { hdus })
}

/// refkv's plan of HDU `h`, whose cards are `cards`.
fn hdu_plan(ir: &Ir, h: &Hdu, cards: &[Card], stream: Option<&Stream>, threshold: usize) -> crate::error::Res<HduPlan> {
    let row = row_of(&rules::bound(PROFILE, ir.limits()), h, cards);
    let arrays = if h.compression.is_some() { Vec::new() } else { arrays(ir, h, row.as_ref().and_then(|r| r.as_ref().ok()).cloned(), threshold, stream)? };
    Ok(HduPlan { row, arrays })
}

const PROFILE: &str = "fits";
/// The most bytes of a chunk of an image or of a table's rows (§3.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#31-the-array>).
const CHUNK_BYTES: u64 = 1 << 20;
/// The most bytes of JSON a node's cards may take (§5.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#53-cards>).
const CARDS_BUDGET: usize = 65536;

/// A card's value as JSON (§5.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#53-cards>): an integer exactly, whatever its magnitude; a real as
/// its binary64 value; a complex as `[re, im]`; no value as null.
fn value_json(v: &Value) -> J {
    match v {
        Value::None => J::Null,
        Value::Logical(b) => json!(b),
        Value::Int(n) => int_json(*n),
        Value::BigInt(t) => big_json(t),
        Value::Real(x, t) => if x.is_finite() { json!(x) } else { json!({"text": t}) },
        Value::Str(s) => json!(s),
        Value::Complex(r, i) => json!([r, i]),
        Value::Unparsed(t) => json!({"text": t}),
    }
}

fn cards_json(cards: &[Card]) -> J {
    J::Array(cards.iter().map(|c| json!([c.keyword, value_json(&c.value), c.comment])).collect())
}

/// A card's numeric value, when it has one.
fn number(cards: &[Card], keyword: &str) -> J {
    match card(cards, keyword).map(|c| &c.value) {
        Some(Value::Int(n)) => int_json(*n),
        Some(Value::BigInt(t)) => big_json(t),
        Some(Value::Real(x, _)) if x.is_finite() => json!(x),
        _ => J::Null,
    }
}

/// An integer card past i128 (its digits, normalized), exactly: a value field holds 70 characters.
fn big_json(digits: &str) -> J {
    J::Number(digits.parse().expect("arbitrary_precision holds every integer"))
}

fn string(cards: &[Card], keyword: &str) -> J {
    match card(cards, keyword).map(|c| &c.value) {
        Some(Value::Str(s)) => json!(s),
        _ => J::Null,
    }
}

/// A card that is a string in one kind of table and a number in the other (TNULLn: an ASCII
/// table's null string, a binary table's null integer): whichever it holds.
fn string_or_number(cards: &[Card], keyword: &str) -> J {
    match string(cards, keyword) {
        J::Null => number(cards, keyword),
        s => s,
    }
}

/// The Zarr data type of the values of `bitpix` (§3.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#31-the-array>): their stored
/// type's, as the convention presents it.
fn data_type(bitpix: i64) -> String {
    let zarr = image_type(bitpix).and_then(|t| data_type::of(&t).ok()).map(data_type::Dtype::take_zarr);
    zarr.as_ref().and_then(J::as_str).unwrap_or("uint8").to_string()
}

/// A binary table's rows as a struct (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#41-rows-as-a-struct>): its Zarr
/// data type and fill value, whether a field has a byte order, and each column's field name (None:
/// a column of no field).
#[derive(Clone, Debug, PartialEq)]
pub struct RowStruct {
    pub data_type: J,
    pub fill_value: J,
    pub ordered: bool,
    pub fields: Vec<Option<String>>,
}

/// The leaf fields a stored type is presented with: a struct's, its members'; an array's, its
/// values'; any other one.
fn leaves(t: &StoredType) -> u64 {
    match t {
        StoredType::Struct { members, .. } => members.iter().fold(0u64, |a, m| a.saturating_add(leaves(&m.of))),
        StoredType::Array { shape, of } => shape.iter().fold(leaves(of), |a, &n| a.saturating_mul(n)),
        _ => 1,
    }
}

/// A column's field, from its stored type ([`row_type`]): its Zarr data type and fill value. A
/// number is the convention's data type (`data_type::of`), its zero `0`, `0.0` for a float and
/// `[0.0, 0.0]` for a complex number; a string `null_terminated_bytes` of its width, its zero
/// `""`; an enumeration (a logical) its integer's; a struct (a descriptor) the struct of its
/// members; and an array of one value that value's
/// field, of more a nested struct of the fields `0`, `1`, ..., since a field of Zarr's `struct` has
/// no shape. None for a type a column does not have.
fn field(t: &StoredType) -> Option<(J, J)> {
    let zarr = || data_type::of(t).ok().map(data_type::Dtype::take_zarr);
    match t {
        StoredType::Int { .. } => Some((zarr()?, json!(0))),
        StoredType::Float { .. } => Some((zarr()?, json!(0.0))),
        StoredType::Logical { logical: Logical::Complex, .. } => Some((zarr()?, json!([0.0, 0.0]))),
        StoredType::Logical { logical: Logical::Enum { .. }, storage } => field(storage),
        StoredType::Logical { logical: Logical::String { .. }, storage } => match **storage {
            StoredType::Bytes { size } => Some((json!({"name": "null_terminated_bytes", "configuration": {"length_bytes": size}}), json!(""))),
            _ => None,
        },
        StoredType::Struct { members, .. } => {
            let (mut fields, mut fills) = (Vec::new(), Map::new());
            for m in members {
                let (ty, fill) = field(&m.of)?;
                fields.push(json!({"name": m.name, "data_type": ty}));
                fills.insert(m.name.clone(), fill);
            }
            Some((json!({"name": "struct", "configuration": {"fields": fields}}), J::Object(fills)))
        }
        StoredType::Array { shape, of } if shape.len() == 1 => {
            let (one, fill) = field(of)?;
            if shape[0] == 1 {
                return Some((one, fill));
            }
            let fields: Vec<J> = (0..shape[0]).map(|k| json!({"name": k.to_string(), "data_type": one})).collect();
            let fills: Map<String, J> = (0..shape[0]).map(|k| (k.to_string(), fill.clone())).collect();
            Some((json!({"name": "struct", "configuration": {"fields": fields}}), J::Object(fills)))
        }
        _ => None,
    }
}

/// A binary table's rows as a struct, or why they stay bytes (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#41-rows-as-a-struct>), from the
/// row's stored type, or why it has none: `fields` where its leaf fields number more than
/// `max_fields`, then `row_size` where a row is more than `max_row` bytes.
fn presented_row(row: Result<RowType, &'static str>, max_fields: u64, max_row: u64) -> Result<RowStruct, &'static str> {
    let RowType { of, fields } = row?;
    let StoredType::Struct { size, members } = &of else { return Err("form") };
    if leaves(&of) > max_fields {
        return Err("fields");
    }
    if *size > max_row {
        return Err("row_size");
    }
    let (data_type, fill_value) = field(&of).ok_or("form")?;
    // a value of more than one byte, a descriptor's among them, has a byte order; an `A`
    // column's value is its characters
    let ordered = members.iter().any(|m| m.of.order().is_some());
    Ok(RowStruct { data_type, fill_value, ordered, fields })
}

/// A binary table's rows as a struct, or why they stay bytes (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#41-rows-as-a-struct>), from its
/// header's `TFORMn` and `TTYPEn`; an ASCII table's stay bytes (`ascii`). None for an HDU that is
/// no table, or a tile-compressed image's table. `r` are the rules bound to the limits the parse kept.
fn row_of(r: &rules::Bound, h: &Hdu, cards: &[Card]) -> Option<Result<RowStruct, &'static str>> {
    if h.kind != Kind::Table {
        return None;
    }
    if h.hdu_type != "bintable" {
        return Some(Err("ascii"));
    }
    let t = h.table.as_ref()?;
    Some(presented_row(row_type(cards, &t.tform, t.row_bytes), r.limit("max_row_fields") as u64, r.limit("max_row_bytes") as u64))
}

/// The elements of the tile-compressed images' heaps (`hdus/<i>/heap/<j>`), by their HDU's node
/// and `j`, which the projection's chunks are: the parser makes one per chunk of [`tile_cut`] that
/// holds a tile.
fn heap_chunks(ir: &Ir) -> HashMap<(u32, u64), u32> {
    (0..ir.len()).filter(|&i| ir.names.get(ir.name[i]) == "heap/").map(|i| ((ir.parent[i], ir.nidx[i]), i as u32)).collect()
}

/// The cards of HDU `h`, from its header element.
fn cards_of(ir: &Ir, h: &Hdu) -> crate::error::Res<Vec<Card>> {
    let raw = ir.value_bytes(h.elements.header).ok_or_else(|| Error::internal("the header is not held"))?;
    Ok(parse_cards(raw, h.cards))
}

/// An HDU node's source metadata (§5.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#52-an-hdus-node>): its index, its cards (null past the budget), an
/// image's scaling members, a table's columns.
fn own_json(h: &Hdu, cards: &[Card], row: Option<&Result<RowStruct, &'static str>>) -> J {
    let mut own = Map::new();
    own.insert("index".into(), json!(h.index));
    let cj = cards_json(cards);
    own.insert("cards".into(), if json_size(&cj) <= CARDS_BUDGET { cj } else { J::Null });
    match h.kind {
        Kind::Image => {
            own.insert("bscale".into(), number(cards, "BSCALE"));
            own.insert("bzero".into(), number(cards, "BZERO"));
            own.insert("blank".into(), number(cards, "BLANK"));
            own.insert("bunit".into(), string(cards, "BUNIT"));
        }
        Kind::Table => {
            let forms: &[String] = h.table.as_ref().map_or(&[], |t| &t.tform);
            let fields = match row {
                Some(Ok(r)) => r.fields.as_slice(),
                _ => &[],
            };
            let columns: Vec<J> = forms
                .iter()
                .enumerate()
                .map(|(k, form)| {
                    let n = k + 1;
                    json!({
                        "name": string(cards, &format!("TTYPE{n}")), "form": form,
                        "unit": string(cards, &format!("TUNIT{n}")), "dim": string(cards, &format!("TDIM{n}")),
                        "scale": number(cards, &format!("TSCAL{n}")), "zero": number(cards, &format!("TZERO{n}")),
                        "null": string_or_number(cards, &format!("TNULL{n}")), "disp": string(cards, &format!("TDISP{n}")),
                        "bcol": number(cards, &format!("TBCOL{n}")),
                        "field": fields.get(k).cloned().flatten(),
                    })
                })
                .collect();
            own.insert("columns".into(), J::Array(columns));
            own.insert("not_struct".into(), match row {
                Some(Err(reason)) => json!(reason),
                _ => J::Null,
            });
        }
        Kind::Empty => {}
    }
    J::Object(own)
}

/// The arrays of HDU `h`, cut as conventions §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#7-source-values-as-arrays> cuts
/// contiguous values; in a compressed file, each one chunk, the file's `length` bytes (§2.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#21-a-compressed-file>).
fn arrays(ir: &Ir, h: &Hdu, row: Option<RowStruct>, threshold: usize, stream: Option<&Stream>) -> crate::error::Res<Vec<Node>> {
    let mut out = cut_arrays(ir, h, row, threshold)?;
    if let Some(length) = stream.map(|s| s.length) {
        for a in &mut out {
            let (start, bytes) = a.element.map_or((0, 0), |e| (ir.start[e as usize], ir.len[e as usize]));
            a.within = Some((start, bytes));
            a.grid = a.shape.iter().map(|&s| s.max(1)).collect();
            a.chunks = if bytes > 0 {
                vec![(vec![0; a.shape.len()], Chunk::Ranges(vec![Part::Src(0, length)]))]
            } else {
                Vec::new()
            };
        }
    }
    Ok(out)
}

fn cut_arrays(ir: &Ir, h: &Hdu, row: Option<RowStruct>, threshold: usize) -> crate::error::Res<Vec<Node>> {
    let index = h.index;
    let mut out = Vec::new();
    match h.kind {
        Kind::Image => {
            let shape: Vec<u64> = h.naxis.iter().rev().copied().collect();
            let dims: Vec<String> = (1..=shape.len()).rev().map(|n| format!("axis{n}")).collect();
            let item = h.bitpix.unsigned_abs() / 8;
            let element = h.elements.data;
            let offset = element.map_or(0, |e| ir.start[e as usize]);
            let (grid, chunks) = grid_chunks(offset, &shape, item, CHUNK_BYTES, threshold).ok_or_else(|| Error::internal("the data cannot be cut into chunks"))?;
            out.push(Node { path: index.to_string(), data_type: data_type(h.bitpix), shape, dims, element, grid, chunks, within: None, row: None });
        }
        Kind::Table => {
            let (rows, row_bytes, heap) = h.table.as_ref().map_or((0, 0, 0), |t| (t.rows, t.row_bytes, t.heap));
            let element = h.elements.rows;
            let offset = element.map_or(0, |e| ir.start[e as usize]);
            let path = format!("{index}/rows");
            // a struct's element is a row; bytes' a byte of a row
            let (shape, item, dims, data_type): (Vec<u64>, u64, Vec<String>, &str) = match row {
                Some(_) => (vec![rows], row_bytes, vec!["row".into()], "struct"),
                None => (vec![rows, row_bytes], 1, vec!["row".into(), "byte".into()], "uint8"),
            };
            let (grid, chunks) = grid_chunks(offset, &shape, item, CHUNK_BYTES, threshold).ok_or_else(|| Error::internal("the rows cannot be cut into chunks"))?;
            out.push(Node { path, data_type: data_type.into(), shape, dims, element, grid, chunks, within: None, row });
            if heap > 0 {
                let e = h.elements.heap.ok_or_else(|| Error::internal("a heap without an element"))?;
                let (size, chunks) = blob_chunks(ir.start[e as usize], heap);
                out.push(Node { path: format!("{index}/heap"), data_type: "uint8".into(), shape: vec![heap], dims: vec!["byte".into()], element: Some(e), grid: vec![size], chunks, within: None, row: None });
            }
        }
        Kind::Empty => {}
    }
    Ok(out)
}

/// The source's ranges of the edge chunks the projection copies.
pub fn reads(plan: &Plan) -> Vec<(u64, u64)> {
    plan.hdus.iter().flat_map(|h| &h.arrays).flat_map(|a| contiguous::copy_reads(&a.chunks)).collect()
}

/// The output of the file `description` describes, as `plan` cuts it.
pub fn project(ir: &Ir, description: &Description, plan: Plan, url: &str, copied: &Copied) -> crate::error::Res<Out> {
    let hdus = &description.hdus;
    let stream = description.stream.as_ref();
    let mut out = Out::new(url);
    // the root: the table of HDUs and the primary header's cards (§5.1
    // <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#51-the-root>)
    let mut table = Vec::with_capacity(hdus.len());
    let mut kinds: Map<String, J> = Map::new();
    let (mut cards_total, mut tables) = (0u64, 0u64);
    let mut docs: Vec<(String, J)> = Vec::new();
    let mut all_arrays = Vec::new();
    let mut tiled: Vec<(&Hdu, J)> = Vec::new();
    let mut primary_cards = J::Null;
    for (h, HduPlan { row, arrays: node_arrays }) in hdus.iter().zip(plan.hdus) {
        let cards = cards_of(ir, h)?;
        cards_total += cards.len() as u64;
        let kind = h.kind.name();
        let n = kinds.get(kind).and_then(|v| v.as_u64()).unwrap_or(0);
        kinds.insert(kind.to_string(), json!(n + 1));
        if kind == "table" {
            tables += 1;
        }
        if h.index == 0 {
            let cj = cards_json(&cards);
            primary_cards = if json_size(&cj) <= CARDS_BUDGET { cj } else { J::Null };
        }
        table.push(json!({
            "index": h.index, "type": h.hdu_type, "kind": kind, "name": h.name, "version": h.version,
            "bitpix": h.bitpix, "naxis": h.naxis, "pcount": h.pcount, "gcount": h.gcount,
            "offset": h.offset, "header_bytes": h.header_bytes, "data_offset": h.data_offset, "data_bytes": h.data_bytes,
            "compression": h.compression.as_ref().map(compression_json),
        }));
        let own = own_json(h, &cards, row.as_ref());
        let index = h.index;
        if h.compression.is_some() {
            tiled.push((h, own));
            continue;
        }
        if kind == "image" {
            // the array is the node itself: its document gets the declaration
        } else {
            docs.push((format!("{index}/zarr.json"), declared_group(Map::new(), PROFILE, None, Some(own.clone()))));
        }
        all_arrays.push((kind == "image", own, node_arrays));
    }
    let root_own = json!({"hdus": table, "cards": primary_cards, "stream": stream.map(|s| json!({"method": s.method, "size": s.size}))});
    out.json("zarr.json", &declared_group(Map::new(), PROFILE, Some(url), Some(root_own)));
    for (key, doc) in docs {
        out.json(&key, &doc);
    }
    let mut summary_arrays = Vec::new();
    let mut count = 0usize;
    // one zero data source for every array's padding
    let mut zeros = contiguous::Zeros::of(all_arrays.iter().flat_map(|(_, _, arrays)| arrays.iter().flat_map(|a| &a.chunks)));
    let mut refs = Refs::new(ir, out);
    for (is_image, own, node_arrays) in all_arrays {
        for node in node_arrays {
            let mut doc = node_doc(&node, stream);
            let Node { path, data_type, shape, grid, chunks, .. } = node;
            if is_image {
                declare_array(&mut doc, PROFILE, own.clone());
            }
            refs.out.json(&format!("{path}/zarr.json"), &doc);
            summary_arrays.push(json!({"path": path, "shape": shape, "dataType": data_type, "chunkShape": grid}));
            count += chunks.len();
            contiguous::emit(&mut refs, chunks, copied, &[&format!("{path}/c/")], |c| c, &mut zeros)?;
        }
    }
    // the tile-compressed images (§3.3
    // <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#33-tile-compressed-images>):
    // the array's chunks are a literal prefix of the tiles' records, then the heap element's
    // ranges; the `refkv.fits_tiles` codec decodes them
    let heaps = if tiled.is_empty() { HashMap::new() } else { heap_chunks(ir) };
    for (h, own) in tiled {
        let Tiled { path, mut doc, chunks } = tiled_array(ir, h, &heaps)?;
        declare_array(&mut doc, PROFILE, own);
        refs.out.json(&format!("{path}/zarr.json"), &doc);
        summary_arrays.push(json!({"path": path, "shape": doc["shape"], "dataType": doc["data_type"],
                                   "chunkShape": doc["chunk_grid"]["configuration"]["chunk_shape"], "compression": h.compression.as_ref().map(|c| &c.codec)}));
        for (coords, e, prefix) in chunks {
            let (start, length, form) = (ir.start[e as usize], ir.len[e as usize], ir.form_id(e).ok_or_else(|| Error::internal("a heap chunk has no form"))?);
            let mut parts = refs.parts(start, length, form)?;
            parts.insert(0, Part::Lit(prefix));
            count += 1;
            refs.chunk(key(&format!("{path}/c/"), coords), parts)?;
        }
    }
    let mut out = refs.out;
    out.summary = json!({"hdus": hdus.len(), "kinds": kinds, "arrays": summary_arrays, "chunks": count, "cards": cards_total, "tables": tables, "stream": stream.map(|s| s.method)});
    Ok(out)
}

/// An array's `zarr.json`, but for its declaration (§3.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#31-the-array>, §4
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#4-tables>): its values
/// big-endian, a table's rows as their struct where they are one, and in a compressed file the
/// codecs that decode the file and skip to the array.
fn node_doc(node: &Node, stream: Option<&Stream>) -> J {
    let item = node.row.as_ref().map_or(item_size(&node.data_type), |r| if r.ordered { 2 } else { 1 });
    let mut codecs = vec![bytes_codec(item, "big")];
    if let Some((length, keep)) = node.within {
        codecs.push(json!({"name": "refkv.skip", "configuration": {"length": length, "keep": keep}}));
        codecs.push(match stream.map(|s| s.method) {
            Some("gzip") => json!({"name": "gzip", "configuration": {"level": 1}}),
            _ => json!({"name": "numcodecs.bz2", "configuration": {"level": 1}}),
        });
    }
    let dim_refs: Vec<&str> = node.dims.iter().map(|s| s.as_str()).collect();
    let mut doc = array_json(&node.shape, &node.data_type, json!(node.grid), J::Array(codecs), &dim_refs);
    if let Some(r) = &node.row {
        doc["data_type"] = r.data_type.clone();
        doc["fill_value"] = r.fill_value.clone();
    }
    doc
}

/// A tile-compressed image (§3.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#33-tile-compressed-images>): its
/// path, its `zarr.json` but for its declaration, and its chunks, each its coordinates, the heap
/// element that holds its tiles, and the literal prefix of their records the `refkv.fits_tiles`
/// codec reads before them. A chunk that holds no tile has no element, and is the fill value.
struct Tiled {
    path: String,
    doc: J,
    chunks: Vec<(Vec<u64>, u32, Vec<u8>)>,
}

fn tiled_array(ir: &Ir, h: &Hdu, heaps: &HashMap<(u32, u64), u32>) -> crate::error::Res<Tiled> {
    let c = h.compression.as_ref().ok_or_else(|| Error::internal("an HDU of no tile-compressed image"))?;
    let path = h.index.to_string();
    let (shape, tile) = (&c.shape, &c.tile);
    let dims: Vec<String> = (1..=shape.len()).rev().map(|n| format!("axis{n}")).collect();
    let dim_refs: Vec<&str> = dims.iter().map(|s| s.as_str()).collect();
    let data_type = data_type(c.zbitpix);
    let item = c.zbitpix.unsigned_abs() / 8;
    let (chunk_shape, _, cut) = tile_cut(shape, tile, item);
    let node = ir.parent[h.elements.header as usize];
    let config = json!({
        "compression": c.codec, "parameters": c.parameters, "zbitpix": c.zbitpix,
        "shape": c.shape, "tile_shape": c.tile, "quantize": c.quantize,
        "dither_seed": c.dither_seed.unwrap_or(0),
    });
    let codecs = json!([{"name": "refkv.fits_tiles", "configuration": config}]);
    let doc = array_json(shape, &data_type, json!(chunk_shape), codecs, &dim_refs);
    let table = h.elements.table.and_then(|t| ir.value_bytes(t)).unwrap_or(&[]);
    let records = tile_records(c, table)?;
    let mut chunks = Vec::new();
    for (j, ch) in cut.into_iter().enumerate() {
        let Some(&e) = heaps.get(&(node, j as u64)) else { continue };
        let (first, n) = (ch.first as usize, ch.count as usize);
        let tiles = records.get(first..first + n).ok_or_else(|| Error::internal("a chunk past the tile table"))?;
        chunks.push((ch.coords, e, prefix(first as u64, tiles)));
    }
    Ok(Tiled { path, doc, chunks })
}

/// The cards of HDU `index` of a FITS file as the convention writes them in its source metadata
/// (§5.3 <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#53-cards>): each
/// `[keyword, value, comment]`, whatever their JSON's size (the source metadata leaves them out
/// past its budget).
pub fn hdu_cards(ir: &Ir, description: &Description, index: u64) -> crate::error::Res<J> {
    Ok(cards_json(&cards_of(ir, hdu(description, index)?)?))
}

/// HDU `index` of the description, which lists the HDUs in the file's order, each at its index.
fn hdu(description: &Description, index: u64) -> crate::error::Res<&Hdu> {
    let h = usize::try_from(index).ok().and_then(|i| description.hdus.get(i)).ok_or_else(|| Error::rejected(format!("no HDU {index}")))?;
    if h.index != index {
        return Err(Error::internal(format!("the description's HDU {index} is not at its index")));
    }
    Ok(h)
}

/// The elements of a FITS file's tile-compressed images' heaps, by their HDU's node and chunk
/// (`hdu_arrays`): built once for a file, for every HDU of it.
pub struct Heaps(HashMap<(u32, u64), u32>);

impl Heaps {
    pub fn of(ir: &Ir) -> Heaps {
        Heaps(heap_chunks(ir))
    }
}

/// A part of a chunk of an HDU's array (`hdu_arrays`): bytes of the file, literal bytes, zeros
/// that pad an edge chunk, or bytes of the file to be copied (an edge chunk whose padded reference
/// would not fit in a payload).
#[derive(Debug, PartialEq)]
pub enum Piece {
    Src(u64, u64),
    Lit(Vec<u8>),
    Zeros(u64),
    Copy(u64, u64),
}

/// An array of an HDU as the convention writes it (`hdu_arrays`): its path under the HDU's node
/// (`""` for the node itself, an image; `rows` and `heap` for a table), its `zarr.json` but for
/// its declaration, and its chunks by their coordinates.
pub struct HduArray {
    pub path: String,
    pub doc: J,
    pub chunks: Vec<(Vec<u64>, Vec<Piece>)>,
}

/// The arrays of HDU `index` of a FITS file, from its IR and the parser's description, as the
/// projection writes them but for their declarations (the routine of
/// design/proposals/profile-plugins.md "The routines" for FITS): an image's, a table's rows and
/// heap, a tile-compressed image's. None for an HDU of no data. `heaps` is the file's (`Heaps::of`).
pub fn hdu_arrays(ir: &Ir, description: &Description, index: u64, heaps: &Heaps, chunking: &Chunking) -> crate::error::Res<Vec<HduArray>> {
    let h = hdu(description, index)?;
    let under = |path: &str| path.strip_prefix(&index.to_string()).unwrap_or(path).trim_start_matches('/').to_string();
    if h.compression.is_some() {
        let Tiled { path, doc, chunks } = tiled_array(ir, h, &heaps.0)?;
        let mut refs = Refs::new(ir, Out::new(""));
        let mut out = Vec::with_capacity(chunks.len());
        for (coords, e, prefix) in chunks {
            let (start, length, form) = (ir.start[e as usize], ir.len[e as usize], ir.form_id(e).ok_or_else(|| Error::internal("a heap chunk has no form"))?);
            let mut pieces = vec![Piece::Lit(prefix)];
            for part in refs.parts(start, length, form)? {
                pieces.push(match part {
                    Part::Src(o, n) => Piece::Src(o, n),
                    Part::Lit(b) => Piece::Lit(b),
                    _ => return Err(Error::internal("a heap chunk's recipe names no range of the file")),
                });
            }
            out.push((coords, pieces));
        }
        return Ok(vec![HduArray { path: under(&path), doc, chunks: out }]);
    }
    let cards = cards_of(ir, h)?;
    let mut out = Vec::new();
    let stream = description.stream.as_ref();
    for node in hdu_plan(ir, h, &cards, stream, chunking.copy_threshold)?.arrays {
        let doc = node_doc(&node, stream);
        let chunks = node.chunks.into_iter().map(|(coords, chunk)| {
            let pieces = match chunk {
                Chunk::Ranges(parts) => {
                    let pad = contiguous::zero_tail(&parts);
                    let mut pieces: Vec<Piece> = parts.into_iter().take(if pad.is_some() { 1 } else { usize::MAX }).map(|p| match p {
                        Part::Src(o, n) => Ok(Piece::Src(o, n)),
                        Part::Lit(b) => Ok(Piece::Lit(b)),
                        _ => Err(Error::internal("a chunk of no range of the file")),
                    }).collect::<Result<_, _>>()?;
                    pieces.extend(pad.map(Piece::Zeros));
                    pieces
                }
                Chunk::Copy(o, n, pad) => {
                    let mut pieces = vec![Piece::Copy(o, n)];
                    if pad > 0 {
                        pieces.push(Piece::Zeros(pad));
                    }
                    pieces
                }
                Chunk::Bytes(b) => vec![Piece::Lit(b)],
            };
            Ok((coords, pieces))
        }).collect::<crate::error::Res<Vec<_>>>()?;
        out.push(HduArray { path: under(&node.path), doc, chunks });
    }
    Ok(out)
}

/// The root table's `compression` member of a tile-compressed image (§5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#51-the-root>): null for
/// any other HDU.
fn compression_json(c: &Compression) -> J {
    json!({"type": c.codec, "parameters": c.parameters, "zbitpix": c.zbitpix, "tile": c.tile,
           "quantize": c.quantize, "dither_seed": c.dither_seed, "zblank": c.zblank, "tiles": c.tiles})
}

/// Every tile's record for the chunks' prefixes (§3.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#33-tile-compressed-images>),
/// from the main table's rows: its
/// stream's length and column, its quantization.
fn tile_records(c: &Compression, table: &[u8]) -> crate::error::Res<Vec<TileRecord>> {
    let cols = &c.columns;
    let row_bytes = c.row_bytes as usize;
    let rows = c.rows as usize;
    if table.len() < rows * row_bytes {
        return Err(Error::internal("the tile table is not held"));
    }
    let descriptor = |col: Option<Descriptor>, r: usize| -> (u64, u64) {
        let Some(Descriptor { offset: at, q }) = col else { return (0, 0) };
        let o = r * row_bytes + at as usize;
        if q {
            (i64::be_at(table, o) as u64, i64::be_at(table, o + 8) as u64)
        } else {
            (i32::be_at(table, o) as u64, i32::be_at(table, o + 4) as u64)
        }
    };
    let f64_at = |col: Option<u64>, r: usize| -> Option<f64> {
        let at = col? as usize;
        let o = r * row_bytes + at;
        Some(f64::be_at(table, o))
    };
    let scaled = cols.zscale.is_some() && cols.zzero.is_some();
    let zblank_keyword = c.zblank;
    let mut out = Vec::with_capacity(rows);
    for r in 0..rows {
        let (n, _) = descriptor(cols.compressed, r);
        let (gn, _) = descriptor(cols.gzip, r);
        let (length, kind) = if n != 0 { (n, 0) } else { (gn, 1) };
        let zblank_column = cols.zblank.map(|at| {
            let o = r * row_bytes + at as usize;
            i32::be_at(table, o)
        });
        let (zblank, has_blank) = match (zblank_column, zblank_keyword) {
            (Some(b), _) => (b, true),
            (None, Some(b)) => (b as i32, true),
            _ => (0, false),
        };
        out.push(TileRecord {
            length: length as u32,
            kind,
            zblank,
            flags: (scaled as u32) | ((has_blank as u32) << 1),
            zscale: if scaled { f64_at(cols.zscale, r).unwrap_or(0.0) } else { 0.0 },
            zzero: if scaled { f64_at(cols.zzero, r).unwrap_or(0.0) } else { 0.0 },
        });
    }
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
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &Copied, chunking: &Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, description, plan, url, copied)
    }
    fn reads(&self, ir: &Ir, description: &Description, chunking: &Chunking) -> crate::error::Res<Vec<(u64, u64)>> {
        Ok(reads(&crate::layouts::Convention::plan(self, ir, description, chunking)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 80-byte cards from `KEYWORD= value` texts.
    fn records(cards: &[&str]) -> Vec<u8> {
        cards.iter().flat_map(|c| format!("{c:<80}").into_bytes()).collect()
    }

    fn presented(cards: &[Card], forms: &[&str], row_bytes: u64) -> Result<RowStruct, &'static str> {
        let forms: Vec<String> = forms.iter().map(|s| s.to_string()).collect();
        presented_row(row_type(cards, &forms, row_bytes), 4096, 1 << 20)
    }

    #[test]
    fn a_table_s_columns_are_a_struct_s_fields() {
        let raw = records(&["TTYPE1  = 'flag    '", "TTYPE2  = 'bands   '", "TTYPE4  = 'name    '", "TTYPE5  = 'var     '"]);
        let cards = parse_cards(&raw, 4);
        let row = presented(&cards, &["L", "2E", "0J", "3A", "PI(3)", "9X"], 1 + 8 + 3 + 8 + 2).unwrap();
        let two = json!({"name": "struct", "configuration": {"fields": [
            {"name": "0", "data_type": "float32"}, {"name": "1", "data_type": "float32"}]}});
        let text = json!({"name": "null_terminated_bytes", "configuration": {"length_bytes": 3}});
        let descriptor = json!({"name": "struct", "configuration": {"fields": [
            {"name": "n", "data_type": "int32"}, {"name": "o", "data_type": "int32"}]}});
        let bits = json!({"name": "struct", "configuration": {"fields": [
            {"name": "0", "data_type": "uint8"}, {"name": "1", "data_type": "uint8"}]}});
        assert_eq!(row.data_type, json!({"name": "struct", "configuration": {"fields": [
            {"name": "flag", "data_type": "uint8"}, {"name": "bands", "data_type": two},
            {"name": "name", "data_type": text}, {"name": "var", "data_type": descriptor},
            {"name": "col6", "data_type": bits}]}}));
        assert_eq!(row.fill_value, json!({"flag": 0, "bands": {"0": 0.0, "1": 0.0}, "name": "", "var": {"n": 0, "o": 0}, "col6": {"0": 0, "1": 0}}));
        assert!(row.ordered);
        assert_eq!(json!(row.fields), json!(["flag", "bands", null, "name", "var", "col6"]));
        // one-byte fields alone have no byte order; a column of up to 8 bits is one byte
        let bytes = presented(&[], &["2B", "3A", "8X", "L"], 7).unwrap();
        assert!(!bytes.ordered);
        assert_eq!(bytes.data_type["configuration"]["fields"][2], json!({"name": "col3", "data_type": "uint8"}));
        // the other numbers
        let numbers = presented(&[], &["I", "K", "D", "C", "M", "QJ"], 2 + 8 + 8 + 8 + 16 + 16).unwrap();
        let types: Vec<J> = numbers.data_type["configuration"]["fields"].as_array().unwrap().iter().map(|f| f["data_type"].clone()).collect();
        let q = json!({"name": "struct", "configuration": {"fields": [{"name": "n", "data_type": "int64"}, {"name": "o", "data_type": "int64"}]}});
        assert_eq!(types, vec![json!("int16"), json!("int64"), json!("float64"), json!("complex64"), json!("complex128"), q]);
        assert_eq!(numbers.fill_value["col4"], json!([0.0, 0.0]));
    }

    /// The row type's reason is the rows' (its cases are `row_type`'s tests).
    #[test]
    fn a_table_with_two_columns_of_one_name_stays_bytes() {
        let raw = records(&["TTYPE1  = 'a       '", "TTYPE2  = 'a       '"]);
        assert_eq!(presented(&parse_cards(&raw, 2), &["J", "J"], 8), Err("names"));
    }

    #[test]
    fn a_table_of_too_many_fields_stays_bytes() {
        assert_eq!(presented(&[], &["4097E"], 4 * 4097), Err("fields"));
        // a descriptor is two fields
        assert_eq!(presented(&[], &["4095B", "PJ"], 4095 + 8), Err("fields"));
    }

    #[test]
    fn a_table_of_too_long_a_row_stays_bytes() {
        assert_eq!(presented(&[], &["2000000A"], 2000000), Err("row_size"));
    }

    /// An image's data type is its BITPIX's (§3.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#31-the-array>).
    #[test]
    fn an_image_s_data_type_is_its_bitpix_s() {
        let cases = [(8, "uint8"), (16, "int16"), (32, "int32"), (64, "int64"), (-32, "float32"), (-64, "float64")];
        for (bitpix, want) in cases {
            assert_eq!(data_type(bitpix), want, "{bitpix}");
        }
    }

    /// A table's `null` member is TNULLn as the card holds it: an ASCII table's string, a
    /// binary table's integer, exact whatever its magnitude (formats/fits/spec.md §5.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#52-an-hdus-node>).
    #[test]
    fn a_column_s_null_is_tnull_as_the_card_holds_it() {
        let raw = records(&[
            "TNULL1  = 'N/A     '",
            "TNULL2  =                  -99",
            "TNULL3  = -9223372036854775808",
            "TNULL4  = -170141183460469231731687303715884105728",
            "TNULL5  = -1234567890123456789012345678901234567890",
        ]);
        let table = crate::formats::fits::description::Table {
            tfields: 5, tform: ["I8", "J", "K", "K", "K"].map(String::from).to_vec(), row_bytes: 0, rows: 0, theap: 0, gap: 0, heap: 0,
        };
        let h = Hdu {
            index: 1, hdu_type: "table".into(), kind: Kind::Table, offset: 0, header_bytes: 0, cards: 5, data_offset: 0, data_bytes: 0,
            pad: 0, bitpix: 8, naxis: vec![0, 0], pcount: 0, gcount: 1, name: None, version: None, table: Some(table), compression: None,
            elements: Default::default(),
        };
        let own = own_json(&h, &parse_cards(&raw, 5), None);
        let columns = own["columns"].as_array().unwrap();
        assert_eq!(columns[0]["null"], json!("N/A"));
        assert_eq!(columns[1]["null"], json!(-99));
        assert_eq!(columns[2]["null"], json!(i64::MIN));
        // i128::MIN, whose magnitude no i128 holds
        assert_eq!(crate::infra::json::to_text(&columns[3]["null"]), "-170141183460469231731687303715884105728");
        // past i128, exactly
        assert_eq!(crate::infra::json::to_text(&columns[4]["null"]), "-1234567890123456789012345678901234567890");
    }

    /// A card's integer past i128 (40 digits; a value field holds 70) is exact, in the cards and in
    /// an image's `bscale`, `bzero` and `blank` (formats/fits/spec.md §5.3
    /// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#53-cards>).
    #[test]
    fn an_integer_card_past_i128_is_exact() {
        let digits = "1234567890123456789012345678901234567890";
        let cards = parse_cards(&records(&[&format!("BLANK   = {digits}"), &format!("HUGE    = -000{digits}")]), 2);
        assert_eq!(crate::infra::json::to_text(&cards_json(&cards)), format!(r#"[["BLANK",{digits},null],["HUGE",-{digits},null]]"#));
        assert_eq!(crate::infra::json::to_text(&number(&cards, "BLANK")), digits);
    }
}
