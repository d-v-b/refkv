//! HDF5 datatypes, decoded whole (formats/hdf5/spec.md §3
//! <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#3-datasets>): every class, so
//! that a compound's or an enumeration's members can be walked, a datatype's elements given their
//! stored type (spec/stored-array.md §2.6
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>), a dataset
//! classified by how the profile reads it, described as JSON, and a value of it decoded as JSON
//! (formats/hdf5/spec.md §6 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>).

use crate::error::Error;

use super::{bad, le, over, DATATYPE_DEPTH, R};
use crate::infra::number::{float_json, int_json, int_of};
use crate::infra::text::text_json;
use crate::stored_type::{Encoding, End, EnumMember, Logical, Member as TypeMember, Order, StoredType};
use serde_json::{json, Map, Value as J};
use crate::infra::deep::{grow, object};

/// A datatype message, decoded. Its datatypes nest as deep as the budget `hdf5.max_datatype_depth`
/// lets them, which a caller raises: each level's copy, comparison and drop runs through
/// [`crate::infra::deep::grow`], as each of the walks below does.
#[derive(Debug)]
pub struct Dt {
    pub version: u8,
    pub size: u64,
    pub kind: Kind,
    /// the message's length in bytes
    pub len: usize,
}

impl Clone for Dt {
    fn clone(&self) -> Dt {
        grow(|| Dt { version: self.version, size: self.size, kind: self.kind.clone(), len: self.len })
    }
}

impl PartialEq for Dt {
    fn eq(&self, other: &Dt) -> bool {
        grow(|| self.version == other.version && self.size == other.size && self.len == other.len && self.kind == other.kind)
    }
}

impl Drop for Dt {
    fn drop(&mut self) {
        let kind = std::mem::replace(&mut self.kind, Kind::Time);
        grow(|| drop(kind));
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// class 0: big-endian, signed, bit offset, precision
    Int { big: bool, signed: bool, offset: u64, precision: u64 },
    /// class 1: big-endian, the IEEE binary width it is (16, 32, 64), or None
    Float { big: bool, ieee: Option<u32> },
    Time,
    /// class 3: padding (0 null-terminated, 1 null-padded, 2 space-padded), character set (0
    /// ASCII, 1 UTF-8; the others reserved)
    Str { pad: u8, cset: u8 },
    /// class 4: big-endian, bit offset, precision
    Bitfield { big: bool, offset: u64, precision: u64 },
    Opaque { tag: String },
    Compound(Vec<Member>),
    /// class 7: 0 object, 1 region (datatype versions 1 to 3); other kinds (version 4)
    Reference { kind: u8 },
    Enum { base: Box<Dt>, members: Vec<(Vec<u8>, Vec<u8>)> },
    /// class 9: a string (else a sequence of `base`), its padding and UTF-8
    Vlen { string: bool, pad: u8, utf8: bool, base: Box<Dt> },
    Array { dims: Vec<u64>, base: Box<Dt> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub name: Vec<u8>,
    pub offset: u64,
    pub dt: Dt,
}

/// The NUL-terminated name at `p` of `d`, and the offset past it (padded to 8 bytes, the
/// name's start being 8-aligned, when `pad`).
fn name_at(d: &[u8], p: usize, pad: bool) -> R<(Vec<u8>, usize)> {
    let Some(e) = d.get(p..).and_then(|t| t.iter().position(|&c| c == 0)) else { return bad("a datatype member's name runs past its message") };
    let n = e + 1;
    let next = if pad { p + n.div_ceil(8) * 8 } else { p + n };
    Ok((d[p..p + e].to_vec(), next))
}

/// The datatype message at the start of `d`, its compounds, enumerations, arrays and sequences
/// nested at most `max` levels deep: deeper refuses the input, naming the budget
/// `hdf5.max_datatype_depth` (formats/hdf5/spec.md §8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#83-checks>).
pub fn parse(d: &[u8], max: u64) -> R<Dt> {
    parse_at(d, 0, max)
}

fn parse_at(d: &[u8], depth: u64, max: u64) -> R<Dt> {
    grow(|| parse_level(d, depth, max))
}

/// [`parse_at`], a level of it.
fn parse_level(d: &[u8], depth: u64, max: u64) -> R<Dt> {
    if depth > max {
        return over(DATATYPE_DEPTH, format!("datatypes nested more than {max} levels deep"));
    }
    let cv = le(d, 0, 1)?;
    let (version, cls) = ((cv >> 4) as u8, (cv & 15) as u8);
    if !(1..=5).contains(&version) {
        return bad(format!("unsupported datatype message version {version}"));
    }
    let bits = le(d, 1, 3)? as u32;
    let size = le(d, 4, 4)?;
    let p = 8usize;
    let (kind, len) = match cls {
        0 => (Kind::Int { big: bits & 1 != 0, signed: bits & 8 != 0, offset: le(d, p, 2)?, precision: le(d, p + 2, 2)? }, p + 4),
        1 => {
            let (offset, precision) = (le(d, p, 2)?, le(d, p + 2, 2)?);
            let locs = [le(d, p + 4, 1)?, le(d, p + 5, 1)?, le(d, p + 6, 1)?, le(d, p + 7, 1)?];
            let bias = le(d, p + 8, 4)?;
            let sign = (bits >> 8) & 0xFF;
            let normal = bits & 0x40 == 0 && (bits >> 4) & 3 == 2 && offset == 0;
            let ieee = [(16u32, [10u64, 5, 0, 10], 15u64), (32, [23, 8, 0, 23], 127), (64, [52, 11, 0, 52], 1023)]
                .into_iter()
                .find(|&(w, l, b)| normal && size * 8 == w as u64 && precision == w as u64 && locs == l && bias == b && sign == w - 1)
                .map(|x| x.0);
            (Kind::Float { big: bits & 1 != 0, ieee }, p + 12)
        }
        2 => (Kind::Time, p + 2),
        3 => (Kind::Str { pad: (bits & 15) as u8, cset: ((bits >> 4) & 15) as u8 }, p),
        4 => (Kind::Bitfield { big: bits & 1 != 0, offset: le(d, p, 2)?, precision: le(d, p + 2, 2)? }, p + 4),
        5 => {
            let n = (bits & 0xFF) as usize;
            let tag = d.get(p..p + n).ok_or(super::Fail::Bad(Error::rejected("an opaque datatype's tag runs past its message")))?;
            (Kind::Opaque { tag: crate::infra::text::utf8_or_latin1(tag.split(|&c| c == 0).next().unwrap_or(&[])) }, p + n)
        }
        6 => {
            let count = (bits & 0xFFFF) as usize;
            let mut q = p;
            let mut members = Vec::with_capacity(count.min(1024));
            for _ in 0..count {
                let (name, mut r) = name_at(d, q, version < 3)?;
                let offset = match version {
                    1 | 2 => {
                        let o = le(d, r, 4)?;
                        r += 4;
                        if version == 1 {
                            // dimensionality, reserved, permutation, reserved, four sizes: a
                            // member of rank 0 is the only kind read
                            if le(d, r, 1)? != 0 {
                                return bad("a compound member with dimensions (datatype version 1)");
                            }
                            r += 28;
                        }
                        o
                    }
                    _ => {
                        let k = [1usize, 2, 3, 4].into_iter().find(|&k| size < 1u64 << (8 * k)).unwrap_or(8);
                        let o = le(d, r, k)?;
                        r += k;
                        o
                    }
                };
                let dt = parse_at(d.get(r..).unwrap_or(&[]), depth + 1, max)?;
                q = r + dt.len;
                members.push(Member { name, offset, dt });
            }
            (Kind::Compound(members), q)
        }
        7 => {
            if version >= 4 {
                // the revised references (H5R_REF): their encoding is not read
                (Kind::Reference { kind: 0x80 | (bits & 15) as u8 }, d.len())
            } else {
                (Kind::Reference { kind: (bits & 15) as u8 }, p)
            }
        }
        8 => {
            let base = parse_at(d.get(p..).unwrap_or(&[]), depth + 1, max)?;
            let count = (bits & 0xFFFF) as usize;
            let mut q = p + base.len;
            let mut names = Vec::with_capacity(count.min(1024));
            for _ in 0..count {
                let (name, r) = name_at(d, q, version < 3)?;
                names.push(name);
                q = r;
            }
            let w = base.size as usize;
            let mut members = Vec::with_capacity(names.len());
            for (k, name) in names.into_iter().enumerate() {
                let v = d.get(q + k * w..q + (k + 1) * w).ok_or(super::Fail::Bad(Error::rejected("an enumeration's values run past its message")))?;
                members.push((name, v.to_vec()));
            }
            (Kind::Enum { base: Box::new(base), members }, q + count * w)
        }
        9 => {
            let base = parse_at(d.get(p..).unwrap_or(&[]), depth + 1, max)?;
            let len = p + base.len;
            (Kind::Vlen { string: bits & 15 == 1, pad: ((bits >> 4) & 15) as u8, utf8: (bits >> 8) & 15 == 1, base: Box::new(base) }, len)
        }
        10 => {
            let rank = le(d, p, 1)? as usize;
            let mut q = p + if version < 3 { 4 } else { 1 };
            let mut dims = Vec::with_capacity(rank);
            for _ in 0..rank {
                dims.push(le(d, q, 4)?);
                q += 4;
            }
            if version < 3 {
                q += 4 * rank;
            }
            let base = parse_at(d.get(q..).unwrap_or(&[]), depth + 1, max)?;
            let len = q + base.len;
            (Kind::Array { dims, base: Box::new(base) }, len)
        }
        _ => return bad(format!("unsupported datatype class {cls}")),
    };
    if len > d.len() {
        return bad("a datatype runs past its message");
    }
    Ok(Dt { version, size, kind, len })
}

/// Whether `dt` is a plain number: a full-precision integer or bitfield of 1, 2, 4 or 8 bytes, or
/// an IEEE float.
pub fn plain(dt: &Dt) -> bool {
    match dt.kind {
        Kind::Int { offset: 0, precision, .. } | Kind::Bitfield { offset: 0, precision, .. } => matches!(dt.size, 1 | 2 | 4 | 8) && precision == 8 * dt.size,
        Kind::Float { ieee, .. } => ieee.is_some(),
        _ => false,
    }
}

/// The stored type of `dt`'s elements (spec/stored-array.md §2.6
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>): an integer
/// or bitfield of all its bits, an integer; an IEEE float, a float; an opaque type, bytes; a
/// fixed-length string, a string over bytes, of its character set and padding; h5py's `bool`, a
/// bool; another enumeration of an integer, an enum, or that integer where two of its names are
/// alike as read (the model holds no names twice); a compound, a struct of its members in the
/// order the datatype lists them; an array, an array. None for a type the model has no form of:
/// an integer or bitfield of fewer bits than its bytes', a float not IEEE's, a time, a reference,
/// a variable-length type, a string of a padding or character set the format reserves, a compound
/// member's name that is not UTF-8, two compound members of one name, or parts whose sizes
/// disagree with the datatype's (an enumeration's base, an array's elements, a member past its
/// compound's end). An enumeration's name that is not UTF-8 is read as Latin-1, as
/// `describe` reads it.
pub fn stored_type(dt: &Dt) -> Option<StoredType> {
    let t = grow(|| typed(dt))?;
    (t.problem().is_none() && t.bytes() == Some(dt.size)).then_some(t)
}

fn typed(dt: &Dt) -> Option<StoredType> {
    let order = |big: bool| Order::from_little(!big);
    let int = |big: bool, signed: bool, offset: u64, precision: u64| {
        let bits = dt.size.checked_mul(8)?;
        (offset == 0 && precision == bits).then(|| StoredType::int(bits, signed, Some(order(big)))).flatten()
    };
    Some(match &dt.kind {
        Kind::Int { big, signed, offset, precision } => int(*big, *signed, *offset, *precision)?,
        Kind::Bitfield { big, offset, precision } => int(*big, false, *offset, *precision)?,
        Kind::Float { big, ieee: Some(w) } => StoredType::float(u64::from(*w), order(*big))?,
        Kind::Opaque { .. } => StoredType::Bytes { size: dt.size },
        Kind::Str { pad, cset } => {
            let end = match pad {
                0 => End::NullTerminated,
                1 => End::NullPadded,
                2 => End::SpacePadded,
                _ => return None,
            };
            let encoding = Some(match cset {
                0 => Encoding::Ascii,
                1 => Encoding::Utf8,
                _ => return None,
            });
            StoredType::Logical { logical: Logical::String { encoding, end }, storage: Box::new(StoredType::Bytes { size: dt.size }) }
        }
        Kind::Enum { base, members } => {
            let storage = stored_type(base)?;
            if is_bool(dt) {
                return Some(StoredType::Logical { logical: Logical::Bool, storage: Box::new(storage) });
            }
            let (StoredType::Int { signed, .. }, Kind::Int { big, .. } | Kind::Bitfield { big, .. }) = (&storage, &base.kind) else { return None };
            if base.size > 8 {
                return None;
            }
            let members: Vec<EnumMember> = members
                .iter()
                .map(|(name, v)| EnumMember { name: crate::infra::text::utf8_or_latin1(name), value: int_of(v, *big, *signed) })
                .collect();
            // names the model cannot hold, two of them alike as read: the integer they name
            let mut names = std::collections::HashSet::new();
            if !members.iter().all(|m| names.insert(m.name.as_str())) {
                return Some(storage);
            }
            StoredType::Logical { logical: Logical::Enum { members }, storage: Box::new(storage) }
        }
        Kind::Compound(members) => StoredType::Struct {
            size: dt.size,
            members: members
                .iter()
                .map(|m| Some(TypeMember { name: String::from_utf8(m.name.clone()).ok()?, offset: m.offset, of: stored_type(&m.dt)? }))
                .collect::<Option<Vec<_>>>()?,
        },
        Kind::Array { dims, base } => StoredType::Array { shape: dims.clone(), of: Box::new(stored_type(base)?) },
        Kind::Time | Kind::Float { ieee: None, .. } | Kind::Reference { .. } | Kind::Vlen { .. } => return None,
    })
}

/// Whether `t` is a string over bytes: a fixed-length string's type.
pub fn is_text(t: &StoredType) -> bool {
    matches!(t, StoredType::Logical { logical: Logical::String { .. }, storage } if matches!(**storage, StoredType::Bytes { .. }))
}

/// The NumPy name of a type the profile presents, for a message: an integer's, a float's, a bool's,
/// an enumeration's integer's, or `records` for a struct; None for another.
pub fn type_name(t: &StoredType) -> Option<String> {
    match t {
        StoredType::Int { bits: bits @ (8 | 16 | 32 | 64), signed, .. } => Some(format!("{}int{bits}", if *signed { "" } else { "u" })),
        StoredType::Float { format, .. } => Some(format!("float{}", format.bits())),
        StoredType::Struct { .. } => Some("records".into()),
        StoredType::Logical { logical: Logical::Bool, .. } => Some("bool".into()),
        StoredType::Logical { logical: Logical::Enum { .. }, storage } => type_name(storage),
        _ => None,
    }
}

/// Whether `dt` is h5py's `bool`: an enumeration of a 1-byte integer whose members are exactly
/// `FALSE = 0` and `TRUE = 1`.
pub fn is_bool(dt: &Dt) -> bool {
    let Kind::Enum { base, members } = &dt.kind else { return false };
    if dt.size != 1 || !plain(base) || matches!(base.kind, Kind::Float { .. }) || members.len() != 2 {
        return false;
    }
    let mut got: Vec<(&[u8], u8)> = members.iter().map(|(n, v)| (n.as_slice(), v[0])).collect();
    got.sort();
    got == [(&b"FALSE"[..], 0), (&b"TRUE"[..], 1)]
}

/// How the profile reads a dataset of `dt` (formats/hdf5/spec.md §3.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#31-data-types>).
#[derive(Debug, Clone, PartialEq)]
pub enum Present {
    /// elements of a stored type, which a reader reads where they are stored
    Typed(StoredType),
    /// variable-length strings
    Strings,
    /// object references
    References,
    /// a compound with string or reference members, which the profile reads, presented as
    /// hdmf-zarr writes one: a `struct` whose strings and references (as paths) are fixed-length
    /// UTF-32, written whole
    Records(Vec<Field>),
}

/// A member of a compound presented as records: its name, offset, and kind.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: String,
    pub offset: u64,
    pub kind: FieldKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldKind {
    /// a fixed-size member: its stored type and size
    Fixed { of: StoredType, size: u64 },
    /// a variable-length string member, or a fixed-length one of its padding
    Text { fixed: Option<u8> },
    /// an object reference member
    Reference,
}

/// The members of a compound with a string or reference member, as records; or why there are
/// none: a gap, or a member of another kind than a plain number or an enumeration of one.
fn records(dt: &Dt) -> Result<Vec<Field>, &'static str> {
    let Kind::Compound(members) = &dt.kind else { return Err("datatype") };
    let mut sorted: Vec<&Member> = members.iter().collect();
    sorted.sort_by_key(|m| m.offset);
    let mut at = 0u64;
    let mut out = Vec::with_capacity(sorted.len());
    for m in sorted {
        if m.offset != at {
            return Err("datatype");
        }
        let Ok(name) = String::from_utf8(m.name.clone()) else { return Err("datatype") };
        if name.is_empty() || out.iter().any(|f: &Field| f.name == name) {
            return Err("datatype");
        }
        let kind = match &m.dt.kind {
            Kind::Vlen { string: true, base, .. } if base.size == 1 && m.dt.size == 16 => FieldKind::Text { fixed: None },
            Kind::Str { pad, .. } => FieldKind::Text { fixed: Some(*pad) },
            Kind::Reference { kind: 0 } if m.dt.size == 8 => FieldKind::Reference,
            Kind::Enum { base, .. } if plain(base) && !matches!(base.kind, Kind::Float { .. }) => {
                FieldKind::Fixed { of: stored_type(&m.dt).ok_or("datatype")?, size: m.dt.size }
            }
            _ if plain(&m.dt) => FieldKind::Fixed { of: stored_type(&m.dt).ok_or("datatype")?, size: m.dt.size },
            _ => return Err("datatype"),
        };
        out.push(Field { name, offset: m.offset, kind });
        at += m.dt.size;
    }
    if at != dt.size || !out.iter().any(|f| !matches!(f.kind, FieldKind::Fixed { .. })) {
        return Err("datatype");
    }
    Ok(out)
}

/// How the profile reads a dataset of `dt`, or the reason it does not: variable-length strings
/// and object references, which it reads; a compound with a string or reference member, as
/// records; any other of a stored type, as it is stored.
pub fn present(dt: &Dt) -> Result<Present, &'static str> {
    match &dt.kind {
        Kind::Vlen { string: true, base, .. } if base.size == 1 && dt.size == 16 => Ok(Present::Strings),
        Kind::Reference { kind: 0 } if dt.size == 8 => Ok(Present::References),
        Kind::Compound(_) => match records(dt) {
            Ok(fields) => Ok(Present::Records(fields)),
            Err(_) => stored_type(dt).map(Present::Typed).ok_or("datatype"),
        },
        _ => stored_type(dt).map(Present::Typed).ok_or("datatype"),
    }
}

/// A fixed-length string's text: to its first NUL, and without trailing spaces when
/// space-padded.
pub fn fixed_text(b: &[u8], pad: u8) -> J {
    let t = b.split(|&c| c == 0).next().unwrap_or(&[]);
    let t = if pad == 2 { &t[..t.iter().rposition(|&c| c != b' ').map_or(0, |e| e + 1)] } else { t };
    text_json(t)
}

/// What a value's decoding needs from the file: a variable-length element's bytes (by its
/// collection's address and object index), and an object reference's path (by address).
pub trait Lookup {
    fn heap(&self, collection: u64, index: u64) -> Option<Vec<u8>>;
    fn path(&self, address: u64) -> Option<String>;
}

/// The value of the integer or IEEE float of `dt` in `b` (its `dt.size` bytes) as a binary64.
pub fn as_f64(dt: &Dt, b: &[u8]) -> Option<f64> {
    match &dt.kind {
        Kind::Int { big, signed, .. } if plain(dt) => Some(int_of(b, *big, *signed) as f64),
        Kind::Float { big, ieee: Some(_) } => match *b {
            [_, _, _, _] => {
                let bytes = [b[0], b[1], b[2], b[3]];
                Some(if *big { f32::from_be_bytes(bytes) } else { f32::from_le_bytes(bytes) } as f64)
            }
            [_, _, _, _, _, _, _, _] => {
                let bytes = [b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]];
                Some(if *big { f64::from_be_bytes(bytes) } else { f64::from_le_bytes(bytes) })
            }
            _ => None,
        },
        _ => None,
    }
}

/// The JSON of one value of `dt` in `b` (its `dt.size` bytes), or None when the datatype has
/// none (formats/hdf5/spec.md §6
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>).
pub fn value_json(dt: &Dt, b: &[u8], look: &dyn Lookup) -> Option<J> {
    grow(|| value_level(dt, b, look))
}

/// [`value_json`], a level of it.
fn value_level(dt: &Dt, b: &[u8], look: &dyn Lookup) -> Option<J> {
    if b.len() as u64 != dt.size {
        return None;
    }
    if is_bool(dt) {
        return Some(json!(b[0] != 0));
    }
    match &dt.kind {
        Kind::Int { big, signed, .. } if plain(dt) => Some(int_json(int_of(b, *big, *signed))),
        Kind::Bitfield { big, .. } if plain(dt) => Some(int_json(int_of(b, *big, false))),
        Kind::Float { big, ieee: Some(_) } => Some(float_json(b, *big)),
        Kind::Enum { base, .. } => value_json(base, b, look),
        Kind::Str { pad, .. } => Some(fixed_text(b, *pad)),
        Kind::Vlen { string: true, base, .. } if base.size == 1 => {
            let (n, coll, index) = (le(b, 0, 4).ok()?, le(b, 4, 8).ok()?, le(b, 12, 4).ok()?);
            if n == 0 || coll == 0 || coll == super::UNDEFINED {
                return Some(json!(""));
            }
            let data = look.heap(coll, index)?;
            (data.len() as u64 == n).then(|| text_json(&data))
        }
        Kind::Reference { kind: 0 } if dt.size == 8 => {
            let a = le(b, 0, 8).ok()?;
            if a == super::UNDEFINED || a == 0 {
                return Some(J::Null);
            }
            Some(look.path(a).map_or(J::Null, |p| json!({"_REFERENCE": {"source": ".", "path": p}})))
        }
        Kind::Compound(members) => {
            let mut m = Map::new();
            for mem in members {
                let (o, n) = (mem.offset as usize, mem.dt.size as usize);
                let v = value_json(&mem.dt, b.get(o..o + n)?, look)?;
                m.insert(crate::infra::text::utf8_or_latin1(&mem.name), v);
            }
            Some(J::Object(m))
        }
        _ => None,
    }
}

/// The JSON of the values of an attribute or a fill value: `count` values of `dt` in `data`,
/// shaped by `dims` (a scalar for none), or None when one has no JSON.
pub fn values_json(dt: &Dt, dims: &[u64], data: &[u8], look: &dyn Lookup) -> Option<J> {
    let w = dt.size as usize;
    let one = |k: usize| value_json(dt, data.get(k * w..(k + 1) * w)?, look);
    fn nest(dims: &[u64], k: &mut usize, one: &dyn Fn(usize) -> Option<J>) -> Option<J> {
        match dims.split_first() {
            None => {
                let v = one(*k);
                *k += 1;
                v
            }
            Some((&n, rest)) => {
                let mut out = Vec::with_capacity(n.min(1 << 16) as usize);
                for _ in 0..n {
                    out.push(nest(rest, k, one)?);
                }
                Some(J::Array(out))
            }
        }
    }
    let mut k = 0usize;
    nest(dims, &mut k, &one)
}

/// A description of `dt` as JSON, for the source metadata (formats/hdf5/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#7-source-metadata>).
pub fn describe(dt: &Dt) -> J {
    grow(|| describe_level(dt))
}

/// [`describe`], a level of it.
fn describe_level(dt: &Dt) -> J {
    let order = |big: bool| if big { "big" } else { "little" };
    let mut d = match &dt.kind {
        Kind::Int { big, signed, offset, precision } => json!({"class": "integer", "order": order(*big), "signed": signed, "offset": offset, "precision": precision}),
        Kind::Float { big, ieee } => json!({"class": "float", "order": order(*big), "ieee": ieee.is_some()}),
        Kind::Time => json!({"class": "time"}),
        Kind::Str { pad, cset } => json!({"class": "string", "padding": pad_name(*pad), "charset": if *cset == 1 { "utf-8" } else { "ascii" }}),
        Kind::Bitfield { big, offset, precision } => json!({"class": "bitfield", "order": order(*big), "offset": offset, "precision": precision}),
        Kind::Opaque { tag } => json!({"class": "opaque", "tag": tag}),
        Kind::Compound(members) => object([("class", json!("compound")), ("members", J::Array(members.iter().map(|m| object([
            ("name", text_json(&m.name)), ("offset", json!(m.offset)), ("datatype", describe(&m.dt))])).collect()))]),
        Kind::Reference { kind } => json!({"class": "reference", "kind": match kind { 0 => "object", 1 => "region", _ => "other" }}),
        Kind::Enum { base, members } => {
            let w = base.size as usize;
            let mut m = Map::new();
            for (name, v) in members {
                let value = match base.kind {
                    Kind::Int { big, signed, .. } if v.len() == w => int_json(int_of(v, big, signed)),
                    _ => J::Null,
                };
                m.insert(crate::infra::text::utf8_or_latin1(name), value);
            }
            object([("class", json!("enum")), ("base", describe(base)), ("members", J::Object(m))])
        }
        Kind::Vlen { string: true, pad, utf8, .. } => {
            json!({"class": "vlen_string", "padding": pad_name(*pad), "charset": if *utf8 { "utf-8" } else { "ascii" }})
        }
        Kind::Vlen { base, .. } => object([("class", json!("vlen_sequence")), ("base", describe(base))]),
        Kind::Array { dims, base } => object([("class", json!("array")), ("dims", json!(dims)), ("base", describe(base))]),
    };
    d["size"] = json!(dt.size);
    d
}

fn pad_name(p: u8) -> &'static str {
    match p {
        0 => "nullterm",
        1 => "nullpad",
        2 => "spacepad",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stored_type::FloatFormat;
    use crate::formats::hdf5::Fail;

    /// A datatype message at the default depth.
    fn parse(d: &[u8]) -> R<Dt> {
        super::parse(d, 16)
    }

    /// Datatypes nest as deep as the budget, and one level more refuses, naming it.
    #[test]
    fn datatypes_nest_within_the_budget() {
        // an array of one element, `levels` arrays deep, of a 1-byte integer
        let nested = |levels: usize| {
            let mut d = int(1, false);
            for _ in 0..levels {
                let mut a = head(10, 0, 1);
                a.extend_from_slice(&[1, 0, 0, 0]);
                a.extend_from_slice(&1u32.to_le_bytes());
                a.extend_from_slice(&[0, 0, 0, 0]);
                a.extend_from_slice(&d);
                d = a;
            }
            d
        };
        assert!(super::parse(&nested(3), 3).is_ok());
        let refused = super::parse(&nested(4), 3).err().unwrap();
        assert!(matches!(&refused, Fail::Bad(e) if *e == Error::over(DATATYPE_DEPTH, "datatypes nested more than 3 levels deep")), "{refused:?}");
        // raised, a datatype 500 levels deep is read, copied, compared and typed
        let deep = super::parse(&nested(500), 500).unwrap();
        assert_eq!(deep.clone(), deep);
        assert!(matches!(stored_type(&deep), Some(StoredType::Array { .. })));
        assert_eq!(describe(&deep)["class"], "array");
    }

    /// A datatype message's 8-byte header: class and version 1, bit fields, size.
    fn head(cls: u8, bits: u32, size: u32) -> Vec<u8> {
        let mut d = vec![0x10 | cls];
        d.extend_from_slice(&bits.to_le_bytes()[..3]);
        d.extend_from_slice(&size.to_le_bytes());
        d
    }

    fn int(size: u32, signed: bool) -> Vec<u8> {
        let mut d = head(0, if signed { 8 } else { 0 }, size);
        d.extend_from_slice(&0u16.to_le_bytes());
        d.extend_from_slice(&((8 * size) as u16).to_le_bytes());
        d
    }

    fn f32le() -> Vec<u8> {
        let mut d = head(1, 0x20 | (31 << 8), 4);
        d.extend_from_slice(&[0, 0, 32, 0, 23, 8, 0, 23]);
        d.extend_from_slice(&127u32.to_le_bytes());
        d
    }

    struct None_;
    impl Lookup for None_ {
        fn heap(&self, _: u64, _: u64) -> Option<Vec<u8>> {
            None
        }
        fn path(&self, a: u64) -> Option<String> {
            Some(format!("/at{a}"))
        }
    }

    fn typed(t: StoredType) -> Result<Present, &'static str> {
        Ok(Present::Typed(t))
    }

    fn st_int(bits: u64, signed: bool) -> StoredType {
        StoredType::Int { bits, signed, order: (bits > 8).then_some(Order::Little) }
    }

    fn st_f32() -> StoredType {
        StoredType::Float { format: FloatFormat::Binary32, order: Order::Little }
    }

    fn over(logical: Logical, storage: StoredType) -> StoredType {
        StoredType::Logical { logical, storage: Box::new(storage) }
    }

    /// Each class decodes, and the classifier gives how the profile reads it: integers, floats,
    /// h5py's bool, an enumeration, a compound (a struct of its members as listed, a gap
    /// included), a string, an opaque type and an array of their stored types; a vlen string, an
    /// object reference and a compound with one as what the profile reads; an integer of fewer
    /// bits than its bytes', a region reference and a sequence as none.
    #[test]
    fn datatypes_classify() {
        let i4 = parse(&int(4, true)).unwrap();
        assert_eq!(present(&i4), typed(st_int(32, true)));
        assert_eq!(present(&parse(&int(1, false)).unwrap()), typed(st_int(8, false)));
        assert_eq!(present(&parse(&f32le()).unwrap()), typed(st_f32()));
        let mut be = int(2, false);
        be[1] |= 1;
        assert_eq!(present(&parse(&be).unwrap()), typed(StoredType::Int { bits: 16, signed: false, order: Some(Order::Big) }));
        let mut partial = int(2, true);
        partial[10] = 12;
        assert_eq!(present(&parse(&partial).unwrap()), Err("datatype"));
        // h5py's bool: enum int8 {FALSE: 0, TRUE: 1}
        let mut b = head(8, 2, 1);
        b.extend(int(1, true));
        b.extend_from_slice(b"FALSE\0\0\0TRUE\0\0\0\0");
        b.extend_from_slice(&[0, 1]);
        let bdt = parse(&b).unwrap();
        assert!(is_bool(&bdt));
        assert_eq!(present(&bdt), typed(over(Logical::Bool, st_int(8, true))));
        assert_eq!(value_json(&bdt, &[1], &None_), Some(json!(true)));
        // enum uint16 {LOW: 1, HIGH: 512}
        let mut e = head(8, 2, 2);
        e.extend(int(2, false));
        e.extend_from_slice(b"LOW\0\0\0\0\0HIGH\0\0\0\0");
        e.extend_from_slice(&[1, 0, 0, 2]);
        let members = vec![EnumMember { name: "LOW".into(), value: 1 }, EnumMember { name: "HIGH".into(), value: 512 }];
        assert_eq!(present(&parse(&e).unwrap()), typed(over(Logical::Enum { members }, st_int(16, false))));
        // a name that is not UTF-8, read as Latin-1
        let mut l = head(8, 1, 1);
        l.extend(int(1, false));
        l.extend_from_slice(b"\xe9\0\0\0\0\0\0\0");
        l.push(7);
        let members = vec![EnumMember { name: "\u{e9}".into(), value: 7 }];
        assert_eq!(present(&parse(&l).unwrap()), typed(over(Logical::Enum { members }, st_int(8, false))));
        // a compound {y: f4 at 4, x: u4 at 0}, version 1 members (name padded, 28 bytes of
        // dimension fields)
        let mut c = head(6, 2, 8);
        for (name, off, t) in [(&b"y\0\0\0\0\0\0\0"[..], 4u32, f32le()), (&b"x\0\0\0\0\0\0\0"[..], 0, int(4, false))] {
            c.extend_from_slice(name);
            c.extend_from_slice(&off.to_le_bytes());
            c.extend_from_slice(&[0u8; 28]);
            c.extend(t);
        }
        let cdt = parse(&c).unwrap();
        let member = |name: &str, offset, of| TypeMember { name: name.into(), offset, of };
        assert_eq!(present(&cdt), typed(StoredType::Struct { size: 8, members: vec![member("y", 4, st_f32()), member("x", 0, st_int(32, false))] }));
        let mut v = 7u32.to_le_bytes().to_vec();
        v.extend_from_slice(&1.5f32.to_le_bytes());
        assert_eq!(value_json(&cdt, &v, &None_), Some(json!({"y": 1.5, "x": 7})));
        // a member that is an object reference: records
        let mut rc = head(6, 2, 12);
        for (name, off, t) in [(&b"i\0\0\0\0\0\0\0"[..], 0u32, int(4, true)), (&b"r\0\0\0\0\0\0\0"[..], 4, head(7, 0, 8))] {
            rc.extend_from_slice(name);
            rc.extend_from_slice(&off.to_le_bytes());
            rc.extend_from_slice(&[0u8; 28]);
            rc.extend(t);
        }
        assert_eq!(present(&parse(&rc).unwrap()), Ok(Present::Records(vec![
            Field { name: "i".into(), offset: 0, kind: FieldKind::Fixed { of: st_int(32, true), size: 4 } },
            Field { name: "r".into(), offset: 4, kind: FieldKind::Reference },
        ])));
        // a reference beside an opaque member: neither records nor of a stored type
        let mut ro = head(6, 2, 12);
        let mut opaque = head(5, 8, 4);
        opaque.extend_from_slice(b"tag\0\0\0\0\0");
        for (name, off, t) in [(&b"r\0\0\0\0\0\0\0"[..], 0u32, head(7, 0, 8)), (&b"o\0\0\0\0\0\0\0"[..], 8, opaque)] {
            ro.extend_from_slice(name);
            ro.extend_from_slice(&off.to_le_bytes());
            ro.extend_from_slice(&[0u8; 28]);
            ro.extend(t);
        }
        assert_eq!(present(&parse(&ro).unwrap()), Err("datatype"));
        // the same members with a gap at the end
        let mut g = c.clone();
        g[4] = 12;
        assert_eq!(present(&parse(&g).unwrap()), typed(StoredType::Struct { size: 12, members: vec![member("y", 4, st_f32()), member("x", 0, st_int(32, false))] }));
        // strings: null-terminated UTF-8, space-padded ASCII
        let s = parse(&head(3, 0x10, 5)).unwrap();
        let string = |encoding, end, size| over(Logical::String { encoding: Some(encoding), end }, StoredType::Bytes { size });
        assert_eq!(present(&s), typed(string(Encoding::Utf8, End::NullTerminated, 5)));
        assert_eq!(present(&parse(&head(3, 2, 3)).unwrap()), typed(string(Encoding::Ascii, End::SpacePadded, 3)));
        assert_eq!(value_json(&s, b"ab\0\0\0", &None_), Some(json!("ab")));
        // an array [2, 3] of f4 (version 3: rank, then the dimensions)
        let mut a = vec![0x3a, 0, 0, 0];
        a.extend_from_slice(&24u32.to_le_bytes());
        a.push(2);
        a.extend_from_slice(&2u32.to_le_bytes());
        a.extend_from_slice(&3u32.to_le_bytes());
        a.extend(f32le());
        assert_eq!(present(&parse(&a).unwrap()), typed(StoredType::Array { shape: vec![2, 3], of: Box::new(st_f32()) }));
        let mut vs = head(9, 1 | (1 << 8), 16);
        vs.extend(head(3, 0x10, 1));
        assert_eq!(present(&parse(&vs).unwrap()), Ok(Present::Strings));
        let r = parse(&head(7, 0, 8)).unwrap();
        assert_eq!(present(&r), Ok(Present::References));
        assert_eq!(value_json(&r, &40u64.to_le_bytes(), &None_), Some(json!({"_REFERENCE": {"source": ".", "path": "/at40"}})));
        assert_eq!(present(&parse(&head(7, 1, 12)).unwrap()), Err("datatype"));
        let mut seq = head(9, 0, 16);
        seq.extend(int(4, true));
        assert_eq!(present(&parse(&seq).unwrap()), Err("datatype"));
        let mut o = head(5, 8, 4);
        o.extend_from_slice(b"tag\0\0\0\0\0");
        assert_eq!(present(&parse(&o).unwrap()), typed(StoredType::Bytes { size: 4 }));
    }

    /// A compound of version 1: its size, and each member's 8-byte name, offset and datatype.
    fn compound(size: u32, members: &[(&[u8; 8], u32, Vec<u8>)]) -> Vec<u8> {
        let mut c = head(6, members.len() as u32, size);
        for (name, off, t) in members {
            c.extend_from_slice(&name[..]);
            c.extend_from_slice(&off.to_le_bytes());
            c.extend_from_slice(&[0u8; 28]);
            c.extend_from_slice(t);
        }
        c
    }

    /// An enumeration of one member `A`: its size, its base, and the value's bytes.
    fn enumeration(size: u32, base: Vec<u8>, value: &[u8]) -> Vec<u8> {
        let mut e = head(8, 1, size);
        e.extend(base);
        e.extend_from_slice(b"A\0\0\0\0\0\0\0");
        e.extend_from_slice(value);
        e
    }

    fn untyped(d: &[u8]) -> bool {
        stored_type(&parse(d).unwrap()).is_none()
    }

    #[test]
    fn a_string_of_a_reserved_padding_has_no_stored_type() {
        assert!(untyped(&head(3, 3, 4)));
    }

    #[test]
    fn a_string_of_a_reserved_character_set_has_no_stored_type() {
        assert!(untyped(&head(3, 0x20, 4)));
    }

    #[test]
    fn a_float_not_ieees_has_no_stored_type() {
        let mut f = f32le();
        f[16..20].copy_from_slice(&100u32.to_le_bytes());
        assert!(untyped(&f));
    }

    #[test]
    fn a_time_has_no_stored_type() {
        let mut t = head(2, 0, 4);
        t.extend_from_slice(&32u16.to_le_bytes());
        assert!(untyped(&t));
    }

    #[test]
    fn a_compound_member_named_other_than_in_utf8_has_no_stored_type() {
        assert!(untyped(&compound(4, &[(b"\xff\0\0\0\0\0\0\0", 0, int(4, true))])));
    }

    #[test]
    fn a_compound_of_two_members_of_one_name_has_no_stored_type() {
        assert!(untyped(&compound(2, &[(b"x\0\0\0\0\0\0\0", 0, int(1, true)), (b"x\0\0\0\0\0\0\0", 1, int(1, true))])));
    }

    #[test]
    fn a_compound_member_past_its_end_has_no_stored_type() {
        assert!(untyped(&compound(4, &[(b"x\0\0\0\0\0\0\0", 2, int(4, true))])));
    }

    #[test]
    fn an_enumeration_of_a_base_past_8_bytes_has_no_stored_type() {
        assert!(untyped(&enumeration(16, int(16, false), &[0; 16])));
    }

    #[test]
    fn an_enumeration_of_a_float_has_no_stored_type() {
        assert!(untyped(&enumeration(4, f32le(), &[0; 4])));
    }

    #[test]
    fn an_enumeration_of_another_size_than_its_bases_has_no_stored_type() {
        assert!(untyped(&enumeration(2, int(1, false), &[0])));
    }

    #[test]
    fn a_compound_with_a_reference_member_has_no_stored_type() {
        assert!(untyped(&compound(12, &[(b"i\0\0\0\0\0\0\0", 0, int(4, true)), (b"r\0\0\0\0\0\0\0", 4, head(7, 0, 8))])));
    }

    /// An enumeration whose names read alike, one UTF-8 and one Latin-1 (`é`), is its integer: the
    /// model holds no name twice.
    #[test]
    fn an_enumeration_of_names_alike_as_read_is_its_integer() {
        let mut e = head(8, 2, 1);
        e.extend(int(1, false));
        e.extend_from_slice(b"\xc3\xa9\0\0\0\0\0\0\xe9\0\0\0\0\0\0\0");
        e.extend_from_slice(&[0, 1]);
        assert_eq!(stored_type(&parse(&e).unwrap()), Some(st_int(8, false)));
    }

    #[test]
    fn an_array_of_another_size_than_its_elements_has_no_stored_type() {
        let mut a = vec![0x3a, 0, 0, 0];
        a.extend_from_slice(&20u32.to_le_bytes());
        a.push(2);
        a.extend_from_slice(&2u32.to_le_bytes());
        a.extend_from_slice(&3u32.to_le_bytes());
        a.extend(f32le());
        assert!(untyped(&a));
    }

    /// Values: nested arrays by shape.
    #[test]
    fn values_decode() {
        let i2 = parse(&int(2, true)).unwrap();
        let data: Vec<u8> = (0..6i16).flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(values_json(&i2, &[2, 3], &data, &None_), Some(json!([[0, 1, 2], [3, 4, 5]])));
        assert_eq!(values_json(&i2, &[], &data[..2], &None_), Some(json!(0)));
        assert_eq!(values_json(&i2, &[0], &[], &None_), Some(json!([])));
    }
}
