//! The ND2 image projection (formats/nd2/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#4-the-image>, and the root's
//! source metadata
//! of §5.1 <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>) from
//! a valid IR: the IR holds what it needs.

/// refkv's plan of a source (`plan.rs`, beside the parser's modules).
pub mod plan;
use crate::error::Error;

use super::{along, image_axes};
use crate::infra::text::json_text;
use crate::formats::nd2::description::{Chunk, Description};
use crate::project::nd2::plan::Plan;
use crate::infra::fed::Word;
use crate::ir::{source_text, Ir, NO_INDEX, STRUCT};
use crate::formats::nd2::lv::well_formed;
use crate::infra::text::base64;
use crate::infra::text::{is_decimal, utf8_or_latin1};
use crate::out::{array_json, bioformats2raw, bytes_codec, full_window, group_json, image_ome, omero_channel, omero_json, payload_size, transpose_codec, Out, Part, MAX_PAYLOAD};
use crate::ir::types::{self, Ty, Val};
use serde_json::{json, Map, Value as J};
use std::collections::{BTreeMap, HashMap, HashSet};

/// A decoded chunk with more JSON than this is on refkv_source.
const MAX_ROOT_JSON: usize = 1 << 14;
/// The most JSON of the root's chunks.
const MAX_ROOT_TOTAL: usize = 1 << 16;
/// The names of the tags (formats/nd2/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>).
const TAGS: [&str; 2] = ["utf16", "float"];

use crate::infra::json::{js_string_size, json_size};
use crate::infra::number::{int_json, int_text};

// ---- values as JSON (formats/nd2/spec.md §5.1
// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>)


/// A binary64 as JSON: itself, or a tag for NaN, the infinities and -0.
fn float_json(v: f64) -> J {
    if v.is_nan() {
        json!({"float": "NaN"})
    } else if v.is_infinite() {
        json!({"float": if v > 0.0 { "Infinity" } else { "-Infinity" }})
    } else if v == 0.0 && v.is_sign_negative() {
        json!({"float": "-0"})
    } else {
        json!(v)
    }
}

fn pair_like(j: &J) -> bool {
    j.as_array().is_some_and(|a| a.len() == 2 && a[0].is_string())
}

/// A name that is an array index (0, 1, ... without leading zeros): JavaScript would order it first.
fn is_index(s: &str) -> bool {
    s == "0" || (!s.is_empty() && !s.starts_with('0') && s.bytes().all(|c| c.is_ascii_digit()))
}

/// Named values as an object, or as [name, value] pairs when a name repeats, a name
/// is an array index, or the object would read as a tag (one member named utf16 or
/// float).
fn pairs_or_object(records: Vec<(String, J)>) -> J {
    let distinct: HashSet<&str> = records.iter().map(|r| r.0.as_str()).collect();
    if distinct.len() < records.len()
        || (records.len() == 1 && TAGS.contains(&records[0].0.as_str()))
        || records.iter().any(|r| is_index(&r.0))
    {
        return J::Array(records.into_iter().map(|(k, v)| J::Array(vec![J::String(k), v])).collect());
    }
    J::Object(records.into_iter().collect())
}

/// The bytes of a decoded value.
fn bytes_of(v: &Val) -> &[u8] {
    match v {
        Val::Bytes(b) => b,
        _ => &[],
    }
}

/// A string's exact JSON value: the text, or {"utf16": base64} when it is not
/// well-formed UTF-16.
fn exact_text(units: &[u8]) -> J {
    let u: Vec<u16> = units.chunks_exact(2).map(|c| u16::le_at(c, 0)).collect();
    if well_formed(&u) {
        json!(String::from_utf16_lossy(&u))
    } else {
        json!({"utf16": base64(units)})
    }
}

/// The range of an XML variant's integer runtype: `lx_int<N>`'s and `lx_uint<N>`'s, of N bits.
fn int_range(runtype: &str) -> Option<(i128, i128)> {
    let (signed, bits) = match runtype.strip_prefix("lx_uint") {
        Some(b) => (false, b),
        None => (true, runtype.strip_prefix("lx_int")?),
    };
    let bits: u32 = match bits {
        "8" => 8,
        "16" => 16,
        "32" => 32,
        "64" => 64,
        _ => return None,
    };
    Some(if signed { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) })
}

/// An XML variant value by its runtype (formats/nd2/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>).
fn scalar(runtype: Option<&str>, value: &str) -> J {
    if let Some((lo, hi)) = runtype.and_then(int_range) {
        // an integer of its runtype's width; any other value is text
        let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
        let int = !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit());
        return int.then(|| int_text(value, lo, hi)).flatten().unwrap_or_else(|| json!(value));
    }
    match runtype {
        Some("double" | "float") if is_decimal(value) => float_json(value.parse().unwrap_or(f64::NAN)),
        Some("bool") if value == "true" || value == "false" => json!(value == "true"),
        _ => json!(value),
    }
}

/// The IR's values decoded by their types (each type parsed once).
struct Values<'a> {
    ir: &'a Ir,
    types: HashMap<u32, Option<Ty>>,
}

impl Values<'_> {
    fn type_name(&self, i: u32) -> &str {
        self.ir.types.get(self.ir.ty[i as usize])
    }

    /// The decoded value of element `i`.
    fn value(&mut self, i: u32) -> crate::error::Res<Val> {
        let ir = self.ir;
        let raw = ir.value_bytes(i).ok_or_else(|| Error::internal(format!("element {i} has no value")))?;
        let tid = ir.ty[i as usize];
        let ty = self.types.entry(tid).or_insert_with(|| types::parse(ir.types.get(tid)).ok());
        types::decode(ty.as_ref().ok_or_else(|| Error::internal("a value of no type"))?, raw)
    }

    /// The name the source gives an LV record or an XML element: its element's name
    /// with `source_names`'s rule undone (formats/nd2/source-model.md
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/source-model.md#elements>).
    fn source_name(&self, i: u32) -> String {
        source_text(self.ir.names.get(self.ir.name[i as usize]), self.ir.nidx[i as usize])
    }

    /// An LV element's JSON: a level (struct) as an object, pairs or a list; a record by its type.
    fn lv_json(&mut self, i: u32) -> crate::error::Res<J> {
        let ir = self.ir;
        if ir.kind[i as usize] == STRUCT {
            let mut members = ir.children(i).get(1..).unwrap_or(&[]); // a level's first child is its header
            if members.last().is_some_and(|&m| self.type_name(m).starts_with("bytes[")) {
                members = &members[..members.len() - 1]; // and its last, when it has records, the bytes it skips
            }
            return self.level(members, false);
        }
        let Val::Rec(fields) = self.value(i)? else {
            return Err(Error::internal(format!("element {i} is not an LV record")));
        };
        let field = |k: &str| fields.iter().find(|f| f.0 == k).map(|f| &f.1);
        let v = field("v").ok_or_else(|| Error::internal("an LV record without a value"))?;
        Ok(match field("lv") {
            Some(Val::Int(1)) => json!(!matches!(v, Val::Int(0))),
            Some(Val::Int(8)) => {
                let b = bytes_of(v);
                exact_text(&b[..b.len().saturating_sub(2)])
            }
            Some(Val::Int(9)) => json!(bytes_of(v)),
            _ => match v {
                Val::Int(x) => int_json(*x),
                Val::Float(f) => float_json(*f),
                _ => return Err(Error::internal("an LV number of no number")),
            },
        })
    }

    /// A level's JSON, a level at a time (`crate::infra::deep`): as deep as the chunk's levels.
    fn level(&mut self, members: &[u32], top: bool) -> crate::error::Res<J> {
        crate::infra::deep::grow(|| {
            let names: Vec<String> = members.iter().map(|&m| self.source_name(m)).collect();
            let items = members.iter().map(|&m| self.lv_json(m)).collect::<crate::error::Res<Vec<J>>>()?;
            if !top && !members.is_empty() && names.iter().all(|n| n.is_empty()) {
                return Ok(if items.iter().all(pair_like) {
                    J::Array(items.into_iter().map(|j| J::Array(vec![J::from(""), j])).collect())
                } else {
                    J::Array(items)
                });
            }
            Ok(pairs_or_object(names.into_iter().zip(items).collect()))
        })
    }

    /// An XML variant element's JSON, a level at a time (`crate::infra::deep`): as deep as the
    /// document's elements.
    fn xml_json(&mut self, i: u32) -> crate::error::Res<J> {
        let ir = self.ir;
        if ir.kind[i as usize] == STRUCT {
            return crate::infra::deep::grow(|| {
                let records = ir.children(i).iter().map(|&c| Ok((self.source_name(c), self.xml_json(c)?))).collect::<crate::error::Res<Vec<_>>>()?;
                Ok(pairs_or_object(records))
            });
        }
        let Val::Str(v) = self.value(i)? else {
            return Err(Error::internal(format!("element {i} is not XML text")));
        };
        Ok(scalar(self.type_name(i).strip_prefix("xml:"), &v))
    }

    /// A decoded chunk's JSON: an XML variant's, or its top-level LV records, always an object.
    fn chunk_json(&mut self, e: u32) -> crate::error::Res<J> {
        if self.ir.name_of(e) == "xml" {
            let &root = self.ir.children(e).first().ok_or_else(|| Error::internal("an XML chunk with no element"))?;
            return self.xml_json(root);
        }
        self.level(self.ir.children(e), true)
    }
}

/// Chunks that grow with the frames: the events, and per-frame metadata after frame 0.
fn frame_scaled(name: &[u8]) -> bool {
    if name == b"ImageEventsLV!" || name == b"CustomData|ExperimentEventsV1_0!" {
        return true;
    }
    let Some(body) = name.strip_suffix(b"!") else { return false };
    let Some(bar) = body.iter().rposition(|&c| c == b'|') else { return false };
    let digits = &body[bar + 1..];
    !digits.is_empty()
        && digits.iter().all(u8::is_ascii_digit)
        && name.starts_with(b"ImageMetadataSeqLV|")
        && digits.iter().any(|&c| c != b'0')
}

/// The root's `chunks` (formats/nd2/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>): the decoded
/// chunks of the description (`chunks`, §7.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#75-the-description>) that do not grow
/// with the frames, have at most 16 KiB of JSON, and fit the root's budget.
fn root_chunks(ir: &Ir, chunks: &[Chunk]) -> crate::error::Res<J> {
    let mut vals = Values { ir, types: HashMap::new() };
    let mut names: Vec<Vec<u8>> = Vec::new();
    let mut values: Vec<J> = Vec::new();
    let mut sizes: Vec<usize> = Vec::new();
    for d in chunks {
        let name = d.name.clone();
        let (e, spent) = (d.element, d.records as usize);
        if frame_scaled(&name) || spent > MAX_ROOT_JSON {
            // bound for refkv_source: each LV record and array byte is at least a byte of JSON
            values.push(J::Null);
            sizes.push(MAX_ROOT_JSON + 1);
        } else {
            let v = vals.chunk_json(e)?;
            sizes.push(json_size(&v));
            values.push(v);
        }
        names.push(name);
    }
    let mut on_node: Vec<bool> = (0..names.len()).map(|k| frame_scaled(&names[k]) || sizes[k] > MAX_ROOT_JSON).collect();
    let texts: Vec<String> = names.iter().map(|b| utf8_or_latin1(b)).collect();
    let mut members: Vec<(usize, usize)> = (0..names.len())
        .filter(|&k| !on_node[k])
        .map(|k| (k, js_string_size(&texts[k]) + 1 + sizes[k]))
        .collect();
    let (mut total, mut count) = (members.iter().map(|m| m.1).sum::<usize>(), members.len());
    members.sort_by_key(|&(k, s)| (std::cmp::Reverse(s), k));
    for (k, s) in members {
        if 2 + total + count.saturating_sub(1) <= MAX_ROOT_TOTAL {
            break;
        }
        on_node[k] = true;
        total -= s;
        count -= 1;
    }
    let mut out = Map::new();
    for (k, v) in values.into_iter().enumerate() {
        if on_node[k] {
            crate::infra::deep::drop_json(v);
        } else {
            out.insert(texts[k].clone(), v);
        }
    }
    Ok(J::Object(out))
}

// ---- the image (formats/nd2/spec.md §4
// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#4-the-image>)

/// Each placed frame's pixels: f -> (start, length), runs expanded.
fn placed_frames(ir: &Ir) -> BTreeMap<u64, (u64, u64)> {
    let child = |i: u32, name: &str| ir.children(i).iter().copied().find(|&c| ir.name_of(c) == name);
    let mut out = BTreeMap::new();
    let Some(frames) = child(0, "frames") else { return out };
    for &c in ir.children(frames) {
        let Some(px) = child(c, "pixels") else { continue };
        let f0 = ir.nidx[c as usize];
        if f0 == NO_INDEX {
            continue;
        }
        let (start, length) = (ir.start[px as usize], ir.len[px as usize]);
        let (count, stride) = ir.run(c).unwrap_or((1, 0));
        for j in 0..count {
            out.insert(f0 + j, (start + j * stride, length));
        }
    }
    out
}

/// The ranges of `count` rows of `length` bytes, `stride` bytes apart from `start`.
fn rows(start: u64, stride: u64, length: u64, count: u64) -> Vec<Part> {
    (0..count).map(|r| Part::Src(start + r * stride, length)).collect()
}

/// The ND2 hierarchy: the root (with its source metadata), and an image per position
/// whose chunks are the frames (or their row blocks), from the parser's description through
/// refkv's plan (`nd2::plan::plan`).
pub fn project(ir: &Ir, description: &Description, p: &Plan, url: &str) -> crate::error::Res<Out> {
    let (width, height, wb, comp, bpc, row) = (p.width, p.height, p.width_bytes, p.components, p.bits, p.row);
    let (compressed, data_type) = (p.compressed, p.data_type);
    let present = placed_frames(ir);
    let mut h = height;
    if !compressed && wb != row && !present.is_empty() {
        let far = present.values().map(|p| p.0).max().unwrap();
        h = (1..=height)
            .rev()
            .find(|&d| height % d == 0 && payload_size(&rows(far + (height - d) * wb, wb, row, d)) <= MAX_PAYLOAD)
            .unwrap_or(1);
    }
    let lp = |kind: &str| p.loops.iter().find(|l| l.kind == kind);
    let (t, z) = (lp("t"), lp("z"));
    let axes = image_axes(t.is_some(), comp > 1, z.is_some());
    let shape: Vec<u64> = axes.iter().map(|ax| along(ax, [t.map_or(1, |l| l.count), comp, z.map_or(1, |l| l.count), height, width])).collect();
    let chunk_shape: Vec<u64> = axes.iter().map(|ax| along(ax, [1, comp, 1, h, width])).collect();
    let [sx, sy, sz, st] = &p.scales;
    let (period, step, calibrated) = (p.timed, p.stepped, p.calibrated);
    let pick = |on: bool, v: &Option<f64>| if on { json!(v) } else { json!(1) };
    let scale: Vec<J> = axes
        .iter()
        .map(|ax| along(ax, [pick(period, st), json!(1), pick(step, sz), pick(calibrated, sy), pick(calibrated, sx)]))
        .collect();
    let mut units = Map::new();
    let unit = |on: bool, u: &str| if on { json!(u) } else { J::Null };
    units.insert("t".into(), unit(period, "second"));
    units.insert("z".into(), unit(step, "micrometer"));
    units.insert("y".into(), unit(calibrated, "micrometer"));
    units.insert("x".into(), unit(calibrated, "micrometer"));
    let mut codecs = if comp > 1 { vec![transpose_codec(&axes)] } else { vec![] };
    codecs.push(bytes_codec(bpc.div_ceil(8), "little"));
    if compressed {
        codecs.push(json!({"name": "numcodecs.zlib", "configuration": {"level": 1}}));
    }
    let codecs = J::Array(codecs);
    let significant = p.significant;
    let b = if significant == significant.trunc() && 1.0 <= significant && significant <= bpc as f64 { significant as u64 } else { bpc };
    let window = (data_type != "float32").then(|| {
        let top = (1u64 << b) - 1;
        full_window(json!(0), json!(top))
    });
    let mut out = Out::new(url);
    let child = |i: u32, name: &str| ir.children(i).iter().copied().find(|&c| ir.name_of(c) == name);
    let sig = child(0, "signature")
        .and_then(|s| child(s, "data"))
        .and_then(|d| ir.value_bytes(d))
        .ok_or_else(|| Error::internal("no signature"))?;
    let root_meta = crate::infra::deep::object([("signature", json_text(sig)), ("chunks", root_chunks(ir, &description.chunks)?)]);
    // the layout, even of no positions
    bioformats2raw(&mut out, "nd2", url, root_meta, p.positions as usize, true);
    for pi in 0..p.positions {
        let tr = if p.translations.is_empty() {
            None
        } else {
            let at = p.translations.get(pi as usize).ok_or_else(|| Error::internal("no translation of a position"))?;
            Some(vec![super::translation(&axes, [json!(at.0), json!(at.1), json!(0)])])
        };
        let mut ome = image_ome(&axes, &units, &[J::Array(scale.clone())], Some(&json!(format!("position {pi}"))), tr.as_deref())?;
        let chans: Vec<J> = p.labels.iter().zip(&p.colors).map(|(label, c)| omero_channel(label, c.as_str(), window.as_ref())).collect();
        ome["omero"] = omero_json(chans);
        out.json(&format!("{pi}/zarr.json"), &group_json(ome));
        out.json(&format!("{pi}/0/zarr.json"), &array_json(&shape, data_type, json!(chunk_shape), codecs.clone(), &axes));
    }
    for (&f, &(start, length)) in &present {
        let mut coords: HashMap<&str, u64> = HashMap::new();
        let mut rest = f;
        for l in p.loops.iter().rev() {
            if l.count == 0 {
                return Err(Error::internal("a loop of no count"));
            }
            let c = rest % l.count;
            coords.insert(l.kind.as_str(), if l.flip { l.count - 1 - c } else { c });
            rest /= l.count;
        }
        let blocks: Vec<Vec<Part>> = if compressed || wb == row {
            vec![vec![Part::Src(start, if compressed { length } else { height * row })]]
        } else {
            (0..height).step_by(h as usize).map(|j| rows(start + j * wb, wb, row, h)).collect()
        };
        let prefix = format!("{}/0/c/", coords.get("p").copied().unwrap_or(0));
        for (j, ranges) in blocks.into_iter().enumerate() {
            let index = axes.iter().map(|&ax| match ax {
                "t" | "z" => coords.get(ax).copied().unwrap_or(0),
                "y" => j as u64,
                _ => 0,
            });
            out.refs(&super::key(&prefix, index), ranges);
        }
    }
    let mut sizes = Map::new();
    for l in &p.loops {
        sizes.insert(l.kind.clone(), json!(l.count));
    }
    sizes.insert("c".into(), json!(comp));
    sizes.insert("y".into(), json!(height));
    sizes.insert("x".into(), json!(width));
    let placed = present.len();
    // `N`, a number of the schema's, is never an integer of JSON's
    let missing = json!(p.frames.unwrap_or(0.0) - placed as f64);
    out.summary = json!({"sizes": sizes, "dataType": data_type, "compressed": compressed, "paddedRows": wb != row,
                         "rowBlock": h, "positions": p.positions, "frames": json!(p.frames), "missing": missing, "channels": p.labels});
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::nd2::plan::Plan;
    fn plan(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<crate::project::nd2::plan::Plan> {
        crate::project::nd2::plan::plan(description, ir.limits())
    }
    fn admit(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<()> {
        crate::project::nd2::plan::admit(description, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, _copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, description, &plan, url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::json::to_text;

    /// An XML variant's integer of its runtype's width, exact (formats/nd2/spec.md §5.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>).
    #[test]
    fn an_xml_integer_within_its_width_is_exact() {
        for (rt, v, want) in [("lx_int8", "-128", "-128"), ("lx_uint8", "+0255", "255"), ("lx_int32", "-0", "0"),
                              ("lx_int64", "-9223372036854775808", "-9223372036854775808"),
                              ("lx_uint64", "18446744073709551615", "18446744073709551615")] {
            assert_eq!(to_text(&scalar(Some(rt), v)), want, "{rt} {v}");
        }
    }

    /// An XML variant's integer outside its runtype's width is no value of it: its text.
    #[test]
    fn an_xml_integer_past_its_width_is_its_text() {
        for (rt, v) in [("lx_int8", "128"), ("lx_uint8", "-1"), ("lx_uint16", "65536"), ("lx_int64", "9223372036854775808"),
                        ("lx_uint64", "18446744073709551616"), ("lx_int64", "-777777777777777777777777777777")] {
            assert_eq!(scalar(Some(rt), v), json!(v), "{rt} {v}");
        }
    }
}
