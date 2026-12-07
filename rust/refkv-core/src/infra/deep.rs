//! Walks whose depth is an input's: a JSON document's arrays and objects, an XML tree's elements,
//! nested containers, sequences or records, each walked one call per level and bounded by a limit
//! the caller may raise (spec/zarrify.md §1.10
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>). Each level's call goes
//! through [`grow`], which carries on in a new stack segment on the heap when the thread's stack
//! runs low, so that how deep an input reads is the limit's alone, not the thread's stack size;
//! and a tree of such levels is taken apart level by level ([`drop_json`], the trees' own `Drop`).
//!
//! On wasm32 the walks stay on the module's stack: [`grow`] calls its function.

use serde_json::Value as J;

/// The stack a level may still use when [`grow`] lets it run where it is: room for the frames
/// of one level of any walk and for the leaf calls it makes (a schema's check, an IR element,
/// a message), with a wide margin, in a debug build too.
#[cfg(not(target_arch = "wasm32"))]
const RED_ZONE: usize = 256 * 1024;

/// The size of each segment [`grow`] adds: several levels' frames in each (a few kilobytes of
/// stack per level), so that a deep walk allocates one segment for hundreds or thousands of
/// levels, not one per level.
#[cfg(not(target_arch = "wasm32"))]
const SEGMENT: usize = 4 * 1024 * 1024;

/// Runs `f`, a level of a walk whose depth is an input's, on this stack while it has
/// [`RED_ZONE`] left, else on a new segment of [`SEGMENT`] bytes.
#[inline]
pub fn grow<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(not(target_arch = "wasm32"))]
    {
        stacker::maybe_grow(RED_ZONE, SEGMENT, f)
    }
    #[cfg(target_arch = "wasm32")]
    {
        f()
    }
}

/// Drops the JSON value `v` a level at a time, its arrays' and objects' values moved into a list
/// on the heap first: serde_json drops a value's children within its own drop, a frame per level.
pub fn drop_json(v: J) {
    let mut stack = vec![v];
    while let Some(v) = stack.pop() {
        match v {
            J::Array(a) => stack.extend(a),
            J::Object(o) => stack.extend(o.into_iter().map(|(_, v)| v)),
            _ => {}
        }
    }
}

/// The JSON text `t`, parsed as `serde_json::from_slice` parses it into a value, but as deep as it
/// nests: serde_json refuses text past 128 levels, and its value's reader calls itself for each
/// level, which this one does through [`grow`]. Its depth is its caller's to bound: refkv's own text
/// of what it read within a limit (`json_depth`), or text the caller checked first.
pub fn from_slice(t: &[u8]) -> serde_json::Result<J> {
    let mut de = serde_json::Deserializer::from_slice(t);
    de.disable_recursion_limit();
    let v = serde::de::DeserializeSeed::deserialize(Level, &mut de)?;
    de.end()?;
    Ok(v)
}

/// [`from_slice`] of text.
pub fn from_str(t: &str) -> serde_json::Result<J> {
    from_slice(t.as_bytes())
}

/// A level of a value [`from_slice`] reads: what serde_json's own reader of a value makes of it (an
/// `arbitrary_precision` number, which it gives as a map of one member, its literal kept), each
/// array's and object's values read through [`grow`].
struct Level;

impl<'de> serde::de::DeserializeSeed<'de> for Level {
    type Value = J;
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<J, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> serde::de::Visitor<'de> for Level {
    type Value = J;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("any JSON value")
    }
    fn visit_bool<E>(self, b: bool) -> Result<J, E> {
        Ok(J::Bool(b))
    }
    fn visit_i64<E>(self, n: i64) -> Result<J, E> {
        Ok(J::from(n))
    }
    fn visit_u64<E>(self, n: u64) -> Result<J, E> {
        Ok(J::from(n))
    }
    fn visit_f64<E>(self, x: f64) -> Result<J, E> {
        Ok(serde_json::Number::from_f64(x).map_or(J::Null, J::Number))
    }
    fn visit_str<E>(self, s: &str) -> Result<J, E> {
        Ok(J::String(s.to_string()))
    }
    fn visit_string<E>(self, s: String) -> Result<J, E> {
        Ok(J::String(s))
    }
    fn visit_unit<E>(self) -> Result<J, E> {
        Ok(J::Null)
    }
    fn visit_none<E>(self) -> Result<J, E> {
        Ok(J::Null)
    }
    fn visit_some<D: serde::Deserializer<'de>>(self, d: D) -> Result<J, D::Error> {
        d.deserialize_any(self)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<J, A::Error> {
        let mut out = Values::default();
        while let Some(v) = grow(|| seq.next_element_seed(Level))? {
            out.push(v);
        }
        Ok(J::Array(out.take()))
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<J, A::Error> {
        let Some(first) = map.next_key::<String>()? else { return Ok(J::Object(serde_json::Map::new())) };
        if first == crate::infra::json::NUMBER_TOKEN {
            let literal: String = map.next_value()?;
            return literal.parse::<serde_json::Number>().map(J::Number).map_err(serde::de::Error::custom);
        }
        let mut out = Members::default();
        let v = grow(|| map.next_value_seed(Level))?;
        out.insert(first, v);
        while let Some(k) = map.next_key::<String>()? {
            let v = grow(|| map.next_value_seed(Level))?;
            // a repeated member's value replaces the earlier one, as serde_json's reader keeps the
            // last: the earlier one dropped a level at a time
            if let Some(old) = out.insert(k, v) {
                drop_json(old);
            }
        }
        Ok(J::Object(out.take()))
    }
}

/// `v`, serialized a level at a time through [`grow`] (serde_json's own `Serialize` of a value
/// calls itself for each child): to text, to a value, or to any serializer.
pub struct Ser<'a>(pub &'a J);

impl serde::Serialize for Ser<'_> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        match self.0 {
            J::Array(a) => grow(|| {
                let mut seq = s.serialize_seq(Some(a.len()))?;
                for v in a {
                    seq.serialize_element(&Ser(v))?;
                }
                seq.end()
            }),
            J::Object(o) => grow(|| {
                let mut map = s.serialize_map(Some(o.len()))?;
                for (k, v) in o {
                    map.serialize_entry(k, &Ser(v))?;
                }
                map.end()
            }),
            leaf => leaf.serialize(s),
        }
    }
}

/// The compact JSON text of `v`, as `serde_json::to_string` writes it, written a level at a time.
pub fn to_text(v: &J) -> String {
    serde_json::to_string(&Ser(v)).unwrap_or_default()
}

/// A copy of `v`, made a level at a time (serde_json's `clone` of a value calls itself for each
/// child).
pub fn clone_json(v: &J) -> J {
    match v {
        J::Array(a) => grow(|| J::Array(a.iter().map(clone_json).collect())),
        J::Object(o) => grow(|| J::Object(o.iter().map(|(k, v)| (k.clone(), clone_json(v))).collect())),
        leaf => leaf.clone(),
    }
}

/// Whether `a` and `b` are equal as serde_json compares values, compared a level at a time
/// (serde_json's `eq` of a value calls itself for each child).
pub fn eq_json(a: &J, b: &J) -> bool {
    let mut pairs = vec![(a, b)];
    while let Some((a, b)) = pairs.pop() {
        match (a, b) {
            (J::Array(x), J::Array(y)) if x.len() == y.len() => pairs.extend(x.iter().zip(y)),
            (J::Object(x), J::Object(y)) if x.len() == y.len() => {
                for (k, v) in x {
                    match y.get(k) {
                        Some(w) => pairs.push((v, w)),
                        None => return false,
                    }
                }
            }
            (J::Array(_) | J::Object(_), _) | (_, J::Array(_) | J::Object(_)) => return false,
            (a, b) if a != b => return false,
            _ => {}
        }
    }
    true
}

/// An object of `members`, their values moved in: `serde_json::json!` copies a value it is given
/// through its serializer, a frame per level.
pub fn object<const N: usize>(members: [(&str, J); N]) -> J {
    J::Object(members.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// A JSON value that drops a level at a time ([`drop_json`]) and serializes through [`grow`]
/// ([`Ser`]): the type of a description's member whose depth is the input's.
#[derive(Debug, Default)]
pub struct Json(pub J);

impl Json {
    /// The value, which the walk keeps.
    pub fn take(mut self) -> J {
        std::mem::take(&mut self.0)
    }
}

impl Drop for Json {
    fn drop(&mut self) {
        drop_json(std::mem::take(&mut self.0));
    }
}

impl Clone for Json {
    fn clone(&self) -> Json {
        Json(clone_json(&self.0))
    }
}

impl serde::Serialize for Json {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Ser(&self.0).serialize(s)
    }
}

impl std::ops::Deref for Json {
    type Target = J;
    fn deref(&self) -> &J {
        &self.0
    }
}

/// Values a walk gathers before it moves them into an array ([`Values::take`]): should it stop
/// first (a rejection it recovers from, a bound it gives up at), they drop a level at a time.
#[derive(Debug, Default)]
pub struct Values(pub Vec<J>);

impl Values {
    /// The values, which the walk keeps.
    pub fn take(mut self) -> Vec<J> {
        std::mem::take(&mut self.0)
    }
}

impl Drop for Values {
    fn drop(&mut self) {
        for v in self.0.drain(..) {
            drop_json(v);
        }
    }
}

impl std::ops::Deref for Values {
    type Target = Vec<J>;
    fn deref(&self) -> &Vec<J> {
        &self.0
    }
}

impl std::ops::DerefMut for Values {
    fn deref_mut(&mut self) -> &mut Vec<J> {
        &mut self.0
    }
}

/// An object's members a walk gathers before it moves them into the object
/// ([`Members::take`]): should it stop first, they drop a level at a time.
#[derive(Debug, Default)]
pub struct Members(pub serde_json::Map<String, J>);

impl Members {
    /// The members, which the walk keeps.
    pub fn take(mut self) -> serde_json::Map<String, J> {
        std::mem::take(&mut self.0)
    }
}

impl Drop for Members {
    fn drop(&mut self) {
        drop_json(J::Object(std::mem::take(&mut self.0)));
    }
}

impl std::ops::Deref for Members {
    type Target = serde_json::Map<String, J>;
    fn deref(&self) -> &serde_json::Map<String, J> {
        &self.0
    }
}

impl std::ops::DerefMut for Members {
    fn deref_mut(&mut self) -> &mut serde_json::Map<String, J> {
        &mut self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value as deep as `n` levels of arrays, with a member at the bottom.
    fn nested(n: usize) -> J {
        let mut v = serde_json::json!({"a": [1, "b"]});
        for _ in 0..n {
            v = J::Array(vec![v]);
        }
        v
    }

    /// A deep value is written, copied, compared and dropped as serde_json does a shallow one,
    /// on a thread with a small stack.
    #[test]
    fn a_deep_value_is_written_copied_and_dropped_a_level_at_a_time() {
        std::thread::Builder::new().stack_size(2 << 20).spawn(|| {
            let shallow = nested(3);
            assert_eq!(to_text(&shallow), serde_json::to_string(&shallow).unwrap());
            assert_eq!(clone_json(&shallow), shallow);
            let deep = Json(nested(20_000));
            let text = to_text(&deep);
            assert!(text == format!(r#"{}{{"a":[1,"b"]}}{}"#, "[".repeat(20_000), "]".repeat(20_000)));
            let copy = deep.clone();
            drop(deep);
            assert_eq!(to_text(&copy), text);
            drop(copy);
            let deep = nested(20_000);
            let value = serde_json::to_value(Ser(&deep)).unwrap();
            drop_json(deep);
            drop_json(value);
        }).unwrap().join().unwrap();
    }

    /// Text is read into the value serde_json reads from it, as deep as it nests: numbers keep their
    /// literal, a repeated member keeps its last value (the earlier one, however deep, dropped).
    #[test]
    fn text_is_read_as_serde_json_reads_it_as_deep_as_it_nests() {
        std::thread::Builder::new().stack_size(2 << 20).spawn(|| {
            for text in [r#"{"a": [1, -2, 3.25, 1e400, 12345678901234567890123, "b\u00e9", null, true, {}], "c": {"d": []}}"#,
                         r#"{"a": 1, "a": 2}"#, "[]", "0.1", r#""x""#, "[[[[{\"z\": false}]]]]"] {
                assert_eq!(from_str(text).unwrap(), serde_json::from_str::<J>(text).unwrap(), "{text}");
            }
            assert_eq!(from_str(r#"{"a": 1, "a": 2}"#).unwrap(), serde_json::json!({"a": 2}));
            assert_eq!(to_text(&from_str("1e400").unwrap()), serde_json::from_str::<J>("1e400").unwrap().to_string());
            let text = format!(r#"{}{{"a":[1,"b"]}}{}"#, "[".repeat(20_000), "]".repeat(20_000));
            let v = from_slice(text.as_bytes()).unwrap();
            assert_eq!(to_text(&v), text);
            drop_json(v);
            // a repeated member whose earlier value is as deep: the later one kept
            let text = format!(r#"{{"a":{}0{},"a":1}}"#, "[".repeat(20_000), "]".repeat(20_000));
            assert_eq!(from_str(&text).unwrap(), serde_json::json!({"a": 1}));
        }).unwrap().join().unwrap();
    }

    /// Values compare as serde_json compares them, as deep as they nest, on a thread with a small
    /// stack.
    #[test]
    fn values_compare_as_serde_json_compares_them() {
        std::thread::Builder::new().stack_size(2 << 20).spawn(|| {
            use serde_json::json;
            let values = [json!(null), json!(1), json!(1.0), json!("a"), json!([1, 2]), json!([2, 1]), json!([1]),
                          json!({"a": 1, "b": [2]}), json!({"b": [2], "a": 1}), json!({"a": 1}), json!({"a": 1, "c": [2]}),
                          json!({"a": [1, 2]}), json!([{"a": 1}])];
            for a in &values {
                for b in &values {
                    assert_eq!(eq_json(a, b), a == b, "{a} {b}");
                }
            }
            let (x, y, z) = (nested(20_000), nested(20_000), nested(19_999));
            assert!(eq_json(&x, &y) && !eq_json(&x, &z));
            for v in [x, y, z] {
                drop_json(v);
            }
        }).unwrap().join().unwrap();
    }

    /// Text that is not one JSON value is refused.
    #[test]
    fn text_that_is_not_json_is_refused() {
        assert!(from_str(r#"{"a": }"#).is_err());
    }

    /// Text past its one JSON value is refused.
    #[test]
    fn text_past_its_value_is_refused() {
        assert!(from_str("[1] 2").is_err());
    }

    /// Deep values a walk holds when it stops early drop a level at a time, on a thread with a
    /// small stack.
    #[test]
    fn deep_values_held_by_a_walk_drop_a_level_at_a_time() {
        std::thread::Builder::new().stack_size(2 << 20).spawn(|| {
            let mut values = Values::default();
            values.push(nested(50_000));
            values.push(nested(50_000));
            drop(values);
            let mut members = Members::default();
            members.insert("a".into(), nested(50_000));
            drop(members);
            let mut kept = Values::default();
            kept.push(nested(3));
            assert_eq!(kept.take(), vec![nested(3)]);
        }).unwrap().join().unwrap();
    }
}
