//! A sans-IO parser of FITS files (images, multi-extension files, binary and ASCII tables,
//! tile-compressed images, whole files in gzip or bzip2) into the IR (formats/fits/spec.md §9
//! <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#9-fits-profile>, and the
//! source model of formats/fits/source-model.md
//! <https://github.com/d-v-b/refkv/blob/main/formats/fits/source-model.md>).
//!
//! Rounds: a window of up to 64 KiB at each HDU's first byte, extended by windows until the
//! header's END card is found, and for a tile-compressed image its main table (the tile
//! descriptors); the data is never read. The schema (`src/formats/fits/schema.json`) holds every check, in
//! the profile's order. The IR is one struct per HDU: its header (one value of 80-byte cards),
//! its data (an image's values; a table's rows, gap and heap; a tile-compressed image's table
//! and the heap in chunks of tiles) and its padding, and a gap for any bytes after the last
//! HDU (special records). A compressed file is read whole and decoded once to learn its decoded
//! size, then again as the walk goes, keeping only the headers: its IR is one derived element,
//! the file, and these elements in its space.

use crate::error::Error;

use crate::expr::V;
use crate::infra::fed::{Fed, Overlap, Word};
use crate::ir::*;
use crate::parse::step::Step;
use crate::rules::{self, Bound, flag, num, text};
use crate::parse::sans;
use crate::infra::text::latin1;
use crate::ir::transform::Transform;
use crate::stored_type::{Encoding, End, EnumMember, FloatFormat, Logical, Member, Order, StoredType};
use serde_json::json;
use std::io::{Cursor, Read};

pub mod description;
mod stored;

use description::{Compression, Description, Descriptor, Elements, Hdu, HeapChunk, Kind, Parameters, Stream, Table};

/// A FITS block, and a card.
pub const BLOCK: u64 = 2880;
pub const CARD: usize = 80;
const CARDS_PER_BLOCK: u64 = 36;
/// The bytes read at a time while looking for a header's END card.
pub const WINDOW: u64 = 1 << 16;
/// The most bytes of a chunk of a tile-compressed image, decoded (§3.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#33-tile-compressed-images>).
pub const TILE_CHUNK_BYTES: u64 = 1 << 20;

use crate::error::Res;

/// `SIMPLE  =` and a fixed-format `T` in column 30.
fn simple(head: &[u8]) -> bool {
    head.len() >= 30 && &head[..9] == b"SIMPLE  =" && head[29] == b'T'
}

/// The compression a file's first bytes say it is in (§9.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#91-choosing-the-profile>): a gzip
/// member of deflate, or a bzip2 stream at its first block.
fn compression(head: &[u8]) -> Option<Transform> {
    match head {
        [0x1f, 0x8b, 8, ..] => Some(Transform::Gunzip),
        [b'B', b'Z', b'h', b'1'..=b'9', 0x31, 0x41, 0x59, 0x26, 0x53, 0x59, ..] => Some(Transform::Bunzip2),
        _ => None,
    }
}

/// A compression's name in a message and in the root's `stream` (§5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#51-the-root>).
fn method(transform: Transform) -> &'static str {
    if transform == Transform::Gunzip { "gzip" } else { "bzip2" }
}

/// Whether a file's first bytes are a FITS file's (spec/zarrify.md §1.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): `simple`, or the first
/// bytes of a gzip member that decodes to that, or a bzip2 stream, whose first block decodes
/// only whole.
pub fn detect(head: &[u8]) -> bool {
    match compression(head) {
        Some(Transform::Gunzip) => {
            let mut decoded = [0u8; 30];
            let mut reader = Transform::Gunzip.reader(head);
            let mut got = 0;
            while let Ok(n @ 1..) = reader.read(&mut decoded[got..]) {
                got += n;
            }
            simple(&decoded[..got])
        }
        Some(_) => true,
        None => simple(head),
    }
}

/// A card's value (FITS Standard 4.0, section 4.2).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// no value: a commentary card, or a value indicator with nothing after it
    None,
    Logical(bool),
    /// an integer, exactly (an optional sign and digits, within i128)
    Int(i128),
    /// an integer past i128: its digits, without a `+` or leading zeros, `-` when negative
    BigInt(String),
    /// a real: its binary64 value (a `D` exponent read as `E`) and its text
    Real(f64, String),
    /// a string: quotes undoubled, trailing spaces trimmed, `CONTINUE` cards joined
    Str(String),
    Complex(f64, f64),
    /// a value field the standard does not define, as text
    Unparsed(String),
}

/// A card: its keyword (a `HIERARCH` card's as written after `HIERARCH`, up to `=`), its
/// value and its comment.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub keyword: String,
    pub value: Value,
    pub comment: Option<String>,
}

/// An integer value field (an optional sign and digits): within i128, or past it, its digits.
fn integer(v: &str) -> Option<Value> {
    let digits = v.strip_prefix(['+', '-']).unwrap_or(v);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(match v.parse() {
        Ok(n) => Value::Int(n),
        Err(_) => Value::BigInt(format!("{}{}", if v.starts_with('-') { "-" } else { "" }, digits.trim_start_matches('0'))),
    })
}

fn real(v: &str) -> Option<f64> {
    let v = v.trim();
    if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'E' | b'e' | b'D' | b'd')) {
        return None;
    }
    v.replace(['D', 'd'], "E").parse().ok()
}

/// The comment after a value: the text after `/`, trimmed; none when the rest is not a
/// comment.
fn comment_of(after: &str) -> Option<String> {
    after.trim_start().strip_prefix('/').map(|c| c.trim().to_string())
}

/// A value field (bytes 11 to 80 of a card) as a value and a comment.
pub fn parse_value(field: &str) -> (Value, Option<String>) {
    let t = field.trim_start();
    if t.is_empty() {
        return (Value::None, None);
    }
    if let Some(rest) = t.strip_prefix('\'') {
        let cs: Vec<char> = rest.chars().collect();
        let (mut out, mut i, mut closed) = (String::new(), 0, false);
        while i < cs.len() {
            if cs[i] == '\'' {
                if cs.get(i + 1) == Some(&'\'') {
                    out.push('\'');
                    i += 2;
                    continue;
                }
                closed = true;
                i += 1;
                break;
            }
            out.push(cs[i]);
            i += 1;
        }
        if !closed {
            return (Value::Unparsed(t.trim_end().to_string()), None);
        }
        let after: String = cs[i..].iter().collect();
        return (Value::Str(out.trim_end().to_string()), comment_of(&after));
    }
    if t.starts_with('/') {
        return (Value::None, comment_of(t));
    }
    let (val, after) = if t.starts_with('(') {
        match t.find(')') {
            Some(k) => (&t[..=k], &t[k + 1..]),
            None => (t, ""),
        }
    } else {
        match t.find('/') {
            Some(k) => (&t[..k], &t[k..]),
            None => (t, ""),
        }
    };
    let val = val.trim();
    let value = match val {
        "T" => Value::Logical(true),
        "F" => Value::Logical(false),
        v if v.starts_with('(') && v.ends_with(')') => {
            let parts: Vec<&str> = v[1..v.len() - 1].split(',').collect();
            match (parts.len(), parts.first().and_then(|p| real(p)), parts.get(1).and_then(|p| real(p))) {
                (2, Some(r), Some(i)) => Value::Complex(r, i),
                _ => Value::Unparsed(v.to_string()),
            }
        }
        v => {
            if let Some(n) = integer(v) {
                n
            } else if let Some(x) = real(v) {
                Value::Real(x, v.to_string())
            } else {
                Value::Unparsed(v.to_string())
            }
        }
    };
    (value, comment_of(after))
}

/// One 80-byte record as a card. A `CONTINUE` card is a card whose keyword is `CONTINUE`
/// and whose value is the string it continues (joined by `parse_cards`).
pub fn parse_card(rec: &[u8]) -> Card {
    let s = latin1(&rec[..CARD]);
    let keyword = s[..8].trim_end().to_string();
    if keyword == "HIERARCH" && &s[8..10] != "= " {
        if let Some(eq) = s[9..].find('=') {
            let name = s[9..9 + eq].trim().to_string();
            let (value, comment) = parse_value(&s[10 + eq..]);
            return Card { keyword: name, value, comment };
        }
    } else if &s[8..10] == "= " {
        let (value, comment) = parse_value(&s[10..]);
        return Card { keyword, value, comment };
    } else if keyword == "CONTINUE" {
        let (value, comment) = parse_value(&s[10..]);
        if let Value::Str(_) = value {
            return Card { keyword, value, comment };
        }
    }
    let comment = s[8..].trim_end().to_string();
    Card { keyword, value: Value::None, comment: Some(comment) }
}

/// The cards of a header's records up to (not including) END, `CONTINUE` cards joined to
/// the string they continue (FITS Standard 4.0, section 4.2.1.2); a string's trailing spaces
/// are not significant.
pub fn parse_cards(records: &[u8], count: usize) -> Vec<Card> {
    let mut out: Vec<Card> = Vec::with_capacity(count);
    for k in 0..count {
        let card = parse_card(&records[k * CARD..]);
        if card.keyword == "CONTINUE" {
            if let (Some(last), Value::Str(more)) = (out.last_mut(), &card.value) {
                if let Value::Str(s) = &mut last.value {
                    if s.ends_with('&') {
                        s.pop();
                        s.push_str(more);
                        match (&mut last.comment, &card.comment) {
                            (Some(a), Some(b)) if !b.is_empty() => {
                                if !a.is_empty() {
                                    a.push(' ');
                                }
                                a.push_str(b);
                            }
                            (None, Some(b)) => last.comment = Some(b.clone()),
                            _ => {}
                        }
                        continue;
                    }
                }
            }
        }
        out.push(card);
    }
    for c in &mut out {
        if let Value::Str(s) = &mut c.value {
            let n = s.trim_end().len();
            s.truncate(n);
        }
    }
    out
}

/// The first card of `keyword`.
pub fn card<'a>(cards: &'a [Card], keyword: &str) -> Option<&'a Card> {
    cards.iter().find(|c| c.keyword == keyword)
}

fn str_of(c: &Card) -> String {
    match &c.value {
        Value::Str(s) => s.trim().to_string(),
        other => value_text(other),
    }
}

/// A value as a message shows it.
pub fn value_text(v: &Value) -> String {
    match v {
        Value::None => String::new(),
        Value::Logical(b) => if *b { "T" } else { "F" }.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Real(_, t) | Value::Str(t) | Value::Unparsed(t) | Value::BigInt(t) => t.clone(),
        Value::Complex(r, i) => format!("({r}, {i})"),
    }
}

// ---- the tile grid of a tile-compressed image

/// A chunk of a tile-compressed image: its coords in the chunk grid, the storage index of its
/// first tile and its tiles (consecutive in storage order).
#[derive(Clone, Debug, PartialEq)]
pub struct TileChunk {
    pub coords: Vec<u64>,
    pub first: u64,
    pub count: u64,
}

/// The chunk grid of a tile-compressed image (§3.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#33-tile-compressed-images>):
/// for the image shape and tile shape (both in the array's order, the slowest axis first) and
/// the bytes of a decoded pixel, the chunk shape, the chunk grid's shape, and the chunks.
pub fn tile_cut(shape: &[u64], tile: &[u64], item: u64) -> (Vec<u64>, Vec<u64>, Vec<TileChunk>) {
    let n = shape.len();
    let tiles: Vec<u64> = (0..n).map(|j| shape[j].div_ceil(tile[j].max(1))).collect();
    if tiles.iter().any(|&g| g == 0) {
        return (tile.to_vec(), tiles, Vec::new());
    }
    // the bytes of one tile, and of one index along each axis of the tile grid
    let tile_bytes = tile.iter().fold(item, |a, &t| a.saturating_mul(t));
    let span = |j: usize| tiles[j + 1..].iter().fold(tile_bytes, |a, &g| a.saturating_mul(g));
    let a = (0..n).find(|&j| span(j) <= TILE_CHUNK_BYTES).unwrap_or(n - 1);
    // c tiles per chunk along a, as conventions §7
    // <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#7-source-values-as-arrays> cuts
    // contiguous values: k chunks of
    // ceil(n / k), k = ceil(n / floor(L / s)), at least one tile
    let per = (TILE_CHUNK_BYTES / span(a).max(1)).clamp(1, tiles[a]);
    let c = tiles[a].div_ceil(tiles[a].div_ceil(per));
    let chunk_shape: Vec<u64> = (0..n).map(|j| if j < a { tile[j] } else if j == a { c * tile[a] } else { shape[j] }).collect();
    let grid: Vec<u64> = (0..n).map(|j| if j < a { tiles[j] } else if j == a { tiles[a].div_ceil(c) } else { 1 }).collect();
    let after: u64 = tiles[a + 1..].iter().product();
    let mut chunks = Vec::new();
    let mut coords = vec![0u64; n];
    loop {
        // the first tile: coords along the axes before a, q * c along a, 0 after
        let mut first = 0u64;
        for j in 0..n {
            let t = if j < a { coords[j] } else if j == a { coords[a] * c } else { 0 };
            first = first * tiles[j] + t;
        }
        let along = c.min(tiles[a] - coords[a] * c);
        chunks.push(TileChunk { coords: coords.clone(), first, count: along * after });
        // the next chunk, in C order over the grid
        let mut j = n;
        loop {
            if j == 0 {
                return (chunk_shape, grid, chunks);
            }
            j -= 1;
            coords[j] += 1;
            if coords[j] < grid[j] {
                break;
            }
            coords[j] = 0;
        }
    }
}

/// The tile's coords in the tile grid and its shape, for storage index `r` (axis 1 fastest:
/// the last of `shape` here).
pub fn tile_at(shape: &[u64], tile: &[u64], r: u64) -> (Vec<u64>, Vec<u64>) {
    let n = shape.len();
    let tiles: Vec<u64> = (0..n).map(|j| shape[j].div_ceil(tile[j].max(1))).collect();
    let mut coords = vec![0u64; n];
    let mut rest = r;
    for j in (0..n).rev() {
        coords[j] = rest % tiles[j];
        rest /= tiles[j];
    }
    let extent: Vec<u64> = (0..n).map(|j| tile[j].min(shape[j] - coords[j] * tile[j])).collect();
    (coords, extent)
}

// ---- the stored types of an HDU's values

/// The stored type of an image's values of `bitpix` (spec/stored-array.md §2.6
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>), big-endian
/// as FITS stores every number (FITS Standard 4.0, sections 5.2 and 5.3): 8, an unsigned byte; 16, 32 and
/// 64, signed integers; -32 and -64, IEEE binary32 and binary64. None for any other.
pub fn image_type(bitpix: i64) -> Option<StoredType> {
    match bitpix {
        8 => StoredType::int(8, false, None),
        16 | 32 | 64 => StoredType::int(bitpix as u64, true, Some(Order::Big)),
        -32 | -64 => StoredType::float(bitpix.unsigned_abs(), Order::Big),
        _ => None,
    }
}

/// The stored type of a binary table column's field, from its `TFORMn`, `rTa` (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#41-rows-as-a-struct>): `r`
/// values of the letter's type, an `array` of them where `r` is above 1; `r` characters, a
/// `string`; and `r` bits, an `array` of the bytes that hold them, as stored. None where it has
/// no bytes (`r` is 0). The field's `TDIMn` is not read here ([`shaped_row`]).
pub fn column_type(form: &str) -> Result<Option<StoredType>, &'static str> {
    let digits = form.bytes().take_while(u8::is_ascii_digit).count();
    let repeat: u64 = if digits == 0 { 1 } else { form[..digits].parse().map_err(|_| "form")? };
    let letter = *form.as_bytes().get(digits).ok_or("form")?;
    let big = Some(Order::Big);
    let int = |bits: u64| StoredType::Int { bits, signed: bits > 8, order: (bits > 8).then_some(Order::Big) };
    let float = |format| StoredType::Float { format, order: Order::Big };
    let complex = |format| StoredType::Logical {
        logical: Logical::Complex,
        storage: Box::new(StoredType::Array { shape: vec![2], of: Box::new(float(format)) }),
    };
    let one = match letter {
        // a logical is the byte `T` (true), `F` (false) or 0 (undefined), none of them `bool`'s
        b'L' => StoredType::Logical {
            logical: Logical::Enum {
                members: vec![EnumMember { name: "true".into(), value: i128::from(b'T') }, EnumMember { name: "false".into(), value: i128::from(b'F') }],
            },
            storage: Box::new(int(8)),
        },
        b'B' => int(8),
        b'I' => int(16),
        b'J' => int(32),
        b'K' => int(64),
        b'E' => float(FloatFormat::Binary32),
        b'D' => float(FloatFormat::Binary64),
        b'C' => complex(FloatFormat::Binary32),
        b'M' => complex(FloatFormat::Binary64),
        b'X' => {
            let bytes = repeat.div_ceil(8);
            return Ok((bytes > 0).then(|| StoredType::Array { shape: vec![bytes], of: Box::new(int(8)) }));
        }
        b'A' => {
            let text = Logical::String { encoding: Some(Encoding::Ascii), end: End::NullTerminated };
            return Ok((repeat > 0).then(|| StoredType::Logical { logical: text, storage: Box::new(StoredType::Bytes { size: repeat }) }));
        }
        b'P' | b'Q' if repeat <= 1 => {
            let (bits, size) = if letter == b'P' { (32, 8) } else { (64, 16) };
            let of = StoredType::Int { bits, signed: true, order: big };
            let members = vec![
                Member { name: "n".into(), offset: 0, of: of.clone() },
                Member { name: "o".into(), offset: size / 2, of },
            ];
            StoredType::Struct { size, members }
        }
        _ => return Err("form"),
    };
    Ok(match repeat {
        0 => None,
        1 => Some(one),
        r => Some(StoredType::Array { shape: vec![r], of: Box::new(one) }),
    })
}

/// A binary table's row as a struct: its stored type, and each column's member name (None: a
/// column of no field).
#[derive(Clone, Debug, PartialEq)]
pub struct RowType {
    pub of: StoredType,
    pub fields: Vec<Option<String>>,
}

/// A column's name: `TTYPEn`, its spaces trimmed, or `col<n>` where that card is absent or blank.
fn column_name(cards: &[Card], n: usize) -> String {
    match card(cards, &format!("TTYPE{n}")).map(|c| &c.value) {
        Some(Value::Str(s)) if !s.trim().is_empty() => s.trim().to_string(),
        _ => format!("col{n}"),
    }
}

/// A binary table's row as a `struct` of its columns' fields, each at the bytes the columns before
/// it take, or why it is not one (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#41-rows-as-a-struct>): the
/// first reason that holds, every column's form before any name: `form`, `names`, `empty` or
/// `width`.
pub fn row_type(cards: &[Card], forms: &[String], row_bytes: u64) -> Result<RowType, &'static str> {
    let columns = forms.iter().map(|form| column_type(form)).collect::<Result<Vec<_>, _>>()?;
    let mut names: Vec<Option<String>> = Vec::with_capacity(forms.len());
    let mut taken = std::collections::HashSet::new();
    for (k, column) in columns.iter().enumerate() {
        if column.is_none() {
            names.push(None);
            continue;
        }
        let name = column_name(cards, k + 1);
        if !taken.insert(name.clone()) {
            return Err("names");
        }
        names.push(Some(name));
    }
    if taken.is_empty() || row_bytes == 0 {
        return Err("empty");
    }
    let mut members = Vec::new();
    let mut at = 0u64;
    for (column, name) in columns.into_iter().zip(&names) {
        let (Some(of), Some(name)) = (column, name) else { continue };
        let bytes = of.bytes().ok_or("width")?;
        members.push(Member { name: name.clone(), offset: at, of });
        at = at.saturating_add(bytes);
    }
    if at != row_bytes {
        return Err("width");
    }
    Ok(RowType { of: StoredType::Struct { size: row_bytes, members }, fields: names })
}

/// A column's `TDIMn`: None where the card is absent; else its axes, `(d1,d2,...)`, fastest first,
/// or None where it gives no axes of at least 1, or more than 999 (FITS Standard 4.0, section
/// 7.3.2: an array of up to 999 axes).
fn dims(cards: &[Card], n: usize) -> Option<Option<Vec<u64>>> {
    let value = &card(cards, &format!("TDIM{n}"))?.value;
    let Value::Str(s) = value else { return Some(None) };
    let inner = s.trim().strip_prefix('(').and_then(|t| t.strip_suffix(')'));
    let axes = inner.filter(|t| t.split(',').count() <= 999).and_then(|t| t.split(',').map(|d| d.trim().parse::<u64>().ok().filter(|&d| d >= 1)).collect());
    Some(axes)
}

/// A binary table's row as [`row_type`] gives it, with the shape each column's `TDIMn` gives its
/// field (FITS Standard 4.0, section 7.3.2), its axes the slowest first: a column of numbers whose
/// `TDIMn`'s axes hold exactly its `r` values (logicals and complex numbers among them), an `array`
/// of that shape, one value too where `TDIMn` has more than one axis; a column of characters
/// (`rA`), its first axis each string's width, an `array` of the others' shape of `string`s of that
/// width where there are others, else the one string. A column of characters whose `TDIMn` is
/// present but does not hold exactly its `r` characters (the standard lets the axes hold fewer, the
/// bytes after them undefined, which no field's type holds) is `bytes`; any other `TDIMn` is not
/// read, nor is that of a column of bits (`X`) or of a descriptor (`P`, `Q`).
pub fn shaped_row(cards: &[Card], forms: &[String], row: RowType) -> StoredType {
    let (size, mut members) = match row.of.into_struct() {
        Ok(parts) => parts,
        Err(of) => return of,
    };
    let columns = row.fields.iter().enumerate().filter_map(|(k, name)| name.as_ref().map(|_| k));
    for (m, k) in members.iter_mut().zip(columns) {
        let letter = forms[k].trim_start_matches(|c: char| c.is_ascii_digit()).bytes().next();
        let Some(axes) = (match letter {
            Some(b'X' | b'P' | b'Q') | None => None,
            _ => dims(cards, k + 1),
        }) else {
            continue;
        };
        let product = axes.as_ref().and_then(|a| a.iter().try_fold(1u64, |p, &d| p.checked_mul(d)));
        let slowest_first = |a: &[u64]| a.iter().rev().copied().collect::<Vec<u64>>();
        m.of = match (&m.of, axes.as_deref()) {
            (StoredType::Logical { logical: logical @ Logical::String { .. }, storage }, axes) => {
                let StoredType::Bytes { size: r } = **storage else { continue };
                match axes {
                    Some(a) if product == Some(r) && a.len() > 1 => StoredType::Array {
                        shape: slowest_first(&a[1..]),
                        of: Box::new(StoredType::Logical { logical: logical.clone(), storage: Box::new(StoredType::Bytes { size: a[0] }) }),
                    },
                    Some(_) if product == Some(r) => continue,
                    _ => StoredType::Bytes { size: r },
                }
            }
            (StoredType::Array { shape, of }, Some(a)) if shape.len() == 1 && product == Some(shape[0]) => {
                StoredType::Array { shape: slowest_first(a), of: of.clone() }
            }
            (one @ (StoredType::Int { .. } | StoredType::Float { .. } | StoredType::Logical { .. }), Some(a)) if product == Some(1) && a.len() > 1 => {
                StoredType::Array { shape: slowest_first(a), of: Box::new(one.clone()) }
            }
            _ => continue,
        };
    }
    StoredType::Struct { size, members }
}

/// An ASCII table's row as a `struct` of its columns' text, each a `string` of ASCII of its
/// `TFORMn`'s width at its `TBCOLn` (FITS Standard 4.0, section 7.2), its spaces after the text not
/// the text's; None where a column's `TBCOLn` or `TFORMn` (`Aw`, `Iw`, `Fw.d`, `Ew.d` or `Dw.d`)
/// does not give one, the row is not `row_bytes` long enough for it, two columns overlap or have
/// one name, or the table has no column.
pub fn ascii_row_type(cards: &[Card], forms: &[String], row_bytes: u64) -> Option<StoredType> {
    let mut members = Vec::with_capacity(forms.len());
    let mut taken = std::collections::HashSet::new();
    for (k, form) in forms.iter().enumerate() {
        let n = k + 1;
        let start = match card(cards, &format!("TBCOL{n}")).map(|c| &c.value) {
            Some(Value::Int(c)) if *c >= 1 => u64::try_from(*c - 1).ok()?,
            _ => return None,
        };
        let form = form.trim();
        let letter = form.chars().next()?;
        let rest = &form[1..];
        let (width, decimals) = rest.split_once('.').map_or((rest, None), |(w, d)| (w, Some(d)));
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let fits = match letter {
            'A' | 'I' => decimals.is_none(),
            'F' | 'E' | 'D' => decimals.is_some_and(digits),
            _ => false,
        };
        if !fits || !digits(width) {
            return None;
        }
        let width: u64 = width.parse().ok().filter(|&w| w > 0)?;
        let name = column_name(cards, n);
        if start.checked_add(width)? > row_bytes || !taken.insert(name.clone()) {
            return None;
        }
        let text = Logical::String { encoding: Some(Encoding::Ascii), end: End::SpacePadded };
        let of = StoredType::Logical { logical: text, storage: Box::new(StoredType::Bytes { size: width }) };
        members.push(Member { name, offset: start, of });
    }
    let mut spans: Vec<(u64, u64)> = members.iter().map(|m| (m.offset, m.offset + m.of.bytes().unwrap_or(0))).collect();
    spans.sort_unstable();
    if members.is_empty() || spans.windows(2).any(|w| w[1].0 < w[0].1) {
        return None;
    }
    Some(StoredType::Struct { size: row_bytes, members })
}

// ---- the parser

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Start,
    /// a compressed file, being read whole
    Whole(Transform),
    Hdu,
    Done,
}

/// A tile-compressed image's columns: each present column's byte offset in a row, and
/// whether a descriptor column is `Q` (64-bit).
#[derive(Clone, Debug, Default)]
struct Columns {
    compressed: Option<(u64, bool)>,
    gzip: Option<(u64, bool)>,
    zscale: Option<u64>,
    zzero: Option<u64>,
    zblank: Option<u64>,
    row_bytes: u64,
}

/// A tile-compressed image's description, from its header, until its table is read.
#[derive(Clone, Debug)]
struct Comp {
    codec: String,
    zbitpix: i64,
    /// the image's shape and tile shape, in the array's order (slowest axis first)
    shape: Vec<u64>,
    tile: Vec<u64>,
    blocksize: i64,
    bytepix: i64,
    quantize: String,
    dither_seed: Option<i64>,
    zblank: Option<i64>,
    columns: Columns,
    rows: u64,
}

/// A tile-compressed image whose table has not been read yet.
struct Pending {
    hdu: usize,
    node: u32,
    table: u32,
    data_offset: u64,
    rows_bytes: u64,
    heap_offset: u64,
    heap: u64,
    comp: Comp,
}

/// A compressed file's stream, decoded as far as the walk has read.
struct Decoded {
    reader: Box<dyn Read + Send + Sync>,
    at: u64,
    transform: Transform,
    /// the file's bytes
    length: u64,
}

pub struct Fits {
    /// the bytes the HDUs are in: the file's, or what a compressed file decodes to
    size: u64,
    /// a compressed file's stream
    decoded: Option<Decoded>,
    /// the element the HDUs are under and the space of their extents: the root and the source, or
    /// a compressed file's derived element and its space
    parent: u32,
    space: u32,
    phase: Phase,
    /// the bytes fed, one contiguous run
    fed: Fed,
    /// the HDU being read: its first byte and its index
    offset: u64,
    index: u64,
    ir: Ir,
    rules: Bound,
    hdus: Vec<Hdu>,
    pending: Option<Pending>,
    table_buf: Option<Vec<u8>>,
}

impl Fits {
    pub fn new(size: u64) -> Self {
        Fits {
            size,
            decoded: None,
            parent: 0,
            space: 0,
            phase: Phase::Start,
            fed: Fed::new(Overlap::Run),
            offset: 0,
            index: 0,
            ir: Ir::new(size),
            rules: rules::defaults("fits"),
            hdus: Vec::new(),
            pending: None,
            table_buf: None,
        }
    }

    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        if let Some(p) = &self.pending {
            if offset == p.data_offset && data.len() as u64 >= p.rows_bytes {
                self.table_buf = Some(data);
                return;
            }
        }
        self.fed.feed(offset, data);
    }

    fn limit(&self, name: &str) -> u64 {
        self.rules.limit_u64(name)
    }

    pub fn step(&mut self) -> crate::error::Res<Step> {
        loop {
            match self.walk()? {
                // a compressed file's reads are of what it decodes to, in order
                Step::Read(reads) if self.decoded.is_some() => {
                    for (o, n) in reads {
                        let b = self.decode(o, n)?;
                        self.fed.feed(o, b);
                    }
                }
                step => return Ok(step),
            }
        }
    }

    /// `n` bytes at `o` of what a compressed file decodes to, past the bytes last read.
    fn decode(&mut self, o: u64, n: u64) -> Res<Vec<u8>> {
        let d = self.decoded.as_mut().ok_or_else(|| Error::internal("no stream"))?;
        let name = method(d.transform);
        let failed = |e: std::io::Error| Error::Rejected(format!("the {name} stream does not decode: {e}"));
        std::io::copy(&mut (&mut d.reader).take(o.saturating_sub(d.at)), &mut std::io::sink()).map_err(failed)?;
        let mut b = Vec::with_capacity(n as usize);
        (&mut d.reader).take(n).read_to_end(&mut b).map_err(failed)?;
        d.at = o + b.len() as u64;
        Ok(b)
    }

    /// The whole of a compressed file, fed: decoded once to learn its size and that it decodes,
    /// and its derived element, whose space the HDUs' extents are in (§2.1
    /// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#21-a-compressed-file>).
    fn open(&mut self, transform: Transform) -> Res<()> {
        let raw = self.fed.from(0).to_vec();
        self.fed = Fed::new(Overlap::Run);
        let name = text(method(transform));
        let decoded = std::io::copy(&mut transform.reader(&raw[..]), &mut std::io::sink());
        let reason = decoded.as_ref().err().map_or(String::new(), |e| e.to_string());
        self.rules.check("stream", rules::env([("method", name), ("ok", flag(decoded.is_ok())), ("reason", text(&reason))]))?;
        let size = decoded.map_err(|e| Error::Rejected(e.to_string()))?;
        let length = raw.len() as u64;
        let form = Form::Derived { transform, skip: None, prefix: None, size: Some(size) };
        self.space = self.ir.derived(0, "stream", 0, (0, length), &form)?;
        self.parent = self.space;
        self.size = size;
        self.decoded = Some(Decoded { reader: transform.reader(Cursor::new(raw)), at: 0, transform, length });
        Ok(())
    }

    /// The parse's next step, its reads of the bytes the HDUs are in.
    fn walk(&mut self) -> crate::error::Res<Step> {
        loop {
            match self.phase {
                Phase::Start => {
                    self.phase = Phase::Hdu;
                    return Ok(Step::Read(vec![(0, self.size.min(WINDOW))]));
                }
                Phase::Whole(transform) => {
                    let have = self.fed.from(0).len() as u64;
                    if have < self.size {
                        return Ok(Step::Read(vec![(have, self.size - have)]));
                    }
                    self.open(transform)?;
                    self.phase = Phase::Hdu;
                }
                Phase::Hdu => {
                    if self.index == 0 && self.decoded.is_none() {
                        if let Some(transform) = compression(self.fed.from(0)) {
                            self.rules.check("stream_size", rules::env([("size", num(self.size as f64)), ("method", text(method(transform)))]))?;
                            self.phase = Phase::Whole(transform);
                            continue;
                        }
                    }
                    if let Some(p) = &self.pending {
                        if self.table_buf.is_none() {
                            // the table, with the next HDU's first window when the current window does not reach it
                            let mut reads = vec![(p.data_offset, p.rows_bytes)];
                            // (the run starts at or before the offset: at the HDU's header)
                            if self.offset < self.size && self.fed.reach(self.offset) == self.offset {
                                reads.push((self.offset, (self.size - self.offset).min(WINDOW)));
                            }
                            return Ok(Step::Read(reads));
                        }
                        self.table()?;
                        if self.offset >= self.size {
                            self.phase = Phase::Done;
                        }
                        continue;
                    }
                    let left = self.size - self.offset;
                    if self.index > 0 && left < CARD as u64 {
                        // too short for a card: special records, a gap
                        self.phase = Phase::Done;
                        continue;
                    }
                    self.fed.keep_from(self.offset);
                    let have = self.fed.from(self.offset).len() as u64;
                    let want = left.min(WINDOW);
                    if have < want.min(CARD as u64) {
                        return Ok(Step::Read(vec![(self.offset + have, want - have)]));
                    }
                    if self.index == 0 {
                        if !simple(self.fed.from(self.offset)) {
                            return Err(Error::rejected("not a FITS file"));
                        }
                        self.rules.check("file", rules::env([("size", num(self.size as f64))]))?;
                    } else if &self.fed.from(self.offset)[..9] != b"XTENSION=" {
                        // not an extension: special records, a gap
                        self.phase = Phase::Done;
                        continue;
                    }
                    // the budget `fits.max_header` bounds the header, however much of the file is held
                    let max = self.limit("max_header");
                    let limit = left.min(max);
                    match self.scan(limit)? {
                        Some(records) => {
                            let header_bytes = (records as u64).div_ceil(CARDS_PER_BLOCK) * BLOCK;
                            let need = header_bytes.min(left);
                            if have < need {
                                return Ok(Step::Read(vec![(self.offset + have, (need - have).min(WINDOW))]));
                            }
                            self.hdu(records, header_bytes)?;
                        }
                        None => {
                            if have < limit {
                                return Ok(Step::Read(vec![(self.offset + have, (limit - have).min(WINDOW))]));
                            }
                            self.rules.check(
                                "header_end",
                                rules::env([("hdu", num(self.index as f64)), ("offset", num(self.offset as f64)), ("scanned", num(limit as f64)), ("found", flag(false)),
                                            // the budget ended the scan where the file holds a card past it
                                            ("capped", flag(max / (CARD as u64) < left / (CARD as u64)))]),
                            )?;
                        }
                    }
                }
                Phase::Done => return Ok(Step::Done),
            }
        }
    }

    /// The records of the header fed from the HDU up to and including END, when END is in its first
    /// `limit` bytes; each scanned record is checked to be printable ASCII (§9.3
    /// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#93-checks>).
    fn scan(&self, limit: u64) -> Res<Option<usize>> {
        let mut k = 0;
        let buf = self.fed.from(self.offset);
        let buf = &buf[..buf.len().min(usize::try_from(limit).unwrap_or(usize::MAX))];
        while (k + 1) * CARD <= buf.len() {
            let rec = &buf[k * CARD..(k + 1) * CARD];
            if let Some(at) = rec.iter().position(|&b| !(32..=126).contains(&b)) {
                self.rules.check(
                    "card_text",
                    rules::env([
                        ("hdu", num(self.index as f64)),
                        ("card", num(k as f64)),
                        ("byte", num(at as f64)),
                        ("value", num(rec[at] as f64)),
                        ("shown", text(&format!("0x{:02x}", rec[at]))),
                    ]),
                )?;
            }
            if &rec[..8] == b"END     " {
                return Ok(Some(k + 1));
            }
            k += 1;
        }
        Ok(None)
    }

    fn mandatory(&self, cards: &[Card], position: usize, expected: &str) -> Res<()> {
        let keyword = cards.get(position).map_or("END", |c| c.keyword.as_str());
        self.rules.check(
            "mandatory",
            rules::env([("hdu", num(self.index as f64)), ("position", num(position as f64)), ("keyword", text(keyword)), ("expected", text(expected))]),
        )
    }

    /// The integer value of the card at `position` (mandatory, and an integer).
    fn mandatory_int(&self, cards: &[Card], position: usize, expected: &str) -> Res<i128> {
        self.mandatory(cards, position, expected)?;
        self.int_of(&cards[position])
    }

    fn int_of(&self, c: &Card) -> Res<i128> {
        let (is_int, shown) = match &c.value {
            Value::Int(n) => (true, n.to_string()),
            other => (false, value_text(other)),
        };
        self.rules.check(
            "integer_card",
            rules::env([("hdu", num(self.index as f64)), ("keyword", text(&c.keyword)), ("value", text(&shown)), ("is_int", flag(is_int))]),
        )?;
        match c.value {
            Value::Int(n) => Ok(n),
            _ => Err(Error::internal("not an integer")),
        }
    }

    /// The integer value of the card of `keyword`, when there is one (and it is an integer).
    fn opt_int(&self, cards: &[Card], keyword: &str) -> Res<Option<i128>> {
        match card(cards, keyword) {
            Some(c) => self.int_of(c).map(Some),
            None => Ok(None),
        }
    }

    fn is_true(cards: &[Card], keyword: &str) -> bool {
        matches!(card(cards, keyword).map(|c| &c.value), Some(Value::Logical(true)))
    }

    /// The HDU whose header is the first `records` records fed from the HDU (END included), with its
    /// checks (§9.3 <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#93-checks>),
    /// then its elements (formats/fits/source-model.md
    /// <https://github.com/d-v-b/refkv/blob/main/formats/fits/source-model.md>).
    fn hdu(&mut self, records: usize, header_bytes: u64) -> Res<()> {
        let hdu = self.index as f64;
        let cards = parse_cards(self.fed.from(self.offset), records - 1);
        let primary = self.index == 0;
        self.mandatory(&cards, 0, if primary { "SIMPLE" } else { "XTENSION" })?;
        let bitpix = self.mandatory_int(&cards, 1, "BITPIX")?;
        self.rules.check("bitpix", rules::env([("hdu", num(hdu)), ("value", num(bitpix as f64))]))?;
        let naxis = self.mandatory_int(&cards, 2, "NAXIS")?;
        self.rules.check("naxis", rules::env([("hdu", num(hdu)), ("value", num(naxis as f64))]))?;
        let mut axes = Vec::with_capacity(naxis as usize);
        for n in 1..=naxis as usize {
            let v = self.mandatory_int(&cards, 2 + n, &format!("NAXIS{n}"))?;
            self.rules.check("naxisn", rules::env([("hdu", num(hdu)), ("n", num(n as f64)), ("value", num(v as f64))]))?;
            axes.push(v as u64);
        }
        let (xtension, kind) = if primary {
            ("PRIMARY".to_string(), "image")
        } else {
            let name = str_of(&cards[0]);
            let mut env = rules::env([("hdu", num(hdu)), ("name", text(&name))]);
            self.rules.check("xtension", &mut env)?;
            let kind = match env.0.iter().find(|(k, _)| *k == "kind").map(|(_, v)| v) {
                Some(V::Str(s)) if s == "image" => "image",
                _ => "table",
            };
            (name, kind)
        };
        let after = 3 + naxis as usize;
        let (pcount, gcount) = if primary {
            (0i128, 1i128)
        } else {
            let p = self.mandatory_int(&cards, after, "PCOUNT")?;
            self.rules.check("pcount", rules::env([("hdu", num(hdu)), ("value", num(p as f64))]))?;
            let g = self.mandatory_int(&cards, after + 1, "GCOUNT")?;
            self.rules.check("gcount", rules::env([("hdu", num(hdu)), ("value", num(g as f64))]))?;
            (p, g)
        };
        self.rules.check("groups", rules::env([("hdu", num(hdu)), ("groups", flag(Self::is_true(&cards, "GROUPS")))]))?;
        // the data's size, exactly (FITS Standard 4.0, sections 4.4.1.1 and 7.1.1)
        let spec = &self.rules.table("data_types")[bitpix.to_string()];
        let item = spec["bytes"].as_u64().unwrap_or(1) as u128;
        let total: u128 = if naxis == 0 {
            0
        } else {
            let prod = axes.iter().fold(1u128, |a, &s| a.saturating_mul(s as u128));
            item.saturating_mul(gcount as u128).saturating_mul((pcount as u128).saturating_add(prod))
        };
        let data_offset = self.offset + header_bytes;
        self.rules.check(
            "data_size",
            rules::env([
                ("hdu", num(hdu)),
                ("total", num(total as f64)),
                ("total_shown", text(&total.to_string())),
                ("offset", num(data_offset as f64)),
                ("size", num(self.size as f64)),
            ]),
        )?;
        let total = total as u64;
        // tables (§9.3 <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#93-checks>):
        // BITPIX 8, NAXIS 2, TFIELDS and a TFORMn per column, the heap's place
        let mut table: Option<Table> = None;
        let mut comp: Option<Comp> = None;
        if kind == "table" {
            let tfields = self.mandatory_int(&cards, after + 2, "TFIELDS")?;
            self.rules.check(
                "table",
                rules::env([("hdu", num(hdu)), ("xtension", text(&xtension)), ("bitpix", num(bitpix as f64)), ("naxis", num(naxis as f64)), ("tfields", num(tfields as f64))]),
            )?;
            let mut forms = Vec::with_capacity(tfields as usize);
            for n in 1..=tfields {
                let c = card(&cards, &format!("TFORM{n}"));
                self.rules.check("tform", rules::env([("hdu", num(hdu)), ("n", num(n as f64)), ("found", flag(c.is_some()))]))?;
                forms.push(str_of(c.unwrap()));
            }
            let rows = axes[0] * axes[1];
            let theap = match card(&cards, "THEAP") {
                Some(c) => self.int_of(c)?,
                None => rows as i128,
            };
            self.rules.check("heap", rules::env([("hdu", num(hdu)), ("theap", num(theap as f64)), ("rows", num(rows as f64)), ("pcount", num(pcount as f64))]))?;
            self.rules.check("ztable", rules::env([("hdu", num(hdu)), ("ztable", flag(Self::is_true(&cards, "ZTABLE")))]))?;
            let gap = theap as u64 - rows;
            table = Some(Table { tfields, tform: forms.clone(), row_bytes: axes[0], rows: axes[1], theap, gap, heap: total - rows - gap });
            if xtension == "BINTABLE" && Self::is_true(&cards, "ZIMAGE") {
                self.rules.check("stream_tiles", rules::env([("hdu", num(hdu)), ("compressed", flag(self.decoded.is_some()))]))?;
                self.rules.check("table_size", rules::env([("hdu", num(hdu)), ("bytes", num(rows as f64))]))?;
                comp = Some(self.compressed(&cards, &forms, axes[1])?);
            }
        }
        // the elements
        let data_end = data_offset + total;
        let padded_end = data_offset + total.div_ceil(BLOCK) * BLOCK;
        let hdu_end = padded_end.min(self.size);
        let space = self.space;
        let s = self.ir.struct_(self.parent, "hdus/", self.index, space, Some((self.offset, hdu_end - self.offset)))?;
        let ty = format!("{{card:ascii[80]}}[{}]", header_bytes / CARD as u64);
        let header = self.ir.value(s, "header", NO_INDEX, &ty, space, (self.offset, header_bytes), Some(&self.fed.from(self.offset)[..header_bytes as usize]))?;
        let mut elements = Elements { header, ..Elements::default() };
        let empty = naxis == 0;
        let (rows, gap, heap) = match &table {
            Some(t) => (t.bytes(), t.gap, t.heap),
            None => (0, 0, 0),
        };
        if kind == "image" && total > 0 {
            let shape: Vec<u64> = axes.iter().rev().copied().collect();
            // its type as BITPIX gives it, not an output's data type, which is its projection's
            // (design/IR.md §2 <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>)
            let form = Form::whole(Some(json!({"bitpix": bitpix, "shape": shape})), Some(json!({"endian": "big"})));
            elements.data = Some(self.ir.data(s, "data", NO_INDEX, space, (data_offset, total), &form)?);
        } else if let Some(c) = &comp {
            // the main table (held once read), the gap; the heap's chunks follow the table
            let ty = Self::table_type(&c.columns, c.rows);
            if rows > 0 {
                elements.table = Some(self.ir.value(s, "table", NO_INDEX, &ty, space, (data_offset, rows), None)?);
            }
            if gap > 0 {
                elements.gap = Some(self.ir.value(s, "gap", NO_INDEX, &format!("bytes[{gap}]"), space, (data_offset + rows, gap), None)?);
            }
        } else if let (true, Some(t)) = (kind == "table", &table) {
            if rows > 0 {
                let form = Form::whole(Some(json!({"rows": t.rows, "row_bytes": t.row_bytes})), None);
                elements.rows = Some(self.ir.data(s, "rows", NO_INDEX, space, (data_offset, rows), &form)?);
            }
            if gap > 0 {
                elements.gap = Some(self.ir.value(s, "gap", NO_INDEX, &format!("bytes[{gap}]"), space, (data_offset + rows, gap), None)?);
            }
            if heap > 0 {
                let form = Form::whole(Some(json!({"bytes": heap})), None);
                elements.heap = Some(self.ir.data(s, "heap", NO_INDEX, space, (data_offset + rows + gap, heap), &form)?);
            }
        }
        let pad = hdu_end.saturating_sub(data_end);
        if pad > 0 {
            elements.pad = Some(self.ir.value(s, "pad", NO_INDEX, &format!("bytes[{pad}]"), space, (data_end, pad), None)?);
        }
        let name = card(&cards, "EXTNAME").and_then(|c| match &c.value {
            Value::Str(s) => Some(s.trim().to_string()),
            _ => None,
        });
        let version = card(&cards, "EXTVER").and_then(|c| match c.value {
            Value::Int(n) => Some(n as i64),
            _ => None,
        });
        let kind_out = if empty {
            Kind::Empty
        } else if comp.is_some() || kind == "image" {
            Kind::Image
        } else {
            Kind::Table
        };
        self.hdus.push(Hdu {
            index: self.index, hdu_type: if primary { "primary".to_string() } else { xtension.to_lowercase() },
            kind: kind_out, offset: self.offset, header_bytes,
            cards: records - 1, data_offset, data_bytes: total, pad,
            bitpix: bitpix as i64, naxis: axes, pcount: pcount as i64, gcount: gcount as i64,
            name, version, table, compression: None, elements,
        });
        if let Some(c) = comp {
            self.pending = Some(Pending {
                hdu: self.hdus.len() - 1,
                node: s,
                table: elements.table.unwrap_or(u32::MAX),
                data_offset,
                rows_bytes: rows,
                heap_offset: data_offset + rows + gap,
                heap,
                comp: c,
            });
        }
        // the next HDU (the window's remaining bytes are its first bytes, often all of it)
        self.index += 1;
        self.offset = padded_end;
        if padded_end >= self.size && self.pending.is_none() {
            self.phase = Phase::Done;
        } else if padded_end < self.size {
            self.rules.check("hdu_count", rules::env([("count", num(self.index as f64 + 1.0))]))?;
        }
        Ok(())
    }

    /// A tile-compressed image's cards and columns, checked (§9.3
    /// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#93-checks>).
    fn compressed(&self, cards: &[Card], forms: &[String], rows: u64) -> Res<Comp> {
        let hdu = self.index as f64;
        let name = card(cards, "ZCMPTYPE").map(str_of).unwrap_or_default();
        let mut env = rules::env([("hdu", num(hdu)), ("name", text(&name))]);
        self.rules.check("zcmptype", &mut env)?;
        let codec = match env.0.iter().find(|(k, _)| *k == "codec").map(|(_, v)| v) {
            Some(V::Str(s)) => s.clone(),
            _ => return Err(Error::internal("no codec")),
        };
        let zbitpix = self.opt_int(cards, "ZBITPIX")?.unwrap_or(0);
        self.rules.check("zbitpix", rules::env([("hdu", num(hdu)), ("value", num(zbitpix as f64))]))?;
        let znaxis = self.opt_int(cards, "ZNAXIS")?.unwrap_or(0);
        self.rules.check("znaxis", rules::env([("hdu", num(hdu)), ("value", num(znaxis as f64))]))?;
        let (mut shape_fits, mut tile_fits) = (Vec::new(), Vec::new());
        for n in 1..=znaxis as usize {
            let size = self.opt_int(cards, &format!("ZNAXIS{n}"))?.unwrap_or(-1);
            self.rules.check("znaxisn", rules::env([("hdu", num(hdu)), ("n", num(n as f64)), ("value", num(size as f64))]))?;
            let tile = self.opt_int(cards, &format!("ZTILE{n}"))?.unwrap_or(if n == 1 { size } else { 1 });
            self.rules.check("ztile", rules::env([("hdu", num(hdu)), ("n", num(n as f64)), ("value", num(tile as f64)), ("size", num(size as f64))]))?;
            shape_fits.push(size as u64);
            tile_fits.push(tile as u64);
        }
        // the algorithm's parameters
        let (mut blocksize, mut bytepix) = (32i128, 4i128);
        for k in 1..=9 {
            match card(cards, &format!("ZNAME{k}")).map(str_of).as_deref() {
                Some("BLOCKSIZE") => blocksize = self.opt_int(cards, &format!("ZVAL{k}"))?.unwrap_or(32),
                Some("BYTEPIX") => bytepix = self.opt_int(cards, &format!("ZVAL{k}"))?.unwrap_or(4),
                _ => {}
            }
        }
        if codec == "RICE_1" {
            self.rules.check("rice", rules::env([("hdu", num(hdu)), ("blocksize", num(blocksize as f64)), ("bytepix", num(bytepix as f64))]))?;
        }
        let quantize = card(cards, "ZQUANTIZ").map(str_of).unwrap_or_else(|| "NO_DITHER".into());
        let mut env = rules::env([("hdu", num(hdu)), ("name", text(&quantize))]);
        self.rules.check("zquantiz", &mut env)?;
        let dithered = matches!(env.0.iter().find(|(k, _)| *k == "method").map(|(_, v)| v.clone()), Some(V::Num(m)) if m > 0.0);
        let dither_seed = if dithered {
            let v = self.opt_int(cards, "ZDITHER0")?;
            self.rules.check("zdither0", rules::env([("hdu", num(hdu)), ("name", text(&quantize)), ("found", flag(v.is_some())), ("value", num(v.unwrap_or(0) as f64))]))?;
            v.map(|v| v as i64)
        } else {
            None
        };
        let zblank = self.opt_int(cards, "ZBLANK")?.map(|v| v as i64);
        // the columns
        let mut columns = Columns::default();
        let mut at = 0u64;
        for (k, form) in forms.iter().enumerate() {
            let name = card(cards, &format!("TTYPE{}", k + 1)).map(str_of).unwrap_or_default().to_uppercase();
            let expected = self.rules.table("tile_columns")[&name].as_str().unwrap_or("").to_string();
            let unsupported = self.rules.table("unsupported_columns")[&name].is_number();
            let known = !expected.is_empty();
            let descriptor = |f: &str| -> Option<bool> {
                let f = f.trim_start_matches('1');
                let f = f.split('(').next().unwrap_or(f);
                match f {
                    "PB" => Some(false),
                    "QB" => Some(true),
                    _ => None,
                }
            };
            let (form_ok, width) = match name.as_str() {
                "COMPRESSED_DATA" | "GZIP_COMPRESSED_DATA" => match descriptor(form) {
                    Some(q) => (true, if q { 16 } else { 8 }),
                    None => (false, 0),
                },
                "ZSCALE" | "ZZERO" => (form.trim_start_matches('1') == "D", 8),
                "ZBLANK" => (form.trim_start_matches('1') == "J", 4),
                _ => (true, 0),
            };
            self.rules.check(
                "tile_column",
                rules::env([
                    ("hdu", num(hdu)),
                    ("name", text(&name)),
                    ("form", text(form)),
                    ("unsupported", flag(unsupported)),
                    ("known", flag(known)),
                    ("form_ok", flag(form_ok)),
                    ("expected", text(&expected)),
                ]),
            )?;
            match name.as_str() {
                "COMPRESSED_DATA" => columns.compressed = Some((at, width == 16)),
                "GZIP_COMPRESSED_DATA" => columns.gzip = Some((at, width == 16)),
                "ZSCALE" => columns.zscale = Some(at),
                "ZZERO" => columns.zzero = Some(at),
                "ZBLANK" => columns.zblank = Some(at),
                _ => {}
            }
            at += width;
        }
        columns.row_bytes = at;
        self.rules.check(
            "tile_columns",
            rules::env([
                ("hdu", num(hdu)),
                ("has_compressed", flag(columns.compressed.is_some())),
                ("has_scale", flag(columns.zscale.is_some())),
                ("has_zero", flag(columns.zzero.is_some())),
            ]),
        )?;
        let shape: Vec<u64> = shape_fits.iter().rev().copied().collect();
        let tile: Vec<u64> = tile_fits.iter().rev().copied().collect();
        let tiles: u64 = (0..shape.len()).map(|j| shape[j].div_ceil(tile[j].max(1))).product();
        self.rules.check("tile_count", rules::env([("hdu", num(hdu)), ("rows", num(rows as f64)), ("tiles", num(tiles as f64))]))?;
        Ok(Comp {
            codec,
            zbitpix: zbitpix as i64,
            shape,
            tile,
            blocksize: blocksize as i64,
            bytepix: bytepix as i64,
            quantize,
            dither_seed,
            zblank,
            columns,
            rows,
        })
    }

    /// The main table's record type: one record per row, a field per column in row order.
    fn table_type(c: &Columns, rows: u64) -> String {
        let mut fields: Vec<(u64, String)> = Vec::new();
        if let Some((at, q)) = c.compressed {
            fields.push((at, format!("COMPRESSED_DATA:{{n:>i{0},o:>i{0}}}", if q { 8 } else { 4 })));
        }
        if let Some((at, q)) = c.gzip {
            fields.push((at, format!("GZIP_COMPRESSED_DATA:{{n:>i{0},o:>i{0}}}", if q { 8 } else { 4 })));
        }
        if let Some(at) = c.zscale {
            fields.push((at, "ZSCALE:>f8".into()));
        }
        if let Some(at) = c.zzero {
            fields.push((at, "ZZERO:>f8".into()));
        }
        if let Some(at) = c.zblank {
            fields.push((at, "ZBLANK:>i4".into()));
        }
        fields.sort();
        format!("{{{}}}[{rows}]", fields.into_iter().map(|(_, f)| f).collect::<Vec<_>>().join(","))
    }

    /// The tile-compressed image whose table was just read: the descriptors checked, the
    /// heap's chunks as elements, the facts.
    fn table(&mut self) -> Res<()> {
        let p = self.pending.take().ok_or_else(|| Error::internal("no pending table"))?;
        let raw = self.table_buf.take().ok_or_else(|| Error::internal("no table bytes"))?;
        let hdu = p.hdu as f64;
        let c = &p.comp;
        if p.table != u32::MAX {
            self.ir.put_value(p.table, &raw[..p.rows_bytes as usize]);
        }
        let read = |at: usize, q: bool, row: u64| -> (i64, i64) {
            let o = (row * c.columns.row_bytes) as usize + at;
            if q {
                (i64::be_at(&raw, o), i64::be_at(&raw, o + 8))
            } else {
                (i32::be_at(&raw, o) as i64, i32::be_at(&raw, o + 4) as i64)
            }
        };
        // each tile's bytes in the heap: (start, length) from the heap's first byte, or None
        let mut tiles: Vec<Option<(u64, u64)>> = Vec::with_capacity(c.rows as usize);
        let (mut previous, mut end) = (0u64, 0u64);
        for r in 0..c.rows {
            let (at, q) = c.columns.compressed.unwrap();
            let (n, o) = read(at as usize, q, r);
            let gz = c.columns.gzip.map(|(at, q)| read(at as usize, q, r));
            let both = n != 0 && gz.is_some_and(|(gn, _)| gn != 0);
            self.rules.check("tile_one", rules::env([("hdu", num(hdu)), ("tile", num(r as f64)), ("both", flag(both))]))?;
            let (n, o) = if n != 0 { (n, o) } else { gz.filter(|(gn, _)| *gn != 0).unwrap_or((0, 0)) };
            if n == 0 {
                tiles.push(None);
                continue;
            }
            self.rules.check(
                "tile_descriptor",
                rules::env([("hdu", num(hdu)), ("tile", num(r as f64)), ("offset", num(o as f64)), ("length", num(n as f64)), ("heap", num(p.heap as f64))]),
            )?;
            if tiles.iter().any(|t| t.is_some()) {
                self.rules.check(
                    "tile_order",
                    rules::env([("hdu", num(hdu)), ("tile", num(r as f64)), ("offset", num(o as f64)), ("previous", num(previous as f64)), ("end", num(end as f64))]),
                )?;
            }
            previous = r;
            end = (o + n) as u64;
            tiles.push(Some((o as u64, n as u64)));
        }
        // the chunks: an element per chunk with a present tile
        let item = c.zbitpix.unsigned_abs() / 8;
        let (_, _, chunks) = tile_cut(&c.shape, &c.tile, item);
        let mut chunk_facts = Vec::with_capacity(chunks.len());
        for (j, ch) in chunks.iter().enumerate() {
            let present: Vec<(u64, u64)> = (ch.first..ch.first + ch.count).filter_map(|r| tiles[r as usize]).collect();
            let element = if let (Some(&(s0, _)), Some(&(s1, n1))) = (present.first(), present.last()) {
                let start = p.heap_offset + s0;
                let length = s1 + n1 - s0;
                let adjacent = present.windows(2).all(|w| w[0].0 + w[0].1 == w[1].0);
                let recipe = if adjacent {
                    vec![RecipePart::WHOLE]
                } else {
                    present.iter().map(|&(s, n)| RecipePart::Src { offset: s - s0, length: Some(n) }).collect()
                };
                let form = Form::data(Some(json!({"tiles": [ch.first, ch.count]})), None, recipe);
                Some(self.ir.data(p.node, "heap/", j as u64, 0, (start, length), &form)?)
            } else {
                None
            };
            chunk_facts.push(HeapChunk { coords: ch.coords.clone(), first: ch.first, count: ch.count, element });
        }
        let descriptor = |(offset, q): (u64, bool)| Descriptor { offset, q };
        self.hdus[p.hdu].compression = Some(Compression {
            codec: c.codec.clone(), parameters: Parameters { blocksize: c.blocksize, bytepix: c.bytepix }, zbitpix: c.zbitpix,
            shape: c.shape.clone(), tile: c.tile.clone(), quantize: c.quantize.clone(), dither_seed: c.dither_seed,
            zblank: c.zblank, columns: description::Columns {
                compressed: c.columns.compressed.map(descriptor),
                gzip: c.columns.gzip.map(descriptor),
                zscale: c.columns.zscale, zzero: c.columns.zzero, zblank: c.columns.zblank,
            },
            row_bytes: c.columns.row_bytes, rows: c.rows, tiles: tiles.len(),
            present: tiles.iter().filter(|t| t.is_some()).count(),
            // the heap's elements, one per chunk the projection cuts (`tile_cut`), which `stored.rs`
            // reads to place each tile; the description's JSON leaves them out
            chunks: chunk_facts,
        });
        Ok(())
    }

    /// The finished IR, with its HDUs' arrays described (`stored.rs`), and the description of
    /// the file (formats/fits/spec.md §9.6
    /// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#96-the-description>): each
    /// HDU as its header and the IR give it, with none of the output's decisions (a data type, a
    /// row's struct, the chunks of a tile-compressed image), which the projection makes.
    pub fn finish(mut self) -> crate::error::Res<crate::parsed::Parsed<Description>> {
        let described = if self.phase == Phase::Done { Some(stored::described(&self.ir, &self.hdus)?) } else { None };
        let mut facts = Description { hdus: std::mem::take(&mut self.hdus), stream: None };
        if let Some(d) = &self.decoded {
            // the checker fills the source's gaps: this one, special records, is in the space
            if self.offset < self.size {
                self.ir.add(GAP, self.parent, "gaps/", self.offset, "", self.space, Some((self.offset, self.size - self.offset)))?;
            }
            facts.stream = Some(Stream { method: method(d.transform), length: d.length, size: self.size });
        }
        let mut parsed = sans::finish(self.phase == Phase::Done, self.ir, facts, Default::default())?;
        if let Some(stored) = described {
            parsed.ir.describe(stored)?;
        }
        Ok(parsed)
    }
}

impl Fits {
    /// The caller's limits on the IR it builds (`crate::Parser::limits`).
    pub fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.ir.limit(limits)?;
        self.rules = rules::bound("fits", limits);
        Ok(())
    }
}

crate::parser!(Fits, Description);

/// The FITS profile's file run (formats/fits/spec.md).
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = Description;
    /// `SIMPLE  =` and a fixed-format `T` in column 30 (`detect`).
    fn detect(&self, head: &[u8]) -> bool {
        detect(head)
    }
    fn parser(&self, size: u64) -> crate::parse::FileParser<Self::Description> {
        crate::parse::FileParser::of::<Fits>(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(s: &str) -> Vec<u8> {
        format!("{s:<80}").into_bytes()
    }

    #[test]
    fn cards_of_every_value_type() {
        let c = parse_card(&rec("SIMPLE  =                    T / conforms to FITS"));
        assert_eq!(c, Card { keyword: "SIMPLE".into(), value: Value::Logical(true), comment: Some("conforms to FITS".into()) });
        assert_eq!(parse_card(&rec("BITPIX  =                  -32")).value, Value::Int(-32));
        assert_eq!(parse_card(&rec("BIGINT  =      123456789012345678901 / big")).value, Value::Int(123456789012345678901));
        // past i128, 40 digits: its digits, normalized
        let digits = "1234567890123456789012345678901234567890";
        assert_eq!(parse_card(&rec(&format!("HUGE    = -00{digits}"))).value, Value::BigInt(format!("-{digits}")));
        assert_eq!(parse_card(&rec(&format!("HUGE    = +{digits}"))).value, Value::BigInt(digits.into()));
        assert_eq!(parse_card(&rec("DEXPON  =        1.5000000000D+03 / a real")).value, Value::Real(1500.0, "1.5000000000D+03".into()));
        assert_eq!(parse_card(&rec("CRVAL1  =   229.537988811 / deg")).value, Value::Real(229.537988811, "229.537988811".into()));
        assert_eq!(parse_card(&rec("CPLX    =           (1.5, 2.5) / c")).value, Value::Complex(1.5, 2.5));
        let s = parse_card(&rec("QUOTED  = 'it''s   ' / a string"));
        assert_eq!(s.value, Value::Str("it's".into()));
        assert_eq!(s.comment.as_deref(), Some("a string"));
        assert_eq!(parse_card(&rec("EMPTYSTR= ''")).value, Value::Str(String::new()));
        assert_eq!(parse_card(&rec("NOVALUE =")).value, Value::None);
        assert_eq!(parse_card(&rec("ODD     = 12abc / text")).value, Value::Unparsed("12abc".into()));
        let h = parse_card(&rec("HIERARCH ESO INS OPTI-3 ID = 'ESO#427 ' / a HIERARCH card"));
        assert_eq!(h, Card { keyword: "ESO INS OPTI-3 ID".into(), value: Value::Str("ESO#427".into()), comment: Some("a HIERARCH card".into()) });
        let c = parse_card(&rec("COMMENT a comment card"));
        assert_eq!((c.keyword.as_str(), &c.value, c.comment.as_deref()), ("COMMENT", &Value::None, Some("a comment card")));
        let b = parse_card(&rec("        blank card text"));
        assert_eq!((b.keyword.as_str(), b.comment.as_deref()), ("", Some("blank card text")));
    }

    #[test]
    fn continue_cards_join_long_strings() {
        let mut recs = rec("LONGSTR = 'the first part &' / c1");
        recs.extend(rec("CONTINUE  'and the second &'"));
        recs.extend(rec("CONTINUE  'and the last' / c3"));
        recs.extend(rec("CONTINUE  'orphan'"));
        recs.extend(rec("END"));
        let cards = parse_cards(&recs, 4);
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].value, Value::Str("the first part and the second and the last".into()));
        assert_eq!(cards[0].comment.as_deref(), Some("c1 c3"));
        assert_eq!(cards[1].keyword, "CONTINUE");
    }

    fn int(bits: u64, signed: bool) -> StoredType {
        StoredType::Int { bits, signed, order: (bits > 8).then_some(Order::Big) }
    }

    fn member(name: &str, offset: u64, of: StoredType) -> Member {
        Member { name: name.into(), offset, of }
    }

    fn array(n: u64, of: StoredType) -> StoredType {
        StoredType::Array { shape: vec![n], of: Box::new(of) }
    }

    fn logical() -> StoredType {
        let members = vec![EnumMember { name: "true".into(), value: 84 }, EnumMember { name: "false".into(), value: 70 }];
        StoredType::Logical { logical: Logical::Enum { members }, storage: Box::new(int(8, false)) }
    }

    fn text(end: End, size: u64) -> StoredType {
        StoredType::Logical { logical: Logical::String { encoding: Some(Encoding::Ascii), end }, storage: Box::new(StoredType::Bytes { size }) }
    }

    /// Each BITPIX's stored type, big-endian, and none for another.
    #[test]
    fn an_image_s_values_have_the_type_of_their_bitpix() {
        let float = |format| StoredType::Float { format, order: Order::Big };
        let cases = [
            (8, Some(int(8, false))),
            (16, Some(int(16, true))),
            (32, Some(int(32, true))),
            (64, Some(int(64, true))),
            (-32, Some(float(FloatFormat::Binary32))),
            (-64, Some(float(FloatFormat::Binary64))),
            (24, None),
        ];
        for (bitpix, want) in cases {
            assert_eq!(image_type(bitpix), want, "{bitpix}");
        }
    }

    /// Every letter's stored type, of one value, of several, and of none.
    #[test]
    fn a_column_s_field_has_the_type_of_its_form() {
        let float = |format| StoredType::Float { format, order: Order::Big };
        let complex = |format| StoredType::Logical { logical: Logical::Complex, storage: Box::new(array(2, float(format))) };
        let descriptor = |bits, size| StoredType::Struct { size, members: vec![member("n", 0, int(bits, true)), member("o", size / 2, int(bits, true))] };
        let cases = [
            ("L", Some(logical())),
            ("3L", Some(array(3, logical()))),
            ("B", Some(int(8, false))),
            ("1I", Some(int(16, true))),
            ("J", Some(int(32, true))),
            ("2K", Some(array(2, int(64, true)))),
            ("E", Some(float(FloatFormat::Binary32))),
            ("4D", Some(array(4, float(FloatFormat::Binary64)))),
            ("C", Some(complex(FloatFormat::Binary32))),
            ("M", Some(complex(FloatFormat::Binary64))),
            ("X", Some(array(1, int(8, false)))),
            ("9X", Some(array(2, int(8, false)))),
            ("5A", Some(text(End::NullTerminated, 5))),
            ("PE(3)", Some(descriptor(32, 8))),
            ("1QJ(2)", Some(descriptor(64, 16))),
            ("0J", None),
            ("0X", None),
            ("0A", None),
            ("0PE", None),
        ];
        for (form, want) in cases {
            assert_eq!(column_type(form), Ok(want.clone()), "{form}");
            assert_eq!(want.and_then(|t| t.problem()), None, "{form}");
        }
    }

    #[test]
    fn a_form_of_no_letter_has_no_type() {
        assert_eq!(column_type("3"), Err("form"));
        assert_eq!(column_type(""), Err("form"));
    }

    #[test]
    fn a_form_of_an_unknown_letter_has_no_type() {
        assert_eq!(column_type("2Z"), Err("form"));
    }

    #[test]
    fn a_form_of_a_repeat_past_u64_has_no_type() {
        assert_eq!(column_type("99999999999999999999J"), Err("form"));
    }

    #[test]
    fn a_table_s_columns_are_a_struct_s_members() {
        let mut raw = rec("TTYPE1  = 'flag    '");
        raw.extend(rec("TTYPE2  = 'bands   '"));
        raw.extend(rec("TTYPE4  = 'name    '"));
        raw.extend(rec("TTYPE5  = 'var     '"));
        let cards = parse_cards(&raw, 4);
        let forms = ["L", "2E", "0J", "3A", "PI(3)", "9X"].map(String::from);
        let row = row_type(&cards, &forms, 1 + 8 + 3 + 8 + 2).unwrap();
        let descriptor = StoredType::Struct { size: 8, members: vec![member("n", 0, int(32, true)), member("o", 4, int(32, true))] };
        let members = vec![
            member("flag", 0, logical()),
            member("bands", 1, array(2, StoredType::Float { format: FloatFormat::Binary32, order: Order::Big })),
            member("name", 9, text(End::NullTerminated, 3)),
            member("var", 12, descriptor),
            member("col6", 20, array(2, int(8, false))),
        ];
        assert_eq!(row.of, StoredType::Struct { size: 22, members });
        assert_eq!(row.of.problem(), None);
        // the zero-width column has no field
        assert_eq!(json!(row.fields), json!(["flag", "bands", null, "name", "var", "col6"]));
    }

    #[test]
    fn a_table_with_an_unknown_form_has_no_row_type() {
        assert_eq!(row_type(&[], &["3Z".into()], 3), Err("form"));
    }

    #[test]
    fn a_table_with_a_descriptor_of_repeat_2_has_no_row_type() {
        assert_eq!(row_type(&[], &["2PE(3)".into()], 16), Err("form"));
    }

    #[test]
    fn a_table_with_two_columns_of_one_name_has_no_row_type() {
        let mut raw = rec("TTYPE1  = 'a       '");
        raw.extend(rec("TTYPE2  = 'a       '"));
        assert_eq!(row_type(&parse_cards(&raw, 2), &["J".into(), "J".into()], 8), Err("names"));
    }

    #[test]
    fn a_table_without_a_field_has_no_row_type() {
        assert_eq!(row_type(&[], &[], 0), Err("empty"));
        assert_eq!(row_type(&[], &["0J".into()], 0), Err("empty"));
    }

    #[test]
    fn a_table_whose_fields_do_not_tile_its_row_has_no_row_type() {
        assert_eq!(row_type(&[], &["J".into()], 8), Err("width"));
    }

    /// An ASCII table's row: each column's text at its TBCOLn, of its TFORMn's width, the gaps
    /// between them no member's.
    #[test]
    fn an_ascii_table_s_columns_are_a_struct_of_text() {
        let raw: Vec<u8> = ["TTYPE1  = 'a_i     '", "TBCOL1  =                    1", "TBCOL2  =                    9", "TBCOL3  =                   20"]
            .iter()
            .flat_map(|c| rec(c))
            .collect();
        let cards = parse_cards(&raw, 4);
        let given = ["I6", "F8.3", "A5"].map(String::from);
        let want = StoredType::Struct {
            size: 25,
            members: vec![member("a_i", 0, text(End::SpacePadded, 6)), member("col2", 8, text(End::SpacePadded, 8)), member("col3", 19, text(End::SpacePadded, 5))],
        };
        assert_eq!(ascii_row_type(&cards, &given, 25), Some(want));
        // E and D, and columns out of order
        let cards = cards_of(&["TBCOL1  =                   11", "TBCOL2  =                    1"]);
        let want = StoredType::Struct { size: 20, members: vec![member("col1", 10, text(End::SpacePadded, 10)), member("col2", 0, text(End::SpacePadded, 9))] };
        assert_eq!(ascii_row_type(&cards, &forms(&["E10.3", "D9.2"]), 20), Some(want));
    }

    fn cards_of(texts: &[&str]) -> Vec<Card> {
        parse_cards(&texts.iter().flat_map(|c| rec(c)).collect::<Vec<u8>>(), texts.len())
    }

    fn forms(f: &[&str]) -> Vec<String> {
        f.iter().map(|s| s.to_string()).collect()
    }

    fn one_column() -> Vec<Card> {
        cards_of(&["TBCOL1  =                    1"])
    }

    #[test]
    fn an_ascii_column_of_no_tbcol_has_no_row_type() {
        assert_eq!(ascii_row_type(&[], &forms(&["I6"]), 6), None);
    }

    #[test]
    fn an_ascii_column_at_tbcol_0_has_no_row_type() {
        assert_eq!(ascii_row_type(&cards_of(&["TBCOL1  =                    0"]), &forms(&["I6"]), 6), None);
    }

    #[test]
    fn an_ascii_column_at_a_tbcol_of_no_integer_has_no_row_type() {
        assert_eq!(ascii_row_type(&cards_of(&["TBCOL1  =                  1.5"]), &forms(&["I6"]), 6), None);
    }

    #[test]
    fn an_ascii_column_of_a_letter_of_no_text_has_no_row_type() {
        assert_eq!(ascii_row_type(&one_column(), &forms(&["L6"]), 6), None);
    }

    #[test]
    fn an_ascii_column_of_no_width_has_no_row_type() {
        assert_eq!(ascii_row_type(&one_column(), &forms(&["I"]), 6), None);
    }

    #[test]
    fn an_ascii_column_of_width_0_has_no_row_type() {
        assert_eq!(ascii_row_type(&one_column(), &forms(&["I0"]), 6), None);
    }

    #[test]
    fn an_ascii_float_of_no_decimals_has_no_row_type() {
        assert_eq!(ascii_row_type(&one_column(), &forms(&["F6"]), 6), None);
    }

    #[test]
    fn an_ascii_float_of_decimals_of_no_digits_has_no_row_type() {
        assert_eq!(ascii_row_type(&one_column(), &forms(&["F6.x"]), 6), None);
    }

    #[test]
    fn an_ascii_text_column_of_decimals_has_no_row_type() {
        assert_eq!(ascii_row_type(&one_column(), &forms(&["A6.2"]), 6), None);
    }

    #[test]
    fn an_ascii_column_past_its_row_has_no_row_type() {
        assert_eq!(ascii_row_type(&one_column(), &forms(&["I7"]), 6), None);
    }

    #[test]
    fn overlapping_ascii_columns_have_no_row_type() {
        let two = cards_of(&["TBCOL1  =                    1", "TBCOL2  =                    3"]);
        assert_eq!(ascii_row_type(&two, &forms(&["I3", "I2"]), 6), None);
    }

    #[test]
    fn ascii_columns_of_one_name_have_no_row_type() {
        let named = cards_of(&["TBCOL1  =                    1", "TBCOL2  =                    3", "TTYPE1  = 'a'", "TTYPE2  = 'a'"]);
        assert_eq!(ascii_row_type(&named, &forms(&["I2", "I2"]), 6), None);
    }

    #[test]
    fn an_ascii_table_of_no_column_has_no_row_type() {
        assert_eq!(ascii_row_type(&one_column(), &[], 6), None);
    }

    /// Each column's TDIMn shapes its field, its axes the slowest first: numbers, and characters,
    /// the first axis a string's width; one axis leaves a field as it is; a TDIMn whose axes do not
    /// hold a column of numbers, or a column of bits' or descriptor's, is not read.
    #[test]
    fn a_column_s_tdim_shapes_its_field() {
        let cards = cards_of(&[
            "TDIM1   = '(5,4)'",
            "TDIM2   = '(2,3)'",
            "TDIM3   = '(4)'",
            "TDIM4   = '(4)'",
            "TDIM5   = '(2,1)'",
            "TDIM6   = '(2,2)'",
            "TDIM7   = '(1)'",
            "TDIM8   = '(5,2)'",
            "TDIM9   = '(1,1)'",
            "TDIM10  = '(1)'",
        ]);
        let f = forms(&["20A", "6E", "4A", "6B", "16X", "3J", "PJ", "10L", "C", "D"]);
        let row = row_type(&cards, &f, 20 + 24 + 4 + 6 + 2 + 12 + 8 + 10 + 8 + 8).unwrap();
        let Ok((_, members)) = shaped_row(&cards, &f, row).into_struct() else { panic!("not a struct") };
        let shaped = |shape: Vec<u64>, of: StoredType| StoredType::Array { shape, of: Box::new(of) };
        let float = StoredType::Float { format: FloatFormat::Binary32, order: Order::Big };
        let types: Vec<StoredType> = members.into_iter().map(|m| m.of).collect();
        assert_eq!(types[0], shaped(vec![4], text(End::NullTerminated, 5)));
        assert_eq!(types[1], shaped(vec![3, 2], float.clone()));
        assert_eq!(types[2], text(End::NullTerminated, 4));
        assert_eq!(types[3], array(6, int(8, false)));
        assert_eq!(types[4], array(2, int(8, false)));
        assert_eq!(types[5], array(3, int(32, true)));
        assert!(matches!(types[6], StoredType::Struct { .. }));
        assert_eq!(types[7], shaped(vec![2, 5], logical()));
        let complex = StoredType::Logical { logical: Logical::Complex, storage: Box::new(array(2, float.clone())) };
        assert_eq!(types[8], shaped(vec![1, 1], complex));
        assert_eq!(types[9], StoredType::Float { format: FloatFormat::Binary64, order: Order::Big });
    }

    #[test]
    fn a_tdim_of_more_than_999_axes_is_not_read() {
        let axes = vec!["1"; 1000].join(",");
        let raw: Vec<u8> = [format!("TDIM1   = '(2,{axes})'"), "TDIM2   = '(5,2)'".into()].iter().flat_map(|c| {
            // a card holds 68 characters of a string; CONTINUE cards hold the rest
            let mut text = c.clone();
            let mut out = Vec::new();
            while text.len() > 70 {
                let (head, tail) = text.split_at(69);
                out.extend(rec(&format!("{head}&'")));
                text = format!("CONTINUE  '{tail}");
            }
            out.extend(rec(&text));
            out
        }).collect();
        let n = raw.len() / CARD;
        let cards = parse_cards(&raw, n);
        assert!(matches!(&card(&cards, "TDIM1").unwrap().value, Value::Str(s) if s.len() > 2000));
        let f = forms(&["2E", "10A"]);
        let Ok((_, members)) = shaped_row(&cards, &f, row_type(&cards, &f, 18).unwrap()).into_struct() else { panic!("not a struct") };
        assert_eq!(members[0].of, array(2, StoredType::Float { format: FloatFormat::Binary32, order: Order::Big }));
        assert_eq!(members[1].of, array(2, text(End::NullTerminated, 5)));
    }

    #[test]
    fn a_text_column_of_an_unreadable_tdim_is_bytes() {
        let cards = cards_of(&["TDIM1   = '(5,x)'"]);
        let f = forms(&["20A"]);
        let Ok((_, members)) = shaped_row(&cards, &f, row_type(&cards, &f, 20).unwrap()).into_struct() else { panic!("not a struct") };
        assert_eq!(members[0].of, StoredType::Bytes { size: 20 });
    }

    #[test]
    fn a_text_column_whose_tdim_does_not_hold_it_is_bytes() {
        let cards = cards_of(&["TDIM1   = '(5,3)'"]);
        let f = forms(&["20A"]);
        let Ok((_, members)) = shaped_row(&cards, &f, row_type(&cards, &f, 20).unwrap()).into_struct() else { panic!("not a struct") };
        assert_eq!(members[0].of, StoredType::Bytes { size: 20 });
    }

    #[test]
    fn detects_only_a_fixed_format_simple_t() {
        assert!(detect(&rec("SIMPLE  =                    T")));
        assert!(!detect(&rec("SIMPLE  =                    F")));
        assert!(!detect(&rec("XTENSION= 'IMAGE   '")));
        assert!(!detect(b"SIMPLE  ="));
    }

    /// A compressed file over the budget `fits.max_stream` is refused from its first bytes, before
    /// it is read, as that budget; raised past the file, it is read.
    #[test]
    fn refuses_a_compressed_file_over_the_budget() {
        let mut parser = Fits::new((1 << 31) + 1);
        assert!(matches!(parser.step(), Ok(Step::Read(_))));
        parser.feed(0, vec![0x1f, 0x8b, 8, 0]);
        let e = parser.step().err().unwrap();
        assert_eq!(e.limit(), Some("fits.max_stream"));
        assert!(e.to_string().starts_with("budget: a gzip file of 2147483649 bytes, over the 2147483648"), "{e}");
        let mut parser = Fits::new((1 << 31) + 1);
        parser.limits(&crate::limits::Limits::new([("fits.max_stream", 1 << 32)]).unwrap()).unwrap();
        assert!(matches!(parser.step(), Ok(Step::Read(_))));
        parser.feed(0, vec![0x1f, 0x8b, 8, 0]);
        assert!(matches!(parser.step(), Ok(Step::Read(_))));
    }

    /// A header with no END card is refused as the budget `fits.max_header` where the budget, not
    /// the file's end, ended its scan (the file holds a whole card past the budget), and rejected
    /// otherwise.
    #[test]
    fn a_header_without_end_is_over_the_budget_only_where_the_budget_ended_its_scan() {
        let mut file = rec("SIMPLE  =                    T");
        file.resize(2880, b' ');
        for (limit, budget) in [(Some(100), true), (Some(2870), true), (Some(2880), false), (Some(2959), false), (None, false)] {
            let mut parser = Fits::new(file.len() as u64);
            if let Some(v) = limit {
                parser.limits(&crate::limits::Limits::new([("fits.max_header", v)]).unwrap()).unwrap();
            }
            let e = loop {
                match parser.step() {
                    Ok(Step::Read(reads)) => {
                        for (o, n) in reads {
                            parser.feed(o, file[o as usize..(o + n) as usize].to_vec());
                        }
                    }
                    Ok(_) => panic!("{limit:?}: the header is read"),
                    Err(e) => break e,
                }
            };
            assert_eq!(e.limit(), budget.then_some("fits.max_header"), "{limit:?}: {e}");
            assert!(e.to_string().contains("HDU 0: no END card in the "), "{e}");
        }
    }

    /// A gzip member's first bytes are tested as what they decode to; a bzip2 stream's first
    /// block decodes only whole, so its magic numbers are the test.
    #[test]
    fn detects_a_compressed_file_by_its_stream() {
        let gzip = |data: &[u8]| {
            let mut g = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            std::io::Write::write_all(&mut g, data).unwrap();
            g.finish().unwrap()
        };
        assert!(detect(&gzip(&rec("SIMPLE  =                    T"))));
        assert!(!detect(&gzip(&rec("SIMPLE  =                    F"))));
        assert!(!detect(&gzip(b"not a FITS file, though long enough to test")));
        // cut in the middle of its deflate stream, past the bytes the test needs
        let long = gzip(&rec("SIMPLE  =                    T").repeat(40));
        assert!(detect(&long[..long.len() - 12]));
        assert!(detect(b"BZh91AY&SY..."));
        assert!(!detect(b"BZh9\x17\x72\x45\x38\x50\x90\0\0\0\0"));
        assert!(!detect(&[0x1f, 0x8b, 7, 0]));
    }

    /// The tile grid cut (§3.3 <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#33-tile-compressed-images>).
    #[test]
    fn tile_cut_rows_squares_and_planes() {
        // DECam: 4094 row tiles of 2046 float32 (8184 bytes): 128 rows per chunk, 32 chunks
        let (shape, grid, chunks) = tile_cut(&[4094, 2046], &[1, 2046], 4);
        assert_eq!((shape, grid, chunks.len()), (vec![128, 2046], vec![32, 1], 32));
        assert_eq!(chunks[0], TileChunk { coords: vec![0, 0], first: 0, count: 128 });
        assert_eq!(chunks[31], TileChunk { coords: vec![31, 0], first: 3968, count: 126 });
        // Legacy Surveys: 100 x 100 float32 tiles on 3600 x 3600: a tile row is 1.44 MB, over the
        // limit, so the cut is along axis 1: 18 tiles per chunk, 2 chunks per tile row
        let (shape, grid, chunks) = tile_cut(&[3600, 3600], &[100, 100], 4);
        assert_eq!((shape, grid, chunks.len()), (vec![100, 1800], vec![36, 2], 72));
        assert_eq!(chunks[3], TileChunk { coords: vec![1, 1], first: 54, count: 18 });
        // a cube tiled by plane, 6 planes of 20 x 30 int16 (1200 bytes): all 6 in one chunk
        let (shape, grid, chunks) = tile_cut(&[6, 20, 30], &[1, 20, 30], 2);
        assert_eq!((shape, grid, chunks.len()), (vec![6, 20, 30], vec![1, 1, 1], 1));
        assert_eq!(chunks[0], TileChunk { coords: vec![0, 0, 0], first: 0, count: 6 });
        // an axis of 0: no chunks
        assert_eq!(tile_cut(&[0, 30], &[1, 30], 2).2.len(), 0);
        // the tile at a storage index: coords and its (edge) extent
        assert_eq!(tile_at(&[230, 350], &[100, 100], 7), (vec![1, 3], vec![100, 50]));
        assert_eq!(tile_at(&[230, 350], &[100, 100], 11), (vec![2, 3], vec![30, 50]));
    }
}
