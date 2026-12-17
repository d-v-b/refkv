//! A store's JSON documents as the store profiles read them
//! (spec/zarrify.md §1.6 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>):
//! UTF-8 without a byte order mark, at most 16 MiB, nesting at most 256 deep, no `NaN` or
//! `Infinity` literal, every number finite in binary64, a repeated member the last one
//! written (in the place of the first). An integer literal (no fraction, no exponent) keeps
//! every digit, so a document's members are copied exactly; any other number is its
//! binary64 value. A string keeps the literal it was written as, so that one with an
//! unpaired surrogate escape is copied as written.
//!
//! [`parse`] also gives the extents of a top-level object's members' values, which a
//! store parser makes the values of the document's IR. [`json_size`] counts the bytes a JSON value
//! is written in, and [`to_text`] writes it.

use crate::error::Error;
use crate::infra::deep::grow;

use serde_json::Value as J;
use std::collections::HashMap;

/// A document's most bytes, and how deep its arrays and objects nest at most, unless the caller
/// sets the limits `json_bytes` and `json_depth` (`crate::limits`; [`Within`]).
pub const MAX_DOCUMENT: u64 = 1 << 24;
pub const MAX_DEPTH: usize = 256;

/// The bounds a document is read within: its bytes and its depth, each a limit the caller may set
/// (`json_bytes`, `json_depth`), or the defaults of a document no caller's limit reaches (a
/// listing's, [`Within::PLAIN`]), past which it is rejected naming none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Within {
    pub bytes: u64,
    pub depth: usize,
    /// whether the bounds are the caller's limits, which a document past them is refused naming
    named: bool,
}

impl Within {
    /// The bounds of a document no caller's limit reaches, at the defaults: one past them is
    /// rejected, naming no limit.
    pub const PLAIN: Within = Within { bytes: MAX_DOCUMENT, depth: MAX_DEPTH, named: false };

    /// The bounds of text refkv wrote itself of what it read within the caller's limits (a
    /// description's or an output's document, which a projection reads back): none of its own,
    /// the reads it was written of having been bounded; past them nothing is refused.
    pub const OWN: Within = Within { bytes: u64::MAX, depth: usize::MAX, named: false };

    /// The bounds of a store's documents under the caller's `limits`.
    pub fn of(limits: &crate::limits::Limits) -> Within {
        let depth = limits.or("json_depth", MAX_DEPTH as u64);
        Within { bytes: limits.or("json_bytes", MAX_DOCUMENT), depth: usize::try_from(depth).unwrap_or(usize::MAX), named: true }
    }

    /// These bounds, nesting one level deeper: a document the parser built from documents it read
    /// (such as a node's source metadata, which nests its attributes one level deeper).
    pub fn deeper(self) -> Within {
        Within { depth: self.depth.saturating_add(1), ..self }
    }

    /// The bounds of a document read again that the parser read within these, or that refkv wrote
    /// of such documents (a description's or a plan's text, which the plan or the projection reads
    /// back): its levels never below the defaults' (lowered, they refuse no document read within
    /// the defaults; raised, they bound it as they did what it was written of), and no bound on
    /// its bytes, which refkv's text of a document may hold more of than the document (a number
    /// written again). The caller's limits were held to when the source was read, so a document
    /// past these is refused naming no limit.
    pub fn or_defaults(self) -> Within {
        Within { bytes: u64::MAX, depth: self.depth.max(MAX_DEPTH), named: false }
    }

    /// The refusal of a document of `n` bytes, past `self.bytes`: `what` names it.
    pub fn too_long(&self, what: String) -> Error {
        if self.named { Error::over("json_bytes", what) } else { Error::Rejected(what) }
    }

    /// The refusal of a document that nests past `self.depth`: `what` says how deep.
    pub(crate) fn too_deep(&self, what: String) -> Error {
        if self.named { Error::over("json_depth", what) } else { Error::Rejected(what) }
    }
}

/// A string: its text, its literal as written, and where its unpaired surrogate escapes are
/// (`lone`: the byte offsets in `text` of each one's marker, `\u{FFFD}` and the escape's four
/// hex digits in lower case): two strings are one when their texts and markers are.
#[derive(Clone, Debug)]
pub struct Js {
    pub text: String,
    pub raw: String,
    pub lone: Vec<u32>,
}

impl Js {
    pub fn new(s: &str) -> Js {
        Js { text: s.to_string(), raw: serde_json::to_string(s).unwrap(), lone: Vec::new() }
    }
}

impl Js {
    /// The text, when no escape in it left a surrogate unpaired.
    pub fn as_str(&self) -> Option<&str> {
        self.lone.is_empty().then_some(self.text.as_str())
    }
}

impl PartialEq for Js {
    fn eq(&self, o: &Js) -> bool {
        self.text == o.text && self.lone == o.lone
    }
}

/// A JSON value. `Int` is an integer literal's digits (with its sign; `-0` is `0`). As deep as
/// the document it was read from: it is copied and compared a level at a time
/// (`crate::infra::deep`), and dropped with its arrays' and objects' values held in a list.
#[derive(Debug)]
pub enum Jv {
    Null,
    Bool(bool),
    Int(String),
    Float(f64),
    Str(Js),
    Arr(Vec<Jv>),
    Obj(Vec<(Js, Jv)>),
}

impl Clone for Jv {
    fn clone(&self) -> Jv {
        match self {
            Jv::Null => Jv::Null,
            Jv::Bool(b) => Jv::Bool(*b),
            Jv::Int(d) => Jv::Int(d.clone()),
            Jv::Float(x) => Jv::Float(*x),
            Jv::Str(s) => Jv::Str(s.clone()),
            Jv::Arr(a) => grow(|| Jv::Arr(a.clone())),
            Jv::Obj(m) => grow(|| Jv::Obj(m.clone())),
        }
    }
}

impl PartialEq for Jv {
    fn eq(&self, o: &Jv) -> bool {
        match (self, o) {
            (Jv::Null, Jv::Null) => true,
            (Jv::Bool(a), Jv::Bool(b)) => a == b,
            (Jv::Int(a), Jv::Int(b)) => a == b,
            (Jv::Float(a), Jv::Float(b)) => a == b,
            (Jv::Str(a), Jv::Str(b)) => a == b,
            (Jv::Arr(a), Jv::Arr(b)) => grow(|| a == b),
            (Jv::Obj(a), Jv::Obj(b)) => grow(|| a == b),
            _ => false,
        }
    }
}

impl Drop for Jv {
    fn drop(&mut self) {
        let take = |v: &mut Jv, held: &mut Vec<Jv>| match v {
            Jv::Arr(a) => held.append(a),
            Jv::Obj(m) => held.extend(std::mem::take(m).into_iter().map(|(_, v)| v)),
            _ => {}
        };
        let mut held = Vec::new();
        take(self, &mut held);
        while let Some(mut v) = held.pop() {
            take(&mut v, &mut held);
        }
    }
}

impl Jv {
    pub fn str(s: &str) -> Jv {
        Jv::Str(Js::new(s))
    }

    /// The member `k` of an object (None when absent or not an object).
    pub fn get(&self, k: &str) -> Option<&Jv> {
        match self {
            Jv::Obj(m) => m.iter().find(|(n, _)| n.lone.is_empty() && n.text == k).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn members(&self) -> &[(Js, Jv)] {
        match self {
            Jv::Obj(m) => m,
            _ => &[],
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Jv::Str(s) => Some(&s.text),
            _ => None,
        }
    }

    pub fn is_number(&self) -> bool {
        matches!(self, Jv::Int(_) | Jv::Float(_))
    }

    /// A number's binary64 value.
    pub fn num(&self) -> Option<f64> {
        match self {
            Jv::Int(d) => d.parse().ok(),
            Jv::Float(x) => Some(*x),
            _ => None,
        }
    }

    /// An integer of spec/zarrify.md §1.6
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents> from `lo` to `hi` (within ±(2^53 − 1)): an integer literal, or a
    /// number whose value is an integer.
    pub fn int(&self, lo: i64, hi: i64) -> Option<i64> {
        const MAX_SAFE: f64 = 9007199254740991.0;
        let x = self.num()?;
        if x.fract() != 0.0 || x.abs() > MAX_SAFE {
            return None;
        }
        let v = x as i64;
        (lo <= v && v <= hi).then_some(v)
    }

    /// An object of the given members.
    pub fn obj(m: Vec<(&str, Jv)>) -> Jv {
        Jv::Obj(m.into_iter().map(|(k, v)| (Js::new(k), v)).collect())
    }

    /// Sets the member `k` (replacing it in its place, or appending it).
    pub fn set(&mut self, k: &str, v: Jv) {
        if let Jv::Obj(m) = self {
            match m.iter_mut().find(|(n, _)| n.lone.is_empty() && n.text == k) {
                Some(e) => e.1 = v,
                None => m.push((Js::new(k), v)),
            }
        }
    }

    pub fn is_empty_object(&self) -> bool {
        matches!(self, Jv::Obj(m) if m.is_empty())
    }

    /// A serde value as a JSON value (its numbers are serde's: integers as written).
    pub fn from_j(j: &J) -> Jv {
        match j {
            J::Null => Jv::Null,
            J::Bool(b) => Jv::Bool(*b),
            // an integer literal, whatever its magnitude (serde_json's arbitrary_precision)
            J::Number(n) if n.is_i64() || n.is_u64() || !n.to_string().contains(['.', 'e', 'E']) => Jv::Int(n.to_string()),
            J::Number(n) => Jv::Float(n.as_f64().unwrap_or(0.0)),
            J::String(s) => Jv::str(s),
            J::Array(a) => grow(|| Jv::Arr(a.iter().map(Jv::from_j).collect())),
            J::Object(o) => grow(|| Jv::Obj(o.iter().map(|(k, v)| (Js::new(k), Jv::from_j(v))).collect())),
        }
    }

    /// The value for the schema's expressions: numbers as binary64, `null` absent.
    pub fn to_v(&self) -> crate::expr::V {
        use crate::expr::V;
        match self {
            Jv::Null => V::Absent,
            Jv::Bool(b) => V::Bool(*b),
            Jv::Int(_) | Jv::Float(_) => V::Num(self.num().unwrap_or(f64::NAN)),
            Jv::Str(s) => V::Str(s.text.clone()),
            Jv::Arr(a) => grow(|| V::List(a.iter().map(|x| x.to_v()).collect())),
            Jv::Obj(m) => grow(|| V::Obj(m.iter().map(|(k, v)| (k.text.clone(), v.to_v())).collect())),
        }
    }

    /// Compact JSON text (no whitespace), strings as written, integers with every digit.
    pub fn write(&self, out: &mut String) {
        match self {
            Jv::Null => out.push_str("null"),
            Jv::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Jv::Int(d) => out.push_str(d),
            Jv::Float(x) => out.push_str(&serde_json::to_string(x).unwrap_or_else(|_| "null".into())),
            Jv::Str(s) => out.push_str(&s.raw),
            Jv::Arr(a) => grow(|| {
                out.push('[');
                for (k, v) in a.iter().enumerate() {
                    if k > 0 {
                        out.push(',');
                    }
                    v.write(out);
                }
                out.push(']');
            }),
            Jv::Obj(m) => grow(|| {
                out.push('{');
                for (k, (n, v)) in m.iter().enumerate() {
                    if k > 0 {
                        out.push(',');
                    }
                    out.push_str(&n.raw);
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }),
        }
    }

    pub fn text(&self) -> String {
        let mut s = String::new();
        self.write(&mut s);
        s
    }

    /// The JSON text, cut to `n` characters (for messages).
    pub fn short(&self, n: usize) -> String {
        let t = self.text();
        match t.char_indices().nth(n) {
            Some((at, _)) => t[..at].to_string(),
            None => t,
        }
    }
}

/// A parsed document, and, when it is an object, each member's key and the extent
/// `(start, end)` of its value's text, in the order written (a repeated key included).
pub struct Doc {
    pub value: Jv,
    pub members: Vec<(String, u64, u64)>,
}

/// A JSON number's literal `t` as serde_json reads it without `arbitrary_precision`, but for an
/// integer literal, which keeps every digit (conventions §6
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#6-source-metadata-as-json>): any
/// other number its binary64 value, and `-0` too (−0.0); None when that is not finite (`1e400`),
/// which serde_json refuses as out of range.
pub fn number_text(t: &str) -> Option<J> {
    if t.bytes().any(|c| matches!(c, b'.' | b'e' | b'E')) || t == "-0" {
        let x: f64 = t.parse().ok()?;
        return serde_json::Number::from_f64(x).map(J::Number);
    }
    t.parse::<serde_json::Number>().ok().map(J::Number)
}

/// `j`, parsed by serde_json, with each of its numbers as [`number_text`] reads it: serde_json's
/// `arbitrary_precision` keeps a number's literal as written, and does not refuse one out of
/// binary64's range. None when a number is not finite.
pub fn binary64(j: J) -> Option<J> {
    Some(match j {
        J::Number(n) => number_text(&n.to_string())?,
        J::Array(a) => grow(|| a.into_iter().map(binary64).collect::<Option<_>>().map(J::Array))?,
        J::Object(o) => grow(|| o.into_iter().map(|(k, v)| Some((k, binary64(v)?))).collect::<Option<_>>().map(J::Object))?,
        other => other,
    })
}

/// The JSON text `t` parsed as serde_json parses it without `arbitrary_precision`: its numbers as
/// [`binary64`] reads them, and `-0` as −0.0, which serde_json with `arbitrary_precision` reads as
/// the integer 0. None when it is not JSON, has [`NUMBER_TOKEN`] (which serde_json would read as a
/// number), or a number not finite in binary64.
pub fn parse_binary64(t: &str) -> Option<J> {
    binary64_with(t, |text| serde_json::from_str::<J>(text).ok())
}

/// The JSON text `t` read within `within` (`deep::read`), its numbers as `rules` takes them
/// (`Binary64` or `Finite`: as [`parse_binary64`] reads them), refused where it has a string that
/// is [`NUMBER_TOKEN`], which serde_json would read as a number. Text past `within` is refused
/// naming the caller's limit, whatever else is wrong with it.
pub fn parse_binary64_deep(t: &str, within: &Within, rules: crate::infra::deep::Rules) -> crate::error::Res<J> {
    match crate::infra::deep::read(t.as_bytes(), within, rules) {
        Err(e) if e.limit().is_some() => Err(e),
        read if has_number_token(t) => {
            read.map(crate::infra::deep::drop_json).ok();
            Err(Error::rejected(format!("it has the string {NUMBER_TOKEN:?}, which this parser cannot read")))
        }
        read => read,
    }
}

/// [`parse_binary64`] with `read` the reader of the text.
fn binary64_with(t: &str, read: impl Fn(&str) -> Option<J>) -> Option<J> {
    if has_number_token(t) {
        return None;
    }
    // each literal -0 outside strings as -0.0
    let b = t.as_bytes();
    let (mut out, mut replaced, mut in_string, mut i) = (Vec::with_capacity(b.len()), false, false, 0);
    while i < b.len() {
        let c = b[i];
        if in_string {
            if c == b'\\' && i + 1 < b.len() {
                out.extend_from_slice(&b[i..i + 2]);
                i += 2;
                continue;
            }
            in_string = c != b'"';
        } else if c == b'"' {
            in_string = true;
        } else if c == b'-'
            && (i == 0 || b"[,: \t\r\n".contains(&b[i - 1])) // a `-` that starts a number, not an exponent's
            && b.get(i + 1) == Some(&b'0')
            && !b.get(i + 2).is_some_and(|d| d.is_ascii_digit() || b".eE".contains(d))
        {
            out.extend_from_slice(b"-0.0");
            replaced = true;
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    let text = if replaced { String::from_utf8(out).ok()? } else { t.to_string() };
    read(text.as_str()).and_then(binary64)
}

/// The key of the map serde_json's `arbitrary_precision` makes of a number, which a document
/// cannot hold: serde_json reads an object of it as a number.
pub const NUMBER_TOKEN: &str = "$serde_json::private::Number";

/// Whether the JSON text `t` has a string that is [`NUMBER_TOKEN`], escaped or not. (Text that is
/// not JSON is left to its parser.)
pub fn has_number_token(t: &str) -> bool {
    let b = t.as_bytes();
    let mut i = 0;
    while let Some(k) = b[i..].iter().position(|&c| c == b'"') {
        let start = i + k;
        let mut j = start + 1;
        let mut escaped = false;
        while j < b.len() && b[j] != b'"' {
            escaped |= b[j] == b'\\';
            j += if b[j] == b'\\' { 2 } else { 1 };
        }
        let Some(literal) = t.get(start..(j + 1).min(t.len())) else { return false };
        let found = if escaped {
            serde_json::from_str::<String>(literal).is_ok_and(|s| s == NUMBER_TOKEN)
        } else {
            literal.get(1..literal.len().saturating_sub(1)) == Some(NUMBER_TOKEN)
        };
        if found {
            return true;
        }
        i = j + 1;
        if i >= b.len() {
            break;
        }
    }
    false
}

/// The document `data` by spec/zarrify.md §1.6
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>, read `within` its
/// bounds of bytes and depth, or the reason it is rejected.
pub fn parse(data: &[u8], within: &Within) -> crate::error::Res<Doc> {
    if data.len() as u64 > within.bytes {
        return Err(within.too_long(format!("JSON document of {} bytes exceeds {}", data.len(), within.bytes)));
    }
    if data.starts_with(b"\xef\xbb\xbf") {
        return Err(Error::rejected("JSON document starts with a byte order mark"));
    }
    let text = std::str::from_utf8(data).map_err(|_| Error::rejected("JSON document is not UTF-8"))?;
    let mut p = P { s: text.as_bytes(), at: 0, depth: 0, within, members: Vec::new() };
    p.ws();
    let value = p.value(true)?;
    p.ws();
    if p.at != p.s.len() {
        return Err(p.fail("extra data"));
    }
    Ok(Doc { value, members: p.members })
}

/// The error `e` of the store's document `key`, naming it: `<key>: <message>`, a budget's
/// `budget: <key>: <what> (limit "<name>")` (`Error::over`).
pub fn keyed(e: Error, key: &str) -> Error {
    match e {
        Error::Budget(m, limit) => match m.strip_prefix("budget: ") {
            Some(what) => Error::Budget(format!("budget: {key}: {what}"), limit),
            None => Error::Budget(format!("{key}: {m}"), limit),
        },
        e => e.context(|m| format!("{key}: {m}")),
    }
}

struct P<'a> {
    s: &'a [u8],
    at: usize,
    depth: usize,
    within: &'a Within,
    members: Vec<(String, u64, u64)>,
}

impl P<'_> {
    fn fail(&self, why: &str) -> Error {
        Error::Rejected(format!("invalid JSON: {why} at byte {}", self.at))
    }

    fn ws(&mut self) {
        while self.at < self.s.len() && matches!(self.s[self.at], b' ' | b'\t' | b'\n' | b'\r') {
            self.at += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }

    fn lit(&mut self, t: &str) -> bool {
        if self.s[self.at..].starts_with(t.as_bytes()) {
            self.at += t.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self, top: bool) -> crate::error::Res<Jv> {
        match self.peek() {
            None => Err(self.fail("expecting a value")),
            // a level of the document: its depth is the caller's limit's (`infra::deep`)
            Some(b'{') => grow(|| self.object(top)),
            Some(b'[') => grow(|| self.array()),
            Some(b'"') => Ok(Jv::Str(self.string()?)),
            Some(b't') if self.lit("true") => Ok(Jv::Bool(true)),
            Some(b'f') if self.lit("false") => Ok(Jv::Bool(false)),
            Some(b'n') if self.lit("null") => Ok(Jv::Null),
            Some(b'N') if self.lit("NaN") => Err(Error::rejected("JSON literal NaN is not allowed")),
            Some(b'I') if self.lit("Infinity") => Err(Error::rejected("JSON literal Infinity is not allowed")),
            Some(b'-') if self.s[self.at..].starts_with(b"-Infinity") => Err(Error::rejected("JSON literal -Infinity is not allowed")),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            Some(_) => Err(self.fail("expecting a value")),
        }
    }

    fn enter(&mut self) -> crate::error::Res<()> {
        self.depth += 1;
        if self.depth > self.within.depth {
            return Err(self.within.too_deep(format!("JSON nests more than {} deep", self.within.depth)));
        }
        self.at += 1;
        Ok(())
    }

    fn object(&mut self, top: bool) -> crate::error::Res<Jv> {
        self.enter()?;
        let mut m: Vec<(Js, Jv)> = Vec::new();
        let mut index: HashMap<(Vec<u32>, String), usize> = HashMap::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.at += 1;
            self.depth -= 1;
            return Ok(Jv::Obj(m));
        }
        loop {
            self.ws();
            if self.peek() != Some(b'"') {
                return Err(self.fail("expecting a property name in double quotes"));
            }
            let k = self.string()?;
            self.ws();
            if self.peek() != Some(b':') {
                return Err(self.fail("expecting ':'"));
            }
            self.at += 1;
            self.ws();
            let start = self.at;
            let v = self.value(false)?;
            if top {
                self.members.push((k.text.clone(), start as u64, self.at as u64));
            }
            match index.get(&(k.lone.clone(), k.text.clone())) {
                Some(&i) => m[i].1 = v, // the last one written, in the place of the first
                None => {
                    index.insert((k.lone.clone(), k.text.clone()), m.len());
                    m.push((k, v));
                }
            }
            self.ws();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    break;
                }
                _ => return Err(self.fail("expecting ',' or '}'")),
            }
        }
        self.depth -= 1;
        Ok(Jv::Obj(m))
    }

    fn array(&mut self) -> crate::error::Res<Jv> {
        self.enter()?;
        let mut a = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.at += 1;
            self.depth -= 1;
            return Ok(Jv::Arr(a));
        }
        loop {
            self.ws();
            a.push(self.value(false)?);
            self.ws();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    break;
                }
                _ => return Err(self.fail("expecting ',' or ']'")),
            }
        }
        self.depth -= 1;
        Ok(Jv::Arr(a))
    }

    fn hex4(&mut self) -> crate::error::Res<u32> {
        let h = self.s.get(self.at..self.at + 4).ok_or_else(|| self.fail("invalid \\u escape"))?;
        let t = std::str::from_utf8(h).map_err(|_| self.fail("invalid \\u escape"))?;
        if !t.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(self.fail("invalid \\u escape"));
        }
        self.at += 4;
        Ok(u32::from_str_radix(t, 16).unwrap())
    }

    fn string(&mut self) -> crate::error::Res<Js> {
        let start = self.at;
        self.at += 1;
        let mut text = String::new();
        let mut lone = Vec::new();
        loop {
            // the plain bytes up to the next quote, backslash or control character, at once (the
            // document is UTF-8, and these are ASCII, so the run ends on a character boundary)
            let run = self.s[self.at..].iter().position(|&c| c == b'"' || c == b'\\' || c < 0x20)
                .ok_or_else(|| { self.at = self.s.len(); self.fail("unterminated string") })?;
            text.push_str(std::str::from_utf8(&self.s[self.at..self.at + run]).unwrap());
            self.at += run;
            match self.s[self.at] {
                b'"' => {
                    self.at += 1;
                    break;
                }
                b'\\' => {
                    self.at += 1;
                    let e = self.peek().ok_or_else(|| self.fail("unterminated string"))?;
                    self.at += 1;
                    match e {
                        b'"' => text.push('"'),
                        b'\\' => text.push('\\'),
                        b'/' => text.push('/'),
                        b'b' => text.push('\u{8}'),
                        b'f' => text.push('\u{c}'),
                        b'n' => text.push('\n'),
                        b'r' => text.push('\r'),
                        b't' => text.push('\t'),
                        b'u' => {
                            let u = self.hex4()?;
                            if (0xd800..0xdc00).contains(&u) && self.s[self.at..].starts_with(b"\\u") {
                                let back = self.at;
                                self.at += 2;
                                let l = self.hex4()?;
                                if (0xdc00..0xe000).contains(&l) {
                                    text.push(char::from_u32(0x10000 + ((u - 0xd800) << 10) + (l - 0xdc00)).unwrap());
                                    continue;
                                }
                                self.at = back;
                            }
                            match char::from_u32(u) {
                                Some(ch) => text.push(ch),
                                None => {
                                    // an unpaired surrogate
                                    lone.push(text.len() as u32);
                                    text.push('\u{FFFD}');
                                    text.push_str(&format!("{u:04x}"));
                                }
                            }
                        }
                        _ => return Err(self.fail("invalid escape")),
                    }
                }
                _ => return Err(self.fail("invalid control character in a string")),
            }
        }
        let raw = std::str::from_utf8(&self.s[start..self.at]).unwrap().to_string();
        Ok(Js { text, raw, lone })
    }

    fn number(&mut self) -> crate::error::Res<Jv> {
        let start = self.at;
        let s = self.s;
        let mut i = self.at;
        if s.get(i) == Some(&b'-') {
            i += 1;
        }
        match s.get(i) {
            Some(b'0') => i += 1,
            Some(c) if c.is_ascii_digit() => {
                while s.get(i).is_some_and(|c| c.is_ascii_digit()) {
                    i += 1;
                }
            }
            _ => return Err(self.fail("expecting a value")),
        }
        let mut int = true;
        if s.get(i) == Some(&b'.') && s.get(i + 1).is_some_and(|c| c.is_ascii_digit()) {
            int = false;
            i += 1;
            while s.get(i).is_some_and(|c| c.is_ascii_digit()) {
                i += 1;
            }
        }
        if matches!(s.get(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            if matches!(s.get(j), Some(b'+' | b'-')) {
                j += 1;
            }
            if s.get(j).is_some_and(|c| c.is_ascii_digit()) {
                int = false;
                i = j;
                while s.get(i).is_some_and(|c| c.is_ascii_digit()) {
                    i += 1;
                }
            }
        }
        self.at = i;
        let t = std::str::from_utf8(&s[start..i]).unwrap();
        let x: f64 = t.parse().map_err(|_| self.fail("invalid number"))?;
        if !x.is_finite() {
            return Err(Error::rejected(format!("JSON number {} is not finite in binary64", &t[..t.len().min(40)])));
        }
        if int {
            let d = if t == "-0" { "0" } else { t };
            return Ok(Jv::Int(d.to_string()));
        }
        Ok(Jv::Float(x))
    }
}

/// The names a member cannot take plainly: the gaps' (`gaps/<o>`), and `json`, which named a
/// document of many members held as one value until every document was held a value per member:
/// kept, so that no member's name changes.
pub const FIXED_NAMES: [&str; 2] = ["gaps", "json"];

/// Holds a store's document, the object `o` of `n` bytes, in its IR (design/IR.md §4
/// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>): a value per
/// top-level member (`members`, from [`parse`]: its value's text, `ascii[n]`, named by its key
/// as [`crate::ir::source_names`] names texts, with [`FIXED_NAMES`] fixed), however many there are
/// (the IR's limits `records` and `elements` bound them), the rest gaps
/// ([`crate::ir::check::finish`] fills them); a document of no member is one gap.
pub fn hold(ir: &mut crate::ir::Ir, o: u32, n: u64, members: &[(String, u64, u64)]) -> crate::error::Res<()> {
    use crate::ir::{source_names, GAP};
    if members.is_empty() {
        ir.add(GAP, o, "gaps/", 0, "", 0, Some((0, n)))?;
        return Ok(());
    }
    let texts: Vec<&str> = members.iter().map(|m| m.0.as_str()).collect();
    for ((name, nidx), (_, a, e)) in source_names(&texts, &FIXED_NAMES).into_iter().zip(members) {
        ir.value(o, &name, nidx, &format!("ascii[{}]", e - a), 0, (*a, e - a), None)?;
    }
    Ok(())
}

impl Jv {
    /// Whether an object has the member `k` (`null` included).
    pub fn has(&self, k: &str) -> bool {
        self.get(k).is_some()
    }

    pub fn is_obj(&self) -> bool {
        matches!(self, Jv::Obj(_))
    }

    /// An array's items.
    pub fn items(&self) -> Option<&[Jv]> {
        match self {
            Jv::Arr(a) => Some(a),
            _ => None,
        }
    }

    /// An object's members but those named in `drop`.
    pub fn without(&self, drop: &[&str]) -> Vec<(Js, Jv)> {
        self.members().iter().filter(|(k, _)| !(k.lone.is_empty() && drop.contains(&k.text.as_str()))).cloned().collect()
    }

    /// An integer, as an integer literal.
    pub fn integer(v: i64) -> Jv {
        Jv::Int(v.to_string())
    }
}

// ---- JSON sizes, as ECMAScript's JSON.stringify writes values (formats/nd2/spec.md §5.1
// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>)

/// The length of ECMAScript's Number::toString of a finite binary64.
pub fn js_number_size(x: f64) -> usize {
    if x == 0.0 {
        return 1;
    }
    let sign = usize::from(x < 0.0);
    // the shortest digits that round-trip, as d.ddde±x
    let s = format!("{:e}", x.abs());
    let (mantissa, exp) = s.split_once('e').unwrap();
    let k = mantissa.bytes().filter(u8::is_ascii_digit).count();
    let n = exp.parse::<i64>().unwrap() + 1;
    let k_i = k as i64;
    sign + if k_i <= n && n <= 21 {
        n as usize
    } else if 0 < n && n <= 21 {
        k + 1
    } else if -6 < n && n <= 0 {
        2 + (-n) as usize + k
    } else {
        let e = n - 1;
        1 + if k > 1 { k } else { 0 } + 2 + e.unsigned_abs().to_string().len()
    }
}

pub fn js_string_size(s: &str) -> usize {
    2 + s
        .chars()
        .map(|c| match c {
            '"' | '\\' | '\u{8}' | '\u{c}' | '\n' | '\r' | '\t' => 2,
            c if (c as u32) < 0x20 => 6,
            c => c.len_utf8(),
        })
        .sum::<usize>()
}

/// JSON text as the hosts write documents: compact, UTF-8 (no \u escapes but
/// for control characters), members in insertion order.
pub fn to_text(v: &J) -> String {
    crate::infra::deep::to_text(v)
}

/// The length in UTF-8 bytes of `v` as JSON.stringify writes it, without whitespace.
pub fn json_size(v: &J) -> usize {
    match v {
        J::Null | J::Bool(true) => 4,
        J::Bool(false) => 5,
        J::Number(x) => match x.as_f64() {
            Some(f) if x.is_f64() => js_number_size(f),
            _ => x.to_string().len(),
        },
        J::String(s) => js_string_size(s),
        J::Array(a) => grow(|| 2 + a.iter().map(json_size).sum::<usize>() + a.len().saturating_sub(1)),
        J::Object(o) => grow(|| 2 + o.iter().map(|(k, x)| js_string_size(k) + 1 + json_size(x)).sum::<usize>() + o.len().saturating_sub(1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A number's literal as serde_json reads it without arbitrary_precision, but for an integer
    /// literal, which keeps every digit.
    #[test]
    fn numbers_read_as_binary64_but_integers() {
        for (t, want) in [("0.50", "0.5"), ("1E2", "100.0"), ("-0.0", "-0.0"), ("-0", "-0.0"), ("0", "0"), ("7", "7"),
                          ("-170141183460469231731687303715884105729", "-170141183460469231731687303715884105729")] {
            assert_eq!(number_text(t).map(|j| to_text(&j)).as_deref(), Some(want), "{t}");
        }
        let j: J = serde_json::from_str(r#"{"a":[1.50,{"b":2e0}],"c":18446744073709551616}"#).unwrap();
        assert_eq!(to_text(&binary64(j).unwrap()), r#"{"a":[1.5,{"b":2.0}],"c":18446744073709551616}"#);
    }

    /// A string that is serde_json's number token, escaped or not, is found; any other is not.
    #[test]
    fn the_number_token_is_found() {
        assert!(has_number_token(r#"{"a":{"$serde_json::private::Number":"1"}}"#));
        assert!(has_number_token(r#"{"\u0024serde_json::private::Number":"1"}"#));
        for t in [r#"{"a":"$serde_json::private::Numbers","b":"\"$serde_json::private::Number"}"#, r#"{"a":1}"#, r#"""#] {
            assert!(!has_number_token(t), "{t}");
        }
    }

    /// JSON text as serde_json parses it without arbitrary_precision: -0 as -0.0 (not in a string),
    /// floats by value, integers exact.
    #[test]
    fn text_parses_as_binary64() {
        let j = parse_binary64(r#"{"a":-0,"b":[-0 ,-0.5,-5e1],"c":"-0","d":"\"-0","e":1.50,"f":18446744073709551616,"g":1e-0,"h":[2.5E-0]}"#);
        assert_eq!(j.map(|j| to_text(&j)).as_deref(),
                   Some(r#"{"a":-0.0,"b":[-0.0,-0.5,-50.0],"c":"-0","d":"\"-0","e":1.5,"f":18446744073709551616,"g":1.0,"h":[2.5]}"#));
    }

    /// Text that has the number token, or a number not finite, has no value.
    #[test]
    fn text_with_the_token_or_1e400_has_none() {
        assert_eq!(parse_binary64(r#"{"a":{"$serde_json::private::Number":"1"}}"#), None);
        assert_eq!(parse_binary64(r#"[1e400]"#), None);
    }

    /// A number not finite in binary64 has no value.
    #[test]
    fn a_number_not_finite_has_none() {
        assert_eq!(number_text("1e400"), None);
        assert_eq!(binary64(serde_json::from_str(r#"{"a":[-1e400]}"#).unwrap()), None);
    }
}
