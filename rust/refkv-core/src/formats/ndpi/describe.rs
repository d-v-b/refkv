//! NDPI's description of a file (formats/ndpi/spec.md §7.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#71-the-description>), which the
//! TIFF parser asks of its refinement once the layout has read the bytes it needs
//! (`tiff::refine::Refine::describe_file`): its main chain's IFDs with the values of NDPI's table,
//! and of each image with a Magnification above 0, its tiles with their high bytes, McuStarts with
//! McuStartsHighBytes, its focal offset, its acquisition tags and its stream's header. It reads the
//! parse through the container's API (`Tiff`'s `pub(crate)` readings).

use super::description::{Elements, EntryElements, Frame, McuStarts, NdpiFile, NdpiIfd, NdpiImage, Stream, TileTables, XrHeader};
use crate::error::{Error, Res};
use crate::formats::tiff::description::{ByteOrder, Entry};
use crate::formats::tiff::refine::{combine, Described, View, ViewIfd};
use crate::formats::tiff::{type_size, Tiff, Typed, MAX_SAFE};
use crate::infra::fed::Word;
use crate::parsed::Refined;
use crate::rules::{self, flag, int};
use serde_json::{json, Value as J};
use std::collections::HashMap;

/// An IFD's tags of NDPI's table, by tag, as the profile reads them.
pub(crate) type NVals = HashMap<u16, Typed>;

/// NDPI's acquisition tags (formats/ndpi/spec.md §2
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#2-the-source>): Fluorescence,
/// Wavelength and ExposureTime, each read when of its field types.
const ACQUISITION: [(u16, &str, &[u16]); 3] =
    [(65434, "Fluorescence", &[2]), (65451, "Wavelength", &[11, 12]), (65454, "ExposureTime", &[3, 4])];

/// The values of IFD `k`'s tags of NDPI's table (those of `only`, or all): a scalar's first, an
/// array's every value. The bytes not read yet are added to `need` (and the tag left out); with
/// `check`, an integer tag's values are checked (the `values` role).
fn nload(t: &Tiff, k: usize, only: Option<&[u16]>, need: &mut Vec<(u64, u64)>, check: bool) -> Res<NVals> {
    let mut out = NVals::new();
    for e in t.ifds()[k].fields().filter(|e| t.table(e.tag) && only.is_none_or(|o| o.contains(&e.tag))) {
        let tag = e.tag;
        let z = type_size(e.typ).ok_or_else(|| Error::internal("a checked NDPI tag of unknown type"))?;
        let n = if super::SCALARS.contains(&tag) { 1.min(e.count) } else { e.count };
        let v = if matches!(e.typ, 1 | 3 | 4 | 13 | 16 | 18) {
            let Some(mut v) = t.ints(e, n == 1 && e.count >= 1) else {
                need.push((e.off, n * z));
                continue;
            };
            v.truncate(n as usize);
            if check {
                let safe = v.iter().all(|&x| x <= MAX_SAFE);
                t.rules().check("values", rules::env([("tag", int(tag as i128)), ("safe", flag(safe))]))?;
            }
            Typed::Ints(v)
        } else {
            let Some(b) = t.bytes_of(e, n * z) else {
                need.push((e.off, n * z));
                continue;
            };
            let c = b.chunks_exact(z as usize);
            match e.typ {
                8 => Typed::Signed(c.map(|x| i16::le_at(x, 0) as i64).collect()),
                9 => Typed::Signed(c.map(|x| i32::le_at(x, 0) as i64).collect()),
                11 => Typed::Floats(c.map(|x| f32::le_at(x, 0) as f64).collect()),
                12 => Typed::Floats(c.map(|x| f64::le_at(x, 0)).collect()),
                5 => Typed::Rats(c.map(|x| (u32::at(x, 0, true) as u64, u32::at(x, 4, true) as u64)).collect()),
                _ => return Err(Error::internal("an NDPI tag of an unexpected type")),
            }
        };
        out.insert(tag, v);
    }
    Ok(out)
}

fn nint(m: &NVals, tag: u16) -> Option<u64> {
    m.get(&tag).and_then(|v| v.ints()).and_then(|v| v.first().copied())
}

/// An entry's elements for the projection: its value, field type, and its high word when its
/// value has it (`Tiff::high_word`).
fn ent_facts(t: &Tiff, k: usize, tag: u16) -> Option<EntryElements> {
    let e = t.ifds()[k].field(tag)?;
    Some(EntryElements { value: e.val, typ: e.typ, high: if t.high_word(e) { e.hi } else { None } })
}

/// The frame header of the strip at `s0` of `n` bytes, of a level without McuStarts
/// (`ndpi::frame`), from its first bytes read so far: `FRAME_READ` of them, then, while the header
/// continues past them, at least twice as many, up to the budget `max_frame_read` and the strip's
/// end (past which it has none); a header that continues past the budget, within the strip,
/// refuses the input with a budget error. Err: the first bytes to read next.
fn frame(t: &Tiff, s0: u64, n: u64) -> Result<Res<Option<super::Frame>>, (u64, u64)> {
    let most = t.rules().limit_u64("max_frame_read");
    let mut have = n.min(super::FRAME_READ).min(most);
    loop {
        let Some(b) = t.head(s0, have) else { return Err((s0, have)) };
        match super::frame(b) {
            super::Scan::Frame(f) => return Ok(Ok(Some(f))),
            super::Scan::Need(k) if k > n => return Ok(Ok(None)),
            super::Scan::Need(k) if k > most => {
                let what = format!("the JPEG frame header of the NDPI strip at {s0} continues past the {most} bytes read for it");
                return Ok(Err(t.rules().over("max_frame_read", what)));
            }
            super::Scan::Need(k) => have = n.min(most).min(k.max(2 * have)),
            _ => return Ok(Ok(None)),
        }
    }
}

/// The header of a JPEG XR level's first stream at `s0` of `n` bytes (`ndpi::stream`), from its
/// first bytes read so far: `min(n, STREAM_READ, most)` of them, then, while the header continues
/// past them, at least twice as many, up to `most` and the stream's end; and whether the header
/// continues past `most` (when it is None). Err: the first bytes to read next.
pub(super) fn stream_within(t: &Tiff, s0: u64, n: u64, most: u64) -> Result<(Option<super::Stream>, bool), (u64, u64)> {
    let mut have = n.min(super::STREAM_READ).min(most);
    loop {
        let Some(b) = t.head(s0, have) else { return Err((s0, have)) };
        match super::stream(b, n, most) {
            super::XrScan::Read(h) => return Ok((h, false)),
            super::XrScan::Past => return Ok((None, true)),
            super::XrScan::Need(k) if k > have => have = k,
            super::XrScan::Need(_) => return Ok((None, false)),
        }
    }
}

/// The header of a JPEG XR level's first stream at `s0` of `n` bytes, read within the budget
/// `max_stream_read` (`stream_within`), past which a header refuses the input with a budget error.
/// Err: the first bytes to read next.
fn stream(t: &Tiff, s0: u64, n: u64) -> Result<Res<Option<super::Stream>>, (u64, u64)> {
    let most = t.rules().limit_u64("max_stream_read");
    Ok(match stream_within(t, s0, n, most)? {
        (None, true) => Err(past_stream_read(t, most)),
        (h, _) => Ok(h),
    })
}

/// The refusal of a JPEG XR stream's container header that continues past `most` bytes, the
/// budget `max_stream_read`.
pub(super) fn past_stream_read(t: &Tiff, most: u64) -> crate::error::Error {
    t.rules().over("max_stream_read", format!("an NDPI level's JPEG XR stream's container header continues past the {most} bytes read for it"))
}

/// A JPEG XR level's first stream: its strip, or its first tile whose byte count is above 0.
fn first_stream(t: &Tiff, k: usize, m: &NVals, tiled: bool) -> Option<(u64, u64)> {
    if tiled {
        let h = t.high_tiles(k)?;
        h.offsets.iter().zip(&h.counts).find(|x| *x.1 > 0).map(|(&o, &c)| (o, c))
    } else {
        Some((nint(m, 273)?, nint(m, 279)?))
    }
}

/// Level 0's acquisition tags (formats/ndpi/spec.md §5
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#5-source-metadata>), as the
/// root's source metadata. A tag of another field type, without a value, or with a value outside
/// the file, is left out; a Fluorescence is kept whatever its length. The bytes not read yet are
/// added to `need`.
fn acquisition(t: &Tiff, k: usize, need: &mut Vec<(u64, u64)>) -> serde_json::Map<String, J> {
    let f = &t.ifds()[k];
    let mut own = serde_json::Map::new();
    for (tag, name, types) in ACQUISITION {
        let Some(e) = f.field(tag).filter(|e| types.contains(&e.typ) && e.count > 0) else { continue };
        let z = type_size(e.typ).unwrap_or(1);
        let n = if e.typ == 2 { e.count } else { z };
        if !(e.inline || t.within(e.off, n)) {
            continue;
        }
        let v = if e.typ == 2 {
            t.bytes_of(e, n).map(|b| {
                let s = &b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())];
                crate::infra::text::text_json(s)
            })
        } else if e.typ == 11 {
            t.bytes_of(e, n).map(|b| crate::infra::number::tagged_float_json(u32::le_at(&b, 0) as u64, 4, f32::le_at(&b, 0) as f64))
        } else if e.typ == 12 {
            t.bytes_of(e, n).map(|b| crate::infra::number::tagged_float_json(u64::le_at(&b, 0), 8, f64::le_at(&b, 0)))
        } else {
            t.ints(e, true).map(|v| json!(v[0]))
        };
        match v {
            Some(v) => {
                own.insert(name.into(), v);
            }
            None => need.push((e.off, n)),
        }
    }
    own
}

/// An image's focal offset in nanometers (formats/ndpi/spec.md §2
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#2-the-source>): the first value
/// of tag 65424, when of its field types, within the file, and at most 2^53 - 1 from 0; the bytes
/// not read yet are added to `need`. It never rejects.
fn focal(t: &Tiff, k: usize, need: &mut Vec<(u64, u64)>) -> Option<i64> {
    let e = t.ifds()[k].field(65424).filter(|e| matches!(e.typ, 3 | 4 | 8 | 9) && e.count > 0)?;
    let z = type_size(e.typ)?;
    if !(e.inline || t.within(e.off, z)) {
        return None;
    }
    let Some(b) = t.bytes_of(e, z) else {
        need.push((e.off, z));
        return None;
    };
    let v = match e.typ {
        8 => i16::le_at(&b, 0) as i64,
        9 => i32::le_at(&b, 0) as i64,
        _ => i64::try_from(*t.ints(e, true)?.first()?).ok()?,
    };
    (v.unsigned_abs() <= MAX_SAFE).then_some(v)
}

/// IFD `k`'s McuStarts `starts` with its McuStartsHighBytes `high`, where it has them
/// (formats/ndpi/spec.md §7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>).
pub(super) fn mcu_starts(t: &Tiff, k: usize, starts: Vec<u64>, high: Option<&[u64]>) -> McuStarts {
    let word = t.ifds()[k].field(65426).filter(|e| t.high_word(e)).map(|e| e.high);
    let mut x = McuStarts { starts, same_length: true, high_word: true, added: false };
    match (high, word) {
        (Some(h), _) if h.len() != x.starts.len() => x.same_length = false,
        (Some(h), Some(w)) => x.high_word = h[0] == w,
        (h, _) => {
            x.added = h.is_some();
            x.starts = combine(x.starts, h);
        }
    }
    x
}

/// The description of an NDPI (formats/ndpi/spec.md §7.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#71-the-description>): its main
/// chain's IFDs with the values of NDPI's table, and of each image with a Magnification above 0,
/// its tiles with their high bytes, McuStarts with McuStartsHighBytes, its focal offset, its
/// acquisition tags and its stream's header; or the bytes to read first.
pub(super) fn describe(t: &Tiff) -> Res<Described> {
    let mut need = Vec::new();
    let mut ifds = Vec::with_capacity(t.chain().len());
    for &k in t.chain() {
        let m = nload(t, k, None, &mut need, false)?;
        let f = &t.ifds()[k];
        let tags = f.fields().filter(|e| m.contains_key(&e.tag)).map(|e| Entry { tag: e.tag, typ: e.typ, count: e.count, value: m[&e.tag].clone() }).collect();
        let mut ifd = NdpiIfd { offset: f.offset, element: f.el, tags, tiles: None, image: None, set_strips: None };
        let image = m.get(&65421).and_then(|v| v.first()).is_some_and(|x| x > 0.0);
        if image {
            let (s0, n) = (nint(&m, 273).unwrap_or(0), nint(&m, 279).unwrap_or(0));
            let tile_tables = t.high_tiles(k).map(|h| TileTables { offsets: h.offsets, byte_counts: h.counts, high_tables_fit: h.matched });
            let starts = m.get(&65426).and_then(|v| v.ints()).map(|s| mcu_starts(t, k, s.to_vec(), m.get(&65432).and_then(|v| v.ints())));
            let elements = Elements { mcu_starts: ent_facts(t, k, 65426), mcu_starts_high: ent_facts(t, k, 65432) };
            let focal_offset = focal(t, k, &mut need);
            let acquisition = acquisition(t, k, &mut need);
            // the stream's header: a JPEG XR stream's, a JPEG strip's before its first restart
            // interval, or its frame header
            let fits = (s0 as u128 + n as u128) <= t.size() as u128;
            let mut stream = None;
            if nint(&m, 259) == Some(super::JPEGXR) {
                let tiled = [322u16, 323].iter().all(|&g| nint(&m, g).is_some_and(|v| v >= 1)) && f.has(324) && f.has(325);
                let first = first_stream(t, k, &m, tiled).filter(|x| x.1 > 0);
                let header = match first.filter(|&(o, c)| t.within(o, c)) {
                    Some((o, c)) => match self::stream(t, o, c) {
                        Ok(h) => h?,
                        Err(r) => {
                            need.push(r);
                            None
                        }
                    },
                    None => None,
                };
                stream = Some(Stream::Jpegxr {
                    first: first.map(|(o, c)| [o, c]),
                    header: header.map(|(pixel_format, width, height)| XrHeader { pixel_format, width, height }),
                });
            } else if let Some(x) = starts.as_ref().filter(|x| x.same_length && x.high_word) {
                let first = x.starts.first().copied().filter(|&f| f >= 2 && f <= n);
                stream = Some(Stream::JpegHeader(match first.filter(|_| fits) {
                    Some(f) => match t.head(s0, f) {
                        Some(b) => Some(b.to_vec()),
                        None => {
                            need.push((s0, f));
                            None
                        }
                    },
                    None => None,
                }));
            } else if starts.is_none() && fits && n >= 4 {
                stream = Some(Stream::JpegFrame(match frame(t, s0, n) {
                    Ok(f) => f?.map(Frame),
                    Err(r) => {
                        need.push(r);
                        None
                    }
                }));
            }
            ifd.image = Some(NdpiImage { tile_tables, mcu_starts: starts, elements, focal_offset, acquisition, stream });
        }
        ifds.push(ifd);
    }
    if !need.is_empty() {
        return Ok(Described::Need(need));
    }
    Ok(Described::Own(Refined::new(NdpiFile { byte_order: ByteOrder::Little, bigtiff: false, size: t.size(), ifds })))
}

/// The description `d` with each IFD's `tiles` element (`tiles`, the main chain's, in order),
/// which the IR has once the parse is done.
pub(super) fn finish(d: &Refined, tiles: &[(Option<u32>, Option<u32>)]) -> Res<Refined> {
    let mut n = d.get::<NdpiFile>()?.clone();
    for (e, &(t, _)) in n.ifds.iter_mut().zip(tiles) {
        e.tiles = t;
    }
    Ok(Refined::new(n))
}

/// The description `d` of a file of an image across files, with each IR element it names
/// (`element`, `tiles`) the store IR's (`at`), and each IFD, which has no `strips`, given a null
/// one.
pub(super) fn remap(d: &Refined, at: &dyn Fn(u32) -> u32) -> Res<Refined> {
    let mut n = d.get::<NdpiFile>()?.clone();
    for f in &mut n.ifds {
        f.element = at(f.element);
        f.tiles = f.tiles.map(at);
        f.set_strips = Some(());
    }
    Ok(Refined::new(n))
}

/// The NDPI the description `d` describes, as TIFF's plan reads a file: its header and IFDs.
pub(super) fn view(d: &Refined) -> Res<View<'_>> {
    let n = d.get::<NdpiFile>()?;
    let ifds = n.ifds.iter().map(|f| ViewIfd { offset: f.offset, element: f.element, tags: &f.tags, tiles: f.tiles }).collect();
    Ok(View { byte_order: n.byte_order, bigtiff: n.bigtiff, size: n.size, ifds })
}
