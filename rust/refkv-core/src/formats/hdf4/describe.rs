//! The description of an HDF4 file (formats/hdf4/spec.md §9.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/hdf4/spec.md#96-the-description>): what the
//! parser found of the file's known structures, in HDF4's own terms. These are its library version,
//! its Vgroups and its Vdatas (an attribute's values decoded), and the SD interface's datasets, each
//! with its number type, dimension record and how its data is stored, a chunked element's chunks
//! listed. It holds none of an output's decisions.

use crate::error::Error;
use super::description::{self as d, Description, Storage, Text};
use super::{bad, text_json, vars_of, Acc, ChunkedHeader, Fail, Logical, Pass, Rd, Special, Stored, Vg, Vh, ATTRIBUTE, NDG, NT, R, SD, SDD, VERSION, VS};
use crate::infra::text::hex;
use serde_json::Value as J;
use std::collections::{BTreeMap, HashSet};

/// The description of the file whose Vgroups `vgs` and Vdata headers `vhs` the pass `p` read. It
/// reads what each Vdata, dataset and chunk table names, each independent thing going on past a
/// miss.
pub(super) fn description(p: &mut Pass, vgs: &BTreeMap<u16, Vg>, vhs: &BTreeMap<u16, Vh>) -> R<Description> {
    let vgroups: Vec<d::Vgroup> = vgs.iter().map(|(&r, v)| d::Vgroup {
        rf: r, name: Text::of(&v.name), class: Text::of(&v.class), version: v.version, members: v.members.clone(), attributes: v.attrs.clone(),
    }).collect();
    let mut vdatas = Vec::with_capacity(vhs.len());
    let mut acc = Acc::default();
    for (&r, h) in vhs {
        if let Some(d) = acc.take(vdata(p, r, h, vhs)) {
            vdatas.push(d);
        }
        if acc.stopped() {
            break;
        }
    }
    acc.done()?;
    let (_, vars) = vars_of(vgs, vhs);
    let mut datasets = Vec::with_capacity(vars.len());
    let mut acc = Acc::default();
    for var in &vars {
        let read = (|| -> R<d::Dataset> {
            let number_type = match var.nt.and_then(|r| p.by.get(&(NT, r)).copied()) {
                Some(i) => match p.header(i)?[..] {
                    [version, ty, width, class, ..] => Some(d::NumberType { version, ty, width, class }),
                    _ => None,
                },
                None => None,
            };
            let sizes = match var.sdd.and_then(|r| p.by.get(&(SDD, r)).copied()) {
                Some(i) => {
                    let b = p.header(i)?;
                    let mut r = Rd::new(&b);
                    let rank = r.u16().unwrap_or(0) as usize;
                    (0..rank).map(|_| r.u32()).collect::<Option<Vec<u32>>>()
                }
                None => None,
            };
            let data = match var.sd {
                Some(r) => storage(p, SD, r, vhs)?,
                None => None,
            };
            Ok(d::Dataset {
                vgroup: var.vg, name: Text::of(&var.name),
                dimensions: var.dims.iter().map(|d| d::Dimension { name: Text::of(&d.0), unlimited: d.1 }).collect(),
                attributes: var.attrs.clone(), ndg: var.ndg, sd: var.sd, coordinate: var.marked,
                number_type, dimension_sizes: sizes, data, element: None,
            })
        })();
        if let Some(d) = acc.take(read) {
            datasets.push(d);
        }
        if acc.stopped() {
            break;
        }
    }
    acc.done()?;
    let version = match p.dds.iter().position(|d| d.tag == VERSION) {
        Some(i) => {
            let v = p.header(i)?;
            let mut r = Rd::new(&v);
            match (r.u32(), r.u32(), r.u32()) {
                (Some(major), Some(minor), Some(release)) => {
                    let rest = &v[12..];
                    Some(d::Version { major, minor, release, text: Text::of(&rest[..rest.iter().position(|&c| c == 0).unwrap_or(rest.len())]) })
                }
                _ => None,
            }
        }
        None => None,
    };
    // the DFSD interface's datasets, which a file the SD interface did not write holds
    let ndgs: Vec<u16> = p.dds.iter().filter(|d| d.tag == NDG).map(|d| d.rf).collect();
    Ok(Description { descriptors: p.dds.len(), version, vgroups, vdatas, datasets, ndgs })
}

/// The Vdata of ref `r`, header `h`: its header's fields and its records' storage; of an attribute
/// (class `Attr0.0`), the bytes of its value and the value decoded, where the profile reads them.
fn vdata(p: &mut Pass, r: u16, h: &Vh, vhs: &BTreeMap<u16, Vh>) -> R<d::Vdata> {
    let fields = h.fields.iter().map(|(name, ty, isize, offset, order)| {
        d::Field { name: Text::of(name), ty: *ty, size: *isize, offset: *offset, order: *order }
    }).collect();
    let mut d = d::Vdata {
        rf: r, name: Text::of(&h.name), class: Text::of(&h.class), version: h.version,
        interlace: h.interlace, records: h.nvert, record_size: h.ivsize, fields,
        attributes: h.attrs.clone(),
        data: storage(p, VS, r, vhs)?,
        bytes: None, value: None,
    };
    if h.class == ATTRIBUTE
        && let Some((bytes, value)) = attribute_value(p, r, h)?
    {
        d.bytes = Some(hex(&bytes));
        d.value = Some(value);
    }
    Ok(d)
}

/// An attribute's bytes and its value, where the profile reads them (formats/hdf4/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf4/spec.md#7-attributes>): of one field,
/// not interlaced, its records stored as they are; one of more than the budget
/// `hdf4.attribute_bytes` refuses the input. The value is a
/// `char8` field's text, all of it, NULs too; a number type's numbers, in a list; or null for
/// another type.
fn attribute_value(p: &mut Pass, r: u16, h: &Vh) -> R<Option<(Vec<u8>, J)>> {
    let [(_, ty, isize, _, order)] = h.fields[..] else { return Ok(None) };
    let total = isize as u64 * h.nvert as u64;
    if h.interlace != 0 || ty & !0x40ff != 0 {
        return Ok(None);
    }
    let l = match p.stored(VS, r)? {
        Stored::Plain(l) if l.len >= total => l,
        Stored::None if total == 0 => super::Logical::default(),
        _ => return Ok(None),
    };
    let most = p.limit("attribute_bytes");
    if total > most {
        return Err(Fail::Bad(Error::over(super::budget("attribute_bytes"), format!("the attribute ref {r} is {total} bytes, more than {most}"))));
    }
    let b = p.read(&l.prefix(total))?;
    let (code, big) = ((ty & 0xff) as u8, ty & 0x4000 == 0);
    let value = match code {
        4 => text_json(&b),
        c => match super::numeric(c) {
            Some((_, item, _)) if isize as u64 == item * order as u64 => J::Array(b.chunks(item as usize).map(|v| super::number_json(c, v, big)).collect()),
            _ => J::Null,
        },
    };
    Ok(Some((b, value)))
}

/// An attribute's number type code (its base), byte order and bytes, where the profile reads them
/// and they are text or one number: what a `_FillValue` gives.
pub(super) fn attribute_raw(p: &mut Pass, r: u16, h: &Vh) -> R<Option<(u8, bool, Vec<u8>)>> {
    let Some((b, _)) = attribute_value(p, r, h)? else { return Ok(None) };
    let [(_, ty, isize, _, order)] = h.fields[..] else { return Ok(None) };
    let (code, big) = ((ty & 0xff) as u8, ty & 0x4000 == 0);
    Ok(match code {
        4 => Some((4, true, b)),
        c => match super::numeric(c) {
            Some((_, item, _)) if isize as u64 == item * order as u64 && b.chunks(item as usize).count() == 1 => Some((c, big, b)),
            _ => None,
        },
    })
}

/// How the element `tag` `rf` is stored, as the description gives it: null where no descriptor
/// describes it.
fn storage(p: &mut Pass, tag: u16, rf: u16, vhs: &BTreeMap<u16, Vh>) -> R<Option<Storage>> {
    let plain = p.by.contains_key(&(tag, rf));
    let st = p.stored(tag, rf)?;
    stored_json(p, st, !plain, true, vhs)
}

fn stored_json(p: &mut Pass, st: Stored, linked: bool, chunks: bool, vhs: &BTreeMap<u16, Vh>) -> R<Option<Storage>> {
    Ok(Some(match st {
        Stored::None => return Ok(None),
        Stored::Plain(l) => Storage::Plain { length: l.len, linked, segments: segments(&l) },
        Stored::Compressed { length, method, model, data } => Storage::Compressed { length, method, model, segments: segments(&data) },
        Stored::Chunked(i) if chunks => Storage::Chunked(Box::new(chunked(p, i, vhs)?)),
        Stored::Chunked(_) => Storage::Unlisted,
        Stored::External => Storage::External,
        Stored::Other(code) => Storage::Special { code },
    }))
}

/// A logical element's segments: each its offset in the file, or None for zeros, and its length.
fn segments(l: &Logical) -> Vec<d::Segment> {
    l.segs.iter().map(|&(d, o, n)| (d.map(|_| o), n)).collect()
}

/// A chunked element `i`: its header (its length, chunk table, dimensions and fill value) and every
/// chunk its table places, each its coordinates in the grid and how it is stored.
fn chunked(p: &mut Pass, i: usize, vhs: &BTreeMap<u16, Vh>) -> R<d::Chunked> {
    let Special::Chunked(h) = p.special(i)? else { return Err(Fail::Bad(Error::internal("a chunked element's header is not one"))) };
    let what = p.what(i);
    let dims = h.dims.iter().map(|d| d::ChunkDimension { flag: d.0, length: d.1, chunk: d.2 }).collect();
    let mut chunks = Vec::new();
    let mut acc = Acc::default();
    for (at, ct, cr) in chunk_rows(p, i, &h, vhs)? {
        let plain = p.by.contains_key(&(ct, cr));
        let Some(st) = acc.take(p.stored(ct, cr)) else {
            if acc.stopped() {
                break;
            }
            continue;
        };
        if matches!(st, Stored::None) {
            return bad(format!("the chunk at {at:?} of {what} names tag {ct} ref {cr}, which no descriptor describes"));
        }
        chunks.push(d::Chunk { at, tag: ct, rf: cr, data: stored_json(p, st, !plain, false, vhs)? });
    }
    acc.done()?;
    Ok(d::Chunked { length: h.length, table: h.table, dimensions: dims, fill: hex(&h.fill), chunks })
}

/// The rows of the chunk table of the chunked element `i` (header `h`): each chunk's coordinates in
/// the grid and its element's tag and ref. A chunk length of 0, a table whose records are not a
/// chunk's, more than the budget, a chunk outside the grid or placed twice rejects the file.
pub(super) fn chunk_rows(p: &mut Pass, i: usize, h: &ChunkedHeader, vhs: &BTreeMap<u16, Vh>) -> R<Vec<(Vec<u64>, u16, u16)>> {
    let what = p.what(i);
    if h.dims.iter().any(|d| d.2 == 0) {
        return bad(format!("the chunked element {what} has a chunk length of 0"));
    }
    let grid: Vec<u64> = h.dims.iter().map(|d| d.1.div_ceil(d.2)).collect();
    let Some(vh) = vhs.get(&h.table) else {
        return bad(format!("the chunk table ref {} of {what} has no Vdata header", h.table));
    };
    let rank = h.dims.len();
    let record = 4 * rank as u64 + 4;
    if vh.ivsize as u64 != record {
        return bad(format!("the chunk table ref {} of {what} has records of {} bytes, not {record}", h.table, vh.ivsize));
    }
    let rows = vh.nvert as u64;
    if rows > p.limit("max_chunks") {
        return Err(Fail::Bad(Error::over(super::budget("max_chunks"), format!("the chunk table ref {} of {what} has more than {} chunks", h.table, p.limit("max_chunks")))));
    }
    if rows * record > p.limit("chunk_table_bytes") {
        return Err(Fail::Bad(Error::over(super::budget("chunk_table_bytes"), format!("the chunk table ref {} of {what} is more than {} bytes", h.table, p.limit("chunk_table_bytes")))));
    }
    let table = match p.stored(VS, h.table)? {
        Stored::Plain(l) if l.len >= rows * record => p.read(&l.prefix(rows * record))?,
        Stored::None if rows == 0 => Vec::new(),
        _ => return bad(format!("the chunk table ref {} of {what} holds fewer than its {rows} records", h.table)),
    };
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(rows as usize);
    for k in 0..rows as usize {
        let mut r = Rd::new(&table[k * record as usize..(k + 1) * record as usize]);
        let at: Vec<u64> = (0..rank).map(|_| r.u32().unwrap_or(0) as u64).collect();
        let (ct, cr) = (r.u16().unwrap_or(0), r.u16().unwrap_or(0));
        if at.iter().zip(&grid).any(|(a, g)| a >= g) {
            return bad(format!("the chunk table of {what} places a chunk at {at:?}, outside its grid {grid:?}"));
        }
        if !seen.insert(at.clone()) {
            return bad(format!("the chunk table of {what} places two chunks at {at:?}"));
        }
        out.push((at, ct, cr));
    }
    Ok(out)
}
