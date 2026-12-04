//! The stored arrays of a FITS file (spec/stored-array.md §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): for every HDU
//! that holds data, descriptions keyed by its header. An image is one unit, its data; a table is
//! its rows, a record each, and its heap, each one unit; a tile-compressed image is its pixels, a
//! tile a unit in the chain of its compression, and its table's rows and heap. A quantized image's
//! pixels are the integers its tiles store: its scales, zeros and dither, in its header and its
//! table's rows, are declarations, which the profile reads to make the floats. Built from the
//! description and the IR the parser made, before the IR is finished: it reads no byte the parser did
//! not.

use crate::error::Error;

use super::description::{Descriptor, Hdu, Kind, Table};
use super::{ascii_row_type, card, column_type, image_type, parse_card, parse_cards, row_type, shaped_row, str_of, tile_at, Card, Value, CARD};
use crate::array::{is_decimal, AxisUnits, Chain, ChunkMap, Codec, Edge, Grid, Param, Place, Row, StoredArray};
use crate::stored_type::FloatFormat;
use crate::infra::fed::Word;
use crate::ir::{Ir, Res};
use crate::stored_type::{Order, StoredType};
use serde_json::{json, Value as J};
use std::collections::BTreeMap;

/// The descriptions, their chains and their rows, as they are built.
#[derive(Default)]
struct Built {
    arrays: Vec<StoredArray>,
    chains: Vec<Chain>,
    chain_index: BTreeMap<String, u32>,
    map: ChunkMap,
}

/// A heap's stored type: bytes, which the rows' descriptors give the types of.
const HEAP: StoredType = StoredType::Bytes { size: 1 };

/// `of`, where it is a type of no problem whose bits are `bits` (spec/stored-array.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#51-each-description>).
fn typed(of: Option<StoredType>, bits: Option<u64>) -> Option<StoredType> {
    of.filter(|t| bits.is_some() && t.bits() == bits && t.problem().is_none())
}

fn whole_place(element: u32) -> Place {
    Place::Element { element, member: None, range: None }
}

fn codec<const N: usize>(name: &str, parameters: [(&str, Option<Param>); N]) -> Codec {
    Codec { name: name.into(), parameters: parameters.into_iter().filter_map(|(k, v)| Some((k.to_string(), v?))).collect() }
}

/// Whether a row of the binary table whose description is `t` is its columns' fields: every TFORMn one
/// the parser reads, and their bytes NAXIS1 in all. Of any other table, readers do not agree on
/// where a row is: the standard's rows are NAXIS1 bytes each, and astropy's the fields' bytes.
fn fields_fill_rows(t: &Table) -> bool {
    let mut bytes = 0u64;
    for form in &t.tform {
        match column_type(form) {
            Ok(Some(t)) => match t.bytes() {
                Some(b) => bytes = bytes.saturating_add(b),
                None => return false,
            },
            Ok(None) => {}
            Err(_) => return false,
        }
    }
    bytes == t.row_bytes
}

/// The place of the first card of `keyword` in the header `header`, whose bytes are `raw` and
/// whose cards before END are `count`: the card's 80 bytes.
fn card_place(header: u32, raw: &[u8], count: usize, keyword: &str) -> Option<Place> {
    let k = (0..count).find(|&k| {
        let rec = &raw[k * CARD..(k + 1) * CARD];
        // a card's keyword is its first 8 bytes, but a HIERARCH card's
        (rec[..8].trim_ascii_end() == keyword.as_bytes() || rec.starts_with(b"HIERARCH")) && parse_card(rec).keyword == keyword
    })?;
    Some(Place::Element { element: header, member: None, range: Some(((k * CARD) as u64, CARD as u64)) })
}

/// The place of the number the first card of `keyword` holds, in the header `header` (its bytes
/// `raw`, its cards before END `count`): the bytes of the card's value, from its first character to
/// the space or `/` after its last, where the card has a value indicator and they are a decimal as
/// the `scale_offset` entry reads one (spec/stored-array.md §3.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#32-the-list>); else None.
fn number_place(header: u32, raw: &[u8], count: usize, keyword: &str) -> Option<Place> {
    let Some(Place::Element { range: Some((at, _)), .. }) = card_place(header, raw, count, keyword) else { return None };
    let rec = &raw[at as usize..at as usize + CARD];
    if &rec[8..10] != b"= " {
        return None;
    }
    let field = &rec[10..];
    let start = field.iter().position(|&b| b != b' ')?;
    let len = field[start..].iter().position(|&b| b == b' ' || b == b'/').unwrap_or(field.len() - start);
    is_decimal(&field[start..start + len]).then(|| Place::Element { element: header, member: None, range: Some((at + 10 + start as u64, len as u64)) })
}

/// The value codec of an image of BITPIX `bitpix` whose header `header` holds `cards` (its bytes
/// `raw`, its cards before END `count`): `scale_offset`, where `BSCALE` or `BZERO` makes its
/// physical values other than those it stores (FITS Standard 4.0 section 4.4.2.5: `BZERO +
/// BSCALE × stored`), each given as the place of its number, and absent where the header has no
/// such card. To the integers of the other signedness where they are the standard's convention for
/// them (section 5.2.5): an integer `BZERO` of 2^(n-1) on an image of 16, 32 or 64 bits, or of -128
/// on one of 8, with `BSCALE` absent or the integer 1; to binary64 otherwise, big-endian as FITS
/// stores its numbers. None where the cards are 1 and 0, or a card is no number or one the entry
/// does not read.
fn scaling(header: u32, (cards, raw, count): (&[Card], &[u8], usize), bitpix: i64) -> Option<Codec> {
    // a card's number: None of a card that is no number; Some(None) of no card
    let number = |k: &str| match card(cards, k).map(|c| &c.value) {
        None => Some(None),
        Some(Value::Int(n)) => Some(Some(*n as f64)),
        Some(Value::Real(x, _)) if x.is_finite() => Some(Some(*x)),
        Some(_) => None,
    };
    let (slope, zero) = (number("BSCALE")?, number("BZERO")?);
    if slope.unwrap_or(1.0) == 1.0 && zero.unwrap_or(0.0) == 0.0 {
        return None;
    }
    let place = |k: &str| -> Option<Option<Param>> {
        match card(cards, k) {
            None => Some(None),
            Some(_) => Some(Some(Param::Source(number_place(header, raw, count, k)?))),
        }
    };
    let (slope_at, zero_at) = (place("BSCALE")?, place("BZERO")?);
    let int = |k: &str| match card(cards, k).map(|c| &c.value) {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    };
    let unit_slope = card(cards, "BSCALE").is_none() || int("BSCALE") == Some(1);
    let bits = bitpix.unsigned_abs();
    let output = match (bitpix, int("BZERO")) {
        (16 | 32 | 64, Some(z)) if unit_slope && z == 1i128 << (bits - 1) => StoredType::Int { bits, signed: false, order: Some(Order::Big) },
        (8, Some(-128)) if unit_slope => StoredType::Int { bits: 8, signed: true, order: None },
        _ => StoredType::Float { format: FloatFormat::Binary64, order: Order::Big },
    };
    Some(codec("scale_offset", [("slope", slope_at), ("intercept", zero_at), ("output", Some(Param::Value(output.to_json())))]))
}

impl Built {
    /// The position of `chain` in the chain table.
    fn chain(&mut self, chain: Chain) -> u32 {
        let key = J::Array(chain.iter().map(Codec::to_json).collect()).to_string();
        *self.chain_index.entry(key).or_insert_with(|| {
            self.chains.push(chain);
            (self.chains.len() - 1) as u32
        })
    }

    /// An array the source stores as it is, in one unit: array `index` of the header `key`, of
    /// `shape`, its elements of `bits` bits (None: of no bytes, which no grid holds) and of the
    /// stored type `of` where it has those bits, its bytes `unit`, an element and the range of it
    /// that is the array's where that is not all of it (None: an array of no bytes); `values`, the
    /// value codec its chain begins with, where it has a stored type.
    #[allow(clippy::too_many_arguments)]
    fn whole(&mut self, key: u32, index: u64, shape: Vec<u64>, bits: Option<u64>, of: Option<StoredType>, unit: Option<(u32, Option<(u64, u64)>)>, values: Option<Codec>) -> Res<()> {
        let array = self.arrays.len() as u32;
        let rank = shape.len();
        // the source lists its axes fastest first, NAXIS1 to NAXISn
        let axes = (rank >= 2).then(|| (0..rank as u32).rev().collect());
        let grid = bits.map(|_| Grid {
            axes: shape.iter().map(|&n| if n == 0 { AxisUnits::List(Vec::new()) } else { AxisUnits::Each(n) }).collect(),
            edge: Edge::Short,
            sparse: None,
        });
        let stored_type = typed(of, bits);
        let chain = values.filter(|_| stored_type.is_some()).into_iter().collect();
        let chains = if grid.is_some() { vec![self.chain(chain)] } else { Vec::new() };
        let described = grid.is_some();
        self.arrays.push(StoredArray {
            element: key,
            index: Some(index),
            declarations: vec![whole_place(key)],
            shape: Some(shape),
            axes,
            item_bits: bits,
            pad_from: None,
            grid,
            chains,
            unit_parameters: Vec::new(),
            stored_type,
        });
        if let (Some((element, range)), true) = (unit, described) {
            self.map.push(Row { array, coords: vec![0; rank], element: Some(element), range, ..Row::default() })?;
        }
        Ok(())
    }

    /// A table's rows, array `index` of the header `key`: a record a row, in the element `rows`;
    /// `fields`, whether a row's bytes are its columns' fields; `of`, a row's stored type.
    fn rows(&mut self, key: u32, index: u64, t: &Table, rows: Option<u32>, fields: bool, of: StoredType) -> Res<()> {
        let (n1, n2) = (t.row_bytes, t.rows);
        let unit = rows.filter(|_| n1 > 0 && n2 > 0).map(|e| (e, None));
        self.whole(key, index, vec![n2], (n1 > 0 && fields).then_some(8 * n1), Some(of), unit, None)
    }

    /// The pixels of the tile-compressed image of the HDU `h`, array 0 of its header `key`, whose
    /// bytes are `raw`: `records` cards before END, which are `cards` with CONTINUE cards joined;
    /// `fields`, whether a row of its table is its columns' fields. A quantized image's pixels are
    /// the 4-byte integers its tiles store.
    fn tiled(&mut self, ir: &Ir, h: &Hdu, key: u32, (cards, raw, records): (&[Card], &[u8], usize), fields: bool) -> Res<()> {
        let c = h.compression.as_ref().ok_or_else(|| Error::internal(format!("HDU {}'s tile table was not read", h.index)))?;
        let cols = &c.columns;
        let (shape, tile) = (&c.shape, &c.tile);
        let rank = shape.len();
        let zbitpix = c.zbitpix;
        let (float, item) = (zbitpix < 0, zbitpix.unsigned_abs() / 8);
        let scaled = cols.zscale.is_some() && cols.zzero.is_some();
        let quantized = float && scaled;
        let blank_column = cols.zblank;
        let has = |k: &str| card(cards, k).is_some();
        // a BLANK that is no integer is one readers take each their own way, as the blank value
        // of a quantized tile's integers where neither its row nor a ZBLANK card gives one
        let blank_agreed = blank_column.is_some() || has("ZBLANK") || card(cards, "BLANK").is_none_or(|c| matches!(c.value, Value::Int(_)));
        // the tables of the descriptors, read where the image is modeled
        let (rows, row_bytes) = (c.rows, c.row_bytes);
        let table = || h.elements.table.and_then(|t| ir.value_bytes(t)).filter(|t| t.len() as u64 >= rows * row_bytes);
        let descriptor = |table: &[u8], col: Option<Descriptor>, r: u64| -> (i64, i64) {
            let Some(Descriptor { offset: at, q }) = col else { return (0, 0) };
            let o = (r * row_bytes + at) as usize;
            if q {
                (i64::be_at(table, o), i64::be_at(table, o + 8))
            } else {
                (i32::be_at(table, o) as i64, i32::be_at(table, o + 4) as i64)
            }
        };
        // a tile of a quantized image in GZIP_COMPRESSED_DATA holds the image's floats, not the
        // integers the others hold: one array's units would hold two kinds of elements
        let gzip_tile = |table: &[u8]| (0..rows).any(|r| descriptor(table, cols.compressed, r).0 == 0 && descriptor(table, cols.gzip, r).0 != 0);
        // what readers do not agree on, and the IR does not model: quantization that an integer
        // image's columns or a float image's cards alone give; a blank value of pixels that are
        // not quantized; rows that are not their columns' bytes; and the floats of a quantized
        // image's tile among its integers
        let agreed = if quantized {
            blank_agreed && !table().is_some_and(gzip_tile)
        } else {
            !scaled && !(float && (has("ZSCALE") || has("ZZERO") || has("ZBLANK") || has("BLANK"))) && blank_column.is_none()
        };
        let modeled = agreed && fields;
        let array = self.arrays.len() as u32;
        // the header, and the table's rows where they give each tile's scale, zero or blank value
        let mut declarations = vec![whole_place(key)];
        let per_tile = cols.zscale.is_some() || cols.zzero.is_some() || cols.zblank.is_some();
        declarations.extend(h.elements.table.filter(|_| per_tile).map(whole_place));
        let mut described = StoredArray {
            element: key,
            index: Some(0),
            declarations,
            shape: Some(shape.clone()),
            axes: (rank >= 2).then(|| (0..rank as u32).rev().collect()),
            item_bits: Some(if quantized { 32 } else { 8 * item }),
            pad_from: None,
            grid: None,
            chains: Vec::new(),
            unit_parameters: Vec::new(),
            stored_type: None,
        };
        // its elements as the codecs that store them make them: the pixels of ZBITPIX, or a
        // quantized image's 4-byte integers, big-endian as FITS stores them; none where the source's
        // own codec makes them (below)
        let elements = if quantized { Some(StoredType::Int { bits: 32, signed: true, order: Some(Order::Big) }) } else { image_type(zbitpix) };
        if !modeled {
            self.arrays.push(described);
            return Ok(());
        }
        // the ZVALn cards the parser read BLOCKSIZE and BYTEPIX from: the last of each name
        let (mut block, mut bytes) = (None, None);
        for k in 1..=9 {
            let value = || card_place(key, raw, records, &format!("ZVAL{k}")).map(Param::Source);
            match card(cards, &format!("ZNAME{k}")).map(str_of).as_deref() {
                Some("BLOCKSIZE") => block = value(),
                Some("BYTEPIX") => bytes = value(),
                _ => {}
            }
        }
        let bytepix = u64::try_from(c.parameters.bytepix).unwrap_or(0);
        let gzip = || codec("gzip", []);
        // the steps that store the elements (a quantized image's integers); None where the list's
        // entry cannot state what the stream decodes to for this image: Rice of integers of
        // another width than the elements'
        let compressor: Option<Chain> = match c.codec.as_str() {
            "RICE_1" => {
                let fits = if quantized { bytepix == 4 } else { !float && bytepix == item };
                fits.then(|| vec![codec("fits_rice", [("block_size", block), ("byte_pix", bytes)])])
            }
            "GZIP_1" => Some(vec![gzip()]),
            "GZIP_2" => {
                let width = if quantized { 4 } else { item };
                Some(vec![codec("shuffle", [("element_size", Some(Param::Value(json!(width))))]), gzip()])
            }
            "NOCOMPRESS" => Some(Vec::new()),
            _ => None,
        };
        // the value codec of an image whose tiles hold its pixels as they are: a quantized image's
        // physical values are the floats its tiles' integers dequantize to, which no chain makes
        let values = (compressor.is_some() && !quantized).then(|| scaling(key, (cards, raw, records), zbitpix)).flatten();
        if compressor.is_some() {
            described.stored_type = typed(elements, described.item_bits);
        }
        let values: Chain = values.filter(|_| described.stored_type.is_some()).into_iter().collect();
        let first = compressor.map(|c| [values.clone(), c].concat()).unwrap_or_else(|| {
            let id = card(cards, "ZCMPTYPE").map(str_of).unwrap_or_default();
            vec![codec("source", [("format", Some(Param::Value(json!("fits")))), ("id", Some(Param::Value(json!(id))))])]
        });
        // a tile in GZIP_COMPRESSED_DATA is a gzip stream of its elements, whatever the image's
        // compression; a quantized image has none (above)
        let fallback = [values, vec![gzip()]].concat();
        let second = cols.gzip.is_some() && first != fallback && !quantized;
        described.chains = vec![self.chain(first)];
        if second {
            described.chains.push(self.chain(fallback));
        }
        // a table row with both descriptors empty holds no tile: FITS has no fill value
        described.grid = Some(Grid::sparse(tile.iter().map(|&n| AxisUnits::Each(n.max(1))).collect(), Edge::Short, None));
        self.arrays.push(described);
        // the tiles, from the table's rows, each in its chunk of the heap
        let Some(table) = table() else {
            return if rows == 0 { Ok(()) } else { Err(Error::internal(format!("HDU {}'s tile table is not held", h.index))) };
        };
        let mut chunks: Vec<(u64, u64, u32)> = Vec::new();
        for ch in &c.chunks {
            if let Some(e) = ch.element {
                chunks.push((ch.first, ch.count, e));
            }
        }
        chunks.sort_unstable();
        let heap = h.data_offset + h.table.as_ref().map_or(0, |t| t.bytes() + t.gap);
        for r in 0..rows {
            let (n, o) = descriptor(table, cols.compressed, r);
            let (gn, go) = descriptor(table, cols.gzip, r);
            let (n, o, gzipped) = if n != 0 { (n as u64, o as u64, false) } else if gn != 0 { (gn as u64, go as u64, true) } else { continue };
            // the chunk whose element holds the tile
            let k = chunks.partition_point(|&(first, _, _)| first <= r);
            let Some(&(_, _, e)) = k.checked_sub(1).and_then(|k| chunks.get(k)).filter(|&&(first, count, _)| r < first + count) else {
                return Err(Error::internal(format!("HDU {}'s tile {r} is in no chunk of its heap", h.index)));
            };
            let (start, length) = (ir.start[e as usize], ir.len[e as usize]);
            let at = (heap + o).checked_sub(start).filter(|at| at + n <= length);
            let Some(at) = at else {
                return Err(Error::internal(format!("HDU {}'s tile {r} is outside its chunk of the heap", h.index)));
            };
            // a tile that is all of its element is the element (spec/stored-array.md §4.2
            // <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#42-rows>): the
            // recipe of an element of one tile is the identity
            let range = (n != length).then_some((at, n));
            let chain = (gzipped && second).then_some(1);
            self.map.push(Row { array, coords: tile_at(shape, tile, r).0, element: Some(e), range, chain, ..Row::default() })?;
        }
        Ok(())
    }
}

/// The descriptions of the arrays of the HDUs whose descriptions are `hdus`, their chains and their rows.
pub(super) fn described(ir: &Ir, hdus: &[Hdu]) -> Res<(Vec<StoredArray>, Vec<Chain>, ChunkMap)> {
    let mut b = Built::default();
    for h in hdus {
        // an HDU of no axes holds no array; the others' are keyed by their header
        if h.kind == Kind::Empty {
            continue;
        }
        let key = h.elements.header;
        let Some(t) = &h.table else {
            // an image: its values, NAXIS1 fastest; where the HDU's data is longer than they
            // are (PCOUNT or GCOUNT say so), they are its first bytes
            let shape: Vec<u64> = h.naxis.iter().rev().copied().collect();
            let bits = h.bitpix.unsigned_abs();
            let bytes = shape.iter().fold((bits / 8) as u128, |a, &n| a.saturating_mul(n as u128));
            let unit = h.elements.data.filter(|&e| bytes > 0 && bytes <= ir.len[e as usize] as u128).map(|e| (e, (bytes as u64 != ir.len[e as usize]).then_some((0, bytes as u64))));
            let raw = ir.value_bytes(key).ok_or_else(|| Error::internal("a header is not held"))?;
            let records = h.cards.min(raw.len() / CARD);
            let values = scaling(key, (&parse_cards(raw, records), raw, records), h.bitpix);
            b.whole(key, 0, shape, Some(bits), image_type(h.bitpix), unit, values)?;
            continue;
        };
        let heap = t.heap;
        if h.compression.is_none() {
            if h.kind == Kind::Image {
                return Err(Error::internal(format!("HDU {}'s tile table was not read", h.index)));
            }
            // a table: its rows, then its heap. An ASCII table's row is NAXIS1 characters, which
            // its fields need not fill
            let raw = ir.value_bytes(key).ok_or_else(|| Error::internal("a header is not held"))?;
            let cards = parse_cards(raw, h.cards.min(raw.len() / CARD));
            let ascii = h.hdu_type == "table";
            let row = if ascii { ascii_row_type(&cards, &t.tform, t.row_bytes) } else { row_type(&cards, &t.tform, t.row_bytes).ok().map(|r| shaped_row(&cards, &t.tform, r)) };
            b.rows(key, 0, t, h.elements.rows, ascii || fields_fill_rows(t), row.unwrap_or(StoredType::Bytes { size: t.row_bytes }))?;
            b.whole(key, 1, vec![heap], Some(8), Some(HEAP), h.elements.heap.filter(|_| heap > 0).map(|e| (e, None)), None)?;
            continue;
        }
        // a tile-compressed image: its pixels, then its table's rows and heap. The heap is in
        // elements of tiles, so it is a range of its HDU
        let raw = ir.value_bytes(key).ok_or_else(|| Error::internal("a header is not held"))?;
        let records = h.cards.min(raw.len() / CARD);
        let fields = fields_fill_rows(t);
        let cards = parse_cards(raw, records);
        b.tiled(ir, h, key, (&cards, raw, records), fields)?;
        let row = row_type(&cards, &t.tform, t.row_bytes).map_or(StoredType::Bytes { size: t.row_bytes }, |r| shaped_row(&cards, &t.tform, r));
        b.rows(key, 1, t, h.elements.table, fields, row)?;
        let node = ir.parent[key as usize];
        let at = h.data_offset + t.bytes() + t.gap;
        let within = at.checked_sub(ir.start[node as usize]).filter(|_| heap > 0).map(|o| (node, Some((o, heap))));
        b.whole(key, 2, vec![heap], Some(8), Some(HEAP), within, None)?;
    }
    Ok((b.arrays, b.chains, b.map))
}
