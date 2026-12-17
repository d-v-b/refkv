//! The Zarr v3 store's nodes, as the source model has them (formats/zarr3/spec.md §2
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#2-nodes>, §3
//! <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#3-arrays>): its candidates walked
//! from the root down ([`walk`]), a node's document checked by the source model schema
//! (`src/formats/zarr3/schema.json`), a node below an array or a node left out not a node, and a node
//! that fails below the root left out and recorded. The parser holds the documents the walk
//! reaches, and refkv's plan writes the nodes it finds (`crate::project::zarr3_nodes`).

use super::{ancestors, doc_key};
use crate::error::Error;
use crate::infra::json::{self, Jv};
use crate::ir::Res;
use crate::rules::{self, Bound, Vars};
use std::collections::{BTreeMap, HashMap, HashSet};

const MAX_SAFE: i64 = 9007199254740991;

/// An array's chunk keys: its encoding (`v2`, else `default`), separator and the chunks along
/// each axis (formats/zarr3/spec.md
/// §3.1 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#31-chunk-grids-and-chunk-keys>).
#[derive(Clone, Debug)]
pub struct Grid {
    pub v2: bool,
    pub sep: String,
    pub counts: Vec<u64>,
}

/// A positive integer of at most 2^53 − 1.
fn size(v: &Jv) -> Option<u64> {
    v.int(1, MAX_SAFE).map(|x| x as u64)
}

/// The chunks along each axis of an array of `shape` whose chunk grid is `grid` (`name` its
/// name, `conf` its configuration), or None when the configuration is not that grid's for
/// `shape.len()` dimensions. A rectilinear axis's chunks are those its list needs to cover the
/// axis, in order (none for an axis of 0), and a list that does not cover it is not the grid's.
fn counts(name: &str, conf: Option<&Jv>, shape: &[u64]) -> Option<Vec<u64>> {
    let conf = conf?;
    let per_axis: &[Jv] = match name {
        "regular" => conf.get("chunk_shape")?.items()?,
        "rectilinear" if conf.get("kind").and_then(Jv::as_str) == Some("inline") => conf.get("chunk_shapes")?.items()?,
        _ => return None,
    };
    if per_axis.len() != shape.len() {
        return None;
    }
    let mut out = Vec::with_capacity(shape.len());
    for (v, &s) in per_axis.iter().zip(shape) {
        if let Some(c) = size(v) {
            out.push(s.div_ceil(c));
            continue;
        }
        // rectilinear: a nonempty list of sizes, each an integer or a run [size, count]
        if name != "rectilinear" {
            return None;
        }
        let items = v.items().filter(|a| !a.is_empty())?;
        let (mut n, mut left) = (0u64, s);
        for x in items {
            let (size, run) = match x.items() {
                Some([a, r]) => (size(a)?, size(r)?),
                Some(_) => return None,
                None => (size(x)?, 1),
            };
            // the chunks of this run the axis still needs
            let k = run.min(left.div_ceil(size));
            n += k;
            left = left.saturating_sub(size.saturating_mul(k));
        }
        if left > 0 {
            return None;
        }
        out.push(n);
    }
    Some(out)
}

/// An extension point's name and configuration: an object `{"name": …, "configuration": …}`,
/// or a string, its name alone. `ok` when it is one of these, with a configuration that is
/// absent or an object.
fn named(v: Option<&Jv>) -> (Option<String>, Option<&Jv>, bool) {
    match v {
        Some(Jv::Str(s)) => (Some(s.text.clone()), None, true),
        Some(o @ Jv::Obj(_)) => {
            let name = o.get("name").and_then(Jv::as_str).map(str::to_string);
            let conf = o.get("configuration");
            let ok = name.is_some() && conf.is_none_or(Jv::is_obj);
            (name, conf, ok)
        }
        _ => (None, None, false),
    }
}

/// What an array's document says of its chunk keys, and whether its chunks are shards.
#[derive(Clone, Debug)]
pub struct ArrayInfo {
    pub grid: Grid,
    pub sharded: bool,
}

/// Checks a node's document (formats/zarr3/spec.md
/// §2 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#2-nodes>,
/// §3 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#3-arrays>): an array's
/// chunk keys, or None for a group. An array of more axes than `most` fails the check: the
/// projection's bound (the schema's `max_dims`); the parser's walk has none.
fn check(s: &Bound, shown: &str, key: &str, d: &Jv, most: Option<u64>) -> Res<Option<ArrayInfo>> {
    let mut env = Vars::default();
    env.insert("key", rules::text(key));
    env.insert("object", rules::flag(d.is_obj()));
    env.insert("zarr_format", d.get("zarr_format").map(Jv::to_v).unwrap_or(crate::expr::V::Absent));
    env.insert("node_type", d.get("node_type").map(Jv::to_v).unwrap_or(crate::expr::V::Absent));
    env.insert("attributes_ok", rules::flag(d.get("attributes").is_none_or(Jv::is_obj)));
    s.check("node", &mut env)?;
    if d.get("node_type").and_then(Jv::as_str) != Some("array") {
        return Ok(None);
    }
    let shape: Option<Vec<u64>> = d.get("shape").and_then(Jv::items).filter(|a| most.is_none_or(|m| a.len() as u64 <= m))
        .and_then(|a| a.iter().map(|x| x.int(0, MAX_SAFE).map(|v| v as u64)).collect());
    let n = shape.as_ref().map_or(0, Vec::len);
    let (grid, conf, _) = named(d.get("chunk_grid"));
    let grid = grid.unwrap_or_default();
    let counts = shape.as_deref().and_then(|sh| counts(&grid, conf, sh));
    let (encoding, econf, encoding_ok) = named(d.get("chunk_key_encoding"));
    let encoding = encoding.unwrap_or_default();
    let separator = econf.and_then(|c| c.get("separator"));
    let codecs = d.get("codecs").and_then(Jv::items).unwrap_or(&[]);
    let mut env = Vars::default();
    env.insert("path", rules::text(shown));
    env.insert("shape", d.get("shape").map(Jv::to_v).unwrap_or(crate::expr::V::Absent));
    env.insert("shape_ok", rules::flag(shape.is_some()));
    env.insert("n", rules::num(n as f64));
    env.insert("grid", rules::text(&grid));
    env.insert("grid_ok", rules::flag(counts.is_some()));
    env.insert("encoding", rules::text(&encoding));
    env.insert("encoding_ok", rules::flag(encoding_ok));
    // a separator written as null is not one of the two, nor absent
    env.insert("separator", separator.map(|v| if *v == Jv::Null { rules::text("null") } else { v.to_v() }).unwrap_or(crate::expr::V::Absent));
    env.insert("transformers", rules::flag(d.get("storage_transformers").is_none_or(|t| t.items().is_some_and(<[Jv]>::is_empty))));
    env.insert("data_type", rules::flag(d.has("data_type")));
    env.insert("fill_value", rules::flag(d.has("fill_value")));
    env.insert("codecs", rules::flag(!codecs.is_empty()));
    s.check("array", &mut env)?;
    let v2 = encoding == "v2";
    let sep = separator.and_then(Jv::as_str).unwrap_or(if v2 { "." } else { "/" }).to_string();
    let counts = counts.ok_or_else(|| Error::internal("a chunk grid the schema checked has no chunks"))?;
    let sharded = codecs.iter().any(|c| named(Some(c)).0.as_deref() == Some("sharding_indexed"));
    Ok(Some(ArrayInfo { grid: Grid { v2, sep, counts }, sharded }))
}

/// What a walk of a store's candidates finds beside its nodes.
#[derive(Default)]
pub struct Walk {
    /// the nodes left out, by path: why
    pub left_out: BTreeMap<String, String>,
    /// the nodes whose document was read: path -> its top-level members' extents, empty when it
    /// is not a JSON object
    pub held: BTreeMap<String, Vec<(String, u64, u64)>>,
}

/// Walks the candidates `cands` (from the root down), each with its document's bytes or why they
/// were not read (formats/zarr3/spec.md
/// §2 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#2-nodes>,
/// §3.3 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#33-nodes-that-are-not-presented>).
/// Each node goes to `node` as it is found: its path, its document as parsed, and an array's chunk
/// keys (None of a group). The walk keeps no parsed document itself. Each document is read
/// `within` the bounds given, and checked by the source model's `rules`, an array's axes bounded by
/// the schema's `max_dims` where `presented` (the projection's walk, which presents no array of
/// more; the parser's holds every node whatever its axes). A
/// root that fails rejects the store, as does a node past a caller's limit; a node left out is
/// recorded with its reason.
pub fn walk(cands: &[String], docs: &HashMap<String, crate::error::Res<Vec<u8>>>, rules: &Bound, within: &json::Within,
            presented: bool, mut node: impl FnMut(&str, Jv, Option<ArrayInfo>)) -> Res<Walk> {
    let most = presented.then(|| rules.limit_u64("max_dims"));
    let mut w = Walk::default();
    // the arrays and the nodes left out: a candidate below one is not a node
    let mut closed: HashSet<&str> = HashSet::new();
    for p in cands {
        if ancestors(p).iter().any(|a| closed.contains(a)) {
            continue;
        }
        let shown = if p.is_empty() { "/" } else { p.as_str() };
        let key = doc_key(p);
        let got = docs.get(p).cloned().unwrap_or_else(|| Err(Error::internal(format!("{key} was not read"))));
        let checked = got.and_then(|b| {
            let d = json::parse(&b, within).map_err(|e| json::keyed(e, &key));
            w.held.insert(p.clone(), d.as_ref().map(|d| d.members.clone()).unwrap_or_default());
            let d = d?;
            Ok((check(rules, shown, &key, &d.value, most)?, d.value))
        });
        match checked {
            Ok((array, d)) => {
                if array.is_some() {
                    closed.insert(p);
                }
                node(p, d, array);
            }
            Err(reason) if p.is_empty() || reason.limit().is_some() => return Err(reason),
            Err(reason) => {
                closed.insert(p);
                w.left_out.insert(p.clone(), reason.to_string());
            }
        }
    }
    Ok(w)
}
