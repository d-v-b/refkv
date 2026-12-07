//! The Zarr v3 data type of a stored array's type (spec/stored-array.md §2.6
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>), as refkv's
//! convention presents it: the IR names no data type, and this is where its types become Zarr's.
//! A projection that presents a type otherwise says so in its own code.

use crate::error::{Error, Res};
use crate::infra::deep::{clone_json, drop_json, eq_json, grow, object};
use crate::stored_type::{Encoding, FloatFormat, Logical, Order, StoredType};
use serde_json::{json, Map, Value as J};

/// A presented data type: the Zarr data type, the element's size in bytes, its `bytes` codec's
/// byte order (Some(true) little-endian, Some(false) big-endian, None for none), the trailing
/// axis of bytes it is presented with, and its fill value, the type's zero. A structure's data type
/// and fill value nest as deep as its type: they are copied, compared and dropped a level at a
/// time (a value is taken out with `std::mem::take`).
#[derive(Debug)]
pub struct Dtype {
    pub zarr: J,
    pub item: u64,
    pub little: Option<bool>,
    pub trailing: Option<u64>,
    pub fill: J,
}

impl Dtype {
    /// Its Zarr data type, moved out.
    pub fn take_zarr(mut self) -> J {
        std::mem::take(&mut self.zarr)
    }
}

impl Clone for Dtype {
    fn clone(&self) -> Dtype {
        Dtype { zarr: clone_json(&self.zarr), item: self.item, little: self.little, trailing: self.trailing, fill: clone_json(&self.fill) }
    }
}

impl PartialEq for Dtype {
    fn eq(&self, other: &Dtype) -> bool {
        (self.item, self.little, self.trailing) == (other.item, other.little, other.trailing)
            && eq_json(&self.zarr, &other.zarr)
            && eq_json(&self.fill, &other.fill)
    }
}

impl Drop for Dtype {
    fn drop(&mut self) {
        drop_json(std::mem::take(&mut self.zarr));
        drop_json(std::mem::take(&mut self.fill));
    }
}

/// `t`'s presented data type: a boolean, `bool`; an integer of 8, 16, 32 or 64 bits, `int<n>` or
/// `uint<n>`; an enumeration, its integer's (its names are not presented); a binary float of 16,
/// 32 or 64 bits, `float<n>`; a complex number of two binary32 or binary64, `complex64` or
/// `complex128`; an instant or a duration, NumPy's `datetime64` or `timedelta64`; a UTF-32
/// string, `fixed_length_utf32`; bytes, or a string over bytes, `uint8` with a trailing axis of
/// their size; a structure of named members that, in offset order, are packed from its start
/// and to its end, in one byte order, none of them bytes, `struct`, its fields in offset order.
/// Any other is a problem. A structure's members' types are presented a level at a time, each
/// moved into the structure's.
pub fn of(t: &StoredType) -> Res<Dtype> {
    grow(|| of_level(t))
}

/// [`of`], a level of it.
fn of_level(t: &StoredType) -> Res<Dtype> {
    let item = t.bytes().ok_or_else(|| Error::rejected("a type not of whole bytes"))?;
    let little = |o: Option<Order>| o.map(|o| o == Order::Little);
    let simple = |zarr: J, order: Option<Order>, fill: J| Ok(Dtype { zarr, item, little: little(order), trailing: None, fill });
    match t {
        StoredType::Int { bits: bits @ (8 | 16 | 32 | 64), signed, order } => {
            simple(json!(format!("{}int{bits}", if *signed { "" } else { "u" })), *order, json!(0))
        }
        StoredType::Float { format, order } => simple(json!(float(*format)), Some(*order), json!(0)),
        StoredType::Bytes { size } => Ok(Dtype { zarr: json!("uint8"), item, little: None, trailing: Some(*size), fill: json!(0) }),
        StoredType::Struct { size, members } => {
            if members.is_empty() {
                return Err(Error::rejected("a structure of no members"));
            }
            let mut members: Vec<_> = members.iter().collect();
            members.sort_by_key(|m| m.offset);
            let (mut fields, mut fill, mut at, mut order) = (Vec::new(), Map::new(), 0u64, None);
            for m in members {
                if m.name.is_empty() {
                    return Err(Error::rejected("a member of no name"));
                }
                if m.offset != at {
                    return Err(Error::rejected(format!("the member {:?} is not packed", m.name)));
                }
                let mut d = of(&m.of)?;
                if d.trailing.is_some() {
                    return Err(Error::rejected(format!("the member {:?} is bytes", m.name)));
                }
                if let Some(o) = m.of.order() {
                    if order.is_some_and(|x| x != o) {
                        return Err(Error::rejected("fields of two byte orders"));
                    }
                    order = Some(o);
                }
                at = at.checked_add(d.item).ok_or_else(|| Error::rejected("a structure past 2^64 bytes"))?;
                fields.push(object([("name", json!(m.name)), ("data_type", std::mem::take(&mut d.zarr))]));
                fill.insert(m.name.clone(), std::mem::take(&mut d.fill));
            }
            if at != *size {
                return Err(Error::rejected("a structure with padding at its end"));
            }
            simple(object([("name", json!("struct")), ("configuration", object([("fields", J::Array(fields))]))]), order, J::Object(fill))
        }
        StoredType::Logical { logical, storage } => match (logical, &**storage) {
            (Logical::Bool, _) => simple(json!("bool"), None, json!(false)),
            (Logical::Complex, StoredType::Array { of, .. }) => match **of {
                StoredType::Float { format: FloatFormat::Binary32, order } => simple(json!("complex64"), Some(order), json!([0, 0])),
                StoredType::Float { format: FloatFormat::Binary64, order } => simple(json!("complex128"), Some(order), json!([0, 0])),
                _ => Err(Error::rejected("a complex number of no Zarr data type")),
            },
            (Logical::Instant { unit, count } | Logical::Duration { unit, count }, s) => {
                let name = if matches!(logical, Logical::Instant { .. }) { "numpy.datetime64" } else { "numpy.timedelta64" };
                simple(json!({"name": name, "configuration": {"unit": unit, "scale_factor": count}}), s.order(), json!(0))
            }
            (Logical::String { encoding: Some(Encoding::Utf32), .. }, s) => {
                simple(json!({"name": "fixed_length_utf32", "configuration": {"length_bytes": item}}), s.order(), json!(""))
            }
            (Logical::String { .. }, StoredType::Bytes { size }) => {
                Ok(Dtype { zarr: json!("uint8"), item, little: None, trailing: Some(*size), fill: json!(0) })
            }
            (Logical::Enum { .. }, s @ StoredType::Int { .. }) => of(s),
            _ => Err(Error::rejected("a logical type of no Zarr data type")),
        },
        _ => Err(Error::rejected("a type of no Zarr data type")),
    }
}

fn float(f: FloatFormat) -> &'static str {
    match f {
        FloatFormat::Binary16 => "float16",
        FloatFormat::Binary32 => "float32",
        FloatFormat::Binary64 => "float64",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::npy::header::{dtype, Lit};
    use crate::stored_type::{End, EnumMember, Member};

    fn int(bits: u64, signed: bool, order: Option<Order>) -> StoredType {
        StoredType::Int { bits, signed, order }
    }

    fn member(name: &str, offset: u64, of: StoredType) -> Member {
        Member { name: name.into(), offset, of }
    }

    /// A structure far deeper than any default bound lets a source's nest is presented, its data
    /// type and fill value nested as deep, and copied, compared and dropped, on a thread with a
    /// small stack.
    #[test]
    fn a_deep_structure_is_presented_a_level_at_a_time() {
        std::thread::Builder::new().stack_size(2 << 20).spawn(|| {
            let n = 5_000;
            let mut t = int(8, false, None);
            for _ in 0..n {
                t = StoredType::Struct { size: 1, members: vec![member("a", 0, t)] };
            }
            let d = of(&t).unwrap();
            assert_eq!((d.item, d.little, d.trailing), (1, None, None));
            let text = crate::infra::deep::to_text(&d.zarr);
            assert_eq!(text.matches(r#"{"name":"struct","configuration":{"fields":[{"name":"a","data_type":"#).count(), n);
            assert_eq!(crate::infra::deep::to_text(&d.fill), format!("{}0{}", r#"{"a":"#.repeat(n), "}".repeat(n)));
            let copy = d.clone();
            assert!(copy == d);
            let zarr = copy.take_zarr();
            assert_eq!(crate::infra::deep::to_text(&zarr), text);
            drop_json(zarr);
            drop(d);
        }).unwrap().join().unwrap();
    }

    fn refused(t: StoredType) -> String {
        of(&t).unwrap_err().to_string()
    }

    /// Each type NPY presents, as NPY's header gives it: its Zarr data type, element size, byte
    /// order, trailing axis and fill value.
    #[test]
    fn presents_npy_types() {
        let s = |x: &str| Lit::Str(x.into());
        let cases: Vec<(Lit, J, u64, Option<bool>, Option<u64>, J)> = vec![
            (s("|b1"), json!("bool"), 1, None, None, json!(false)),
            (s("<i1"), json!("int8"), 1, None, None, json!(0)),
            (s(">u2"), json!("uint16"), 2, Some(false), None, json!(0)),
            (s("<f8"), json!("float64"), 8, Some(true), None, json!(0)),
            (s(">c16"), json!("complex128"), 16, Some(false), None, json!([0, 0])),
            (s("<M8[ns]"), json!({"name": "numpy.datetime64", "configuration": {"unit": "ns", "scale_factor": 1}}), 8, Some(true), None, json!(0)),
            (s(">m8[10s]"), json!({"name": "numpy.timedelta64", "configuration": {"unit": "s", "scale_factor": 10}}), 8, Some(false), None, json!(0)),
            (s("<U3"), json!({"name": "fixed_length_utf32", "configuration": {"length_bytes": 12}}), 12, Some(true), None, json!("")),
            (s("|S5"), json!("uint8"), 5, None, Some(5), json!(0)),
            (s("|V2"), json!("uint8"), 2, None, Some(2), json!(0)),
            (Lit::List(vec![
                Lit::Tuple(vec![s("x"), s(">f4")]),
                Lit::Tuple(vec![s("y"), Lit::List(vec![Lit::Tuple(vec![s("z"), s("|u1")])])]),
            ]),
             json!({"name": "struct", "configuration": {"fields": [{"name": "x", "data_type": "float32"}, {"name": "y", "data_type": {"name": "struct", "configuration": {"fields": [{"name": "z", "data_type": "uint8"}]}}}]}}),
             5, Some(false), None, json!({"x": 0, "y": {"z": 0}})),
        ];
        for (descr, zarr, item, little, trailing, fill) in cases {
            let t = dtype(crate::rules::of("npy"), &descr).unwrap();
            assert_eq!(of(&t).unwrap(), Dtype { zarr, item, little, trailing, fill }, "{descr:?}");
        }
    }

    /// Types NPY does not give: an enumeration, its integer's; a bool over a signed byte; strings
    /// over bytes of an encoding; a structure whose members are listed out of offset order, its
    /// fields in offset order; one of members all a byte, of no byte order.
    #[test]
    fn presents_other_types() {
        let le = Some(Order::Little);
        let over = |logical, storage| StoredType::Logical { logical, storage: Box::new(storage) };
        let string = |encoding, end| over(Logical::String { encoding: Some(encoding), end }, StoredType::Bytes { size: 4 });
        let cases: Vec<(StoredType, J, u64, Option<bool>, Option<u64>, J)> = vec![
            (over(Logical::Enum { members: vec![EnumMember { name: "A".into(), value: 3 }] }, int(16, true, le)), json!("int16"), 2, Some(true), None, json!(0)),
            (over(Logical::Bool, int(8, true, None)), json!("bool"), 1, None, None, json!(false)),
            (string(Encoding::Ascii, End::SpacePadded), json!("uint8"), 4, None, Some(4), json!(0)),
            (string(Encoding::Utf8, End::NullTerminated), json!("uint8"), 4, None, Some(4), json!(0)),
            (StoredType::Struct { size: 3, members: vec![member("b", 2, int(8, false, None)), member("a", 0, int(16, false, Some(Order::Big)))] },
             json!({"name": "struct", "configuration": {"fields": [{"name": "a", "data_type": "uint16"}, {"name": "b", "data_type": "uint8"}]}}),
             3, Some(false), None, json!({"a": 0, "b": 0})),
            (StoredType::Struct { size: 1, members: vec![member("a", 0, int(8, true, None))] },
             json!({"name": "struct", "configuration": {"fields": [{"name": "a", "data_type": "int8"}]}}), 1, None, None, json!({"a": 0})),
        ];
        for (t, zarr, item, little, trailing, fill) in cases {
            assert_eq!(of(&t).unwrap(), Dtype { zarr, item, little, trailing, fill }, "{t:?}");
        }
    }

    #[test]
    fn refuses_a_structure_of_no_members() {
        assert_eq!(refused(StoredType::Struct { size: 0, members: vec![] }), "a structure of no members");
    }

    #[test]
    fn refuses_a_member_of_no_name() {
        let t = StoredType::Struct { size: 1, members: vec![member("", 0, int(8, false, None))] };
        assert_eq!(refused(t), "a member of no name");
    }

    #[test]
    fn refuses_a_type_not_of_whole_bytes() {
        assert_eq!(refused(int(4, false, None)), "a type not of whole bytes");
    }

    #[test]
    fn refuses_an_integer_of_no_zarr_size() {
        assert_eq!(refused(int(24, true, Some(Order::Little))), "a type of no Zarr data type");
    }

    #[test]
    fn refuses_a_member_not_packed() {
        let t = StoredType::Struct { size: 8, members: vec![member("a", 4, int(32, true, Some(Order::Little)))] };
        assert_eq!(refused(t), "the member \"a\" is not packed");
    }

    #[test]
    fn refuses_a_member_of_bytes() {
        let t = StoredType::Struct { size: 2, members: vec![member("a", 0, StoredType::Bytes { size: 2 })] };
        assert_eq!(refused(t), "the member \"a\" is bytes");
    }

    #[test]
    fn refuses_members_of_two_byte_orders() {
        let t = StoredType::Struct { size: 4, members: vec![member("a", 0, int(16, true, Some(Order::Little))), member("b", 2, int(16, true, Some(Order::Big)))] };
        assert_eq!(refused(t), "fields of two byte orders");
    }

    #[test]
    fn refuses_padding_at_a_structures_end() {
        let t = StoredType::Struct { size: 4, members: vec![member("a", 0, int(16, true, Some(Order::Little)))] };
        assert_eq!(refused(t), "a structure with padding at its end");
    }

    #[test]
    fn refuses_a_complex_number_of_integers() {
        let t = StoredType::Logical { logical: Logical::Complex, storage: Box::new(StoredType::Array { shape: vec![2], of: Box::new(int(16, true, Some(Order::Little))) }) };
        assert_eq!(refused(t), "a complex number of no Zarr data type");
    }

    #[test]
    fn refuses_a_string_of_no_encoding_over_code_units() {
        let t = StoredType::Logical {
            logical: Logical::String { encoding: None, end: End::NullPadded },
            storage: Box::new(StoredType::Array { shape: vec![2], of: Box::new(int(16, false, Some(Order::Little))) }),
        };
        assert_eq!(refused(t), "a logical type of no Zarr data type");
    }

    #[test]
    fn refuses_an_array() {
        assert_eq!(refused(StoredType::Array { shape: vec![2], of: Box::new(int(8, false, None)) }), "a type of no Zarr data type");
    }
}
