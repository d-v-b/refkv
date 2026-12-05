//! The HDF5 convention's decisions (formats/hdf5/spec.md §2
//! <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#2-the-hierarchy>), made from the
//! parser's description of the file (§8.7
//! <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#87-the-description>): which
//! objects are nodes and why the others are not, each array's Zarr data type, codecs, fill value,
//! dimension names and storage, each node's attributes within their budget, and its source
//! metadata. The projection (`super::hdf5`) writes the nodes, and H5J's takes its channels' attributes
//! from them.

use crate::error::Error;

use crate::formats::hdf5::description::{Dataset, DimensionList, File, Kind as ObjectKind, Layout, Link, Masked, Object, Storage, StorageKind, Text, Values};
use crate::formats::hdf5::masks::stored_chunks;
use crate::formats::hdf5::objects::{dataset_of, dimension_only, fill_json, is_scale};
use crate::formats::hdf5::types::{self, describe, present, Dt, Field, FieldKind, Kind, Present};
use crate::formats::hdf5::{unhex, BITSHUFFLE, BLOSC, CHECKSUM, DEFLATE, FLETCHER32, LZ4, LZF, SHUFFLE, ZSTD};
use crate::limits::Limits;
use crate::rules::{self, num, Bound};
use crate::stored_type::{Order, StoredType};
use super::data_type::{self, Dtype};
use serde_json::{json, Map, Value as J};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The names a node of the hierarchy may not take at the root (the mirror's node).
const RESERVED_ROOT: &[&str] = &["refkv_source"];
/// The attribute names the hierarchy writes itself (formats/hdf5/spec.md §2
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#2-the-hierarchy>).
const RESERVED_ATTRIBUTES: &[&str] = &["zarr_conventions", "refkv_zarrified", "_LINKS", "_DTYPE", "_REFERENCE_FIELDS"];
/// The filters the profile itself undoes, to read strings, references and records.
const READABLE: [u64; 3] = [DEFLATE, SHUFFLE, FLETCHER32];
/// Blosc's compressors by their codes, as its filter's seventh value gives them.
const BLOSC_NAMES: [&str; 6] = ["blosclz", "lz4", "lz4hc", "snappy", "zlib", "zstd"];
/// Bitshuffle's compression values (fifth): none, and `BSHUF_H5_COMPRESS_LZ4`.
const BITSHUFFLE_LZ4: u32 = 2;
/// netCDF-4's prefix of a variable named as a dimension it is not the coordinate of.
const NON_COORD_PREFIX: &str = "_nc4_non_coord_";

/// The product of `dims`, saturating.
fn product(dims: &[u64]) -> u128 {
    dims.iter().fold(1u128, |p, &d| p.saturating_mul(d as u128))
}

/// An object's path, its segments joined by `/`.
fn key_of(segs: &[Text]) -> String {
    segs.iter().map(|s| s.text().0).collect::<Vec<_>>().join("/")
}

/// An object's dimensions as the description gives them: a dataset's own, else its dataspace's;
/// none of another object.
fn dims_of(o: &Object) -> &[u64] {
    match &o.dataset {
        Some(Ok(d)) => &d.dims,
        _ => o.dims.as_deref().unwrap_or(&[]),
    }
}

/// Whether a link's name can be a node's (formats/hdf5/spec.md §2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#22-paths>).
pub fn node_name(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.starts_with("__") && !s.contains('/')
}

/// A dataset as the description gives it, its datatype decoded.
struct Ds<'a> {
    dt: Dt,
    dims: Vec<u64>,
    chunk: Vec<u64>,
    filters: Vec<u64>,
    client_data: Vec<Vec<u32>>,
    fill: Option<Vec<u8>>,
    layout: Layout,
    d: &'a Dataset,
}

impl<'a> Ds<'a> {
    fn of(o: &'a Object) -> crate::error::Res<Ds<'a>> {
        let again = || Error::internal("a dataset's datatype does not read again");
        let d = dataset_of(o).ok_or_else(again)?;
        let dt = types::parse(&unhex(&d.type_hex)).map_err(|_| again())?;
        Ok(Ds {
            dt,
            dims: d.dims.clone(),
            chunk: d.chunked.as_ref().map(|c| c.chunk.clone()).unwrap_or_default(),
            filters: d.filters.iter().map(|f| f.id).collect(),
            client_data: d.filters.iter().map(|f| f.values.clone()).collect(),
            fill: d.fill.as_deref().map(unhex),
            layout: d.layout,
            d,
        })
    }
}

/// What the hierarchy holds of an object.
enum Decision<'a> {
    Group,
    Dataset(Box<Ds<'a>>, Present),
    /// the object is not a node: why
    Not(&'static str),
}

/// Whether the object has no `DIMENSION_LIST`, or one that attaches no scale to any axis.
fn attaches_none(o: &Object) -> bool {
    match dataset_of(o).and_then(|d| d.dimension_list.as_ref()) {
        None => true,
        Some(DimensionList::List { counts, .. }) => counts.as_ref().is_some_and(|c| c.iter().all(|&v| v == 0)),
        Some(DimensionList::Unread { .. }) => false,
    }
}

/// The dimension name of a scale's link name: netCDF-4's name of the variable, without the
/// prefix it gives one that is not its dimension's coordinate.
fn dimension_name(link: &Text) -> J {
    let t = link.text().0;
    json!(t.strip_prefix(NON_COORD_PREFIX).unwrap_or(t))
}

/// What the hierarchy holds of the object `o`, whose name is `name` (None for the root); an error
/// where the dataset's description records one.
fn decide<'a>(o: &'a Object, name: Option<&Text>, rules: &Bound) -> crate::error::Res<Decision<'a>> {
    if let Some(name) = name {
        let (t, utf8) = name.text();
        if !utf8 || !node_name(t) {
            return Ok(Decision::Not("name"));
        }
    }
    match o.kind {
        ObjectKind::Group => return Ok(Decision::Group),
        ObjectKind::Dataset => {}
        ObjectKind::NamedDatatype => return Ok(Decision::Not("named_datatype")),
        ObjectKind::Object => return Ok(Decision::Not("object")),
    }
    if let Some(Err(m)) = &o.dataset {
        return Err(recorded(m));
    }
    let ds = Ds::of(o)?;
    if let Some(external) = &ds.d.external {
        let typed = matches!(present(&ds.dt), Ok(Present::Typed(t)) if presented(&t).is_some());
        let presentable = typed && ds.layout == Layout::Contiguous;
        if !presentable || external.is_none() {
            return Ok(Decision::Not("external_storage"));
        }
    }
    match ds.layout {
        Layout::Null => return Ok(Decision::Not("null_dataspace")),
        Layout::Virtual => return Ok(Decision::Not("layout")),
        _ => {}
    }
    if dimension_only(o) {
        return Ok(Decision::Not("dimension_only"));
    }
    let p = match present(&ds.dt) {
        Ok(p) if presentable(&p) => p,
        Ok(_) => return Ok(Decision::Not("datatype")),
        Err(why) => return Ok(Decision::Not(why)),
    };
    if ds.layout == Layout::Chunked {
        // strings, references and records are decoded by the parser, by each chunk's mask, so only
        // with the filters it undoes; the others are the readers'
        let decoded = matches!(p, Present::Strings | Present::References | Present::Records(_));
        if !presented_filters(&ds, decoded) {
            return Ok(Decision::Not("filter"));
        }
        if ds.d.chunked.as_ref().is_some_and(|c| c.raw_edges) {
            return Ok(Decision::Not("edge_chunks"));
        }
        if !decoded && !chunk_parts_of(&ds, &ds.d.storage, rules).is_some_and(|c| c.iter().all(|p| p.1.is_some())) {
            return Ok(Decision::Not("filter_mask"));
        }
    }
    let bytes = product(&ds.dims).saturating_mul(ds.dt.size as u128);
    match (ds.layout, &ds.d.storage.kind) {
        (Layout::Contiguous, StorageKind::Contiguous { address: Some(_), length, .. }) if *length as u128 != bytes => return Ok(Decision::Not("size")),
        (Layout::Compact, StorageKind::Compact { length, .. }) if *length as u128 != bytes => return Ok(Decision::Not("size")),
        _ => {}
    }
    if let Some(f) = &ds.fill {
        if fill_json(&ds.dt, &p, f).is_none() {
            return Ok(Decision::Not("fill_value"));
        }
    }
    Ok(Decision::Dataset(Box::new(ds), p))
}

/// The Zarr data type the hierarchy presents elements of `t` as, the convention's
/// (`super::data_type`); none for bytes of no structure, an opaque type's.
fn presented(t: &StoredType) -> Option<Dtype> {
    if matches!(t, StoredType::Bytes { .. }) {
        return None;
    }
    data_type::of(t).ok()
}

/// Whether the hierarchy presents a dataset read as `p`: elements of a type it presents, or
/// records whose fixed-size members are each of one it presents and not bytes.
fn presentable(p: &Present) -> bool {
    match p {
        Present::Typed(t) => presented(t).is_some(),
        Present::Records(fields) => fields.iter().all(|f| match &f.kind {
            FieldKind::Fixed { of, .. } => presented(of).is_some_and(|d| d.trailing.is_none()),
            _ => true,
        }),
        Present::Strings | Present::References => true,
    }
}

/// Whether the dataset's filters are ones a reader's codecs undo, in an order they can: Fletcher32
/// only last, as its checksum is then the chunk's last bytes; when `decoded`, only the filters the
/// profile undoes itself.
fn presented_filters(ds: &Ds, decoded: bool) -> bool {
    let k = ds.filters.len();
    ds.filters.iter().enumerate().all(|(i, &f)| f != FLETCHER32 || i + 1 == k)
        && ds.filters.iter().zip(&ds.client_data).all(|(&f, cd)| {
            if decoded {
                READABLE.contains(&f)
            } else {
                f == FLETCHER32 || filter_codec(f, cd, ds.dt.size).is_some()
            }
        })
}

/// How a chunk's reference reads it: the `stored` bytes before any checksum, in the literal framing
/// of the filter `wrap`, the one that skipped it, if any.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ChunkPart {
    stored: u64,
    wrap: Option<u64>,
}

/// The reference of each chunk (its size and filter mask) of a dataset of `filters` whose chunks
/// hold `bytes` bytes (formats/hdf5/spec.md §3.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#32-chunks>), None for a chunk that
/// has none: one `stored_chunks` gives nothing of (`crate::formats::hdf5::masks`), or one skipped by a
/// filter that has no literal form of its length; None for all when the chunks deflate skipped pass `budget`
/// bytes, which the parser then did not read.
fn chunk_parts(filters: &[u64], bytes: u128, chunks: impl Iterator<Item = (u64, u32)>, budget: u64) -> Option<Vec<Option<ChunkPart>>> {
    let chunks = stored_chunks(filters, bytes, chunks, budget)?;
    Some(chunks.into_iter().map(|c| {
        let c = c?;
        c.skipped.is_none_or(|f| super::hdf5::framed(f, c.stored)).then_some(ChunkPart { stored: c.stored, wrap: c.skipped })
    }).collect())
}

/// The deflate budget of the chunks a filter skipped (the bytes the parser reads of them), under
/// the caller's limits the `rules` are bound to.
fn storage_budget(rules: &Bound) -> u64 {
    rules.limit("max_storage_bytes") as u64
}

/// The error of a reason the description records, why a dataset or its elements did not read
/// (`Object::dataset`, `Object::unread`): a budget's where it is one's message, naming the limit
/// (`Error::over`), which the caller raises to read it; else a rejection.
fn recorded(m: &str) -> Error {
    let named = crate::limits::names().into_iter().find(|name| m.starts_with("budget: ") && m.ends_with(&format!(" (limit \"{name}\")")));
    match named {
        Some(name) => Error::Budget(m.to_string(), name),
        None => Error::rejected(m),
    }
}

/// Each masked chunk of a chunked dataset's description with its reference, by its grid index;
/// None when one of its chunks has no reference: a masked one, or, with Fletcher32, one no longer
/// than its checksum.
fn chunk_parts_of<'a>(ds: &Ds, storage: &'a Storage, rules: &Bound) -> Option<Vec<(&'a Masked, Option<ChunkPart>)>> {
    let (masked, shortest): (&[Masked], Option<u64>) = match &storage.kind {
        StorageKind::Chunked { masked, shortest, .. } => (masked, *shortest),
        _ => (&[], None),
    };
    let bytes = product(&ds.chunk).saturating_mul(ds.dt.size as u128);
    let parts = chunk_parts(&ds.filters, bytes, masked.iter().map(|m| (m.size, m.mask)), storage_budget(rules))?;
    let short = ds.filters.contains(&FLETCHER32) && shortest.is_some_and(|s| s <= CHECKSUM);
    (!short).then(|| masked.iter().zip(parts).collect())
}

/// The fill value 0 of a Zarr data type: `false`, `0.0`, `""`, or a struct's object of its
/// fields' zeros.
fn zero_of(t: &J) -> J {
    match t {
        J::String(s) if s == "bool" => json!(false),
        J::String(s) if s.starts_with("float") => json!(0.0),
        J::String(s) if s == "string" => json!(""),
        J::Object(o) if o.get("name") == Some(&json!("fixed_length_utf32")) => json!(""),
        J::Object(_) => {
            let mut m = Map::new();
            for f in t["configuration"]["fields"].as_array().into_iter().flatten() {
                m.insert(f["name"].as_str().unwrap_or("").to_string(), zero_of(&f["data_type"]));
            }
            J::Object(m)
        }
        _ => json!(0),
    }
}

/// The codec of a filter in a pipeline of elements of `size` bytes, from its client data values;
/// None for Fletcher32, whose checksum the chunk's reference leaves out, or a filter with values
/// no reader's codec has a form of.
fn filter_codec(f: u64, cd: &[u32], size: u64) -> Option<J> {
    match f {
        DEFLATE => Some(json!({"name": "numcodecs.zlib", "configuration": {"level": 1}})),
        SHUFFLE => Some(json!({"name": "numcodecs.shuffle", "configuration": {"elementsize": size}})),
        LZF => Some(json!({"name": "imagecodecs_lzf", "configuration": {"header": false}})),
        LZ4 => Some(json!({"name": "imagecodecs_lz4h5"})),
        ZSTD => Some(json!({"name": "zstd", "configuration": {"level": cd.first().copied().unwrap_or(0), "checksum": false}})),
        BLOSC => {
            // the values 0 to 3 are the filter's own; a pipeline without the others has its defaults
            let cname = BLOSC_NAMES.get(cd.get(6).copied().unwrap_or(0) as usize)?;
            let shuffle = ["noshuffle", "shuffle", "bitshuffle"].get(cd.get(5).copied().unwrap_or(1) as usize)?;
            Some(json!({"name": "blosc", "configuration": {
                "cname": cname, "clevel": cd.get(4).copied().unwrap_or(5), "shuffle": shuffle, "typesize": size, "blocksize": 0
            }}))
        }
        BITSHUFFLE => {
            let compression = match cd.get(4).copied().unwrap_or(0) {
                0 => "none",
                BITSHUFFLE_LZ4 => "lz4",
                _ => return None,
            };
            let block = match cd.get(3).copied().unwrap_or(0) as u64 {
                0 => crate::formats::hdf5::codec::default_block(size),
                b => b,
            };
            Some(json!({"name": "refkv.h5_bitshuffle", "configuration": {"elementsize": size, "block_size": block, "compression": compression}}))
        }
        _ => None,
    }
}

/// An array's Zarr data type, codecs, fill value, and trailing axis (a fixed-length string's
/// bytes) (formats/hdf5/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#3-datasets>).
fn array_type(ds: &Ds, p: &Present) -> Result<(J, J, J, Option<u64>), Error> {
    let fill = ds.fill.as_ref().and_then(|f| fill_json(&ds.dt, p, f));
    let filters = |size: u64| -> Vec<J> { ds.filters.iter().zip(&ds.client_data).filter_map(|(&f, cd)| filter_codec(f, cd, size)).collect() };
    Ok(match p {
        Present::Strings | Present::References => (json!("string"), json!([{"name": "vlen-utf8"}]), json!(""), None),
        // the data type and fill value are the records' (`records_of`)
        Present::Records(_) => (J::Null, json!([{"name": "bytes", "configuration": {"endian": "little"}}]), J::Null, None),
        Present::Typed(t) => {
            let d = presented(t).ok_or_else(|| Error::internal("a dataset of a type the hierarchy does not present"))?;
            match d.trailing {
                // a fixed-length string: its bytes, a trailing axis
                Some(n) => {
                    let mut codecs = vec![json!({"name": "bytes"})];
                    codecs.extend(filters(n));
                    (d.zarr, J::Array(codecs), fill.unwrap_or(json!(0)), Some(n))
                }
                // a struct's bytes codec has a byte order always: little-endian when every member
                // is one byte
                None => {
                    let mut codecs = vec![match d.little {
                        None if !d.zarr.is_object() => json!({"name": "bytes"}),
                        little => json!({"name": "bytes", "configuration": {"endian": if little == Some(false) { "big" } else { "little" }}}),
                    }];
                    codecs.extend(filters(ds.dt.size));
                    let fill = fill.unwrap_or_else(|| zero_of(&d.zarr));
                    (d.zarr, J::Array(codecs), fill, None)
                }
            }
        }
    })
}

/// A dataset of records as hdmf-zarr writes it (formats/hdf5/spec.md §3.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#33-compounds>): its `struct`
/// data type, whose strings and references are fixed-length UTF-32 of the longest one's code points
/// (at least 1), its fill value, its elements' bytes (little-endian), and an element's size; from
/// the elements' bytes `b` and, for each string or reference member, its texts.
fn records_of(fields: &[Field], b: &[u8], texts: &[Vec<String>], size: u64) -> (J, J, Vec<u8>, u64) {
    let size = size as usize;
    let count = if size == 0 { 0 } else { b.len() / size };
    // each string and reference member's texts, as code points
    let texts: Vec<Vec<Vec<char>>> = fields
        .iter()
        .enumerate()
        .map(|(j, f)| match f.kind {
            FieldKind::Fixed { .. } => Vec::new(),
            _ => texts.get(j).map_or(Vec::new(), |t| t.iter().map(|t| t.chars().collect()).collect()),
        })
        .collect();
    let widths: Vec<usize> = texts.iter().map(|t| t.iter().map(|c| c.len()).max().unwrap_or(0).max(1)).collect();
    let mut out_fields = Vec::with_capacity(fields.len());
    let mut fill = Map::new();
    let mut item = 0u64;
    for (j, f) in fields.iter().enumerate() {
        let t = match &f.kind {
            FieldKind::Fixed { of, size } => {
                item += size;
                let data_type = presented(of).map_or(J::Null, |d| d.zarr);
                fill.insert(f.name.clone(), zero_of(&data_type));
                data_type
            }
            _ => {
                item += 4 * widths[j] as u64;
                fill.insert(f.name.clone(), json!(""));
                json!({"name": "fixed_length_utf32", "configuration": {"length_bytes": 4 * widths[j]}})
            }
        };
        out_fields.push(json!({"name": f.name, "data_type": t}));
    }
    let mut bytes = Vec::with_capacity(count * item as usize);
    for k in 0..count {
        for (j, f) in fields.iter().enumerate() {
            match &f.kind {
                FieldKind::Fixed { of, size: w } => {
                    let at = k * size + f.offset as usize;
                    let v = &b[at..at + *w as usize];
                    if of.order() == Some(Order::Big) {
                        bytes.extend(v.iter().rev());
                    } else {
                        bytes.extend_from_slice(v);
                    }
                }
                _ => {
                    let t = texts[j].get(k).map_or(&[][..], |t| t.as_slice());
                    for c in t {
                        bytes.extend_from_slice(&(*c as u32).to_le_bytes());
                    }
                    bytes.resize(bytes.len() + 4 * (widths[j] - t.len()), 0);
                }
            }
        }
    }
    (json!({"name": "struct", "configuration": {"fields": out_fields}}), J::Object(fill), bytes, item)
}

/// The attributes of an object as the hierarchy presents them (formats/hdf5/spec.md §6
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>): those presented,
/// their datatypes, and those not presented, each with why; an error where an attribute the
/// hierarchy reads does not read.
fn attributes_of(o: &Object, rules: &Bound) -> crate::error::Res<(Map<String, J>, Map<String, J>, Map<String, J>)> {
    let mut values: Vec<(String, J)> = Vec::new();
    let (mut types_of, mut not) = (Map::new(), Map::new());
    for a in &o.attributes {
        let name = a.name.clone();
        if RESERVED_ATTRIBUTES.contains(&name.as_str()) {
            not.insert(name, json!("reserved"));
            continue;
        }
        if let Some(m) = &a.error {
            return Err(Error::rejected(m));
        }
        if a.shared == Some(true) {
            not.insert(name, json!("shared"));
            continue;
        }
        types_of.insert(name.clone(), a.datatype.clone().unwrap_or(J::Null));
        match &a.value {
            Some(v) => values.push((name, v.clone())),
            None => {
                not.insert(name, json!("datatype"));
            }
        }
    }
    // the budget: the largest attributes left out first, until the rest fit
    let budget = rules.limit("attribute_bytes") as usize;
    let mut sizes: Vec<(usize, usize)> = values.iter().enumerate().map(|(k, (n, v))| (crate::infra::json::json_size(v) + n.len() + 4, k)).collect();
    let mut total: usize = sizes.iter().map(|s| s.0).sum();
    sizes.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut dropped = HashSet::new();
    for (s, k) in sizes {
        if total <= budget {
            break;
        }
        total -= s;
        dropped.insert(k);
    }
    let mut out = Map::new();
    for (k, (n, v)) in values.into_iter().enumerate() {
        if dropped.contains(&k) {
            not.insert(n, json!("budget"));
        } else {
            out.insert(n, v);
        }
    }
    Ok((out, types_of, not))
}

/// The value of the `_FillValue` attribute, of one number, of a dataset of the numeric datatype
/// `of`, as xarray's Zarr backend reads the member of that name (formats/hdf5/spec.md §6
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>): for an integer
/// dataset the integer, exactly, whatever its magnitude (one the dataset's type does not have
/// too: xarray reads the number, where it refuses the attribute's list); a float's the Base64 of
/// its 8 little-endian bytes as a float64.
fn xarray_fill(o: &Object, of: &Dt) -> Option<J> {
    let a = o.attributes.iter().find(|a| a.name == "_FillValue")?;
    let dt = types::parse(&unhex(a.type_hex.as_deref()?)).ok()?;
    let data = unhex(a.data.as_deref()?);
    if data.len() as u64 != dt.size {
        return None;
    }
    match of.kind {
        Kind::Float { .. } => Some(json!(crate::infra::text::base64(&types::as_f64(&dt, &data)?.to_le_bytes()))),
        Kind::Int { .. } if types::plain(of) => {
            // the attribute's integer, read exactly (an integer attribute's), or a float's value
            // when it is an integer, exactly (its decimal digits, every one, however large)
            match dt.kind {
                Kind::Int { big, signed, .. } if types::plain(&dt) => Some(crate::infra::number::int_json(crate::infra::number::int_of(&data, big, signed))),
                Kind::Float { .. } => {
                    let x = types::as_f64(&dt, &data)?;
                    // + 0.0: -0.0 as 0
                    (x.is_finite() && x.fract() == 0.0).then(|| J::Number(format!("{:.0}", x + 0.0).parse().expect("an integer's digits")))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// The dimension names of the array of the dataset `o`, of link path `segs`, without a trailing
/// axis: the first scale `DIMENSION_LIST` attaches to each axis, by link name; a dimension scale
/// of rank 1 without one is its own (formats/hdf5/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#3-datasets>). None when no axis
/// has a name.
fn dimension_names(o: &Object, rank: usize, segs: &[Text], segs_of: &HashMap<u64, &[Text]>) -> Option<Vec<J>> {
    let mut names = vec![J::Null; rank];
    match dataset_of(o).and_then(|d| d.dimension_list.as_ref()) {
        Some(DimensionList::List { scales, .. }) => {
            let scales = scales.as_ref()?;
            for (name, scale) in names.iter_mut().zip(scales) {
                let first = scale.as_ref().and_then(|s| s.first());
                if let Some(segs) = first.and_then(|a| segs_of.get(a)) {
                    *name = segs.last().map_or(J::Null, dimension_name);
                }
            }
        }
        Some(DimensionList::Unread { .. }) | None if rank == 1 && is_scale(o) => names[0] = segs.last().map_or(J::Null, dimension_name),
        _ => {}
    }
    names.iter().any(|n| !n.is_null()).then_some(names)
}

/// What each dataset of rank 1 or more counts as among its group's dimensions, by address
/// ([`name_axes`]): `{"scale": [name, length]}` for a dimension scale, `{"unscaled": sizes}`
/// for a dataset no `DIMENSION_LIST` attaches a scale to.
fn axes_hints(objects: &[Object]) -> HashMap<u64, J> {
    let mut out = HashMap::new();
    for o in objects {
        let (Some(name), ObjectKind::Dataset) = (o.segments.last(), o.kind) else { continue };
        let dims = dims_of(o);
        if dims.is_empty() {
            continue;
        }
        let hint = if is_scale(o) {
            json!({"scale": [dimension_name(name), dims[0]]})
        } else if attaches_none(o) {
            json!({"unscaled": dims})
        } else {
            continue;
        };
        out.insert(o.address, hint);
    }
    out
}

/// The hierarchy's nodes, as the projection writes them, and the summary of what the hierarchy
/// holds: refkv's plan of an HDF5 file, as JSON, the form a layout reads it in
/// (`crate::project::hdf5::hierarchy`).
pub struct Nodes {
    pub nodes: Vec<J>,
    pub summary: J,
}

/// The nodes of the HDF5 file `description` describes (formats/hdf5/spec.md §2
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#2-the-hierarchy>); an error, the
/// input rejected, where a dataset the hierarchy reads, or a structure of a node, does not read; or
/// a budget error, where one past a budget of the caller's `limits` (those the parse kept,
/// `crate::ir::Ir::limits`) was not read.
pub fn nodes(description: &File, limits: &Limits) -> crate::error::Res<Nodes> {
    let objects = &description.objects;
    let path = |o: &Object| format!("/{}", key_of(&o.segments));
    let segs_of: HashMap<u64, &[Text]> = objects.iter().map(|o| (o.address, o.segments.as_slice())).collect();
    let path_of: HashMap<u64, String> = objects.iter().map(|o| (o.address, path(o))).collect();
    // the datasets the hierarchy reads the elements of, each read and within the budget of strings
    // (formats/hdf5/spec.md §8.3 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#83-checks>)
    let rules = rules::bound("hdf5", limits);
    let mut strings = 0u64;
    for o in objects {
        let at = |e: Error| e.context(|m| format!("{}: {m}", path(o)));
        let Decision::Dataset(ds, p) = decide(o, o.segments.last(), &rules).map_err(at)? else { continue };
        if let Some(m) = &o.unread {
            return Err(at(recorded(m)));
        }
        if matches!(p, Present::Strings | Present::References | Present::Records(_)) && ds.d.values.is_none() {
            return Err(at(Error::internal("the elements of a dataset the hierarchy reads were not read")));
        }
        if p == Present::Strings {
            strings += match &ds.d.values {
                Some(Values::Strings { count, .. }) => *count as u64,
                _ => 0,
            };
            rules.check("strings", rules::env([("strings", num(strings as f64))])).map_err(at)?;
        }
    }
    let mut nodes = Vec::new();
    let mut counts: BTreeMap<&'static str, u64> = BTreeMap::new();
    let mut not_counts: BTreeMap<String, u64> = BTreeMap::new();
    let (mut n_strings, mut n_refs, mut chunks_total) = (0u64, 0u64, 0u64);
    let mut link_counts = [0u64; 3];
    let mut hints = axes_hints(objects);
    let mut unpresented_axes: HashMap<String, Vec<J>> = HashMap::new();
    // the presented objects by their segments: a name that is not UTF-8 is never one with UTF-8
    // text of the same characters
    let mut presented_paths: HashSet<&[Text]> = HashSet::new();
    let mut unpresented_of: HashMap<String, Map<String, J>> = HashMap::new();
    for o in objects {
        let segs = o.segments.as_slice();
        let key = key_of(segs);
        let parent = key_of(&segs[..segs.len().saturating_sub(1)]);
        if segs.len() > 1 && !presented_paths.contains(&segs[..segs.len() - 1]) {
            continue;
        }
        let at = o.address;
        let mut d = decide(o, segs.last(), &rules)?;
        if segs.len() == 1 && RESERVED_ROOT.contains(&key.as_str()) {
            d = Decision::Not("reserved");
        }
        if let Decision::Not(why) = d {
            let name = segs.last().map_or(String::new(), |s| s.text().0.to_string());
            if let Some(hint) = hints.remove(&at) {
                unpresented_axes.entry(parent.clone()).or_default().push(json!([name, hint]));
            }
            unpresented_of.entry(parent).or_default().insert(name, json!(why));
            *not_counts.entry(why.to_string()).or_default() += 1;
            continue;
        }
        presented_paths.insert(segs);
        let (attributes, attr_types, attr_not) = attributes_of(o, &rules)?;
        let mut own = Map::new();
        own.insert("address".into(), json!(at));
        match d {
            Decision::Group => {
                *counts.entry("groups").or_default() += 1;
                let (mut links_json, mut external) = (Vec::new(), Vec::new());
                let group = o.group.as_ref();
                for l in group.map_or(&[][..], |g| g.links.as_slice()) {
                    let name = l.name().text().0;
                    match l {
                        Link::Soft { soft, .. } => {
                            link_counts[0] += 1;
                            links_json.push(json!({"name": name, "source": ".", "path": soft}));
                        }
                        Link::Hard { hard: a, .. } => {
                            let mut child = segs.to_vec();
                            child.push(l.name().clone());
                            if segs_of.get(a).is_none_or(|s| *s != child.as_slice()) {
                                link_counts[1] += 1;
                                let target = path_of.get(a).cloned().unwrap_or_else(|| format!("object at {a}"));
                                links_json.push(json!({"name": name, "source": ".", "path": target}));
                            }
                        }
                        Link::Other { kind, file, path, .. } => {
                            link_counts[2] += 1;
                            external.push(json!({"name": name, "type": kind, "file": file, "path": path}));
                        }
                    }
                }
                if !attr_types.is_empty() {
                    own.insert("attributes".into(), J::Object(attr_types));
                }
                if !attr_not.is_empty() {
                    own.insert("unpresented_attributes".into(), J::Object(attr_not));
                }
                if !external.is_empty() {
                    own.insert("external_links".into(), J::Array(external));
                }
                if segs.is_empty() {
                    own.insert("superblock".into(), json!(description.superblock));
                    if description.user_block > 0 {
                        own.insert("user_block".into(), json!(description.user_block));
                    }
                }
                let mut attrs = attributes;
                if !links_json.is_empty() {
                    attrs.insert("_LINKS".into(), J::Array(links_json));
                }
                let mut node = json!({"path": key, "segments": segs.len(), "attributes": attrs, "own": own});
                if let Some(order) = group.and_then(|g| g.link_order.as_ref()) {
                    node["link_order"] = J::Object(order.clone());
                }
                nodes.push(node);
            }
            Decision::Dataset(ds, p) => {
                *counts.entry("arrays").or_default() += 1;
                let mut attrs = attributes;
                let (mut data_type, codecs, mut fill, trailing) = array_type(&ds, &p).map_err(|e| e.context(|m| format!("{}: {m}", path(o))))?;
                let mut record_type: Option<(J, J)> = None;
                let d = ds.d;
                let storage = &d.storage;
                let values = d.values.as_ref();
                let invalid = || match values {
                    Some(Values::Invalid { invalid }) => Some(Error::rejected(invalid)),
                    _ => None,
                };
                let item = if trailing.is_some() { 1 } else { ds.dt.size };
                let mut store = match (&p, ds.layout, &storage.kind) {
                    (Present::Strings, _, _) => {
                        if let Some(m) = invalid() {
                            return Err(m);
                        }
                        let (spans, count) = match values {
                            Some(Values::Strings { spans, count }) => (json!(spans), *count as u64),
                            _ => (J::Null, 0),
                        };
                        n_strings += count;
                        json!({"kind": "strings", "spans": spans})
                    }
                    (Present::Records(fields), _, _) => {
                        if let Some(m) = invalid() {
                            return Err(m);
                        }
                        let (elements, texts) = match values {
                            Some(Values::Records { elements, texts }) => (elements.as_str(), texts.as_slice()),
                            _ => ("", &[][..]),
                        };
                        let b = unhex(elements);
                        let (data_type, fill, bytes, item) = records_of(fields, &b, texts, ds.dt.size);
                        let refs: Vec<&str> = fields.iter().filter(|f| f.kind == FieldKind::Reference).map(|f| f.name.as_str()).collect();
                        if !refs.is_empty() {
                            attrs.insert("_REFERENCE_FIELDS".into(), json!(refs));
                        }
                        record_type = Some((data_type, fill));
                        json!({"kind": "records", "hex": crate::formats::hdf5::hex(&bytes), "item": item})
                    }
                    (Present::References, _, _) => {
                        let paths = match values {
                            Some(Values::References { paths }) => paths.as_slice(),
                            _ => &[],
                        };
                        n_refs += paths.len() as u64;
                        attrs.insert("_DTYPE".into(), json!("object_reference"));
                        json!({"kind": "references", "paths": paths})
                    }
                    (_, Layout::Compact, StorageKind::Compact { offset, length }) => json!({"kind": "compact", "offset": offset, "length": length}),
                    (_, Layout::Compact, _) => json!({"kind": "compact", "offset": null, "length": null}),
                    (_, Layout::Contiguous, _) if d.external.is_some() => {
                        let ranges = json!(d.external);
                        own.insert("external_storage".into(), ranges.clone());
                        json!({"kind": "external", "address": at, "ranges": ranges, "item": item})
                    }
                    (_, Layout::Contiguous, kind) => match kind {
                        StorageKind::Contiguous { address: Some(_), length, offset, outside } if *length > 0 => {
                            if *outside == Some(true) {
                                return Err(Error::rejected(format!("{}: its data lies outside the file", path(o))));
                            }
                            json!({"kind": "contiguous", "at": at, "offset": offset, "length": length, "item": item, "element": storage.element})
                        }
                        _ => json!({"kind": "none"}),
                    },
                    (_, _, kind) => {
                        let count = match kind {
                            StorageKind::Chunked { count, .. } => *count as u64,
                            _ => 0,
                        };
                        chunks_total += count;
                        let mut chunk = ds.chunk.clone();
                        if let Some(t) = trailing {
                            chunk.push(t);
                        }
                        if count == 0 {
                            json!({"kind": "none", "chunk": chunk})
                        } else {
                            let parts = chunk_parts_of(&ds, storage, &rules).ok_or_else(|| Error::internal("a chunk's filter mask"))?;
                            let mut masked = Vec::new();
                            for (m, part) in parts {
                                let part = part.ok_or_else(|| Error::internal("a chunk's filter mask"))?;
                                masked.push(json!({"index": m.index, "stored": part.stored, "wrap": part.wrap, "adler": m.adler, "item": ds.dt.size}));
                            }
                            let trim = if ds.filters.contains(&FLETCHER32) { CHECKSUM } else { 0 };
                            let grid = d.chunked.as_ref().map(|c| json!(c.grid)).unwrap_or(J::Null);
                            json!({"kind": "chunked", "at": at, "grid": grid, "chunk": chunk, "trailing": trailing.is_some(), "trim": trim, "masked": masked, "element": storage.element})
                        }
                    }
                };
                if let Some(object) = storage.object {
                    store["object"] = json!(object);
                }
                if let Some((t, f)) = record_type {
                    data_type = t;
                    fill = f;
                }
                let mut dimension_names = dimension_names(o, ds.dims.len(), segs, &segs_of);
                if dimension_names.is_some() {
                    for v in attrs.values_mut() {
                        if let J::Array(values) = v {
                            if values.len() == 1 && !values[0].is_array() {
                                *v = values.remove(0);
                            }
                        }
                    }
                }
                if let Some(fill) = xarray_fill(o, &ds.dt) {
                    attrs.insert("_FillValue".into(), fill);
                }
                let mut shape = ds.dims.clone();
                if let Some(t) = trailing {
                    shape.push(t);
                    if ds.dims.is_empty() {
                        dimension_names = Some(Vec::new());
                    }
                    if let Some(names) = &mut dimension_names {
                        names.push(json!(format!("string{t}")));
                    }
                }
                own.insert("datatype".into(), describe(&ds.dt));
                if let Some(m) = &d.maxdims {
                    own.insert("maxshape".into(), json!(m));
                }
                own.insert("layout".into(), json!(ds.layout));
                if let Some(c) = d.chunked.as_ref().filter(|_| ds.layout == Layout::Chunked) {
                    own.insert("chunks".into(), json!(ds.chunk));
                    own.insert("index".into(), json!(c.index));
                }
                if !ds.filters.is_empty() {
                    own.insert("filters".into(), json!(ds.filters));
                }
                if let Some(f) = &ds.fill {
                    own.insert("fill_value".into(), json!(crate::infra::text::base64(f)));
                }
                if !attr_types.is_empty() {
                    own.insert("attributes".into(), J::Object(attr_types));
                }
                if !attr_not.is_empty() {
                    own.insert("unpresented_attributes".into(), J::Object(attr_not));
                }
                nodes.push(json!({"path": key, "segments": segs.len(), "attributes": attrs, "own": own,
                                  "array": {"shape": shape, "data_type": data_type, "fill_value": fill, "codecs": codecs, "store": store,
                                            "dimension_names": dimension_names}}));
                if let Some(hint) = hints.remove(&at) {
                    nodes.last_mut().unwrap()["axes"] = hint;
                }
            }
            Decision::Not(_) => unreachable!(),
        }
    }
    // each group's children that are not nodes, by the group's path
    for node in nodes.iter_mut() {
        if node.get("array").is_some() {
            continue;
        }
        let key = node["path"].as_str().unwrap_or("").to_string();
        if let Some(m) = unpresented_of.get(&key) {
            node["own"]["unpresented"] = J::Object(m.clone());
        }
        if let Some(a) = unpresented_axes.get(&key) {
            node["axes"] = J::Array(a.clone());
        }
    }
    let root_attrs = nodes.first().map(|n| n["attributes"].clone()).unwrap_or(J::Null);
    let mut summary = json!({
        "objects": objects.len(),
        "groups": counts.get("groups").copied().unwrap_or(0),
        "arrays": counts.get("arrays").copied().unwrap_or(0),
        "unpresented": not_counts,
        "strings": n_strings,
        "references": n_refs,
        "links": {"soft": link_counts[0], "hard": link_counts[1], "external": link_counts[2]},
        "chunks": chunks_total,
    });
    if root_attrs["neurodata_type"] == json!("NWBFile") {
        let mut namespaces = Map::new();
        if let Some(J::Object(r)) = root_attrs.get(".specloc") {
            if let Some(p) = r.get("_REFERENCE").and_then(|x| x["path"].as_str()) {
                let pre: Vec<&str> = p.trim_start_matches('/').split('/').filter(|s| !s.is_empty()).collect();
                for o in objects {
                    let key: Vec<&str> = o.segments.iter().map(|s| s.text().0).collect();
                    if key.len() == pre.len() + 2 && key[..pre.len()] == pre[..] {
                        let e = namespaces.entry(key[pre.len()].to_string()).or_insert(json!([]));
                        e.as_array_mut().unwrap().push(json!(key[pre.len() + 1]));
                    }
                }
            }
        }
        summary["nwb"] = json!({"version": root_attrs["nwb_version"], "namespaces": namespaces});
    }
    name_axes(&mut nodes);
    Ok(Nodes { nodes, summary })
}

/// Names the axes of each unscaled array of `nodes` as h5netcdf's `phony_dims="sort"` does
/// (formats/hdf5/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#3-datasets>), from the
/// `axes` of each array and group ([`axes_hints`]). A group's members and subgroups are
/// taken in the creation order of their links when its `link_order` records it, as h5py iterates
/// them, else in ascending byte order of their names, and groups depth first in that order; a
/// group's dimensions are its dimension scales, then as many
/// `phony_dim_<n>` of each length as one unscaled dataset of it has axes of that length, `n`
/// counting the hierarchy's dimensions before it; an unscaled array's axes take its group's
/// dimensions of their lengths in turn.
pub fn name_axes(nodes: &mut [J]) {
    let segments = |p: &str| -> Vec<String> { if p.is_empty() { Vec::new() } else { p.split('/').map(str::to_string).collect() } };
    // each tracking group's links' creation order, by its path
    let created: HashMap<String, Map<String, J>> = nodes
        .iter()
        .filter_map(|n| Some((n["path"].as_str()?.to_string(), n.get("link_order")?.as_object()?.clone())))
        .collect();
    let rank = |group: &str, name: &str| -> (u64, String) {
        (created.get(group).and_then(|m| m.get(name)).and_then(J::as_u64).unwrap_or(0), name.to_string())
    };
    // each group's members, by its path: (link name, hint, the array's node when presented)
    let mut members: HashMap<String, Vec<(String, J, Option<usize>)>> = HashMap::new();
    let mut groups: Vec<Vec<(u64, String)>> = Vec::new();
    for (k, node) in nodes.iter().enumerate() {
        let path = node["path"].as_str().unwrap_or("");
        if node.get("array").is_none() {
            let segs = segments(path);
            groups.push(segs.iter().enumerate().map(|(k, s)| rank(&segs[..k].join("/"), s)).collect());
            for m in node["axes"].as_array().into_iter().flatten() {
                members.entry(path.to_string()).or_default().push((m[0].as_str().unwrap_or("").to_string(), m[1].clone(), None));
            }
        } else if let Some(hint) = node.get("axes") {
            let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
            members.entry(parent.to_string()).or_default().push((name.to_string(), hint.clone(), Some(k)));
        }
    }
    groups.sort();
    let lengths = |v: &J| -> Vec<u64> { v.as_array().into_iter().flatten().filter_map(J::as_u64).collect() };
    let mut next = 0u64;
    for g in groups {
        let path = g.iter().map(|s| s.1.as_str()).collect::<Vec<_>>().join("/");
        let Some(mut list) = members.remove(&path) else { continue };
        list.sort_by_cached_key(|m| rank(&path, &m.0));
        // the group's dimensions of each length: its scales', then its phony ones
        let mut of_length: HashMap<u64, Vec<J>> = HashMap::new();
        for (_, hint, _) in &list {
            if let Some(s) = hint.get("scale") {
                of_length.entry(s[1].as_u64().unwrap_or(0)).or_default().push(s[0].clone());
                next += 1;
            }
        }
        // the most axes of each length one unscaled dataset has, in order of first appearance
        let mut most: Vec<(u64, usize)> = Vec::new();
        for (_, hint, _) in &list {
            let dims = lengths(&hint["unscaled"]);
            for &n in &dims {
                let c = dims.iter().filter(|&&d| d == n).count();
                match most.iter_mut().find(|e| e.0 == n) {
                    Some(e) => e.1 = e.1.max(c),
                    None => most.push((n, c)),
                }
            }
        }
        for (n, c) in most {
            let names = of_length.entry(n).or_default();
            while names.len() < c {
                names.push(json!(format!("phony_dim_{next}")));
                next += 1;
            }
        }
        for (_, hint, k) in list {
            let (Some(k), Some(dims)) = (k, hint.get("unscaled").map(lengths)) else { continue };
            let mut taken: HashMap<u64, usize> = HashMap::new();
            let mut names: Vec<J> = dims
                .iter()
                .map(|n| {
                    let t = taken.entry(*n).or_default();
                    *t += 1;
                    of_length[n][*t - 1].clone()
                })
                .collect();
            let array = &mut nodes[k]["array"];
            // the trailing axis of a fixed-length string
            if let Some(n) = array["shape"].get(dims.len()).and_then(J::as_u64) {
                names.push(json!(format!("string{n}")));
            }
            array["dimension_names"] = J::Array(names);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::hdf5::description::Group;

    /// A group under a group that is not presented is not presented, whatever its parent's name
    /// reads as: here a name not UTF-8 whose Latin-1 text is a presented group's name.
    #[test]
    fn a_child_of_a_group_not_presented_is_not_a_node() {
        let group = |segments: Vec<Text>| Object {
            address: 0, segments, kind: ObjectKind::Group, attributes: Vec::new(), group: Some(Group { links: Vec::new(), link_order: None }),
            dims: None, dataset: None, unread: None,
        };
        let utf8 = || Text::Utf8("é".into());
        let latin1 = || Text::Latin1 { latin1: "é".into() };
        let description = File { superblock: 2, user_block: 0, refined: None, objects: vec![
            group(vec![]), group(vec![utf8()]), group(vec![latin1()]), group(vec![latin1(), Text::Utf8("kid".into())]),
        ]};
        let paths: Vec<J> = nodes(&description, &Limits::default()).unwrap().nodes.iter().map(|n| n["path"].clone()).collect();
        assert_eq!(paths, [json!(""), json!("é")]);
    }

    /// A reason the description records is a budget's error where it is the message of one that
    /// names a limit refkv has, and else a rejection with the same words.
    #[test]
    fn a_recorded_reason_is_a_budget_error_where_it_names_a_limit() {
        let budget = "budget: more than 3 strings (limit \"hdf5.max_strings\")";
        assert_eq!(recorded(budget), Error::over("hdf5.max_strings", "more than 3 strings"));
        for m in ["budget: more than 3 strings (limit \"hdf5.no_such\")", "more than 3 strings (limit \"hdf5.max_strings\")", "not read"] {
            assert_eq!(recorded(m), Error::rejected(m), "{m}");
        }
    }
}
