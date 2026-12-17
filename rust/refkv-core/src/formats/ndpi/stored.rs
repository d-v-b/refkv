//! What NDPI adds to the stored arrays of a TIFF (spec/stored-array.md §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>,
//! `tiff/stored.rs`): a JPEG strip McuStarts cuts into restart intervals, each a unit, and a JPEG
//! XR image, whose samples are its stream's. What the layout read of each image's stream is kept
//! past the layout (`tiff::refine::Refine::keep`), and read through the container's API.

use super::describe::{mcu_starts, stream_within};
use crate::array::{AxisUnits, Chain, Codec, Edge, Grid, Param, Place, Row};
use crate::formats::tiff::refine::Kept;
use crate::formats::tiff::stored::Image;
use crate::formats::tiff::{Ifd, Tiff, Unit};
use std::collections::HashMap;

/// What the layout read of an NDPI image's stream, which its description needs and the parser
/// holds no longer once the layout is done.
#[derive(Clone, Copy)]
enum ReadStream {
    /// a JPEG strip's header: its length, the rows and columns of a restart interval, and the
    /// frame's components
    Jpeg { header: u64, down: u64, across: u64, components: u64 },
    /// a JPEG XR stream's samples, and their bits
    JpegXr { samples: u64, bits: u64 },
}

/// What the layout read of each image's stream, by IFD: what NDPI keeps (`Tiff::kept`).
struct Streams(HashMap<usize, ReadStream>);

/// IFD `k`'s stream, as the layout read it.
fn read_stream(t: &Tiff, k: usize) -> Option<ReadStream> {
    t.kept::<Streams>()?.0.get(&k).copied()
}

/// What the headers the layout read say of each image's stream, by IFD: taken while the parser
/// holds those bytes. A JPEG XR stream's header past the budget `max_stream_read` refuses the
/// input, as a level's does (`describe::stream`).
pub(super) fn keep(t: &Tiff) -> crate::error::Res<Kept> {
    let mut streams = HashMap::new();
    for k in 0..t.ifds().len() {
        let f = &t.ifds()[k];
        let read = match t.first(f, 259) {
            Some(super::JPEGXR) => jpegxr_pixels(t, k, f)?.map(|(samples, bits)| ReadStream::JpegXr { samples, bits }),
            Some(7) => strip_header(t, k, f),
            _ => None,
        };
        if let Some(read) = read {
            streams.insert(k, read);
        }
    }
    Ok(Box::new(Streams(streams)))
}

/// IFD `k`'s McuStarts with its McuStartsHighBytes, where the parser holds them and they fit
/// one another (formats/ndpi/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>).
fn starts_of_strip(t: &Tiff, k: usize, f: &Ifd) -> Option<Vec<u64>> {
    let high = if f.has(65432) { Some(t.every(f, 65432)?) } else { None };
    let m = mcu_starts(t, k, t.every(f, 65426)?, high.as_deref());
    (m.same_length && m.high_word).then_some(m.starts)
}

/// The header of a JPEG image's strip, its bytes before the first interval McuStarts locates,
/// where the layout read it and it is one the profile reads.
fn strip_header(t: &Tiff, k: usize, f: &Ifd) -> Option<ReadStream> {
    let first = *starts_of_strip(t, k, f)?.first()?;
    let header = t.head(t.first(f, 273)?, first)?;
    let hd = super::header(header, t.rules()).ok()?;
    // an interval is `restart` MCUs across and one down; the frame's component count follows
    // its marker, length, precision, height and width
    let components = *header.get(hd.sof.0 + 9)? as u64;
    Some(ReadStream::Jpeg { header: first, down: hd.mh, across: hd.restart.checked_mul(hd.mw)?, components })
}

/// The samples of a JPEG XR image and their bits, as the pixel format of its first stream gives
/// them (formats/ndpi/spec.md §3 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>):
/// its first tile that holds bytes, or its strip. None where the parser did not read that
/// stream's header, its pixel format is not one the profile reads, or its size is not the unit's;
/// a header that continues past the budget `max_stream_read` refuses the input, naming it.
fn jpegxr_pixels(t: &Tiff, k: usize, f: &Ifd) -> crate::error::Res<Option<(u64, u64)>> {
    let Some(at) = stream_of(t, k, f) else { return Ok(None) };
    let (at, length, unit) = at;
    let most = t.rules().limit_u64("max_stream_read");
    let header = match stream_within(t, at, length, most) {
        Err(_) => None,
        Ok((_, true)) => return Err(super::describe::past_stream_read(t, most)),
        Ok((header, false)) => header,
    };
    let Some((guid, width, height)) = header else { return Ok(None) };
    let pixels = super::pixel_format(&guid).filter(|_| (width, height) == unit);
    Ok(pixels.map(|(bits, samples)| (samples, bits)))
}

/// A JPEG XR image's first stream that holds bytes, its tile or its strip, and the size of its
/// unit, where its fields give them.
fn stream_of(t: &Tiff, k: usize, f: &Ifd) -> Option<(u64, u64, (u64, u64))> {
    let (w, h) = (t.first(f, 256)?, t.first(f, 257)?);
    if f.has(322) && f.has(323) {
        let tiles = t.high_tiles(k)?;
        let (&o, &c) = tiles.offsets.iter().zip(&tiles.counts).find(|x| *x.1 > 0)?;
        Some((o, c, (t.first(f, 322)?, t.first(f, 323)?)))
    } else {
        Some((t.first(f, 273)?, t.first(f, 279)?, (w, t.first(f, 278).unwrap_or(u32::MAX as u64).min(h))))
    }
}

/// The samples of IFD `k`'s JPEG XR image and their bits, as its first stream's pixel format gives
/// them: its streams hold other samples than its fields say, and the stream's are the image's.
pub(super) fn stream_samples(t: &Tiff, k: usize) -> Option<(u64, u64)> {
    match read_stream(t, k) {
        Some(ReadStream::JpegXr { samples, bits }) if t.first(&t.ifds()[k], 259).unwrap_or(1) == super::JPEGXR => Some((samples, bits)),
        _ => None,
    }
}

/// The restart intervals of a JPEG image's strip (formats/ndpi/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>), as McuStarts
/// locates them: their chain, whose codec has the strip's header, their grid, and a row for each.
/// None where the image is not one strip of a JPEG stream with McuStarts, or the parser did not
/// read the strip's header, or the header and the starts do not give the image's intervals: the
/// strip is then one unit, as a TIFF's.
pub(super) fn intervals_of_image(t: &Tiff, k: usize, im: &Image) -> Option<(Chain, (Grid, Vec<Row>))> {
    let f = &t.ifds()[k];
    let cut = im.compression == 7 && im.bits == Some(8) && im.planar == 1 && im.depth == 1 && im.w > 0 && im.h > 0;
    if !cut || f.has(347) || (f.has(322) && f.has(323)) {
        return None;
    }
    let Some(ReadStream::Jpeg { header, down, across, components }) = read_stream(t, k) else { return None };
    let starts = starts_of_strip(t, k, f)?;
    let [Unit::Held(e, false)] = t.table_of_image(k, false)?[..] else { return None };
    // the frame's components are the image's samples
    if components != im.samples {
        return None;
    }
    let (rows, columns) = (im.h.div_ceil(down), im.w.div_ceil(across));
    let ends = super::interval_ends(t.ir.len[e as usize], columns, rows, &starts)?;
    if starts.iter().zip(&ends).any(|(s, e)| e <= s) {
        return None;
    }
    let place = Place::Element { element: e, member: None, range: Some((0, header)) };
    let chain = vec![Codec::new("jpeg_restart_interval", [("header", Param::Source(place))])];
    let mut axes = vec![AxisUnits::Each(down), AxisUnits::Each(across)];
    if im.samples > 1 {
        axes.push(AxisUnits::Each(im.samples));
    }
    let units = starts.iter().zip(&ends).enumerate().map(|(i, (&s, &end))| {
        let i = i as u64;
        let mut coords = vec![i / columns, i % columns];
        if im.samples > 1 {
            coords.push(0);
        }
        Row { coords, element: Some(e), range: Some((s, end - s)), ..Row::default() }
    });
    Some((chain, (Grid::dense(axes, Edge::Full), units.collect())))
}
