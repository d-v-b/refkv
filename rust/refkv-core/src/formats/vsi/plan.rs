//! refkv's plan of a VSI slide (formats/vsi/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#4-the-images>, §5
//! <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#5-scales-units-and-position>): the
//! decisions of refkv's convention, made from the parser's description of the slide
//! (formats/vsi/spec.md §9.6 <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#96-the-description>)
//! and nothing else: which stacks and IFDs are images and in what order, and which IFD images are not
//! presented, with the first reason that applied (§4.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#44-ifd-images-that-are-not-presented>);
//! a pyramid's levels, its tiles inside them, its data type, fill value and codec (§4.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#41-the-pyramid>); an IFD image's
//! strips and JPEG prefix (§4.3 <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#43-the-macro-image>);
//! the channels' names, colors and display limits (§4.2
//! <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#42-channels>); and the units the
//! table `units` names. The plan is public data, which the convention's projection
//! (`src/formats/vsi/project.rs`) reads; it belongs to refkv's convention, not to the IR.

use crate::error::Error;

use crate::formats::vsi::description::{self, Description, TagValue, TileFile};
use crate::formats::vsi::tree::Value;
use crate::formats::vsi::MACRO_NAME;
use crate::infra::fed::Word;
use crate::out::{payload_size, Part, MAX_PAYLOAD};
use crate::limits::Limits;
use crate::rules::{self, flag, num, Bound};
use serde::Serialize;
use serde_json::{json, Value as J};

/// refkv's plan of a slide: `file` and `stacks`, the root's records of the `.vsi` file and of every
/// stack; `images`, the images in the order of formats/vsi/spec.md §4
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#4-the-images>; and `not_presented`,
/// the IFD images left out, with their reasons.
#[derive(Clone, Debug)]
pub struct Plan {
    pub file: File,
    pub stacks: Vec<StackRecord>,
    pub images: Vec<Image>,
    pub not_presented: Vec<NotPresented>,
}

/// The root's record of the `.vsi` file: its key, size, and the count of its main chain's IFDs.
#[derive(Clone, Debug, Serialize)]
pub struct File {
    pub key: String,
    pub size: u64,
    pub ifds: usize,
}

/// The root's record of a stack: its id, name, type, whether it has a tile file, its size, and the
/// key of the tile file read.
#[derive(Clone, Debug, Serialize)]
pub struct StackRecord {
    pub id: u32,
    pub name: String,
    #[serde(rename = "type")]
    pub stack_type: Option<i64>,
    pub external: bool,
    pub width: Option<u64>,
    pub height: Option<u64>,
    pub tile_file: Option<String>,
}

/// An IFD image left out (§4.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#44-ifd-images-that-are-not-presented>):
/// its stack's id (None for the macro image), its name, its IFD, and the first reason.
#[derive(Clone, Debug, Serialize)]
pub struct NotPresented {
    pub id: Option<u32>,
    pub name: String,
    pub ifd: usize,
    pub reason: String,
}

/// An image: its name, its stack's fields as the convention reads them (None for the macro image),
/// and its pixels, a stack's pyramid or an IFD image.
#[derive(Clone, Debug)]
pub struct Image {
    pub name: String,
    pub stack: Option<StackImage>,
    pub source: Source,
}

/// An image's pixels: a stack's pyramid from its tile file, or an IFD image of the `.vsi` file.
#[derive(Clone, Debug)]
pub enum Source {
    Pyramid(Pyramid),
    Ifd(IfdImage),
}

/// A stack's fields as the convention reads them (§2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#22-stacks>). Its JSON is the
/// image's source metadata (§6.1 <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#61-the-root>),
/// which leaves out the units' names that the projection reads.
#[derive(Clone, Debug, Serialize)]
pub struct StackImage {
    pub id: u32,
    #[serde(rename = "type")]
    pub stack_type: Option<i64>,
    pub type_name: Option<String>,
    pub width: Option<u64>,
    pub height: Option<u64>,
    pub dimension_sizes: Vec<i64>,
    pub dimensions: Vec<Dimension>,
    pub scale: Option<[f64; 2]>,
    pub unit: Option<String>,
    /// the table `units`' name of `unit`
    #[serde(skip)]
    pub unit_name: Option<String>,
    pub origin: Option<[f64; 2]>,
    pub z_step: Option<f64>,
    pub z_unit: Option<String>,
    /// the table `units`' name of `z_unit`
    #[serde(skip)]
    pub z_unit_name: Option<String>,
    pub display: Option<[f64; 2]>,
    pub channels: Vec<Channel>,
    pub creation_time: Option<i64>,
    pub magnification: Option<f64>,
    pub default_ifd: Option<u32>,
    pub coarse_ifd: Option<u32>,
}

/// A dimension of a stack beyond x and y: its coordinate in a tile record, and its meaning.
#[derive(Clone, Debug, Serialize)]
pub struct Dimension {
    pub coordinate: usize,
    pub meaning: String,
}

/// A channel of the c dimension (§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#42-channels>):
/// its label, its channel name, its color, its display limits and its wavelength.
#[derive(Clone, Debug, Serialize)]
pub struct Channel {
    pub name: Option<String>,
    pub channel_name: Option<String>,
    pub color: Option<String>,
    pub display: Option<[f64; 2]>,
    pub wavelength: Option<f64>,
}

/// A stack's pyramid from its tile file (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#41-the-pyramid>): the tile file's
/// key and header as the image's source metadata records it, its data type, sample bytes, samples and
/// codec, whether its samples are stored blue first, the tile size, the fill value, the level sizes,
/// the `t`, `c` and `z` sizes, and every tile inside its level as `[element, x, y, level, t, c, z]`,
/// with the count of those outside.
#[derive(Clone, Debug)]
pub struct Pyramid {
    pub key: String,
    pub header: EtsSource,
    pub data_type: String,
    pub bytes: u64,
    pub samples: u64,
    pub codec: String,
    pub bgr: bool,
    /// the tile's width and height
    pub tile: [u64; 2],
    /// the arrays' fill value, as their metadata writes it
    pub fill: J,
    /// each level's width and height
    pub levels: Vec<[u64; 2]>,
    pub sizes: Sizes,
    pub tiles: Vec<[u64; 7]>,
    pub tiles_outside: u64,
}

/// The sizes of a pyramid's `t`, `c` and `z` (1 without the dimension).
#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    pub t: u64,
    pub c: u64,
    pub z: u64,
}

/// A tile file's header, as an image's source metadata records it (§6.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#61-the-root>).
#[derive(Clone, Debug, Serialize)]
pub struct EtsSource {
    pub key: String,
    pub size: u64,
    pub version: i32,
    pub coordinates: i32,
    pub tiles: i32,
    pub ets_version: i32,
    pub pixel_type: i32,
    pub data_type: String,
    pub samples: i32,
    pub colorspace: i32,
    pub compression: i32,
    pub codec: String,
    pub quality: i32,
    pub tile_width: i32,
    pub tile_height: i32,
    pub tile_depth: i32,
    #[serde(serialize_with = "description::base64")]
    pub background: Vec<u8>,
    pub component_order: i32,
    pub use_pyramid: bool,
    pub dimensions: i32,
    pub dimension_sizes: Vec<i32>,
}

/// An IFD image of the `.vsi` file (§4.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#43-the-macro-image>): its index,
/// size, samples, bits, compression and photometric interpretation, its strips as
/// `[element, offset, length]`, and its JPEG prefix.
#[derive(Clone, Debug)]
pub struct IfdImage {
    pub index: usize,
    pub width: u64,
    pub height: u64,
    pub samples: u64,
    pub bits: u64,
    pub compression: u64,
    pub photometric: u64,
    pub strips: Vec<[u64; 3]>,
    pub prefix: Vec<u8>,
}

/// A tree value's numbers, as the parser reads a field "of several numbers" (`Value::numbers`).
fn numbers(v: &Option<Value>) -> Option<Vec<f64>> {
    v.as_ref()?.numbers()
}

/// Two numbers `[a, b]`, from a value of at least two.
fn pair(v: &Option<Value>) -> Option<[f64; 2]> {
    numbers(v).filter(|v| v.len() >= 2).map(|v| [v[0], v[1]])
}

/// A tree value as one number.
fn number(v: &Option<Value>) -> Option<f64> {
    v.as_ref()?.number()
}

/// A tree value as a text.
fn text(v: &Option<Value>) -> Option<&str> {
    v.as_ref()?.text()
}

/// A stack, as the convention reads its described fields (formats/vsi/spec.md §2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#22-stacks>).
struct Stack<'a> {
    d: &'a description::Stack,
    name: String,
    stack_type: Option<i64>,
    width: Option<u64>,
    height: Option<u64>,
    external: bool,
    /// (coordinate, meaning), by coordinate
    dims: Vec<(usize, String)>,
}

impl<'a> Stack<'a> {
    fn of(d: &'a description::Stack) -> Self {
        let boundary = numbers(&d.image_boundary).filter(|v| v.len() >= 4);
        let mut dims: Vec<(usize, String)> = d.dimensions.iter().map(|x| (2 + x.index, x.meaning.clone())).collect();
        dims.sort_by_key(|x| x.0);
        Stack {
            d,
            name: text(&d.name).unwrap_or("").to_string(),
            stack_type: number(&d.stack_type).map(|t| t as i64),
            width: boundary.as_ref().map(|v| v[2].max(0.0) as u64),
            height: boundary.as_ref().map(|v| v[3].max(0.0) as u64),
            external: number(&d.has_external_file).is_some_and(|v| v != 0.0),
            dims,
        }
    }
}

/// refkv's plan of the slide a description describes, its rules bound to the caller's `limits`
/// (the IR's, `crate::ir::Ir::limits`).
pub fn plan(description: &Description, limits: &Limits) -> crate::error::Res<Plan> {
    let rules = &rules::bound("vsi", limits);
    let d = description;
    let stacks: Vec<Stack> = d.stacks.iter().map(Stack::of).collect();
    let tile_files = &d.tile_files;
    let unit_name = |u: Option<&str>| u.and_then(|u| rules.table("units").get(u)).and_then(J::as_str).map(str::to_string);
    let mut images = Vec::new();
    let mut not_presented = Vec::new();
    for s in &stacks {
        let sd = s.d;
        let z_step = sd.z_increment.as_ref().and_then(|z| z.value.number());
        let z_unit = sd.z_increment.as_ref().and_then(|z| z.unit.clone());
        let channels: Vec<Channel> = sd
            .channels
            .iter()
            .map(|c| Channel {
                name: c.dimension_name.clone().or_else(|| c.channel_name.clone()),
                channel_name: c.channel_name.clone(),
                color: c.lut_color.clone(),
                display: pair(&c.display_limits),
                wavelength: number(&c.wavelength),
            })
            .collect();
        let unit = text(&sd.frame_unit).map(str::to_string);
        let image = StackImage {
            id: sd.id,
            stack_type: s.stack_type,
            type_name: sd.type_name.clone(),
            width: s.width,
            height: s.height,
            dimension_sizes: numbers(&sd.dimension_sizes).unwrap_or_default().iter().map(|v| *v as i64).collect(),
            dimensions: s.dims.iter().map(|(c, m)| Dimension { coordinate: *c, meaning: m.clone() }).collect(),
            scale: pair(&sd.frame_scale),
            unit_name: unit_name(unit.as_deref()),
            unit,
            origin: pair(&sd.frame_origin),
            z_step,
            z_unit_name: unit_name(z_unit.as_deref()),
            z_unit,
            display: pair(&sd.display_limits),
            channels,
            creation_time: number(&sd.creation_time).map(|v| v as i64),
            magnification: number(&sd.magnification),
            default_ifd: sd.default_ifd,
            coarse_ifd: sd.coarse_ifd,
        };
        let source = if let Some(f) = sd.tile_file {
            let file = tile_files.get(f).ok_or_else(|| Error::internal(format!("no tile file {f}")))?;
            Source::Pyramid(pyramid(rules, s, file)?)
        } else if let Some(k) = sd.default_ifd.map(|k| k as usize) {
            match ifd_image(rules, d, k, &s.name) {
                Ok(ifd) => Source::Ifd(ifd),
                Err(reason) => {
                    not_presented.push(NotPresented { id: Some(sd.id), name: s.name.clone(), ifd: k, reason: reason.to_string() });
                    continue;
                }
            }
        } else {
            continue;
        };
        images.push(Image { name: s.name.clone(), stack: Some(image), source });
    }
    // the macro image: the collection volume's default sample IFD
    if let Some(k) = d.macro_ifd.map(|k| k as usize) {
        match ifd_image(rules, d, k, MACRO_NAME) {
            Ok(ifd) => images.push(Image { name: MACRO_NAME.to_string(), stack: None, source: Source::Ifd(ifd) }),
            Err(reason) => not_presented.push(NotPresented { id: None, name: MACRO_NAME.to_string(), ifd: k, reason: reason.to_string() }),
        }
    }
    Ok(Plan {
        file: File { key: d.key.clone(), size: d.size, ifds: d.ifds.iter().filter(|f| !f.exif).count() },
        stacks: stacks
            .iter()
            .map(|s| StackRecord {
                id: s.d.id,
                name: s.name.clone(),
                stack_type: s.stack_type,
                external: s.external,
                width: s.width,
                height: s.height,
                tile_file: s.d.tile_file.and_then(|f| tile_files.get(f)).map(|f| f.key.clone()),
            })
            .collect(),
        images,
        not_presented,
    })
}

/// The (offset, length) pairs of an IFD's table of `offsets` and `counts`, where it has both, of
/// one length.
fn segments(ifd: &description::Ifd, offsets: u16, counts: u16) -> Option<Vec<(u64, u64)>> {
    let (o, c) = (ifd.ints(offsets)?, ifd.ints(counts)?);
    (o.len() == c.len()).then(|| o.iter().copied().zip(c.iter().copied()).collect())
}

/// IFD `k` of the chain as an image the layout can present, or the first reason it cannot (§4.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#44-ifd-images-that-are-not-presented>).
fn ifd_image(rules: &Bound, d: &Description, k: usize, what: &str) -> crate::error::Res<IfdImage> {
    let ifd = d
        .ifds
        .iter()
        .find(|f| f.index == k && !f.exif)
        .ok_or_else(|| Error::rejected(format!("{what}: the .vsi file has no IFD {k}")))?;
    let g = |t: u16| ifd.ints(t).and_then(|v| v.first().copied());
    let (width, height) = (g(256).unwrap_or(0), g(257).unwrap_or(0));
    let compression = g(259).unwrap_or(1);
    let samples = g(277).unwrap_or(1);
    let bits = g(258).unwrap_or(1);
    let planar = g(284).unwrap_or(1);
    let format = g(339).unwrap_or(1);
    let photometric = g(262).unwrap_or(if samples == 3 { 2 } else { 1 });
    let strips = segments(ifd, 273, 279).or_else(|| segments(ifd, 324, 325)).unwrap_or_default();
    rules.check(
        "ifd_image",
        &mut rules::env([
            ("ifd", num(k as f64)),
            ("what", rules::text(what)),
            ("width", num(width as f64)),
            ("height", num(height as f64)),
            ("compression", num(compression as f64)),
            ("samples", num(samples as f64)),
            ("bits", num(bits as f64)),
            ("planar", num(planar as f64)),
            ("strips", num(strips.len() as f64)),
            ("format", num(format as f64)),
        ]),
    )?;
    let size = d.size;
    for &(o, n) in &strips {
        if n == 0 || o.checked_add(n).is_none_or(|e| e > size) {
            return Err(Error::rejected(format!("IFD {k} ({what}): a strip ({n} bytes at {o}) is outside the {size}-byte .vsi file")));
        }
    }
    // the JPEG prefix: the Adobe marker for 3 samples, then the body of JPEGTables
    let prefix = if compression == 7 && ifd.ints(259).is_some() {
        let tables = match ifd.tag(347).and_then(|t| t.value.as_ref()) {
            Some(TagValue::Bytes(b)) => Some(b.as_slice()),
            _ => None,
        };
        crate::formats::tiff::jpeg_frame(samples, photometric == 2, tables).0
    } else {
        Vec::new()
    };
    // the IFD's elements, where it lies in a TIFF region: its strips' and then its tiles' (§2.3
    // <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#23-the-tiff-images>)
    let held = |t: &Option<Vec<Option<u32>>>| -> Option<Vec<u64>> { t.as_ref().map(|a| a.iter().flatten().map(|&e| e as u64).collect()) };
    let (from_strips, from_tiles) = (held(&ifd.strips), held(&ifd.tiles).filter(|t| !t.is_empty()));
    if ifd.element.is_none() || (from_strips.is_none() && from_tiles.is_none()) {
        return Err(Error::rejected(format!("IFD {k} ({what}) is not inside the metadata tree")));
    }
    let els: Vec<u64> = from_strips.into_iter().chain(from_tiles).flatten().collect();
    if els.len() != strips.len() {
        return Err(Error::rejected(format!("IFD {k} ({what}) has both strips and tiles")));
    }
    if compression != 7 && payload_size(&runs("", strips.iter().copied())) > MAX_PAYLOAD {
        return Err(Error::rejected(format!("IFD {k} ({what}): its strips do not fit in a reference of {MAX_PAYLOAD} bytes")));
    }
    Ok(IfdImage {
        index: k,
        width,
        height,
        samples,
        bits,
        compression,
        photometric,
        strips: strips.iter().zip(&els).map(|(&(o, n), &e)| [e, o, n]).collect(),
        prefix,
    })
}

/// The size of coordinate `c` (2 or more) of a tile file: the ETS header's, or 1 past the dimensions
/// it lists.
fn coord_size(sizes: &[i64], c: usize) -> i64 {
    sizes.get(c).map_or(1, |&v| v.max(0))
}

/// The fill value of a tile file's arrays (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#41-the-pyramid>): the background
/// color's first sample, as the pixel type reads it.
fn fill_value(data_type: &str, b: &[u8]) -> J {
    match data_type {
        "int8" => json!(b[0] as i8),
        "uint8" => json!(b[0]),
        "int16" => json!(i16::le_at(b, 0)),
        "uint16" => json!(u16::le_at(b, 0)),
        "int32" => json!(i32::le_at(b, 0)),
        "uint32" => json!(u32::le_at(b, 0)),
        "int64" => json!(i64::le_at(b, 0)),
        "uint64" => json!(u64::le_at(b, 0)),
        "float32" => {
            let v = f32::le_at(b, 0);
            if v.is_finite() { json!(v) } else { json!(0) }
        }
        _ => {
            let v = f64::le_at(b, 0);
            if v.is_finite() { json!(v) } else { json!(0) }
        }
    }
}

/// Refuses the slides refkv's output cannot hold, which the parser reads (§9.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#93-tiles-and-levels>): a stack
/// with a tile file whose coordinates the image does not place (`placed`), its rules bound to the
/// caller's `limits`.
pub fn admit(description: &Description, limits: &Limits) -> crate::error::Res<()> {
    let rules = &rules::bound("vsi", limits);
    for sd in &description.stacks {
        if let Some(f) = sd.tile_file {
            let file = description.tile_files.get(f).ok_or_else(|| Error::internal(format!("no tile file {f}")))?;
            placed(rules, &Stack::of(sd), file)?;
        }
    }
    Ok(())
}

/// The coordinates of the dimensions t, c and z that the image presents (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#41-the-pyramid>): of each
/// meaning, the first dimension by coordinate that is a tile record's coordinate and not the
/// level's.
fn presented(s: &Stack, level_coord: Option<usize>, nc: usize) -> [Option<usize>; 3] {
    ["t", "c", "z"].map(|m| s.dims.iter().find(|d| d.1 == m && Some(d.0) != level_coord && d.0 < nc).map(|d| d.0))
}

/// The image places the coordinates of the z, t and c dimensions it presents, and samples or
/// channels, not both (§9.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#93-tiles-and-levels>): a stack
/// it cannot place is refused (the roles `placed` and `image`), though the parser read it. A
/// coordinate of several values that the image does not present would give the tiles of its
/// values the keys of one chunk: a second dimension of a meaning, or a tile record's coordinate
/// that no dimension describes. x, y and the level have no size here.
fn placed(rules: &Bound, s: &Stack, f: &TileFile) -> crate::error::Res<()> {
    let (sis, e) = (&f.sis, &f.ets);
    let nc = (sis.coordinates as i64).max(0) as usize;
    let level_coord = e.use_pyramid.then(|| nc.saturating_sub(1));
    let sizes: Vec<i64> = e.dimension_sizes.iter().map(|&v| v as i64).collect();
    let size_at = |c: usize| if c < 2 || Some(c) == level_coord { i64::MAX } else { coord_size(&sizes, c) };
    let id = num(s.d.id as f64);
    let shown = presented(s, level_coord, nc);
    let check = |c: usize, meaning: &str| {
        let outside = Some(c) == level_coord || c >= nc;
        let size = if outside { 1 } else { size_at(c) };
        rules.check("placed", rules::env([
            ("id", id.clone()), ("index", num(c as f64)), ("meaning", rules::text(meaning)), ("size", num(size as f64)),
            ("presented", flag(outside || shown.contains(&Some(c)))),
        ]))
    };
    for (c, meaning) in &s.dims {
        check(*c, meaning)?;
    }
    // a tile record's coordinate past x and y that is not the level's and that no dimension describes
    for c in 2..nc {
        if Some(c) != level_coord && !s.dims.iter().any(|d| d.0 == c) {
            check(c, "no dimension")?;
        }
    }
    let c_size = shown[1].map_or(1, size_at);
    rules.check("image", rules::env([("id", id), ("samples", num(e.channels as f64)), ("channels", num(c_size as f64))]))
}

/// A stack's pyramid from its tile file (§4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#41-the-pyramid>).
fn pyramid(rules: &Bound, s: &Stack, f: &TileFile) -> crate::error::Res<Pyramid> {
    let (sis, e) = (&f.sis, &f.ets);
    let nc = (sis.coordinates as i64).max(0) as usize;
    let level_coord = e.use_pyramid.then(|| nc.saturating_sub(1));
    let sizes: Vec<i64> = e.dimension_sizes.iter().map(|&v| v as i64).collect();
    placed(rules, s, f)?;
    let [tc, cc, zc] = presented(s, level_coord, nc);
    let size_of = |c: Option<usize>| c.map_or(1, |c| coord_size(&sizes, c).max(1));
    // each tile: (element, coordinates)
    let tiles: Vec<(u64, Vec<i64>)> = f.tiles.iter().map(|t| (t.element as u64, t.coords.iter().map(|&c| c as i64).collect())).collect();
    let at = |t: &[i64], c: usize| t.get(c).copied().unwrap_or(0);
    let levels = if let Some(lc) = level_coord { tiles.iter().map(|t| at(&t.1, lc)).max().unwrap_or(0) + 1 } else { 1 } as usize;
    let (tw, th) = (e.tile_width as i64 as u64, e.tile_height as i64 as u64);
    // the level sizes, as Bio-Formats computes them from the stack's size and the tiles
    let (w0, h0) = (s.width.unwrap_or(0), s.height.unwrap_or(0));
    let mut max_x = vec![0i64; levels];
    let mut max_y = vec![0i64; levels];
    for (_, t) in &tiles {
        let l = level_coord.map_or(0, |lc| at(t, lc) as usize);
        max_x[l] = max_x[l].max(at(t, 0));
        max_y[l] = max_y[l].max(at(t, 1));
    }
    let mut lv: Vec<[u64; 2]> = vec![[w0, h0]];
    for l in 1..levels {
        let [pw, ph] = lv[l - 1];
        let (mx, my) = (tw * (max_x[l] as u64 + 1), th * (max_y[l] as u64 + 1));
        let mut w = pw / 2;
        if pw % 2 == 1 && w < mx {
            w += 1;
        } else if w > mx {
            w = mx;
        }
        let mut h = ph / 2;
        if ph % 2 == 1 && h < my {
            h += 1;
        } else if h > my {
            h = my;
        }
        lv.push([w, h]);
    }
    let mut inside = Vec::with_capacity(tiles.len());
    let mut outside = 0u64;
    for (el, t) in &tiles {
        let l = level_coord.map_or(0, |lc| at(t, lc) as usize);
        let [w, h] = lv[l];
        let (x, y) = (at(t, 0) as u64, at(t, 1) as u64);
        if x >= w.div_ceil(tw) || y >= h.div_ceil(th) {
            outside += 1;
            continue;
        }
        let of = |c: Option<usize>| c.map_or(0, |c| at(t, c) as u64);
        inside.push([*el, x, y, l as u64, of(tc), of(cc), of(zc)]);
    }
    let p = &rules.table("pixel_types")[e.pixel_type.to_string()];
    let data_type = p["dtype"].as_str().unwrap_or("uint8").to_string();
    let bytes = p["bytes"].as_u64().unwrap_or(1);
    let codec = rules.table("compressions")[e.compression.to_string()].as_str().unwrap_or("raw").to_string();
    let mut background = e.background.clone();
    background.resize(40, 0);
    // the tile file's header, as the image's source metadata records it (§6.1
    // <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#61-the-root>)
    let header = EtsSource {
        key: f.key.clone(), size: f.size, version: sis.version, coordinates: sis.coordinates, tiles: sis.tiles,
        ets_version: e.version, pixel_type: e.pixel_type, data_type: data_type.clone(), samples: e.channels,
        colorspace: e.colorspace, compression: e.compression, codec: codec.clone(), quality: e.quality,
        tile_width: e.tile_width, tile_height: e.tile_height, tile_depth: e.tile_depth,
        background: e.background.clone(), component_order: e.component_order,
        use_pyramid: e.use_pyramid, dimensions: e.dimensions, dimension_sizes: e.dimension_sizes.clone(),
    };
    Ok(Pyramid {
        key: f.key.clone(),
        header,
        bytes,
        samples: e.channels.max(0) as u64,
        bgr: e.component_order == 1 && e.compression == crate::formats::vsi::ets::RAW,
        tile: [tw, th],
        fill: fill_value(&data_type, &background),
        data_type,
        codec,
        levels: lv,
        sizes: Sizes { t: size_of(tc) as u64, c: size_of(cc) as u64, z: size_of(zc) as u64 },
        tiles: inside,
        tiles_outside: outside,
    })
}

/// The ranges of an uncompressed image's chunk (formats/vsi/spec.md §9.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#94-chunks>): its strips
/// (offset, length) in order, one range of the object `key` per run of contiguous strips.
pub fn runs(key: &str, strips: impl IntoIterator<Item = (u64, u64)>) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    for (o, n) in strips {
        match parts.last_mut() {
            Some(Part::Obj(_, po, pn)) if *po + *pn == o => *pn += n,
            _ => parts.push(Part::Obj(key.to_string(), o, n)),
        }
    }
    parts
}
