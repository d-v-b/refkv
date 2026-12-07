//! What a stored array's elements are, as they come out of a chain (spec/stored-array.md §2.6
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>): a
//! primitive type, how an element's bytes lie, and over it, where the source says so, a logical
//! type, what those bytes mean, as Arrow lays a logical type over a physical one. The IR's own
//! model: it names no output's data types, and an output's projection maps it to its own.

use crate::infra::deep::{grow, object};
use serde_json::{Value as J, json};

/// The units of an instant or a duration, NumPy's datetime units.
pub const UNITS: &[&str] = &["Y", "M", "W", "D", "h", "m", "s", "ms", "us", "ns", "ps", "fs", "as"];

/// The order of a multi-byte number's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Order {
    Little,
    Big,
}

impl Order {
    /// Little-endian where `little`, else big-endian.
    pub fn from_little(little: bool) -> Order {
        if little { Order::Little } else { Order::Big }
    }

    pub fn name(self) -> &'static str {
        match self {
            Order::Little => "little",
            Order::Big => "big",
        }
    }
}

/// A floating-point format, by its standard's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatFormat {
    /// IEEE 754 binary16
    Binary16,
    /// IEEE 754 binary32
    Binary32,
    /// IEEE 754 binary64
    Binary64,
}

impl FloatFormat {
    /// The format of `bits` bits; None for a width the IR models no float of.
    pub fn from_bits(bits: u64) -> Option<FloatFormat> {
        match bits {
            16 => Some(FloatFormat::Binary16),
            32 => Some(FloatFormat::Binary32),
            64 => Some(FloatFormat::Binary64),
            _ => None,
        }
    }

    pub fn bits(self) -> u64 {
        match self {
            FloatFormat::Binary16 => 16,
            FloatFormat::Binary32 => 32,
            FloatFormat::Binary64 => 64,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            FloatFormat::Binary16 => "binary16",
            FloatFormat::Binary32 => "binary32",
            FloatFormat::Binary64 => "binary64",
        }
    }
}

/// How a string's characters end within its fixed width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    /// the characters, then zeros to the width: the first zero character ends them
    NullPadded,
    /// the characters, then a zero character, unless they fill the width; what follows the zero
    /// is not of the string
    NullTerminated,
    /// the characters, then spaces to the width: trailing spaces are not of the string
    SpacePadded,
}

impl End {
    pub fn name(self) -> &'static str {
        match self {
            End::NullPadded => "null_padded",
            End::NullTerminated => "null_terminated",
            End::SpacePadded => "space_padded",
        }
    }
}

/// A string's character encoding: None, bytes of no encoding the source declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Encoding {
    /// ASCII, one byte a character
    Ascii,
    /// UTF-8
    Utf8,
    /// UTF-32, one code unit of 32 bits a character
    Utf32,
}

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Ascii => "ascii",
            Encoding::Utf8 => "utf8",
            Encoding::Utf32 => "utf32",
        }
    }
}

/// One named value of an enumeration.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnumMember {
    pub name: String,
    pub value: i128,
}

/// What an element's bytes mean, where the source says more than its primitive type does.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Logical {
    /// a truth value: 0 false, any other true; over an integer of 8 bits
    Bool,
    /// a complex number: over an array of 2, its real part, then its imaginary part
    Complex,
    /// a string of a fixed width: over bytes (no encoding, ASCII or UTF-8), or an array of code
    /// units (UTF-32)
    String { encoding: Option<Encoding>, end: End },
    /// one of named values: over an integer of at most 64 bits, each value of its range, no name
    /// twice; a value no member names is still the integer's
    Enum { members: Vec<EnumMember> },
    /// a point in time: `count` `unit`s from 1970-01-01T00:00:00 UTC, the integer's least
    /// value none (NumPy's NaT); over a signed integer of 64 bits
    Instant { unit: String, count: u64 },
    /// a length of time: `count` `unit`s, the integer's least value none; over a signed integer
    /// of 64 bits
    Duration { unit: String, count: u64 },
}

/// One member of a structure: its name, its offset in bytes from the structure's start, and its
/// type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Member {
    pub name: String,
    pub offset: u64,
    pub of: StoredType,
}

/// A stored array's element type (spec/stored-array.md §2.6
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>). Its types
/// nest as deep as the source's (an HDF5 datatype's, as deep as the caller's
/// `hdf5.max_datatype_depth`): it is copied, compared, hashed and written a level at a time through
/// [`grow`], and dropped a level at a time, as each of its walks below is.
pub enum StoredType {
    /// an integer of `bits` bits, two's complement where `signed`; `order` for more than 8 bits of
    /// whole bytes (one not of whole bytes packs most significant bit first, as the description's
    /// `item_bits` say)
    Int { bits: u64, signed: bool, order: Option<Order> },
    /// a floating-point number; `order` always (each format has more than 8 bits)
    Float { format: FloatFormat, order: Order },
    /// `size` bytes the IR gives no structure
    Bytes { size: u64 },
    /// members at offsets within `size` bytes; bytes no member covers are padding
    Struct { size: u64, members: Vec<Member> },
    /// a fixed array of elements of one type, its axes the slowest-varying first, in C order
    Array { shape: Vec<u64>, of: Box<StoredType> },
    /// `logical` over `storage`
    Logical { logical: Logical, storage: Box<StoredType> },
}

impl Clone for StoredType {
    fn clone(&self) -> StoredType {
        grow(|| match self {
            StoredType::Int { bits, signed, order } => StoredType::Int { bits: *bits, signed: *signed, order: *order },
            StoredType::Float { format, order } => StoredType::Float { format: *format, order: *order },
            StoredType::Bytes { size } => StoredType::Bytes { size: *size },
            StoredType::Struct { size, members } => StoredType::Struct { size: *size, members: members.clone() },
            StoredType::Array { shape, of } => StoredType::Array { shape: shape.clone(), of: of.clone() },
            StoredType::Logical { logical, storage } => StoredType::Logical { logical: logical.clone(), storage: storage.clone() },
        })
    }
}

impl PartialEq for StoredType {
    fn eq(&self, other: &StoredType) -> bool {
        grow(|| match (self, other) {
            (StoredType::Int { bits: a, signed: b, order: c }, StoredType::Int { bits: x, signed: y, order: z }) => a == x && b == y && c == z,
            (StoredType::Float { format: a, order: b }, StoredType::Float { format: x, order: y }) => a == x && b == y,
            (StoredType::Bytes { size: a }, StoredType::Bytes { size: x }) => a == x,
            (StoredType::Struct { size: a, members: b }, StoredType::Struct { size: x, members: y }) => a == x && b == y,
            (StoredType::Array { shape: a, of: b }, StoredType::Array { shape: x, of: y }) => a == x && b == y,
            (StoredType::Logical { logical: a, storage: b }, StoredType::Logical { logical: x, storage: y }) => a == x && b == y,
            _ => false,
        })
    }
}

impl Eq for StoredType {}

impl std::hash::Hash for StoredType {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        grow(|| {
            std::mem::discriminant(self).hash(h);
            match self {
                StoredType::Int { bits, signed, order } => (bits, signed, order).hash(h),
                StoredType::Float { format, order } => (format, order).hash(h),
                StoredType::Bytes { size } => size.hash(h),
                StoredType::Struct { size, members } => (size, members).hash(h),
                StoredType::Array { shape, of } => (shape, of).hash(h),
                StoredType::Logical { logical, storage } => (logical, storage).hash(h),
            }
        })
    }
}

impl std::fmt::Debug for StoredType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        grow(|| match self {
            StoredType::Int { bits, signed, order } => f.debug_struct("Int").field("bits", bits).field("signed", signed).field("order", order).finish(),
            StoredType::Float { format, order } => f.debug_struct("Float").field("format", format).field("order", order).finish(),
            StoredType::Bytes { size } => f.debug_struct("Bytes").field("size", size).finish(),
            StoredType::Struct { size, members } => f.debug_struct("Struct").field("size", size).field("members", members).finish(),
            StoredType::Array { shape, of } => f.debug_struct("Array").field("shape", shape).field("of", of).finish(),
            StoredType::Logical { logical, storage } => f.debug_struct("Logical").field("logical", logical).field("storage", storage).finish(),
        })
    }
}

impl Drop for StoredType {
    /// Its parts moved into a list on the heap first, and each part's in turn: a type nested
    /// `n` deep drops in one frame, not `n`.
    fn drop(&mut self) {
        let mut parts = Vec::new();
        take_parts(self, &mut parts);
        while let Some(mut t) = parts.pop() {
            take_parts(&mut t, &mut parts);
        }
    }
}

/// Moves the types `t` is made of into `into`, leaving it none.
fn take_parts(t: &mut StoredType, into: &mut Vec<StoredType>) {
    match t {
        StoredType::Struct { members, .. } => into.extend(std::mem::take(members).into_iter().map(|m| m.of)),
        StoredType::Array { of: part, .. } | StoredType::Logical { storage: part, .. } => {
            into.push(std::mem::replace(&mut **part, StoredType::Bytes { size: 0 }));
        }
        StoredType::Int { .. } | StoredType::Float { .. } | StoredType::Bytes { .. } => {}
    }
}

impl StoredType {
    /// An integer of `bits` bits, its bytes in `order` where it is of more than 8 bits of whole
    /// bytes, which have one, and with no order otherwise; None where it needs an order and `order`
    /// is None.
    pub fn int(bits: u64, signed: bool, order: Option<Order>) -> Option<StoredType> {
        let ordered = bits > 8 && bits % 8 == 0;
        Some(StoredType::Int { bits, signed, order: if ordered { Some(order?) } else { None } })
    }

    /// A float of `bits` bits, its bytes in `order`; None for a width [`FloatFormat::from_bits`]
    /// has no format of.
    pub fn float(bits: u64, order: Order) -> Option<StoredType> {
        Some(StoredType::Float { format: FloatFormat::from_bits(bits)?, order })
    }

    /// The bits of one element; None past 2^64.
    pub fn bits(&self) -> Option<u64> {
        grow(|| {
            match self {
                StoredType::Int { bits, .. } => Some(*bits),
                StoredType::Float { format, .. } => Some(format.bits()),
                StoredType::Bytes { size } | StoredType::Struct { size, .. } => size.checked_mul(8),
                StoredType::Array { shape, of } => shape.iter().try_fold(of.bits()?, |acc, &n| acc.checked_mul(n)),
                StoredType::Logical { storage, .. } => storage.bits(),
            }
        })
    }

    /// The bytes of one element, where it is of whole bytes; None past 2^64, or for a part not of
    /// whole bytes.
    pub fn bytes(&self) -> Option<u64> {
        grow(|| {
            match self {
                StoredType::Int { bits, .. } => (bits % 8 == 0).then_some(bits / 8),
                StoredType::Float { format, .. } => Some(format.bits() / 8),
                StoredType::Bytes { size } | StoredType::Struct { size, .. } => Some(*size),
                StoredType::Array { shape, of } => shape.iter().try_fold(of.bytes()?, |acc, &n| acc.checked_mul(n)),
                StoredType::Logical { storage, .. } => storage.bytes(),
            }
        })
    }

    /// The byte order of its first number of more than 8 bits, in member and storage order; None
    /// where it has none.
    pub fn order(&self) -> Option<Order> {
        grow(|| {
            match self {
                StoredType::Int { order, .. } => *order,
                StoredType::Float { order, .. } => Some(*order),
                StoredType::Bytes { .. } => None,
                StoredType::Struct { members, .. } => members.iter().find_map(|m| m.of.order()),
                StoredType::Array { of, .. } => of.order(),
                StoredType::Logical { storage, .. } => storage.order(),
            }
        })
    }

    /// The types it is made of, itself included.
    pub fn count(&self) -> u64 {
        grow(|| {
            1 + match self {
                StoredType::Int { .. } | StoredType::Float { .. } | StoredType::Bytes { .. } => 0,
                StoredType::Struct { members, .. } => members.iter().map(|m| m.of.count()).sum(),
                StoredType::Array { of, .. } => of.count(),
                StoredType::Logical { logical: Logical::Enum { members }, storage } => members.len() as u64 + storage.count(),
                StoredType::Logical { storage, .. } => storage.count(),
            }
        })
    }

    /// A structure's size and members, moved out of it; Err(itself) for any other type. (It drops a
    /// level at a time, so its parts move out through this, not a pattern.)
    pub fn into_struct(mut self) -> Result<(u64, Vec<Member>), StoredType> {
        if let StoredType::Struct { size, members } = &mut self {
            return Ok((*size, std::mem::take(members)));
        }
        Err(self)
    }

    /// The `kind` of its JSON form ([`StoredType::to_json`]).
    pub fn kind(&self) -> &'static str {
        match self {
            StoredType::Int { .. } => "int",
            StoredType::Float { .. } => "float",
            StoredType::Bytes { .. } => "bytes",
            StoredType::Struct { .. } => "struct",
            StoredType::Array { .. } => "array",
            StoredType::Logical { logical, .. } => match logical {
                Logical::Bool => "bool",
                Logical::Complex => "complex",
                Logical::String { .. } => "string",
                Logical::Enum { .. } => "enum",
                Logical::Instant { .. } => "instant",
                Logical::Duration { .. } => "duration",
            },
        }
    }

    /// Its JSON form (spec/stored-array.md §2.6
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>), each
    /// part's form moved into its own, not copied.
    pub fn to_json(&self) -> J {
        grow(|| {
            match self {
                StoredType::Int { bits, signed, order } => {
                    json!({"kind": "int", "bits": bits, "signed": signed, "order": order.map(Order::name)})
                }
                StoredType::Float { format, order } => json!({"kind": "float", "format": format.name(), "order": order.name()}),
                StoredType::Bytes { size } => json!({"kind": "bytes", "size": size}),
                StoredType::Struct { size, members } => object([
                    ("kind", json!("struct")),
                    ("size", json!(size)),
                    ("members", J::Array(members.iter().map(|m| object([("name", json!(m.name)), ("offset", json!(m.offset)), ("type", m.of.to_json())])).collect())),
                ]),
                StoredType::Array { shape, of } => object([("kind", json!("array")), ("shape", json!(shape)), ("of", of.to_json())]),
                StoredType::Logical { logical, storage } => {
                    let mut j = match logical {
                        Logical::Bool => json!({"kind": "bool"}),
                        Logical::Complex => json!({"kind": "complex"}),
                        Logical::String { encoding, end } => json!({"kind": "string", "encoding": encoding.map(Encoding::name), "end": end.name()}),
                        Logical::Enum { members } => json!({
                            "kind": "enum",
                            "members": members.iter().map(|m| json!({"name": m.name, "value": value_json(m.value)})).collect::<Vec<J>>(),
                        }),
                        Logical::Instant { unit, count } => json!({"kind": "instant", "unit": unit, "count": count}),
                        Logical::Duration { unit, count } => json!({"kind": "duration", "unit": unit, "count": count}),
                    };
                    j["storage"] = storage.to_json();
                    j
                }
            }
        })
    }

    /// The compact text of its JSON form ([`StoredType::to_json`]), written and dropped a level at a
    /// time: the form is as deep as the type.
    pub fn to_text(&self) -> String {
        let j = self.to_json();
        let text = crate::infra::deep::to_text(&j);
        crate::infra::deep::drop_json(j);
        text
    }

    /// The problem, if any, with the type (spec/stored-array.md §5.1
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#51-each-description>): an
    /// integer of no bits, or of more than 8 bits of whole bytes without a byte order, or of any
    /// other with one; a structure with two members of one name, or whose member passes its end;
    /// an array of no axes; a logical type over a storage it does not take, a time of no count or
    /// of a unit not NumPy's, or an enumeration with two members of one name or a value out of its
    /// integer's range.
    pub fn problem(&self) -> Option<String> {
        grow(|| {
            match self {
                StoredType::Int { bits: 0, .. } => Some("an integer of no bits".into()),
                StoredType::Int { bits, order, .. } if (*bits > 8 && bits % 8 == 0) != order.is_some() => {
                    Some(format!("an integer of {bits} bits {} a byte order", if order.is_some() { "with" } else { "without" }))
                }
                StoredType::Int { .. } | StoredType::Float { .. } | StoredType::Bytes { .. } => None,
                StoredType::Struct { size, members } => {
                    let mut names = std::collections::HashSet::new();
                    members.iter().find_map(|m| {
                        if !names.insert(m.name.as_str()) {
                            return Some(format!("two members named {:?}", m.name));
                        }
                        let end = m.of.bits().map(|b| b.div_ceil(8)).and_then(|b| b.checked_add(m.offset));
                        if end.is_none_or(|e| e > *size) {
                            return Some(format!("its member {:?} passes its {size} bytes", m.name));
                        }
                        m.of.problem().map(|p| format!("its member {:?}: {p}", m.name))
                    })
                }
                StoredType::Array { shape, of } => {
                    if shape.is_empty() {
                        return Some("an array of no axes".into());
                    }
                    of.problem()
                }
                StoredType::Logical { logical, storage } => {
                    let takes = match (logical, &**storage) {
                        (Logical::Bool, StoredType::Int { bits: 8, .. }) => true,
                        (Logical::Complex, StoredType::Array { shape, of }) => shape == &[2] && matches!(**of, StoredType::Float { .. } | StoredType::Int { .. }),
                        (Logical::String { encoding: None | Some(Encoding::Ascii | Encoding::Utf8), .. }, StoredType::Bytes { .. }) => true,
                        (Logical::String { encoding: Some(Encoding::Utf32), .. }, StoredType::Array { shape, of }) => {
                            shape.len() == 1 && matches!(**of, StoredType::Int { bits: 32, signed: false, .. })
                        }
                        (Logical::Instant { count, unit } | Logical::Duration { count, unit }, StoredType::Int { bits: 64, signed: true, .. }) => {
                            *count > 0 && UNITS.contains(&unit.as_str())
                        }
                        (Logical::Enum { .. }, StoredType::Int { bits: 1..=64, .. }) => true,
                        _ => false,
                    };
                    if !takes {
                        let kind = self.kind();
                        let article = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
                        return Some(format!("{article} {kind} over {}", storage.kind()));
                    }
                    if let (Logical::Enum { members }, StoredType::Int { bits, signed, .. }) = (logical, &**storage) {
                        let (least, most) = if *signed { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) };
                        let mut names = std::collections::HashSet::new();
                        let found = members.iter().find_map(|m| {
                            if !names.insert(m.name.as_str()) {
                                return Some(format!("two members named {:?}", m.name));
                            }
                            (m.value < least || m.value > most).then(|| format!("its member {:?} of {}, past its integer", m.name, m.value))
                        });
                        if found.is_some() {
                            return found;
                        }
                    }
                    storage.problem()
                }
            }
        })
    }
}

/// An enumeration value's JSON: an integer of at most 64 bits, signed or not.
fn value_json(v: i128) -> J {
    i64::try_from(v).map(J::from).or_else(|_| u64::try_from(v).map(J::from)).unwrap_or(J::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(bits: u64, signed: bool, order: Option<Order>) -> StoredType {
        StoredType::Int { bits, signed, order }
    }

    fn over(logical: Logical, storage: StoredType) -> StoredType {
        StoredType::Logical { logical, storage: Box::new(storage) }
    }

    /// Types of every kind, nested: their bits, types counted and first byte order, and no
    /// problem.
    #[test]
    fn sizes_and_counts_types() {
        let le = Some(Order::Little);
        let f32 = StoredType::Float { format: FloatFormat::Binary32, order: Order::Big };
        let utf32 = over(Logical::String { encoding: Some(Encoding::Utf32), end: End::NullPadded }, StoredType::Array { shape: vec![3], of: Box::new(int(32, false, le)) });
        let s = StoredType::Struct { size: 40, members: vec![
            Member { name: "flag".into(), offset: 0, of: over(Logical::Bool, int(8, false, None)) },
            Member { name: "z".into(), offset: 4, of: over(Logical::Complex, StoredType::Array { shape: vec![2], of: Box::new(f32.clone()) }) },
            Member { name: "t".into(), offset: 12, of: over(Logical::Instant { unit: "s".into(), count: 1 }, int(64, true, le)) },
            Member { name: "name".into(), offset: 20, of: utf32.clone() },
            Member { name: "raw".into(), offset: 32, of: StoredType::Bytes { size: 8 } },
        ] };
        let cases: Vec<(StoredType, Option<u64>, u64, Option<Order>)> = vec![
            (int(12, false, None), Some(12), 1, None),
            (int(16, false, le), Some(16), 1, le),
            (int(4, true, None), Some(4), 1, None),
            (f32.clone(), Some(32), 1, Some(Order::Big)),
            (StoredType::Bytes { size: 3 }, Some(24), 1, None),
            (utf32, Some(96), 3, le),
            (over(Logical::Duration { unit: "ns".into(), count: 10 }, int(64, true, le)), Some(64), 2, le),
            (StoredType::Array { shape: vec![2, 3], of: Box::new(f32) }, Some(192), 2, Some(Order::Big)),
            (s, Some(320), 12, Some(Order::Big)),
            (StoredType::Array { shape: vec![u64::MAX, 2], of: Box::new(int(8, false, None)) }, None, 2, None),
            (over(Logical::Bool, int(8, true, None)), Some(8), 2, None),
            (over(Logical::String { encoding: Some(Encoding::Ascii), end: End::SpacePadded }, StoredType::Bytes { size: 4 }), Some(32), 2, None),
            (over(Logical::String { encoding: Some(Encoding::Utf8), end: End::NullTerminated }, StoredType::Bytes { size: 4 }), Some(32), 2, None),
            (over(Logical::Enum { members: vec![enum_member("LOW", -128), enum_member("HIGH", 127)] }, int(8, true, None)), Some(8), 4, None),
            (over(Logical::Enum { members: vec![enum_member("MAX", u64::MAX as i128)] }, int(64, false, Some(Order::Big))), Some(64), 3, Some(Order::Big)),
        ];
        assert_eq!(StoredType::Bytes { size: u64::MAX }.bytes(), Some(u64::MAX));
        for (t, bits, count, order) in cases {
            assert_eq!((t.bits(), t.count(), t.order(), t.problem()), (bits, count, order, None), "{t:?}");
            assert_eq!(t.bytes(), bits.filter(|b| b % 8 == 0).map(|b| b / 8), "{t:?}");
        }
    }

    /// A type `n` levels deep: structures of one member and arrays of one element in turn, over a
    /// byte.
    fn nested(n: usize) -> StoredType {
        let mut t = int(8, false, None);
        for k in 0..n {
            t = if k % 2 == 0 {
                StoredType::Struct { size: 1, members: vec![Member { name: "a".into(), offset: 0, of: t }] }
            } else {
                StoredType::Array { shape: vec![1], of: Box::new(t) }
            };
        }
        t
    }

    /// A type far deeper than any default bound lets a source's nest is copied, compared, hashed,
    /// sized, checked, written and dropped as a shallow one is, on a thread with a small stack; its
    /// JSON form's members are in the order they have always been.
    #[test]
    fn a_deep_type_is_copied_compared_written_and_dropped_a_level_at_a_time() {
        std::thread::Builder::new().stack_size(2 << 20).spawn(|| {
            use std::hash::BuildHasher;
            use std::collections::hash_map::RandomState;
            let text = crate::infra::deep::to_text(&nested(2).to_json());
            assert_eq!(text, r#"{"kind":"array","shape":[1],"of":{"kind":"struct","size":1,"members":[{"name":"a","offset":0,"type":{"kind":"int","bits":8,"signed":false,"order":null}}]}}"#);
            let deep = nested(20_000);
            let copy = deep.clone();
            assert!(copy == deep && copy != nested(19_999));
            let hasher = RandomState::new();
            assert_eq!(hasher.hash_one(&copy), hasher.hash_one(&deep));
            assert_eq!((deep.bits(), deep.count(), deep.order(), deep.problem(), deep.kind()), (Some(8), 20_001, None, None, "array"));
            let j = deep.to_json();
            assert!(crate::infra::deep::to_text(&j).starts_with(r#"{"kind":"array","shape":[1],"of":{"kind":"struct""#));
            crate::infra::deep::drop_json(j);
            assert_eq!(nested(2).to_text(), text);
            assert!(deep.to_text().starts_with(r#"{"kind":"array","shape":[1],"of":{"kind":"struct""#));
            assert!(format!("{deep:?}").starts_with("Array { shape: [1], of: Struct { size: 1, members: [Member { name: \"a\""));
            drop(copy);
            drop(deep);
        }).unwrap().join().unwrap();
    }

    /// A structure's parts move out of it; any other type is given back.
    #[test]
    fn a_structures_parts_move_out_of_it() {
        let members = vec![Member { name: "a".into(), offset: 0, of: int(8, false, None) }];
        assert_eq!(StoredType::Struct { size: 1, members: members.clone() }.into_struct(), Ok((1, members)));
        assert_eq!(nested(1).into_struct().map(|(size, _)| size), Ok(1));
        assert_eq!(int(8, false, None).into_struct(), Err(int(8, false, None)));
    }

    fn enum_member(name: &str, value: i128) -> EnumMember {
        EnumMember { name: name.into(), value }
    }

    /// An enumeration's JSON: its members' names and values, a value of 64 bits unsigned too.
    #[test]
    fn writes_an_enumerations_members() {
        let t = over(Logical::Enum { members: vec![enum_member("A", -1), enum_member("B", u64::MAX as i128)] }, int(64, false, Some(Order::Little)));
        assert_eq!(t.to_json()["members"], json!([{"name": "A", "value": -1}, {"name": "B", "value": u64::MAX}]));
    }

    #[test]
    fn an_integer_of_no_bits_is_a_problem() {
        assert_eq!(int(0, false, None).problem().unwrap(), "an integer of no bits");
    }

    #[test]
    fn a_multi_byte_integer_without_a_byte_order_is_a_problem() {
        assert_eq!(int(16, false, None).problem().unwrap(), "an integer of 16 bits without a byte order");
    }

    #[test]
    fn a_byte_with_a_byte_order_is_a_problem() {
        assert_eq!(int(8, false, Some(Order::Big)).problem().unwrap(), "an integer of 8 bits with a byte order");
    }

    #[test]
    fn a_member_past_its_structures_end_is_a_problem() {
        let t = StoredType::Struct { size: 3, members: vec![Member { name: "a".into(), offset: 2, of: int(16, true, Some(Order::Little)) }] };
        assert_eq!(t.problem().unwrap(), "its member \"a\" passes its 3 bytes");
    }

    #[test]
    fn a_members_problem_is_its_structures() {
        let t = StoredType::Struct { size: 2, members: vec![Member { name: "a".into(), offset: 0, of: int(16, true, None) }] };
        assert_eq!(t.problem().unwrap(), "its member \"a\": an integer of 16 bits without a byte order");
    }

    #[test]
    fn an_array_of_no_axes_is_a_problem() {
        assert_eq!(StoredType::Array { shape: vec![], of: Box::new(int(8, false, None)) }.problem().unwrap(), "an array of no axes");
    }

    #[test]
    fn a_logical_type_over_a_storage_it_does_not_take_is_a_problem() {
        assert_eq!(over(Logical::Bool, int(16, false, Some(Order::Little))).problem().unwrap(), "a bool over int");
    }

    #[test]
    fn a_time_of_no_count_is_a_problem() {
        assert_eq!(over(Logical::Instant { unit: "s".into(), count: 0 }, int(64, true, Some(Order::Little))).problem().unwrap(), "an instant over int");
    }

    #[test]
    fn a_time_of_a_unit_not_numpys_is_a_problem() {
        assert_eq!(over(Logical::Duration { unit: "fortnight".into(), count: 1 }, int(64, true, Some(Order::Little))).problem().unwrap(), "a duration over int");
    }

    #[test]
    fn an_integer_not_of_whole_bytes_with_a_byte_order_is_a_problem() {
        assert_eq!(int(12, false, Some(Order::Little)).problem().unwrap(), "an integer of 12 bits with a byte order");
    }

    #[test]
    fn an_enumeration_over_a_float_is_a_problem() {
        let t = over(Logical::Enum { members: vec![] }, StoredType::Float { format: FloatFormat::Binary32, order: Order::Little });
        assert_eq!(t.problem().unwrap(), "an enum over float");
    }

    #[test]
    fn an_enumerations_two_members_of_one_name_are_a_problem() {
        let t = over(Logical::Enum { members: vec![enum_member("A", 0), enum_member("A", 1)] }, int(8, false, None));
        assert_eq!(t.problem().unwrap(), "two members named \"A\"");
    }

    #[test]
    fn an_enumeration_over_an_integer_past_64_bits_is_a_problem() {
        let t = over(Logical::Enum { members: vec![] }, int(128, false, Some(Order::Little)));
        assert_eq!(t.problem().unwrap(), "an enum over int");
    }

    #[test]
    fn an_enumerations_value_past_its_integer_is_a_problem() {
        let t = over(Logical::Enum { members: vec![enum_member("A", 128)] }, int(8, true, None));
        assert_eq!(t.problem().unwrap(), "its member \"A\" of 128, past its integer");
    }

    #[test]
    fn a_string_of_an_encoding_over_a_storage_it_does_not_take_is_a_problem() {
        let t = over(Logical::String { encoding: Some(Encoding::Utf8), end: End::NullPadded }, StoredType::Array { shape: vec![2], of: Box::new(int(32, false, Some(Order::Little))) });
        assert_eq!(t.problem().unwrap(), "a string over array");
    }

    #[test]
    fn the_constructors_give_an_order_where_a_type_has_one() {
        let (le, be) = (Some(Order::Little), Some(Order::Big));
        let ints = [
            ((8, false, be), Some(StoredType::Int { bits: 8, signed: false, order: None })),
            ((1, false, None), Some(StoredType::Int { bits: 1, signed: false, order: None })),
            ((12, true, le), Some(StoredType::Int { bits: 12, signed: true, order: None })),
            ((16, true, le), Some(StoredType::Int { bits: 16, signed: true, order: le })),
            ((64, false, be), Some(StoredType::Int { bits: 64, signed: false, order: be })),
            ((32, true, None), None),
        ];
        for ((bits, signed, order), want) in ints {
            assert_eq!(StoredType::int(bits, signed, order), want, "{bits} {signed} {order:?}");
        }
        assert_eq!(StoredType::float(32, Order::Big), Some(StoredType::Float { format: FloatFormat::Binary32, order: Order::Big }));
        assert_eq!(StoredType::float(24, Order::Big), None);
        let formats: Vec<Option<u64>> = [16, 32, 64, 80, 8].iter().map(|&b| FloatFormat::from_bits(b).map(FloatFormat::bits)).collect();
        assert_eq!(formats, [Some(16), Some(32), Some(64), None, None]);
        assert_eq!((Order::from_little(true), Order::from_little(false)), (Order::Little, Order::Big));
    }

    #[test]
    fn two_members_of_one_name_are_a_problem() {
        let byte = |offset| Member { name: "a".into(), offset, of: int(8, false, None) };
        assert_eq!(StoredType::Struct { size: 2, members: vec![byte(0), byte(1)] }.problem().unwrap(), "two members named \"a\"");
    }
}
