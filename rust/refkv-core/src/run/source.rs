//! The source's bytes under `refkv_source` (spec/zarrify.md §1.1
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>, **The
//! source's bytes**): every output a profile writes references the bytes it was made from, and
//! records nothing of how refkv read them. The IR stays inside the core.
//!
//! - A file input: `refkv_source/file`, one range, the whole file.
//! - An input read as a store (a store input, or a file read as one): `refkv_source/objects/<k>`
//!   for each object that is not empty and whose whole no other entry references in one range, and, on
//!   `refkv_source`'s source metadata, the keys of the empty objects (`empty`) and the keys the
//!   listing ignored (`ignored`), with a SAFE product's empty directories (`empty_dirs`), which its
//!   parser's description carries.

use crate::error::{Error, Res};
use crate::ir::Ir;
use crate::out::{declare, group_doc, root_property, to_text, Out, Part, CONVENTION_KEY, SOURCE_NODE};
use crate::project::store::object_key;
use serde_json::{json, Map, Value as J};
use std::collections::HashSet;

/// The key of a file input's bytes.
pub const FILE: &str = "refkv_source/file";

/// The members of `refkv_source`'s source metadata this module writes, in order.
const MEMBERS: [&str; 3] = ["empty_dirs", "empty", "ignored"];

/// Writes to `out`, after its projection, the references to the source's bytes and, for an input
/// read as a store, the keys its listing holds that no reference names, under `profile`'s
/// convention (the output's, which for a store may be the description's: OME-Zarr for a Zarr v2
/// store that declares OME-NGFF 0.4).
pub fn write(out: &mut Out, ir: &Ir, description: &J, profile: &str) -> Res<()> {
    let mut empty = Vec::new();
    if ir.store {
        // the objects some entry already references whole: one of its ranges is the whole object
        // (a chunk object's entry, or Precomputed's, a header and then the object)
        let whole: HashSet<(String, u64)> = out.refs.iter().flat_map(|(_, parts)| parts).filter_map(|p| match p {
            Part::Obj(k, 0, n) => Some((k.clone(), *n)),
            _ => None,
        }).collect();
        for o in ir.sources().objects {
            let (key, size) = (ir.key(o), ir.len[o as usize]);
            if size == 0 {
                empty.push(key);
            } else if !whole.contains(&(key.clone(), size)) {
                let at = object_key(&key);
                if out.reference(&at).is_some() {
                    return Err(Error::internal(format!("{at} is taken by another reference")));
                }
                out.refs(&at, vec![Part::Obj(key, 0, size)]);
            }
        }
    } else {
        if ir.size > 0 {
            out.refs(FILE, vec![Part::Src(0, ir.size)]);
        }
        sized(out, profile, ir.size)?;
    }
    empty.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let strings = |m: &str| -> Vec<String> {
        description[m].as_array().into_iter().flatten().filter_map(J::as_str).map(str::to_string).collect()
    };
    let mut ignored = strings("ignored");
    ignored.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let mut members = Map::new();
    for (m, v) in MEMBERS.into_iter().zip([strings("empty_dirs"), empty, ignored]) {
        if !v.is_empty() {
            members.insert(m.into(), json!(v));
        }
    }
    record(out, profile, members)
}

/// Gives the root's `source` the file's size, after its URL: the root's of a built-in output (one
/// made of these entries alone, a plugin's, has none). The root's text is edited where its
/// property begins, `"refkv_zarrified":{"profile":…,"version":…,"source":{"url":…}`, rather than
/// parsed again: a source's metadata may nest deeper than a JSON parser's recursion limit.
fn sized(out: &mut Out, profile: &str, size: u64) -> Res<()> {
    let key = "zarr.json";
    let Some(at) = out.entries.iter().position(|e| e.0 == key) else { return Ok(()) };
    let property = to_text(&J::Object(root_property(profile, &out.url)));
    let open = &property[..property.len() - 2]; // without the source's and the property's `}`
    let needle = format!("\"{CONVENTION_KEY}\":{open}");
    let text = std::str::from_utf8(&out.entries[at].1).map_err(|e| Error::internal(format!("{key}: {e}")))?;
    let i = declaration_at(text, &needle).ok_or_else(|| Error::internal("the root declares no source of the output's URL"))?;
    let end = i + needle.len();
    let edited = format!("{},\"size\":{size}{}", &text[..end], &text[end..]);
    out.bytes(key, edited.into_bytes());
    Ok(())
}

/// Where the root's own declaration starts in its compact JSON `text`: the member of the root's
/// `attributes` that starts with `needle` (`"refkv_zarrified":{…`), not one nested deeper, which a
/// source's attributes copied into the root may hold. Strings are skipped whole, so none matches.
fn declaration_at(text: &str, needle: &str) -> Option<usize> {
    let b = text.as_bytes();
    let (mut depth, mut i, mut in_attributes) = (0usize, 0usize, false);
    while i < b.len() {
        match b[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                if b.get(i + 1) == Some(&b':') {
                    if depth == 1 {
                        // the key as it decodes: a source's root may spell it with escapes
                        in_attributes = serde_json::from_str::<String>(&text[start..=i]).is_ok_and(|k| k == "attributes");
                    } else if depth == 2 && in_attributes && text[start..].starts_with(needle) {
                        return Some(start);
                    }
                }
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Sets `members` on `refkv_source`'s source metadata: on its `zarr.json`, which the projection may
/// have written (with arrays, or source metadata of its own), or a new group's that declares the
/// convention. Nothing when there are none.
fn record(out: &mut Out, profile: &str, members: Map<String, J>) -> Res<()> {
    if members.is_empty() {
        return Ok(());
    }
    let key = format!("{SOURCE_NODE}/zarr.json");
    let mut doc = match out.entries.iter().find(|e| e.0 == key) {
        Some(e) => serde_json::from_slice(&e.1).map_err(|e| Error::internal(format!("{key}: {e}")))?,
        None => group_doc(Map::new()),
    };
    let attributes = doc["attributes"].as_object().cloned().unwrap_or_default();
    let mut own = attributes.get(CONVENTION_KEY).and_then(|p| p[profile].as_object()).cloned().unwrap_or_default();
    for (m, v) in members {
        if own.insert(m.clone(), v).is_some() {
            return Err(Error::internal(format!("{key} already has the member {m}")));
        }
    }
    let mut attributes = attributes;
    attributes.remove(CONVENTION_KEY);
    attributes.remove("zarr_conventions");
    doc["attributes"] = J::Object(declare(attributes, profile, None, Some(J::Object(own))));
    out.json(&key, &doc);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The root's `source` gains the size after its URL, however deep the root's source metadata
    /// nests (past serde_json's recursion limit of 128).
    #[test]
    fn the_size_is_set_on_a_root_that_nests_deeper_than_a_parser_reads() {
        let mut out = Out::new("https://h/a.dcm");
        let mut deep = json!(1);
        for _ in 0..300 {
            deep = json!([deep]);
        }
        let attributes = declare(Map::new(), "dicom", Some("https://h/a.dcm"), Some(json!({"deep": deep})));
        out.json("zarr.json", &group_doc(attributes));
        sized(&mut out, "dicom", 42).unwrap();
        let text = String::from_utf8(out.entries[0].1.clone()).unwrap();
        assert!(text.contains(r#""source":{"url":"https://h/a.dcm","size":42}"#), "{}", &text[..200]);
    }

    /// The size goes on the root's own declaration, not on an object of the same form that the
    /// root's attributes copied from a source hold before it (a Zarr v3 zip's root keeps its own).
    #[test]
    fn the_size_is_set_on_the_roots_own_declaration() {
        let mut out = Out::new("a.zip");
        let decoy = json!({"refkv_zarrified": {"profile": "zarr3", "version": 0, "source": {"url": "a.zip"}}, "s": "\"refkv_zarrified\":{"});
        let mut attributes = Map::new();
        attributes.insert("a".into(), decoy.clone());
        out.json("zarr.json", &group_doc(declare(attributes, "zarr3", Some("a.zip"), None)));
        sized(&mut out, "zarr3", 7).unwrap();
        let doc: J = serde_json::from_slice(&out.entries[0].1).unwrap();
        assert_eq!(doc["attributes"]["a"], decoy);
        assert_eq!(doc["attributes"][CONVENTION_KEY]["source"], json!({"url": "a.zip", "size": 7}));
    }

    /// The root's `attributes` member is found by its key as it decodes, however the source spelled it.
    #[test]
    fn the_size_is_set_whatever_the_spelling_of_the_attributes_key() {
        let mut out = Out::new("a.zip");
        let declared = to_text(&group_doc(declare(Map::new(), "zarr3", Some("a.zip"), None)));
        out.bytes("zarr.json", declared.replace("\"attributes\"", r#""\u0061ttributes""#).into_bytes());
        sized(&mut out, "zarr3", 7).unwrap();
        let doc: J = serde_json::from_slice(&out.entries[0].1).unwrap();
        assert_eq!(doc["attributes"][CONVENTION_KEY]["source"], json!({"url": "a.zip", "size": 7}));
    }

    /// A root that declares another URL than the output's is a bug of the projection.
    #[test]
    fn a_root_of_another_url_has_no_size_to_set() {
        let mut out = Out::new("https://h/a.dcm");
        out.json("zarr.json", &group_doc(declare(Map::new(), "dicom", Some("https://h/b.dcm"), None)));
        assert_eq!(sized(&mut out, "dicom", 42), Err(Error::internal("the root declares no source of the output's URL")));
    }
}
