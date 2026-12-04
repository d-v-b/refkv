//! An NPY header (formats/npy/spec.md §2
//! <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#2-the-npy-format>): the subset
//! of Python's literals NumPy writes, the dictionary of `descr`, `fortran_order` and `shape`, and
//! the IR's type of its `descr`: the one the profile presents (§3
//! <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#3-data-types>), and NumPy's
//! layout of any, for the description.

use crate::error::Error;

use crate::rules::Rules;
use crate::stored_type::{Encoding, End, FloatFormat, Logical, Member, Order, StoredType};
use serde_json::{json, Value as J};

/// A Python literal of the header's subset.
#[derive(Clone, Debug, PartialEq)]
pub enum Lit {
    Str(String),
    Int(u128),
    Bool(bool),
    Tuple(Vec<Lit>),
    List(Vec<Lit>),
    Dict(Vec<(String, Lit)>),
}

impl Lit {
    /// As JSON: a string, an integer, a boolean, or an array of a tuple's or list's values.
    pub fn json(&self) -> J {
        match self {
            Lit::Str(s) => json!(s),
            Lit::Int(i) => J::Number(serde_json::Number::from_u128(*i).expect("arbitrary_precision holds every u128")),
            Lit::Bool(b) => json!(b),
            Lit::Tuple(v) | Lit::List(v) => J::Array(v.iter().map(Lit::json).collect()),
            Lit::Dict(m) => J::Object(m.iter().map(|(k, v)| (k.clone(), v.json())).collect()),
        }
    }

    /// As Python's `repr` writes it (a problem's message shows a `descr` so).
    pub fn repr(&self) -> String {
        let join = |v: &[Lit]| v.iter().map(Lit::repr).collect::<Vec<_>>().join(", ");
        match self {
            Lit::Str(s) => {
                // single quotes, but double when the text has a single quote and no double one
                let q = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
                let mut out = String::from(q);
                for c in s.chars() {
                    match c {
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        _ if c == q => {
                            out.push('\\');
                            out.push(c);
                        }
                        _ if (c as u32) < 0x20 || c as u32 == 0x7f => out.push_str(&format!("\\x{:02x}", c as u32)),
                        _ => out.push(c),
                    }
                }
                out.push(q);
                out
            }
            Lit::Int(i) => i.to_string(),
            Lit::Bool(b) => if *b { "True" } else { "False" }.into(),
            Lit::Tuple(v) if v.len() == 1 => format!("({},)", v[0].repr()),
            Lit::Tuple(v) => format!("({})", join(v)),
            Lit::List(v) => format!("[{}]", join(v)),
            Lit::Dict(m) => format!("{{{}}}", m.iter().map(|(k, v)| format!("{}: {}", Lit::Str(k.clone()).repr(), v.repr())).collect::<Vec<_>>().join(", ")),
        }
    }
}

/// A header's three members.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub descr: Lit,
    pub fortran_order: bool,
    pub shape: Vec<u64>,
}

struct P<'a> {
    s: &'a [char],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], ' ' | '\t' | '\n' | '\r') {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        self.ws();
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> crate::error::Res<()> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(self.wanted(&format!("'{c}'")))
        }
    }

    fn wanted(&self, what: &str) -> Error {
        Error::Rejected(match self.peek() {
            Some(c) => format!("{what} expected at character {}, not {c:?}", self.i),
            None => format!("{what} expected at character {}, at the end", self.i),
        })
    }

    fn word(&mut self, w: &str) -> bool {
        let n = w.chars().count();
        if self.s.len() >= self.i + n && self.s[self.i..self.i + n].iter().copied().eq(w.chars()) {
            self.i += n;
            true
        } else {
            false
        }
    }

    fn value(&mut self) -> crate::error::Res<Lit> {
        self.ws();
        match self.peek() {
            Some('\'') | Some('"') => self.string().map(Lit::Str),
            Some(c) if c.is_ascii_digit() => {
                let mut v: u128 = 0;
                while let Some(d) = self.peek().and_then(|c| c.to_digit(10)) {
                    v = v.checked_mul(10).and_then(|v| v.checked_add(d as u128)).ok_or_else(|| Error::rejected("an integer past 2^128"))?;
                    self.i += 1;
                }
                // a Python 2 long, as files written by Python 2 have them (NumPy reads them)
                if self.peek() == Some('L') {
                    self.i += 1;
                }
                Ok(Lit::Int(v))
            }
            Some('(') => {
                self.i += 1;
                let (items, comma) = self.items(')')?;
                // `(x)` is x in Python, not a tuple
                if items.len() == 1 && !comma {
                    return Err(Error::rejected(format!("a tuple of one value without its comma, before character {}", self.i)));
                }
                Ok(Lit::Tuple(items))
            }
            Some('[') => {
                self.i += 1;
                Ok(Lit::List(self.items(']')?.0))
            }
            _ if self.word("True") => Ok(Lit::Bool(true)),
            _ if self.word("False") => Ok(Lit::Bool(false)),
            _ => Err(self.wanted("a value")),
        }
    }

    /// The values up to `close`, and whether the last is followed by a comma.
    fn items(&mut self, close: char) -> crate::error::Res<(Vec<Lit>, bool)> {
        let mut out = Vec::new();
        let mut comma = false;
        loop {
            if self.eat(close) {
                return Ok((out, comma));
            }
            if !out.is_empty() && !comma {
                return Err(self.wanted(&format!("',' or '{close}'")));
            }
            out.push(self.value()?);
            comma = self.eat(',');
        }
    }

    fn string(&mut self) -> crate::error::Res<String> {
        let q = self.s[self.i];
        self.i += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else { return Err(Error::rejected("a string without its closing quote")) };
            self.i += 1;
            match c {
                _ if c == q => return Ok(out),
                '\n' | '\r' => return Err(Error::rejected("a line break in a string")),
                '\\' => {
                    let Some(e) = self.peek() else { return Err(Error::rejected("a string without its closing quote")) };
                    self.i += 1;
                    let hex = |p: &mut Self, n: usize| -> crate::error::Res<char> {
                        let digits: String = p.s.get(p.i..p.i + n).ok_or_else(|| Error::rejected("a short escape"))?.iter().collect();
                        p.i += n;
                        u32::from_str_radix(&digits, 16).ok().filter(|_| digits.chars().all(|d| d.is_ascii_hexdigit()))
                            .and_then(char::from_u32).ok_or_else(|| Error::rejected(format!("the escape of {digits:?} is not a character")))
                    };
                    out.push(match e {
                        '\\' | '\'' | '"' => e,
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        'x' => hex(self, 2)?,
                        'u' => hex(self, 4)?,
                        'U' => hex(self, 8)?,
                        _ => return Err(Error::rejected(format!("the escape \\{e} in a string"))),
                    });
                }
                _ => out.push(c),
            }
        }
    }
}

/// The header text's dictionary, and its three members (the problem when it is not one).
pub fn parse(text: &str, max_rank: usize) -> crate::error::Res<Header> {
    let chars: Vec<char> = text.chars().collect();
    let mut p = P { s: &chars, i: 0 };
    p.expect('{')?;
    let mut members: Vec<(String, Lit)> = Vec::new();
    let mut comma = true;
    loop {
        if p.eat('}') {
            break;
        }
        if !comma {
            return Err(p.wanted("',' or '}'"));
        }
        p.ws();
        if !matches!(p.peek(), Some('\'') | Some('"')) {
            return Err(p.wanted("a string key"));
        }
        let k = p.string()?;
        p.expect(':')?;
        let v = p.value()?;
        if members.iter().any(|(m, _)| *m == k) {
            return Err(Error::rejected(format!("the key {k:?} twice")));
        }
        members.push((k, v));
        comma = p.eat(',');
    }
    p.ws();
    if p.i != chars.len() {
        return Err(Error::rejected(format!("text after the dictionary, at character {}", p.i)));
    }
    let mut keys: Vec<&str> = members.iter().map(|(k, _)| k.as_str()).collect();
    keys.sort_unstable();
    if keys != ["descr", "fortran_order", "shape"] {
        return Err(Error::rejected(format!("its keys are {keys:?}, not descr, fortran_order and shape")));
    }
    let get = |k: &str| members.iter().find(|(m, _)| m == k).map(|(_, v)| v.clone()).unwrap();
    let fortran_order = match get("fortran_order") {
        Lit::Bool(b) => b,
        v => return Err(Error::rejected(format!("fortran_order is {}, not True or False", v.repr()))),
    };
    let shape = match get("shape") {
        Lit::Tuple(v) => v
            .iter()
            .map(|d| match d {
                Lit::Int(i) => u64::try_from(*i).map_err(|_| Error::Rejected(format!("a size of {i} in shape"))),
                other => Err(Error::rejected(format!("{} in shape, not an integer", other.repr()))),
            })
            .collect::<crate::error::Res<Vec<u64>>>()?,
        v => return Err(Error::rejected(format!("shape is {}, not a tuple", v.repr()))),
    };
    if shape.len() > max_rank {
        return Err(Error::rejected(format!("a shape of {} axes, more than {max_rank}", shape.len())));
    }
    let descr = get("descr");
    if !matches!(descr, Lit::Str(_) | Lit::List(_)) {
        return Err(Error::rejected(format!("descr is {}, not a string or a list", descr.repr())));
    }
    Ok(Header { descr, fortran_order, shape })
}

/// The byte order a type string's first character gives: `<` Some(Little), `>` Some(Big), `|`
/// None; any other is a problem.
fn order(c: char) -> crate::error::Res<Option<Order>> {
    match c {
        '<' => Ok(Some(Order::Little)),
        '>' => Ok(Some(Order::Big)),
        '|' => Ok(None),
        _ => Err(Error::rejected(format!("its byte order {c:?} is not <, > or |"))),
    }
}

/// A number's type from a type string's kind and size, as the table `types` admits it: `b1`, a
/// boolean; `i`, `u`, integers; `f`, binary floats; `c`, complex numbers of two of them.
fn number(kind: &str, size: u64, order: Option<Order>) -> Option<StoredType> {
    let float = |bytes: u64| match bytes {
        2 => Some(FloatFormat::Binary16),
        4 => Some(FloatFormat::Binary32),
        8 => Some(FloatFormat::Binary64),
        _ => None,
    };
    Some(match (kind, size) {
        ("b", 1) => logical(Logical::Bool, StoredType::Int { bits: 8, signed: false, order: None }),
        ("i" | "u", 1 | 2 | 4 | 8) => StoredType::Int { bits: size * 8, signed: kind == "i", order: if size > 1 { order } else { None } },
        ("f", _) => StoredType::Float { format: float(size)?, order: order? },
        ("c", _) => logical(Logical::Complex, StoredType::Array { shape: vec![2], of: Box::new(StoredType::Float { format: float(size / 2)?, order: order? }) }),
        _ => return None,
    })
}

fn logical(logical: Logical, storage: StoredType) -> StoredType {
    StoredType::Logical { logical, storage: Box::new(storage) }
}

/// `U<n>`'s type: n UTF-32 code units, null-padded.
fn utf32(n: u64, order: Order) -> StoredType {
    let unit = StoredType::Int { bits: 32, signed: false, order: Some(order) };
    logical(Logical::String { encoding: Some(Encoding::Utf32), end: End::NullPadded }, StoredType::Array { shape: vec![n], of: Box::new(unit) })
}

/// `S<n>`'s type: n bytes of no encoding, null-padded.
fn null_padded(n: u64) -> StoredType {
    logical(Logical::String { encoding: None, end: End::NullPadded }, StoredType::Bytes { size: n })
}

/// The bytes of one element of a type the profile presents (each of whole bytes and less than
/// 2^64 of them, as its checks make it).
pub fn bytes(t: &StoredType) -> u64 {
    t.bytes().unwrap_or(u64::MAX)
}

/// A type string's presented type, `scalar` restricting it to the numbers, booleans, datetimes
/// and timedeltas a structure's fields may be.
fn simple(rules: &Rules, s: &str, scalar: bool) -> crate::error::Res<StoredType> {
    let mut chars = s.chars();
    let Some(first) = chars.next() else { return Err(Error::rejected("an empty type string")) };
    let o = order(first)?;
    let rest = chars.as_str();
    if let Some(why) = rules.entry("unsupported", rest).and_then(J::as_str) {
        return Err(Error::rejected(why));
    }
    let kind: String = rest.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    let after = &rest[kind.len()..];
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    let unit = &after[digits.len()..];
    let size: u64 = digits.parse().map_err(|_| Error::Rejected(format!("{s:?} is not a NumPy type string")))?;
    let need_order = |o: Option<Order>, item: u64| -> crate::error::Res<Option<Order>> {
        if item > 1 && o.is_none() {
            return Err(Error::rejected("a type of more than one byte with no byte order"));
        }
        Ok(if item > 1 { o } else { None })
    };
    match kind.as_str() {
        "M" | "m" if size == 8 => {
            let inner = unit.strip_prefix('[').and_then(|u| u.strip_suffix(']')).ok_or_else(|| Error::rejected("a datetime or timedelta without a unit"))?;
            let k: String = inner.chars().take_while(|c| c.is_ascii_digit()).collect();
            let u = &inner[k.len()..];
            let count: u64 = if k.is_empty() { 1 } else { k.parse().map_err(|_| Error::rejected("a unit's multiple past 2^64"))? };
            if rules.entry("units", u).is_none() || count == 0 {
                return Err(Error::rejected(format!("the unit {inner:?} is not one of NumPy's")));
            }
            let storage = StoredType::Int { bits: 64, signed: true, order: need_order(o, 8)? };
            let unit = u.to_string();
            Ok(logical(if kind == "M" { Logical::Instant { unit, count } } else { Logical::Duration { unit, count } }, storage))
        }
        _ if !unit.is_empty() => Err(Error::rejected(format!("{s:?} is not a NumPy type string"))),
        "U" | "S" | "a" | "V" if scalar => Err(Error::rejected(format!("a field of type {s}"))),
        "U" | "S" | "a" | "V" if size == 0 => Err(Error::rejected("a size of 0")),
        "U" => {
            size.checked_mul(4).ok_or_else(|| Error::rejected("a size past 2^64"))?;
            let order = o.ok_or_else(|| Error::rejected("a type of more than one byte with no byte order"))?;
            Ok(utf32(size, order))
        }
        "S" | "a" => Ok(null_padded(size)),
        "V" => Ok(StoredType::Bytes { size }),
        _ => {
            let t = rules.entry("types", &format!("{kind}{size}")).ok_or_else(|| Error::rejected(format!("{s:?} is not a NumPy type string")))?;
            let item = t["bytes"].as_u64().unwrap_or(1);
            let order = need_order(o, item)?;
            number(&kind, size, order).ok_or_else(|| Error::internal(format!("the table's type {kind}{size} is no number")))
        }
    }
}

/// A structure's presented type: its fields in order, packed, each a scalar type string or a
/// nested list, their multi-byte fields of one byte order.
fn structure(rules: &Rules, fields: &[Lit]) -> crate::error::Res<StoredType> {
    if fields.is_empty() {
        return Err(Error::rejected("a structure with no fields"));
    }
    let mut members: Vec<Member> = Vec::new();
    let mut names: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let (mut item, mut order): (u64, Option<Order>) = (0, None);
    for f in fields {
        let Lit::Tuple(parts) = f else { return Err(Error::rejected(format!("the field {} is not a tuple", f.repr()))) };
        let (name, d) = match &parts[..] {
            [Lit::Str(n), d] => (n, d),
            [_, _, _] => return Err(Error::rejected("a field of shape")),
            [Lit::Tuple(_), _] => return Err(Error::rejected("a field with a title")),
            _ => return Err(Error::rejected(format!("the field {} is not (name, descr)", f.repr()))),
        };
        if name.is_empty() {
            return Err(Error::rejected("a padding field"));
        }
        if !names.insert(name) {
            return Err(Error::rejected(format!("two fields named {name:?}")));
        }
        let t = match d {
            Lit::Str(s) => simple(rules, s, true)?,
            Lit::List(l) => structure(rules, l)?,
            other => return Err(Error::rejected(format!("the field {name:?}'s type {} is not a string or a list", other.repr()))),
        };
        if let Some(l) = t.order() {
            if order.is_some_and(|m| m != l) {
                return Err(Error::rejected("fields of two byte orders"));
            }
            order = Some(l);
        }
        let size = bytes(&t);
        members.push(Member { name: name.clone(), offset: item, of: t });
        item = item.checked_add(size).ok_or_else(|| Error::rejected("a structure past 2^64 bytes"))?;
    }
    Ok(StoredType::Struct { size: item, members })
}

/// The type of an element of `descr` as NumPy lays it out, whether or not the profile presents
/// it, for the description (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): None where
/// [`item_size`] is, and for a type of the machine's byte order (`=`, `|` or none on a type of
/// more than one byte), a long double, a datetime or timedelta of no unit (NumPy's generic one),
/// and a field of an empty name that is not padding (one of void bytes, which takes no member).
/// Its members' names are NumPy's: a comma string's `f0`, `f1` and on.
pub fn stored_type(descr: &Lit) -> Option<StoredType> {
    item_size(descr)?;
    let t = layout_type(descr)?;
    (t.bits()? > 0).then_some(t)
}

/// [`stored_type`] of any `descr`, of no bytes too.
fn layout_type(descr: &Lit) -> Option<StoredType> {
    match descr {
        Lit::Str(s) => string_type(s),
        Lit::Tuple(parts) => match &parts[..] {
            [d, shape] => subarray(layout_type(d)?, &shape_of(shape)?),
            _ => None,
        },
        Lit::List(fields) => {
            let (mut members, mut offset): (Vec<Member>, u64) = (Vec::new(), 0);
            let mut names: std::collections::HashSet<&str> = std::collections::HashSet::new();
            for f in fields {
                let Lit::Tuple(parts) = f else { return None };
                let (name, d, shape) = match &parts[..] {
                    [n, d] => (n, d, None),
                    [n, d, s] => (n, d, Some(s)),
                    _ => return None,
                };
                let (name, titled) = match name {
                    Lit::Str(n) => (n, false),
                    Lit::Tuple(t) => match &t[..] {
                        [_, Lit::Str(n)] => (n, true),
                        _ => return None,
                    },
                    _ => return None,
                };
                let mut t = layout_type(d)?;
                if let Some(s) = shape {
                    t = subarray(t, &shape_of(s)?)?;
                }
                let size = t.bits()? / 8;
                // NumPy's padding: an empty name, not a title's, of void bytes or a subarray (whose
                // type is void too)
                let padding = !titled && matches!(&t, StoredType::Bytes { .. } | StoredType::Array { .. });
                if name.is_empty() && !padding {
                    return None;
                }
                if !name.is_empty() {
                    if !names.insert(name) {
                        return None;
                    }
                    members.push(Member { name: name.clone(), offset, of: t });
                }
                offset = offset.checked_add(size)?;
            }
            Some(StoredType::Struct { size: offset, members })
        }
        _ => None,
    }
}

/// A shape: an integer, or a tuple of them.
fn shape_of(shape: &Lit) -> Option<Vec<u64>> {
    match shape {
        Lit::Int(k) => Some(vec![u64::try_from(*k).ok()?]),
        Lit::Tuple(ks) => ks.iter().map(|k| match k {
            Lit::Int(k) => u64::try_from(*k).ok(),
            _ => None,
        }).collect(),
        _ => None,
    }
}

/// `t` repeated over `shape`, as NumPy makes a subarray: `t` itself for an empty shape; a
/// subarray's elements may be subarrays themselves, which NumPy keeps nested.
fn subarray(t: StoredType, shape: &[u64]) -> Option<StoredType> {
    if shape.is_empty() {
        return Some(t);
    }
    Some(StoredType::Array { shape: shape.to_vec(), of: Box::new(t) })
}

/// A type string's type: a comma string's by [`comma_type`], else one type's by [`type_type`].
fn string_type(s: &str) -> Option<StoredType> {
    let t = s.strip_prefix(['<', '>', '|', '=']).unwrap_or(s);
    let repeated = t.starts_with(|c: char| c.is_ascii_digit() || c == '(');
    if s.contains(',') || repeated { comma_type(s) } else { type_type(s) }
}

/// One type's type, of the type strings [`type_size`] sizes.
fn type_type(s: &str) -> Option<StoredType> {
    let (o, t) = match s.chars().next() {
        Some(c @ ('<' | '>' | '|' | '=')) => (Some(c), &s[1..]),
        _ => (None, s),
    };
    let order = |bytes: u64| -> Option<Option<Order>> {
        match (bytes, o) {
            (0 | 1, _) => Some(None),
            (_, Some('<')) => Some(Some(Order::Little)),
            (_, Some('>')) => Some(Some(Order::Big)),
            _ => None,
        }
    };
    let kind: String = t.chars().take_while(char::is_ascii_alphabetic).collect();
    let rest = &t[kind.len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let unit = &rest[digits.len()..];
    let time = |kind: &str, unit: &str| -> Option<StoredType> {
        let inner = unit.strip_prefix('[')?.strip_suffix(']')?;
        let k: String = inner.chars().take_while(char::is_ascii_digit).collect();
        let u = match &inner[k.len()..] {
            "μs" => "us",
            u if crate::stored_type::UNITS.contains(&u) => u,
            _ => return None,
        };
        let count: u64 = if k.is_empty() { 1 } else { k.parse().ok().filter(|&c| c > 0)? };
        let storage = StoredType::Int { bits: 64, signed: true, order: order(8)? };
        let unit = u.to_string();
        Some(logical(if kind == "M" { Logical::Instant { unit, count } } else { Logical::Duration { unit, count } }, storage))
    };
    if kind.is_empty() {
        return (t == "?").then(|| logical(Logical::Bool, StoredType::Int { bits: 8, signed: false, order: None }));
    }
    if digits.is_empty() {
        if !unit.is_empty() {
            return None;
        }
        let (k, size) = match kind.as_str() {
            "b" => ("i", 1),
            "B" => ("u", 1),
            "c" => return Some(null_padded(1)),
            "h" => ("i", 2),
            "H" => ("u", 2),
            "e" => ("f", 2),
            "i" => ("i", 4),
            "I" => ("u", 4),
            "f" => ("f", 4),
            "q" => ("i", 8),
            "Q" => ("u", 8),
            "d" => ("f", 8),
            "F" => ("c", 8),
            "D" => ("c", 16),
            "S" => return Some(null_padded(0)),
            "U" => return Some(utf32(0, order(4)??)),
            "V" => return Some(StoredType::Bytes { size: 0 }),
            _ => return None,
        };
        return number(k, size, order(size)?);
    }
    let n: u64 = digits.parse().ok()?;
    match (kind.as_str(), n) {
        ("M" | "m", 8) => time(&kind, unit),
        _ if !unit.is_empty() => None,
        ("U", _) => Some(utf32(n, order(4)??)),
        ("S", _) => Some(null_padded(n)),
        ("V", _) => Some(StoredType::Bytes { size: n }),
        ("b" | "i" | "u" | "f" | "c", _) => number(kind.as_str(), n, order(n)?),
        _ => None,
    }
}

/// A comma string's type: a structure of its fields, named `f0`, `f1` and on, packed; one field
/// with no comma after it, that field's type (a subarray where it has a repeat count).
fn comma_type(s: &str) -> Option<StoredType> {
    let (fields, separated) = comma_fields(s)?;
    let mut members = Vec::with_capacity(fields.len());
    let mut offset = 0u64;
    for (k, (o, repeats, ty)) in fields.iter().enumerate() {
        let mut t = type_type(&format!("{}{ty}", o.map(String::from).unwrap_or_default()))?;
        if !repeats.trim().is_empty() {
            t = subarray(t, &repeats_shape(repeats)?)?;
        }
        if !separated {
            return Some(t);
        }
        let size = t.bits()? / 8;
        members.push(Member { name: format!("f{k}"), offset, of: t });
        offset = offset.checked_add(size)?;
    }
    Some(StoredType::Struct { size: offset, members })
}

/// The size in bytes of an element of `descr` as NumPy lays it out, whether or not the profile
/// presents it (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): its
/// [`layout_size`], where that is not 0. None for an object, whose elements are pointers rather
/// than bytes, for a size of 0 or past 2^64, for a type whose size is the machine's (`l`, `L`, `g`,
/// `G`, `p`, `P`), and for a `descr` that is no NumPy type.
pub fn item_size(descr: &Lit) -> Option<u64> {
    layout_size(descr).filter(|&n| n > 0)
}

/// The size of a type string of one type, as NumPy reads one with no comma: an optional byte
/// order (`<`, `>`, `|` or `=`) and the type, with no space. `U<n>`, 4n bytes; `S<n>` and `V<n>`,
/// n (`S`, `U` and `V` alone, 0); `M` and `m`, or `M8` and `m8` with or without a unit of NumPy's,
/// 8; a number or boolean, its digits, of a size NumPy has for its kind; a one-character code, its
/// fixed size. NumPy 2 has no `a`.
fn type_size(t: &str) -> Option<u64> {
    let t = t.strip_prefix(['<', '>', '|', '=']).unwrap_or(t);
    let kind: String = t.chars().take_while(char::is_ascii_alphabetic).collect();
    let rest = &t[kind.len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let unit = &rest[digits.len()..];
    // NumPy's datetime units, after a multiple (`[10s]`)
    let unit_ok = |u: &str| {
        let u = u.trim_start_matches(|c: char| c.is_ascii_digit());
        ["Y", "M", "W", "D", "h", "m", "s", "ms", "us", "μs", "ns", "ps", "fs", "as", "generic"].contains(&u)
    };
    let datetime_unit = unit.strip_prefix('[').and_then(|u| u.strip_suffix(']')).is_some_and(unit_ok);
    if kind.is_empty() {
        // `?`, the boolean's code, is the one code that is not a letter
        return (t == "?").then_some(1);
    }
    if digits.is_empty() {
        if !unit.is_empty() {
            // a unit follows `M8` or `m8`, never `M` or `m` alone
            return None;
        }
        return match kind.as_str() {
            "M" | "m" => Some(8),
            "b" | "B" | "c" => Some(1),
            "h" | "H" | "e" => Some(2),
            "i" | "I" | "f" => Some(4),
            "q" | "Q" | "d" | "F" => Some(8),
            "D" => Some(16),
            "S" | "U" | "V" => Some(0),
            // `l`, `L`, `g`, `G`, `p`, `P`: the machine's sizes, which a header does not give
            _ => None,
        };
    }
    let n: u64 = digits.parse().ok()?;
    match (kind.as_str(), n) {
        ("M" | "m", 8) if unit.is_empty() || datetime_unit => Some(8),
        _ if !unit.is_empty() => None,
        ("U", _) => n.checked_mul(4),
        ("S" | "V", _) => Some(n),
        ("b", 1) | ("i" | "u", 1 | 2 | 4 | 8) | ("f", 2 | 4 | 8 | 12 | 16) | ("c", 8 | 16 | 24 | 32) => Some(n),
        _ => None,
    }
}

/// A repeat count of a comma string's field (`3`, `2,3`, `(2,3)`, `(2,)`, `()`, with spaces about
/// them), as Python's `ast.literal_eval` reads it: the product of its integers (1 for `()`); None
/// for a parenthesized single number with no comma (`(2)`, which NumPy refuses), an empty one
/// other than the last after a comma (`(2,,3)`), or an integer of a leading zero (`02`) but zeros.
fn repeats_count(r: &str) -> Option<u64> {
    repeats_shape(r)?.iter().try_fold(1u64, |acc, &n| acc.checked_mul(n))
}

/// A repeat count's integers, the shape of its field's subarray (none for `()`), as
/// [`repeats_count`] reads them.
fn repeats_shape(r: &str) -> Option<Vec<u64>> {
    let t = r.trim();
    let (inner, parenthesized) = match t.strip_prefix('(') {
        Some(i) => (i.strip_suffix(')')?, true),
        None => (t, false),
    };
    if parenthesized && inner.trim().is_empty() {
        return Some(Vec::new());
    }
    if parenthesized && !inner.contains(',') {
        return None;
    }
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    let mut shape = Vec::with_capacity(parts.len());
    for (k, p) in parts.iter().enumerate() {
        if p.is_empty() {
            // one empty part, last, after a comma: `(2,)`, `2,`
            if k + 1 == parts.len() && k > 0 {
                continue;
            }
            return None;
        }
        if p.len() > 1 && p.starts_with('0') && !p.bytes().all(|c| c == b'0') {
            return None;
        }
        shape.push(p.parse().ok()?);
    }
    Some(shape)
}

/// A field of a comma string: its byte order, its repeat count's text and its type's.
type CommaField = (Option<char>, String, String);

/// A comma string's size: its fields' sizes summed (one field and no comma: that field's).
fn comma_size(s: &str) -> Option<u64> {
    let (fields, _) = comma_fields(s)?;
    let mut total = 0u64;
    for (o, repeats, ty) in &fields {
        let mut size = type_size(&format!("{}{ty}", o.map(String::from).unwrap_or_default()))?;
        if !repeats.trim().is_empty() {
            size = size.checked_mul(repeats_count(repeats)?)?;
        }
        total = total.checked_add(size)?;
    }
    Some(total)
}

/// A comma string's fields, as NumPy's `_commastring` reads one: fields, each an optional byte
/// order, an optional repeat count, an optional byte order and a type (`[A-Za-z0-9.?]*` and an
/// optional bracketed unit), separated by commas with spaces about them, a trailing comma and
/// trailing spaces allowed. Each field is its byte order, its repeat count's text and its type's;
/// and whether a comma follows any field.
fn comma_fields(s: &str) -> Option<(Vec<CommaField>, bool)> {
    let b = s.as_bytes();
    let n = b.len();
    let order = |pos: &mut usize| -> Option<u8> {
        let c = *b.get(*pos)?;
        b"<>|=".contains(&c).then(|| {
            *pos += 1;
            c
        })
    };
    let (mut pos, mut fields, mut separated) = (0usize, Vec::new(), false);
    while pos < n {
        let o1 = order(&mut pos);
        // the repeats: ` *[(]?[ ,0-9]*[)]? *`
        let r0 = pos;
        while b.get(pos) == Some(&b' ') {
            pos += 1;
        }
        if b.get(pos) == Some(&b'(') {
            pos += 1;
        }
        while b.get(pos).is_some_and(|c| *c == b' ' || *c == b',' || c.is_ascii_digit()) {
            pos += 1;
        }
        if b.get(pos) == Some(&b')') {
            pos += 1;
        }
        while b.get(pos) == Some(&b' ') {
            pos += 1;
        }
        let repeats = &s[r0..pos];
        let o2 = order(&mut pos);
        // the type: `[A-Za-z0-9.?]*`, then a unit `\[[a-zA-Z0-9,.]+\]` if one is whole
        let t0 = pos;
        while b.get(pos).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'.' || *c == b'?') {
            pos += 1;
        }
        if b.get(pos) == Some(&b'[') {
            let mut q = pos + 1;
            while b.get(q).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b',' || *c == b'.') {
                q += 1;
            }
            if q > pos + 1 && b.get(q) == Some(&b']') {
                pos = q + 1;
            }
        }
        let ty = &s[t0..pos];
        // then the end, trailing spaces, or a comma with spaces about it
        if pos < n {
            if s[pos..].chars().all(char::is_whitespace) {
                pos = n;
            } else {
                let rest = s[pos..].trim_start();
                let rest = rest.strip_prefix(',')?;
                separated = true;
                pos = n - rest.trim_start().len();
            }
        }
        let o = match (o1, o2) {
            // NumPy maps `=` to the reading machine's order before comparing: refkv takes a
            // little-endian one's, as the table of NumPy's sizes was made on, and then the order
            // written beside it
            (Some(a), Some(c)) if a != c && !matches!((a, c), (b'=', b'<') | (b'<', b'=')) => return None,
            (Some(b'='), Some(c)) => Some(c as char),
            (Some(a), _) | (None, Some(a)) => Some(a as char),
            (None, None) => None,
        };
        fields.push((o, repeats.to_string(), ty.to_string()));
    }
    Some((fields, separated))
}

/// A shape's element count: an integer, or a tuple of them.
fn shape_count(shape: &Lit) -> Option<u64> {
    match shape {
        Lit::Int(k) => u64::try_from(*k).ok(),
        Lit::Tuple(ks) => ks.iter().try_fold(1u64, |acc, k| match k {
            Lit::Int(k) => acc.checked_mul(u64::try_from(*k).ok()?),
            _ => None,
        }),
        _ => None,
    }
}

/// A type string's size: a comma string's (one with a comma, or that starts, after an optional
/// byte order, with a repeat count) by [`comma_size`]; else one type's, by [`type_size`].
fn string_size(s: &str) -> Option<u64> {
    let t = s.strip_prefix(['<', '>', '|', '=']).unwrap_or(s);
    let repeated = t.starts_with(|c: char| c.is_ascii_digit() || c == '(');
    if s.contains(',') || repeated { comma_size(s) } else { type_size(s) }
}

/// The size in bytes of an element of `descr`, 0 for a type of no bytes (`|S0`, `|V0`, `<U0`, or
/// a structure of such fields): a type string's ([`string_size`]); a structure's, its fields'
/// summed (a field of shape repeated over it, a field's type a type string, a structure, or a
/// (type, shape) tuple; padding fields, named `""`, counted), None where two fields share a name,
/// which NumPy refuses; a (type, shape) tuple's.
pub fn layout_size(descr: &Lit) -> Option<u64> {
    match descr {
        Lit::Str(s) => string_size(s),
        Lit::Tuple(parts) => match &parts[..] {
            [d, shape] => layout_size(d)?.checked_mul(shape_count(shape)?),
            _ => None,
        },
        Lit::List(fields) => {
            let mut names = std::collections::HashSet::new();
            let mut total = 0u64;
            for f in fields {
                let Lit::Tuple(parts) = f else { return None };
                let (name, d, shape) = match &parts[..] {
                    [n, d] => (n, d, None),
                    [n, d, s] => (n, d, Some(s)),
                    _ => return None,
                };
                // names and string titles share one namespace, as NumPy has them: a string title
                // that is another field's name or title, or its own field's name, is refused; a
                // title of another kind is NumPy's to keep, and takes no name
                let (title, name) = match name {
                    Lit::Str(n) => (None, n),
                    Lit::Tuple(t) => match &t[..] {
                        [Lit::Str(title), Lit::Str(n)] => (Some(title), n),
                        [_, Lit::Str(n)] => (None, n),
                        _ => return None,
                    },
                    _ => return None,
                };
                if title.is_some_and(|t| t == name || !names.insert(t.clone())) {
                    return None;
                }
                if !name.is_empty() && !names.insert(name.clone()) {
                    return None;
                }
                let mut size = layout_size(d)?;
                if let Some(s) = shape {
                    size = size.checked_mul(shape_count(s)?)?;
                }
                total = total.checked_add(size)?;
            }
            Some(total)
        }
        _ => None,
    }
}

/// A header's `descr` as the type the profile presents (§3
/// <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#3-data-types>), or why it is
/// not presented.
pub fn dtype(rules: &Rules, descr: &Lit) -> crate::error::Res<StoredType> {
    match descr {
        Lit::Str(s) => simple(rules, s, false),
        Lit::List(l) => structure(rules, l),
        other => Err(Error::rejected(format!("{} is not a type string or a list", other.repr()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> &'static Rules {
        crate::rules::of("npy")
    }

    /// The literals NumPy writes, and the variations the grammar allows, each read.
    #[test]
    fn reads_headers() {
        let cases: &[(&str, Header)] = &[
            ("{'descr': '<f8', 'fortran_order': False, 'shape': (3, 4), }          \n",
             Header { descr: Lit::Str("<f8".into()), fortran_order: false, shape: vec![3, 4] }),
            ("{'descr': '|u1', 'fortran_order': True, 'shape': (7,), }", Header { descr: Lit::Str("|u1".into()), fortran_order: true, shape: vec![7] }),
            ("{\"shape\": (), \"descr\": \"<i2\", \"fortran_order\": False}", Header { descr: Lit::Str("<i2".into()), fortran_order: false, shape: vec![] }),
            ("{'descr': [('a', '<f4'), ('b\\'c', [('d', '|u1')])], 'fortran_order': False, 'shape': (2,)}",
             Header {
                 descr: Lit::List(vec![
                     Lit::Tuple(vec![Lit::Str("a".into()), Lit::Str("<f4".into())]),
                     Lit::Tuple(vec![Lit::Str("b'c".into()), Lit::List(vec![Lit::Tuple(vec![Lit::Str("d".into()), Lit::Str("|u1".into())])])]),
                 ]),
                 fortran_order: false,
                 shape: vec![2],
             }),
            ("{'descr': '\\u00e9', 'fortran_order': False, 'shape': (0, 2)}", Header { descr: Lit::Str("é".into()), fortran_order: false, shape: vec![0, 2] }),
            ("{'descr': '<f8', 'fortran_order': False, 'shape': (2L, 3L), }", Header { descr: Lit::Str("<f8".into()), fortran_order: false, shape: vec![2, 3] }),
        ];
        for (text, want) in cases {
            assert_eq!(&parse(text, 64).unwrap(), want, "{text}");
        }
    }

    #[test]
    fn rejects_a_header_that_is_not_a_dictionary() {
        assert!(parse("['descr']", 64).unwrap_err().to_string().starts_with("'{' expected"));
    }

    #[test]
    fn rejects_a_missing_key() {
        assert_eq!(parse("{'descr': '<f8', 'shape': (1,)}", 64).unwrap_err(), Error::rejected("its keys are [\"descr\", \"shape\"], not descr, fortran_order and shape"));
    }

    #[test]
    fn rejects_a_repeated_key() {
        assert_eq!(parse("{'descr': '<f8', 'descr': '<f8'}", 64).unwrap_err(), Error::rejected("the key \"descr\" twice"));
    }

    #[test]
    fn rejects_a_one_value_tuple_without_its_comma() {
        assert!(parse("{'descr': '<f8', 'fortran_order': False, 'shape': (3)}", 64).unwrap_err().to_string().starts_with("a tuple of one value without its comma"));
    }

    #[test]
    fn rejects_a_shape_that_is_not_integers() {
        assert_eq!(parse("{'descr': '<f8', 'fortran_order': False, 'shape': ('a',)}", 64).unwrap_err(), Error::rejected("'a' in shape, not an integer"));
    }

    #[test]
    fn rejects_a_shape_past_the_rank_limit() {
        let text = format!("{{'descr': '<f8', 'fortran_order': False, 'shape': ({}), }}", "1, ".repeat(65));
        assert_eq!(parse(&text, 64).unwrap_err(), Error::rejected("a shape of 65 axes, more than 64"));
    }

    #[test]
    fn rejects_text_after_the_dictionary() {
        assert_eq!(parse("{'descr': '<f8', 'fortran_order': False, 'shape': ()} x", 64).unwrap_err(), Error::rejected("text after the dictionary, at character 54"));
    }

    #[test]
    fn rejects_an_unknown_escape() {
        assert_eq!(parse("{'d\\q': 1}", 64).unwrap_err(), Error::rejected("the escape \\q in a string"));
    }

    /// The IR's type of every `descr` it models, presented or not (None for the rest), as its JSON
    /// form; and where the profile presents the `descr`, its presented type is that one.
    #[test]
    fn types_every_descr() {
        let int = |bits: u64, signed: bool, order: Option<&str>| json!({"kind": "int", "bits": bits, "signed": signed, "order": order});
        let float = |format: &str, order: &str| json!({"kind": "float", "format": format, "order": order});
        let over = |kind: &str, storage: J| json!({"kind": kind, "storage": storage});
        let bytes = |size: u64| json!({"kind": "bytes", "size": size});
        let s = |size: u64| json!({"kind": "string", "encoding": null, "end": "null_padded", "storage": bytes(size)});
        let member = |name: &str, offset: u64, t: J| json!({"name": name, "offset": offset, "type": t});
        let array = |shape: J, of: J| json!({"kind": "array", "shape": shape, "of": of});
        let cases: Vec<(&str, Option<J>)> = vec![
            ("'|b1'", Some(over("bool", int(8, false, None)))),
            ("'?'", Some(over("bool", int(8, false, None)))),
            ("'<i1'", Some(int(8, true, None))),
            ("'B'", Some(int(8, false, None))),
            ("'>u2'", Some(int(16, false, Some("big")))),
            ("'<h'", Some(int(16, true, Some("little")))),
            ("'<f2'", Some(float("binary16", "little"))),
            ("'>f8'", Some(float("binary64", "big"))),
            ("'<c8'", Some(over("complex", array(json!([2]), float("binary32", "little"))))),
            ("'>D'", Some(over("complex", array(json!([2]), float("binary64", "big"))))),
            ("'<M8[ns]'", Some(json!({"kind": "instant", "unit": "ns", "count": 1, "storage": int(64, true, Some("little"))}))),
            ("'>m8[10s]'", Some(json!({"kind": "duration", "unit": "s", "count": 10, "storage": int(64, true, Some("big"))}))),
            ("'<U3'", Some(json!({"kind": "string", "encoding": "utf32", "end": "null_padded", "storage": array(json!([3]), int(32, false, Some("little")))}))),
            ("'|S5'", Some(s(5))),
            ("'c'", Some(s(1))),
            ("'|V2'", Some(bytes(2))),
            ("[('x', '>f4'), ('y', [('z', '|u1')])]", Some(json!({"kind": "struct", "size": 5, "members": [
                member("x", 0, float("binary32", "big")),
                member("y", 4, json!({"kind": "struct", "size": 1, "members": [member("z", 0, int(8, false, None))]})),
            ]}))),
            // padding, a title, a field of shape, two byte orders, a string field and one of no bytes
            ("[('a', '<f4'), ('', '|V4'), (('t', 'b'), '>i2', (2, 3)), ('c', '|S3'), ('d', '|S0')]", Some(json!({"kind": "struct", "size": 23, "members": [
                member("a", 0, float("binary32", "little")),
                member("b", 8, array(json!([2, 3]), int(16, true, Some("big")))),
                member("c", 20, s(3)),
                member("d", 23, s(0)),
            ]}))),
            ("[('a', ('<i2', (2,)), 3)]", Some(json!({"kind": "struct", "size": 12, "members": [member("a", 0, array(json!([3]), array(json!([2]), int(16, true, Some("little")))))]}))),
            ("[('', '<i4', (2,)), ('a', '<f4')]", Some(json!({"kind": "struct", "size": 12, "members": [member("a", 8, float("binary32", "little"))]}))),
            ("[(('t', ''), '|V4'), ('b', '<f4')]", None),
            ("'=2<f4'", Some(array(json!([2]), float("binary32", "little")))),
            ("'<2=f4'", Some(array(json!([2]), float("binary32", "little")))),
            ("'<M8[μs]'", Some(json!({"kind": "instant", "unit": "us", "count": 1, "storage": int(64, true, Some("little"))}))),
            ("'(2,3)<f4'", Some(array(json!([2, 3]), float("binary32", "little")))),
            ("'<f8,<i4'", Some(json!({"kind": "struct", "size": 12, "members": [
                member("f0", 0, float("binary64", "little")),
                member("f1", 8, int(32, true, Some("little"))),
            ]}))),
            ("'<f8,'", Some(json!({"kind": "struct", "size": 8, "members": [member("f0", 0, float("binary64", "little"))]}))),
            ("'|O'", None),
            ("'<f16'", None),
            ("'<M8'", None),
            ("'=f8'", None),
            ("'|f8'", None),
            ("'<d'", Some(float("binary64", "little"))),
            ("'d'", None),
            ("'<l'", None),
            ("'|S0'", None),
            ("[('', '<f4')]", None),
        ];
        for (text, want) in cases {
            let descr = parse(&format!("{{'descr': {text}, 'fortran_order': False, 'shape': ()}}"), 64).unwrap().descr;
            let t = stored_type(&descr);
            assert_eq!(t.as_ref().map(StoredType::to_json), want, "{text}");
            assert_eq!(t.as_ref().map(StoredType::problem), t.as_ref().map(|_| None), "{text}");
            if let Ok(presented) = dtype(rules(), &descr) {
                assert_eq!(Some(presented), t, "{text}");
            }
        }
    }

    /// The element size of every `descr`, presented or not: NumPy's `itemsize` (for a structure,
    /// with its padding fields and fields of shape).
    #[test]
    fn sizes_every_descr() {
        let s = |x: &str| Lit::Str(x.into());
        let field = |n: &str, d: Lit| Lit::Tuple(vec![s(n), d]);
        let cases: Vec<(Lit, u64)> = vec![
            (s("|b1"), 1),
            (s("<f8"), 8),
            (s("<f16"), 16),
            (s("<f12"), 12),
            (s("<c32"), 32),
            (s("<c24"), 24),
            (s("<M8"), 8),
            (s("<M8[ns]"), 8),
            (s(">m8[10s]"), 8),
            (s("<U3"), 12),
            (s("|S5"), 5),
            (s("|V2"), 2),
            (s("|V3000000000000000000"), 3_000_000_000_000_000_000),
            (s("<U1000000000000000000"), 4_000_000_000_000_000_000),
            (Lit::List(vec![field("a", s("<f4")), field("", s("|V4")), field("b", s(">i2"))]), 10),
            (Lit::List(vec![Lit::Tuple(vec![Lit::Tuple(vec![s("title"), s("a")]), s("<u2")]), field("b", s("|S3"))]), 5),
            (Lit::List(vec![Lit::Tuple(vec![s("a"), s("<f4"), Lit::Tuple(vec![Lit::Int(2), Lit::Int(3)])]), Lit::Tuple(vec![s("b"), s("|u1"), Lit::Int(4)])]), 28),
            (Lit::List(vec![field("x", Lit::List(vec![field("y", s("<U2"))]))]), 8),
        ];
        for (descr, size) in cases {
            assert_eq!(item_size(&descr), Some(size), "{descr:?}");
            if let Some(t) = stored_type(&descr) {
                assert_eq!(t.bits(), size.checked_mul(8), "{descr:?}");
            }
        }
    }

    /// The item size of each `descr` below is NumPy's: `np.lib.format.descr_to_dtype(descr).itemsize`
    /// as NumPy 2.5.3 gives it (None where NumPy refuses the `descr`, its type holds objects, or its
    /// size is 0), a table made with NumPy and kept here.
    #[test]
    fn sizes_every_descr_as_numpy_does() {
        let cases: &[(&str, Option<u64>)] = &[
            (r#"'<f8'"#, Some(8)),
            (r#"'|b1'"#, Some(1)),
            (r#"'<i2'"#, Some(2)),
            (r#"'>u8'"#, Some(8)),
            (r#"'<f2'"#, Some(2)),
            (r#"'<c8'"#, Some(8)),
            (r#"'>c16'"#, Some(16)),
            (r#"'?'"#, Some(1)),
            (r#"'b'"#, Some(1)),
            (r#"'B'"#, Some(1)),
            (r#"'<h'"#, Some(2)),
            (r#"'>H'"#, Some(2)),
            (r#"'<i'"#, Some(4)),
            (r#"'I'"#, Some(4)),
            (r#"'<q'"#, Some(8)),
            (r#"'>Q'"#, Some(8)),
            (r#"'<e'"#, Some(2)),
            (r#"'f'"#, Some(4)),
            (r#"'<d'"#, Some(8)),
            (r#"'F'"#, Some(8)),
            (r#"'>D'"#, Some(16)),
            (r#"'<M8[ns]'"#, Some(8)),
            (r#"'>m8[10s]'"#, Some(8)),
            (r#"'<M8'"#, Some(8)),
            (r#"'<m8'"#, Some(8)),
            (r#"'|S5'"#, Some(5)),
            (r#"'|S0'"#, None),
            (r#"'|V0'"#, None),
            (r#"'<U0'"#, None),
            (r#"'<U3'"#, Some(12)),
            (r#"'|V7'"#, Some(7)),
            (r#"'|O'"#, None),
            (r#"'<f8,<i4'"#, Some(12)),
            (r#"'<f8,(2,3)<i2'"#, Some(20)),
            (r#"'(2,3)<f4'"#, Some(24)),
            (r#"'(4,)|u1'"#, Some(4)),
            (r#"'3<i2'"#, Some(6)),
            (r#"[('a', '<f4'), ('b', '|S0')]"#, Some(4)),
            (r#"[('a', '|S0')]"#, None),
            (r#"[('a', '<f4'), ('', '|V4'), ('b', '>i2')]"#, Some(10)),
            (r#"[(('t', 'a'), '<u2'), ('b', '|S3')]"#, Some(5)),
            (r#"[('a', '<f4', (2, 3)), ('b', '|u1', 4)]"#, Some(28)),
            (r#"[('a', ('<f4', (2,)))]"#, Some(8)),
            (r#"[('x', [('y', '<U2')])]"#, Some(8)),
            (r#"[('a', '<i4'), ('a', '<i2')]"#, None),
            (r#"[(('a', 'b'), '<u2'), ('a', '<f4')]"#, None),
            (r#"[(('t', 'a'), '<u2'), (('t', 'b'), '<f4')]"#, None),
            (r#"[(('a', 'a'), '<u2')]"#, None),
            (r#"[((1, 'a'), '<u2')]"#, Some(2)),
            (r#"[((True, 'a'), '<u2'), ('b', '<f4')]"#, Some(6)),
            (r#"[('a', '|O')]"#, None),
            (r#"[('a', '<h'), ('b', 'B'), ('c', '<D'), ('d', '?')]"#, Some(20)),
            (r#"[('a', '<f8,<i4')]"#, Some(12)),
            (r#"'<f3'"#, None),
            (r#"'<i5'"#, None),
            (r#"'|b2'"#, None),
            (r#"'<M8[bogus]'"#, None),
            (r#"'<q8'"#, None),
            (r#"'<a5'"#, None),
            (r#"'a5'"#, None),
            (r#"'!f8'"#, None),
            (r#"'M[ns]'"#, None),
            (r#"'(2)<f4'"#, None),
            (r#"'(2,,3)<f4'"#, None),
            (r#"' <i8'"#, None),
            (r#"'<i8 '"#, None),
            (r#"'i4,'"#, Some(4)),
            (r#"'<f8,'"#, Some(8)),
            (r#"'(2,)<f4,'"#, Some(8)),
            (r#"'2,3<f4'"#, Some(24)),
            (r#"'<2f4'"#, Some(8)),
            (r#"'i4 ,i2'"#, Some(6)),
            (r#"'i4, '"#, Some(4)),
            (r#"'M'"#, Some(8)),
            (r#"'S'"#, None),
            (r#"'(2,)<f4,<i2'"#, Some(10)),
            (r#"'<f8,<i4,'"#, Some(12)),
            (r#"'()<f4'"#, Some(4)),
            (r#"'() f4'"#, Some(4)),
            (r#"'02f4'"#, None),
            (r#"'(02,)f4'"#, None),
            (r#"'2,03f4'"#, None),
            (r#"'00f4'"#, None),
            (r#"[('a', '<f4'), ('b', '00f4')]"#, Some(4)),
            (r#"'=2<f4'"#, Some(8)),
            (r#"'<2=f4'"#, Some(8)),
        ];
        for &(text, want) in cases {
            let descr = parse(&format!("{{'descr': {text}, 'fortran_order': False, 'shape': ()}}"), 64).unwrap().descr;
            assert_eq!(item_size(&descr), want, "{text}");
            if let Some(t) = stored_type(&descr) {
                assert_eq!(t.bits(), want.and_then(|n| n.checked_mul(8)), "{text}");
            }
        }
    }

    /// A type of no bytes has a layout size of 0, and so does a structure of such fields; the item
    /// size is None only at the top, so a structure with one such field has its other fields' size.
    #[test]
    fn sizes_a_type_of_no_bytes_0_within_a_structure() {
        let s = |x: &str| Lit::Str(x.into());
        for d in ["|S0", "|V0", "<U0", "S", "V"] {
            assert_eq!((layout_size(&s(d)), item_size(&s(d))), (Some(0), None), "{d}");
        }
        let zero = Lit::List(vec![Lit::Tuple(vec![s("a"), s("<f4")]), Lit::Tuple(vec![s("b"), s("|S0")])]);
        assert_eq!(item_size(&zero), Some(4));
    }

    /// The types whose sizes are the machine's: a header does not give them, so they have none.
    #[test]
    fn sizes_no_type_of_the_machines_size() {
        for d in ["<l", "L", "<g", "G", "p", "P"] {
            assert_eq!(item_size(&Lit::Str(d.into())), None, "{d}");
        }
    }

    /// No size: an object, a size of 0, one past 2^64, a string that is no type.
    #[test]
    fn sizes_no_object_or_impossible_descr() {
        for d in ["|O", "|O8", "|S0", "<U5000000000000000000", "<q8", "<f8[s]", "=x", "<f3", "<i5", "|b2", "<c7", "<M8[bogus]", "<M4"] {
            assert_eq!(item_size(&Lit::Str(d.into())), None, "{d}");
        }
        assert_eq!(item_size(&Lit::List(vec![Lit::Tuple(vec![Lit::Str("a".into()), Lit::Str("|O".into())])])), None);
    }

    #[test]
    fn does_not_present_an_object_array() {
        assert_eq!(dtype(rules(), &Lit::Str("|O".into())).unwrap_err(), Error::rejected("an object array holds a pickle"));
    }

    #[test]
    fn does_not_present_a_long_double() {
        assert_eq!(dtype(rules(), &Lit::Str("<f16".into())).unwrap_err(), Error::rejected("a long double has no Zarr data type"));
    }

    #[test]
    fn does_not_present_a_datetime_without_a_unit() {
        assert_eq!(dtype(rules(), &Lit::Str("<M8".into())).unwrap_err(), Error::rejected("a datetime or timedelta without a unit"));
    }

    #[test]
    fn does_not_present_a_native_byte_order() {
        assert_eq!(dtype(rules(), &Lit::Str("=f8".into())).unwrap_err(), Error::rejected("its byte order '=' is not <, > or |"));
    }

    #[test]
    fn does_not_present_a_multi_byte_type_without_a_byte_order() {
        assert_eq!(dtype(rules(), &Lit::Str("|f8".into())).unwrap_err(), Error::rejected("a type of more than one byte with no byte order"));
    }

    #[test]
    fn does_not_present_a_size_of_zero() {
        assert_eq!(dtype(rules(), &Lit::Str("|S0".into())).unwrap_err(), Error::rejected("a size of 0"));
    }

    #[test]
    fn does_not_present_a_padding_field() {
        let d = Lit::List(vec![Lit::Tuple(vec![Lit::Str("".into()), Lit::Str("|V4".into())])]);
        assert_eq!(dtype(rules(), &d).unwrap_err(), Error::rejected("a padding field"));
    }

    #[test]
    fn does_not_present_a_field_of_shape() {
        let d = Lit::List(vec![Lit::Tuple(vec![Lit::Str("a".into()), Lit::Str("<f4".into()), Lit::Tuple(vec![Lit::Int(2)])])]);
        assert_eq!(dtype(rules(), &d).unwrap_err(), Error::rejected("a field of shape"));
    }

    #[test]
    fn does_not_present_a_string_field() {
        let d = Lit::List(vec![Lit::Tuple(vec![Lit::Str("a".into()), Lit::Str("|S3".into())])]);
        assert_eq!(dtype(rules(), &d).unwrap_err(), Error::rejected("a field of type |S3"));
    }

    #[test]
    fn does_not_present_fields_of_two_byte_orders() {
        let d = Lit::List(vec![
            Lit::Tuple(vec![Lit::Str("a".into()), Lit::Str("<f4".into())]),
            Lit::Tuple(vec![Lit::Str("b".into()), Lit::Str(">i2".into())]),
        ]);
        assert_eq!(dtype(rules(), &d).unwrap_err(), Error::rejected("fields of two byte orders"));
    }

    #[test]
    fn shows_a_descr_as_python_does() {
        let d = Lit::List(vec![Lit::Tuple(vec![Lit::Str("a".into()), Lit::Str("<f4".into()), Lit::Tuple(vec![Lit::Int(2)])])]);
        assert_eq!(d.repr(), "[('a', '<f4', (2,))]");
    }
}
