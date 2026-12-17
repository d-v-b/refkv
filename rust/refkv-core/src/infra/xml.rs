//! XML variant chunks (formats/nd2/spec.md §5.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>): the tag
//! scan of the TIFF
//! convention's OME-XML reading (formats/tiff/spec.md §3
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#3-ome-xml>), and the `variant`
//! document as a tree with the positions of its elements and value attributes.

use crate::infra::text::is_decimal;

pub struct Tag {
    pub start: usize,
    pub end: usize,
    pub is_end: bool,
    pub self_closing: bool,
    pub name: String,
    /// (name, raw value, value span)
    pub attrs: Vec<(String, String, (usize, usize))>,
}

impl Tag {
    /// The first attribute of that name, references decoded, and its raw span.
    pub fn attr(&self, name: &str) -> Option<(String, (usize, usize))> {
        self.attrs
            .iter()
            .find(|(k, _, _)| k == name)
            .map(|(_, v, s)| (decode_refs(v), *s))
    }
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

fn is_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-'
}

fn find(x: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    if from > x.len() {
        return None;
    }
    x[from..]
        .windows(pat.len())
        .position(|w| w == pat)
        .map(|p| p + from)
}

/// One step of the scan: a skipped section (comment, CDATA, processing
/// instruction or declaration) or a tag.
pub enum Ev<'a> {
    Skip(usize, usize),
    Tag(TagRef<'a>),
}

/// A tag, borrowed from the text: its attributes are read when asked for.
#[derive(Clone, Copy)]
pub struct TagRef<'a> {
    pub start: usize,
    pub end: usize,
    pub is_end: bool,
    pub self_closing: bool,
    pub name: &'a str,
    attrs: (usize, usize),
}

impl<'a> TagRef<'a> {
    /// Its attributes in order: (name, raw value, value span).
    pub fn attrs(&self, x: &str) -> Vec<(String, String, (usize, usize))> {
        let b = x.as_bytes();
        let mut out = Vec::new();
        let mut p = self.attrs.0;
        while p < self.attrs.1 {
            let mut q = p;
            while q < b.len() && is_ws(b[q]) {
                q += 1;
            }
            match match_attr(x, q) {
                Some((k, v, span, q2)) if q > p => {
                    out.push((k, v, span));
                    p = q2;
                }
                _ => break,
            }
        }
        out
    }

    /// The first attribute of that name, references decoded, and its raw span.
    pub fn attr(&self, x: &str, name: &str) -> Option<(String, (usize, usize))> {
        self.attrs(x)
            .into_iter()
            .find(|(k, _, _)| k == name)
            .map(|(_, v, s)| (decode_refs(&v), s))
    }

    pub fn owned(&self, x: &str) -> Tag {
        Tag {
            start: self.start,
            end: self.end,
            is_end: self.is_end,
            self_closing: self.self_closing,
            name: self.name.to_string(),
            attrs: self.attrs(x),
        }
    }
}

/// The scan of formats/tiff/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#3-ome-xml> as an iterator: it
/// holds nothing but its position.
pub struct Scan<'a> {
    x: &'a str,
    i: usize,
}

pub fn scan(x: &str) -> Scan<'_> {
    Scan { x, i: 0 }
}

impl<'a> Iterator for Scan<'a> {
    type Item = Ev<'a>;
    fn next(&mut self) -> Option<Ev<'a>> {
        let b = self.x.as_bytes();
        while self.i < b.len() {
            let i = self.i;
            if b[i] != b'<' {
                self.i = match b[i..].iter().position(|&c| c == b'<') {
                    Some(k) => i + k,
                    None => b.len(),
                };
                continue;
            }
            let rest = &b[i..];
            let skip: Option<(usize, &[u8])> = if rest.starts_with(b"<!--") {
                Some((4, b"-->"))
            } else if rest.starts_with(b"<![CDATA[") {
                Some((9, b"]]>"))
            } else if rest.starts_with(b"<?") {
                Some((2, b"?>"))
            } else if rest.starts_with(b"<!") {
                Some((2, b">"))
            } else {
                None
            };
            if let Some((ml, endm)) = skip {
                self.i = match find(b, i + ml, endm) {
                    Some(p) => p + endm.len(),
                    None => b.len(),
                };
                return Some(Ev::Skip(i, self.i));
            }
            if let Some(t) = match_tag(self.x, i) {
                self.i = t.end;
                return Some(Ev::Tag(t));
            }
            self.i = i + 1;
        }
        None
    }
}

/// The tags of `x`, in order (comments, CDATA, processing instructions and
/// declarations skipped).
pub fn tags(x: &str) -> Vec<Tag> {
    scan(x)
        .filter_map(|e| match e {
            Ev::Tag(t) => Some(t.owned(x)),
            Ev::Skip(..) => None,
        })
        .collect()
}

fn match_tag(x: &str, i: usize) -> Option<TagRef<'_>> {
    let b = x.as_bytes();
    let at = |p: usize| -> Option<u8> { b.get(p).copied() };
    let mut p = i + 1;
    let mut is_end = false;
    if at(p) == Some(b'/') {
        is_end = true;
        p += 1;
    }
    let n1 = p;
    while at(p).is_some_and(is_name) {
        p += 1;
    }
    if p == n1 {
        return None;
    }
    let mut local = &x[n1..p];
    if at(p) == Some(b':') {
        p += 1;
        let n2 = p;
        while at(p).is_some_and(is_name) {
            p += 1;
        }
        if p == n2 {
            return None;
        }
        local = &x[n2..p];
    }
    let a0 = p;
    loop {
        let mut q = p;
        while at(q).is_some_and(is_ws) {
            q += 1;
        }
        if q > p {
            if let Some((_, _, _, q2)) = match_attr(x, q) {
                p = q2;
                continue;
            }
        }
        break;
    }
    let a1 = p;
    while at(p).is_some_and(is_ws) {
        p += 1;
    }
    let mut sc = false;
    if at(p) == Some(b'/') {
        sc = true;
        p += 1;
    }
    if at(p) != Some(b'>') {
        return None;
    }
    Some(TagRef {
        start: i,
        end: p + 1,
        is_end,
        self_closing: sc,
        name: local,
        attrs: (a0, a1),
    })
}

fn match_attr(x: &str, q: usize) -> Option<(String, String, (usize, usize), usize)> {
    let b = x.as_bytes();
    let at = |p: usize| -> Option<u8> { b.get(p).copied() };
    let mut p = q;
    while let Some(c) = at(p) {
        if is_ws(c) || matches!(c, b'=' | b'/' | b'>' | b'"' | b'\'' | b'<') {
            break;
        }
        p += 1;
    }
    if p == q {
        return None;
    }
    let name = x[q..p].to_string();
    while at(p).is_some_and(is_ws) {
        p += 1;
    }
    if at(p) != Some(b'=') {
        return None;
    }
    p += 1;
    while at(p).is_some_and(is_ws) {
        p += 1;
    }
    let quote = at(p)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let vs = p + 1;
    let ve = vs + b[vs..].iter().position(|&c| c == quote)?;
    Some((name, x[vs..ve].to_string(), (vs, ve), ve + 1))
}

/// The five predefined entities and numeric character references (others kept).
pub fn decode_refs(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut last = 0;
    while i < b.len() {
        if b[i] != b'&' {
            i += 1;
            continue;
        }
        let rest = &s[i..];
        let mut rep: Option<(char, usize)> = None;
        for (ent, c) in [
            ("&lt;", '<'),
            ("&gt;", '>'),
            ("&amp;", '&'),
            ("&quot;", '"'),
            ("&apos;", '\''),
        ] {
            if rest.starts_with(ent) {
                rep = Some((c, ent.len()));
            }
        }
        if rep.is_none() {
            let (ds, radix) = if rest.starts_with("&#x") {
                (3, 16)
            } else if rest.starts_with("&#") {
                (2, 10)
            } else {
                (0, 0)
            };
            if radix != 0 {
                let rb = rest.as_bytes();
                let mut j = ds;
                while j < rb.len()
                    && (if radix == 16 {
                        rb[j].is_ascii_hexdigit()
                    } else {
                        rb[j].is_ascii_digit()
                    })
                {
                    j += 1;
                }
                if j > ds && j < rb.len() && rb[j] == b';' {
                    let mut v: u64 = 0;
                    for &d in &rb[ds..j] {
                        v = v
                            .saturating_mul(radix as u64)
                            .saturating_add((d as char).to_digit(radix).unwrap() as u64);
                    }
                    if v != 0 && v <= 0x10FFFF {
                        if let Some(c) = char::from_u32(v as u32) {
                            rep = Some((c, j + 1));
                        }
                    }
                }
            }
        }
        if let Some((c, l)) = rep {
            out.push_str(&s[last..i]);
            out.push(c);
            i += l;
            last = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&s[last..]);
    out
}

/// An element of a variant document: its name, its span, and either its value
/// attribute (runtype, value, raw span) or its child elements. As deep as the document nests its
/// elements (a limit the caller may raise), it is copied a level at a time
/// (`crate::infra::deep`) and dropped with its levels' children held in a list; its debug form is
/// its own level's, its children counted.
pub struct El {
    pub name: String,
    pub span: (usize, usize),
    pub value: Option<(Option<String>, String, (usize, usize))>,
    pub children: Vec<El>,
}

impl Clone for El {
    fn clone(&self) -> El {
        crate::infra::deep::grow(|| El { name: self.name.clone(), span: self.span, value: self.value.clone(), children: self.children.clone() })
    }
}

impl std::fmt::Debug for El {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("El")
            .field("name", &self.name)
            .field("span", &self.span)
            .field("value", &self.value)
            .field("children", &self.children.len())
            .finish()
    }
}

impl Drop for El {
    fn drop(&mut self) {
        let mut held = std::mem::take(&mut self.children);
        while let Some(mut e) = held.pop() {
            held.append(&mut e.children);
        }
    }
}

/// A variant document whose elements nest deeper than the levels it is read within.
#[derive(Debug, PartialEq)]
pub struct TooDeep;

/// The `variant` document element, or None when the chunk is not a variant
/// document (not UTF-8, mismatched or missing end tags, content after the
/// document element, another document element, a `variant` with a value); an element of a
/// document whose element is a `variant` without a value, nested deeper than `most` levels (the
/// `variant` element at level 0), is `TooDeep`, whatever follows it. A document whose element is
/// anything else is None at any depth, so it is never `TooDeep`.
pub fn variant(data: &[u8], most: usize) -> Result<Option<El>, TooDeep> {
    let Ok(x) = std::str::from_utf8(data) else { return Ok(None) };
    let mut stack: Vec<El> = Vec::new();
    let mut root: Option<El> = None;
    for t in tags(x) {
        if root.is_some() {
            return Ok(None);
        }
        let el = if t.is_end {
            if stack.last().map(|e| e.name.as_str()) != Some(t.name.as_str()) {
                return Ok(None);
            }
            let mut e = stack.pop().unwrap();
            e.span.1 = t.end;
            e
        } else {
            // the document element: a document of any other is not a variant document, however
            // deep it nests
            if stack.is_empty() && (t.name != "variant" || t.attr("value").is_some()) {
                return Ok(None);
            }
            if stack.len() > most {
                return Err(TooDeep);
            }
            let value = t
                .attr("value")
                .map(|(v, span)| (t.attr("runtype").map(|r| r.0), v, span));
            let e = El {
                name: t.name.clone(),
                span: (t.start, t.end),
                value,
                children: Vec::new(),
            };
            if !t.self_closing {
                stack.push(e);
                continue;
            }
            e
        };
        if let Some(top) = stack.last_mut() {
            if top.value.is_none() {
                top.children.push(el);
            } else {
                // the children of an element with a value attribute are not kept
            }
        } else if el.name == "variant" && el.value.is_none() {
            root = Some(el);
        } else {
            return Ok(None);
        }
    }
    Ok(if stack.is_empty() { root } else { None })
}

// ---- values (formats/nd2/spec.md §5.1
// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>)

#[derive(Debug, Clone, PartialEq)]
pub enum Scalar {
    Int(i128), // within ±(2^53 - 1); larger integers are Tag
    Float(f64),
    Bool(bool),
    Str(String),
    Tag,
}

const MAX_SAFE: i128 = (1 << 53) - 1;

/// An XML variant value as the convention reads it (its JSON, up to tags).
pub fn scalar(runtype: Option<&str>, value: &str) -> Scalar {
    let ints = [
        "lx_int8",
        "lx_int16",
        "lx_int32",
        "lx_int64",
        "lx_uint8",
        "lx_uint16",
        "lx_uint32",
        "lx_uint64",
    ];
    if let Some(rt) = runtype {
        let b = value.as_bytes();
        let digits = b
            .strip_prefix(b"+")
            .or_else(|| b.strip_prefix(b"-"))
            .unwrap_or(b);
        if ints.contains(&rt) && !digits.is_empty() && digits.iter().all(|c| c.is_ascii_digit()) {
            let stripped: &[u8] = {
                let k = digits
                    .iter()
                    .position(|&c| c != b'0')
                    .unwrap_or(digits.len());
                &digits[k..]
            };
            if stripped.len() > 20 {
                return Scalar::Tag;
            }
            let mut n: i128 = 0;
            for &c in stripped {
                n = n * 10 + (c - b'0') as i128;
            }
            if b[0] == b'-' {
                n = -n;
            }
            return if n.abs() <= MAX_SAFE {
                Scalar::Int(n)
            } else {
                Scalar::Tag
            };
        }
        if (rt == "double" || rt == "float") && is_decimal(value) {
            let f: f64 = value.parse().unwrap_or(f64::NAN);
            return if f.is_finite() && !(f == 0.0 && f.is_sign_negative()) {
                Scalar::Float(f)
            } else {
                Scalar::Tag
            };
        }
        if rt == "bool" && (value == "true" || value == "false") {
            return Scalar::Bool(value == "true");
        }
    }
    Scalar::Str(value.to_string())
}

/// An element read as an object (formats/nd2/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>): its
/// children by name, first position, last value; None for an element with a value.
pub fn as_object(e: &El) -> Option<Vec<(String, &El)>> {
    if e.value.is_some() {
        return None;
    }
    let mut out: Vec<(String, &El)> = Vec::new();
    for c in &e.children {
        match out.iter_mut().find(|(n, _)| *n == c.name) {
            Some(slot) => slot.1 = c,
            None => out.push((c.name.clone(), c)),
        }
    }
    Some(out)
}

/// The streams `CustomDataV2_0` declares (formats/nd2/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>): (ID, data
/// type, member index).
pub fn declared_streams(doc: &El) -> Vec<(String, &'static str, usize)> {
    let mut out: Vec<(String, &'static str, usize)> = Vec::new();
    let Some(top) = as_object(doc) else {
        return out;
    };
    let Some(tags) = top
        .iter()
        .find(|(n, _)| n == "CustomTagDescription_v1.0")
        .and_then(|(_, e)| as_object(e))
    else {
        return out;
    };
    for (i, (_, tag)) in tags.iter().enumerate() {
        let Some(t) = as_object(tag) else { continue };
        let get = |k: &str| t.iter().find(|(n, _)| n == k).map(|(_, e)| *e);
        let read = |e: &El| -> Option<Scalar> {
            e.value.as_ref().map(|(rt, v, _)| scalar(rt.as_deref(), v))
        };
        let sid = get("ID").and_then(read);
        let typ = get("Type").and_then(read);
        let dt = match typ {
            Some(Scalar::Int(2)) => Some("int32"),
            Some(Scalar::Int(3)) => Some("float64"),
            Some(Scalar::Float(f)) if f == 2.0 => Some("int32"),
            Some(Scalar::Float(f)) if f == 3.0 => Some("float64"),
            _ => None,
        };
        if let (Some(Scalar::Str(sid)), Some(dt)) = (sid, dt) {
            if !out.iter().any(|(s, _, _)| *s == sid) {
                out.push((sid, dt, i));
            }
        }
    }
    out
}

/// A decimal value (formats/tiff/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#3-ome-xml>), finite (and above
/// 0 when `positive`), or None.
pub fn decimal_value(v: &str, positive: bool) -> Option<f64> {
    if !is_decimal(v) {
        return None;
    }
    let x: f64 = v.parse().ok()?;
    (x.is_finite() && (x > 0.0 || !positive)).then_some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `levels` elements `<e>` nested in the `variant` element, a value at the bottom.
    fn nested(levels: usize) -> String {
        format!("<variant>{}<v runtype=\"lx_int32\" value=\"1\"/>{}</variant>", "<e>".repeat(levels), "</e>".repeat(levels))
    }

    #[test]
    fn a_variant_reads_within_its_levels() {
        // the bottom value is at level `levels + 1`
        let el = variant(nested(3).as_bytes(), 4).unwrap().unwrap();
        assert_eq!(el.name, "variant");
        let mut e = &el;
        for _ in 0..3 {
            e = &e.children[0];
        }
        assert_eq!(e.children[0].value.as_ref().map(|v| v.1.as_str()), Some("1"));
        // as deep as raised levels allow, and not a variant document where it is not one
        assert!(variant(nested(5000).as_bytes(), 5001).unwrap().is_some());
        for not_one in [&b"<variant><e></variant>"[..], b"<other/>", &[0xff]] {
            assert!(matches!(variant(not_one, 4), Ok(None)));
        }
    }

    #[test]
    fn a_variant_nested_past_its_levels_is_too_deep() {
        assert_eq!(variant(nested(3).as_bytes(), 3).err(), Some(TooDeep));
        // whatever follows the element past them
        assert_eq!(variant(format!("{}<", nested(3)).as_bytes(), 3).err(), Some(TooDeep));
    }

    #[test]
    fn a_document_of_another_element_is_none_however_deep() {
        let other = format!("<other>{}</other>", "<e>".repeat(10) + &"</e>".repeat(10));
        assert!(matches!(variant(other.as_bytes(), 3), Ok(None)));
        let valued = format!("<variant value=\"1\">{}</variant>", "<e>".repeat(10) + &"</e>".repeat(10));
        assert!(matches!(variant(valued.as_bytes(), 3), Ok(None)));
    }

    #[test]
    fn a_deep_element_is_debugged_at_its_own_level() {
        let text = nested(3);
        let el = variant(text.as_bytes(), 4).unwrap().unwrap();
        let want = format!(r#"El {{ name: "variant", span: (0, {}), value: None, children: 1 }}"#, text.len());
        assert_eq!(format!("{el:?}"), want);
    }
}
