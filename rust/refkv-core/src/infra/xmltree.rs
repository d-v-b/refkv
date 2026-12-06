//! The XML subset of spec/zarrify.md §1.5
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#15-listing-a-store> as a tree: the
//! reading of an S3 listing (`host::listing`) and of a SAFE product's metadata documents
//! (formats/safe/spec.md §2.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#21-objects>). Elements,
//! attributes, character data, the five entities and character references, and comments;
//! anything else (CDATA, processing instructions, a DOCTYPE) is not in the subset, nor is
//! nesting deeper than 256, or than a limit the caller sets ([`parse_within`]).

use crate::error::Error;
use crate::infra::deep::grow;

/// How deep elements nest at most, unless the caller sets a limit ([`parse_within`]).
pub const MAX_DEPTH: usize = 256;

/// An element, as deep as its document: copied and walked a level at a time
/// (`crate::infra::deep`), and dropped with its descendants held in a list.
#[derive(Debug, Default)]
pub struct Element {
    pub name: String,
    pub children: Vec<Element>,
    /// the character data, references replaced, in pieces
    pub text: Vec<String>,
    /// (name, value) in document order, values with references replaced
    pub attributes: Vec<(String, String)>,
}

impl Clone for Element {
    fn clone(&self) -> Element {
        grow(|| Element { name: self.name.clone(), children: self.children.clone(), text: self.text.clone(), attributes: self.attributes.clone() })
    }
}

impl Drop for Element {
    fn drop(&mut self) {
        let mut held = std::mem::take(&mut self.children);
        while let Some(mut e) = held.pop() {
            held.append(&mut e.children);
        }
    }
}

/// The element as a description gives it ([`Element::to_json`]), serialized a level at a time.
impl serde::Serialize for Element {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        grow(|| {
            let mut m = s.serialize_map(Some(4))?;
            m.serialize_entry("name", &self.name)?;
            m.serialize_entry("attributes", &self.attributes.iter().map(|(n, v)| [n, v]).collect::<Vec<_>>())?;
            m.serialize_entry("text", &self.text)?;
            m.serialize_entry("children", &self.children)?;
            m.end()
        })
    }
}

fn is_char(c: u32) -> bool {
    matches!(c, 0x9 | 0xA | 0xD) || (0x20..=0xD7FF).contains(&c) || (0xE000..=0xFFFD).contains(&c) || (0x10000..=0x10FFFF).contains(&c)
}

fn name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b':'
}

fn name_char(b: u8) -> bool {
    name_start(b) || b.is_ascii_digit() || b == b'.' || b == b'-'
}

fn ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

struct Xml<'a> {
    s: &'a str,
    b: &'a [u8],
    pos: usize,
    what: &'a str,
    depth: u64,
    /// how deep elements may nest, and the caller's limit that sets it, if any
    max_depth: u64,
    limit: Option<&'static str>,
}

type R<T> = crate::error::Res<T>;

impl<'a> Xml<'a> {
    fn fail<T>(&self, why: &str) -> R<T> {
        Err(Error::rejected(format!("{} is not well formed: {why} at {}", self.what, self.pos)))
    }

    fn at(&self, t: &str) -> bool {
        self.b[self.pos..].starts_with(t.as_bytes())
    }

    fn skip_ws(&mut self) {
        while self.pos < self.b.len() && ws(self.b[self.pos]) {
            self.pos += 1;
        }
    }

    fn chars(&self, t: &str) -> R<()> {
        for ch in t.chars() {
            if !is_char(ch as u32) {
                return self.fail(&format!("character U+{:04X}", ch as u32));
            }
        }
        Ok(())
    }

    fn find(&self, pat: &str, from: usize) -> Option<usize> {
        self.s.get(from..).and_then(|r| r.find(pat)).map(|k| k + from)
    }

    fn comment(&mut self) -> R<()> {
        let end = self.find("--", self.pos + 4);
        match end {
            Some(e) if self.b[e..].starts_with(b"-->") => {
                self.chars(&self.s[self.pos + 4..e])?;
                self.pos = e + 3;
                Ok(())
            }
            _ => self.fail("bad comment"),
        }
    }

    fn misc(&mut self) -> R<()> {
        loop {
            self.skip_ws();
            if self.at("<!--") {
                self.comment()?;
            } else {
                return Ok(());
            }
        }
    }

    fn name(&mut self) -> R<String> {
        let start = self.pos;
        if start >= self.b.len() || !name_start(self.b[start]) {
            return self.fail("expected a name");
        }
        self.pos += 1;
        while self.pos < self.b.len() && name_char(self.b[self.pos]) {
            self.pos += 1;
        }
        Ok(self.s[start..self.pos].to_string())
    }

    fn reference(&mut self) -> R<String> {
        let Some(end) = self.find(";", self.pos) else { return self.fail("unterminated reference") };
        let body = &self.s[self.pos + 1..end];
        self.pos = end + 1;
        let named = match body {
            "lt" => Some("<"),
            "gt" => Some(">"),
            "amp" => Some("&"),
            "quot" => Some("\""),
            "apos" => Some("'"),
            _ => None,
        };
        if let Some(t) = named {
            return Ok(t.to_string());
        }
        let v: i64 = if let Some(h) = body.strip_prefix("#x").filter(|h| !h.is_empty() && h.bytes().all(|c| c.is_ascii_hexdigit())) {
            if body.len() < 12 { i64::from_str_radix(h, 16).unwrap_or(-1) } else { -1 }
        } else if let Some(d) = body.strip_prefix('#').filter(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit())) {
            if body.len() < 12 { d.parse().unwrap_or(-1) } else { -1 }
        } else {
            return self.fail(&format!("unknown reference &{body};"));
        };
        match u32::try_from(v).ok().filter(|&c| is_char(c)).and_then(char::from_u32) {
            Some(c) => Ok(c.to_string()),
            None => self.fail(&format!("reference &{body}; is not a character")),
        }
    }

    /// Text up to `<` or `&` (or the quote `stop`), checked.
    fn chardata(&mut self, stop: u8) -> R<String> {
        let start = self.pos;
        while self.pos < self.b.len() && self.b[self.pos] != b'<' && self.b[self.pos] != b'&' && self.b[self.pos] != stop {
            self.pos += 1;
        }
        let t = &self.s[start..self.pos];
        self.chars(t)?;
        Ok(t.to_string())
    }

    fn element(&mut self) -> R<Element> {
        if !self.at("<") {
            return self.fail("expected an element");
        }
        self.depth += 1;
        if self.depth > self.max_depth {
            let why = format!("{} is not well formed: elements nest more than {} deep at {}", self.what, self.max_depth, self.pos);
            return Err(match self.limit {
                Some(limit) => Error::over(limit, why),
                None => Error::Rejected(why),
            });
        }
        // a level of the document: its depth is the caller's limit's (`infra::deep`)
        let el = grow(|| self.element_body())?;
        self.depth -= 1;
        Ok(el)
    }

    fn element_body(&mut self) -> R<Element> {
        self.pos += 1;
        let mut el = Element { name: self.name()?, children: Vec::new(), text: Vec::new(), attributes: Vec::new() };
        let n = self.b.len();
        while self.pos < n && ws(self.b[self.pos]) {
            self.skip_ws();
            if self.pos < n && name_start(self.b[self.pos]) {
                let name = self.name()?;
                self.skip_ws();
                if !self.at("=") {
                    return self.fail("expected =");
                }
                self.pos += 1;
                self.skip_ws();
                let q = self.b.get(self.pos).copied().unwrap_or(0);
                if q != b'\'' && q != b'"' {
                    return self.fail("expected a quoted value");
                }
                self.pos += 1;
                let mut value = String::new();
                loop {
                    value.push_str(&self.chardata(q)?);
                    if self.at("&") {
                        value.push_str(&self.reference()?);
                    } else if self.pos < n && self.b[self.pos] == q {
                        self.pos += 1;
                        break;
                    } else {
                        return self.fail("bad attribute value");
                    }
                }
                el.attributes.push((name, value));
                continue;
            }
            break;
        }
        if self.at("/>") {
            self.pos += 2;
            return Ok(el);
        }
        if !self.at(">") {
            return self.fail("expected >");
        }
        self.pos += 1;
        loop {
            if self.pos >= n {
                return self.fail("unterminated element");
            }
            if self.at("</") {
                self.pos += 2;
                if self.name()? != el.name {
                    return self.fail("mismatched end tag");
                }
                self.skip_ws();
                if !self.at(">") {
                    return self.fail("expected >");
                }
                self.pos += 1;
                return Ok(el);
            }
            if self.at("<!--") {
                self.comment()?;
            } else if self.at("<!") || self.at("<?") {
                return self.fail("unsupported markup");
            } else if self.at("<") {
                let c = self.element()?;
                el.children.push(c);
            } else if self.at("&") {
                let t = self.reference()?;
                el.text.push(t);
            } else {
                let t = self.chardata(b'<')?;
                if t.contains("]]>") {
                    return self.fail("]]> in character data");
                }
                el.text.push(t);
            }
        }
    }

    fn document(&mut self) -> R<Element> {
        self.skip_ws();
        if self.at("<?xml") && self.b.get(self.pos + 5).is_some_and(|&c| ws(c)) {
            let Some(end) = self.find("?>", self.pos + 5) else { return self.fail("unterminated XML declaration") };
            self.chars(&self.s[self.pos..end])?;
            self.pos = end + 2;
        }
        self.misc()?;
        let root = self.element()?;
        self.misc()?;
        if self.pos != self.b.len() {
            return self.fail("content after the root element");
        }
        Ok(root)
    }
}

/// The root element of a document in the subset, or the rejection (naming `what`).
pub fn parse(s: &str, what: &str) -> crate::error::Res<Element> {
    Xml { s, b: s.as_bytes(), pos: 0, what, depth: 0, max_depth: MAX_DEPTH as u64, limit: None }.document()
}

/// [`parse`], its elements nesting at most `max_depth` deep, the value of the caller's limit
/// `limit`: a document nesting deeper is refused naming it.
pub fn parse_within(s: &str, what: &str, max_depth: u64, limit: &'static str) -> crate::error::Res<Element> {
    Xml { s, b: s.as_bytes(), pos: 0, what, depth: 0, max_depth, limit: Some(limit) }.document()
}

impl Element {
    /// The element as a description gives it (formats/safe/spec.md §8.11
    /// <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#811-the-description>): its
    /// `name` as written, `attributes` as `[name, value]` pairs in document order, `text`, its
    /// character data in pieces, and `children`.
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::Value as J;
        // the children's values moved in, not copied (`json!` copies a value through its
        // serializer)
        grow(|| crate::infra::deep::object([
            ("name", J::String(self.name.clone())),
            ("attributes", J::Array(self.attributes.iter().map(|(n, v)| J::Array(vec![J::String(n.clone()), J::String(v.clone())])).collect())),
            ("text", J::Array(self.text.iter().cloned().map(J::String).collect())),
            ("children", J::Array(self.children.iter().map(Element::to_json).collect())),
        ]))
    }

    /// The element a description gives ([`Element::to_json`]).
    pub fn from_json(v: &serde_json::Value) -> Element {
        let s = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
        fn list(v: &serde_json::Value) -> &[serde_json::Value] {
            v.as_array().map_or(&[], |a| a.as_slice())
        }
        grow(|| Element {
            name: s(&v["name"]),
            attributes: list(&v["attributes"]).iter().map(|a| (s(&a[0]), s(&a[1]))).collect(),
            text: list(&v["text"]).iter().map(s).collect(),
            children: list(&v["children"]).iter().map(Element::from_json).collect(),
        })
    }

    /// The value of the attribute `name` (as written), the first if repeated.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_subset() {
        let e = parse("<?xml version=\"1.0\"?>\n<!-- c --><a x='1' y=\"&lt;&#65;&#x42;\"><b>t&amp;u</b> v<c/></a>\n", "d").unwrap();
        assert_eq!(e.name, "a");
        assert_eq!(e.attributes, vec![("x".into(), "1".into()), ("y".into(), "<AB".into())]);
        assert_eq!(e.children.len(), 2);
        assert_eq!(e.children[0].text.concat(), "t&u");
        assert_eq!(e.text.concat(), " v");
    }

    #[test]
    fn a_tree_round_trips_through_json() {
        let e = parse("<a x='1'><b>t</b> v<c y='2'/></a>", "d").unwrap();
        let back = Element::from_json(&e.to_json());
        assert_eq!(back.to_json(), e.to_json());
        assert_eq!((back.children[1].attr("y"), back.text.concat().as_str()), (Some("2"), " v"));
    }

    #[test]
    fn rejects_a_doctype() {
        assert!(parse("<!DOCTYPE a><a/>", "d").unwrap_err().to_string().contains("not well formed"));
    }

    #[test]
    fn nesting_is_bounded_by_the_caller_s_limit() {
        let (deep, shallow) = ("<a>".repeat(257) + &"</a>".repeat(257), "<a><a/></a>");
        let cases: [(&str, Option<u64>, Option<Error>); 6] = [
            (&deep, None, Some(Error::rejected("d is not well formed: elements nest more than 256 deep at 768"))),
            (&deep, Some(256), Some(Error::over("x.depth", "d is not well formed: elements nest more than 256 deep at 768"))),
            (&deep, Some(257), None),
            (shallow, Some(1), Some(Error::over("x.depth", "d is not well formed: elements nest more than 1 deep at 3"))),
            (shallow, Some(2), None),
            (shallow, None, None),
        ];
        for (s, most, want) in cases {
            let got = match most {
                None => parse(s, "d"),
                Some(m) => parse_within(s, "d", m, "x.depth"),
            };
            assert_eq!(got.err(), want, "{most:?}");
        }
    }

    #[test]
    fn rejects_an_unclosed_element() {
        assert!(parse("<a><b></b>", "d").unwrap_err().to_string().contains("unterminated element"));
    }

    #[test]
    fn rejects_a_bad_reference() {
        assert!(parse("<a>&#0;</a>", "d").unwrap_err().to_string().contains("is not a character"));
    }
}
