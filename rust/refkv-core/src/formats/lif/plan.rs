//! refkv's plan of a LIF, LOF or LIFEXT file's images, and of a LAS X project's (formats/lif/spec.md
//! §3 <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#3-placement>, §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#4-output> and §8.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#84-the-images>), made from the
//! parser's description alone (§9 <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#9-the-description>):
//! each image's checks (§7.3 <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#73-rejection>),
//! its data type, channels, axes, fields, bands, scales and units, where its data starts, and its
//! source metadata; of a project, the walk over its documents, which images it
//! presents, and the LOFs no image uses. These are decisions of refkv's convention, which the
//! description does not hold.

use crate::error::Error;

use crate::formats::lif::description::{Description, Document, File, Image, Lof, SetDescription};
use crate::formats::lif::{given, integer, item};
use crate::expr::V;
use crate::out::MAX_PAYLOAD;
use crate::limits::Limits;
use crate::rules::{self, Bound, flag, num, text};
use serde::Serialize;
use serde_json::{Map, Value as J, json};
use std::collections::{HashMap, HashSet};

/// The bytes of a band of rows (formats/lif/spec.md §3.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#34-rows-and-bands>).
const BAND: u64 = 1 << 24;

/// refkv's plan of a LIF, LOF or LIFEXT file: each image's layout and source metadata, the
/// series, and the file's version `V` (formats/lif/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#51-the-root>).
#[derive(Clone, Debug)]
pub struct Plan {
    pub images: Vec<ImagePlan>,
    pub series: u64,
    pub version: u64,
}

/// refkv's plan of a LAS X project: the images it presents, those it leaves out, the LOFs no
/// image uses (each one's key and size), the series and the LOFs' blocks.
#[derive(Clone, Debug)]
pub struct SetPlan {
    pub images: Vec<ImagePlan>,
    pub not_presented: Vec<NotPresented>,
    pub unused: Vec<(String, u64)>,
    pub series: u64,
    pub blocks: usize,
}

/// A document's image a project leaves out: the documents' names down to it, its key, and why,
/// as the root's source metadata records it.
#[derive(Clone, Debug, Serialize)]
pub struct NotPresented {
    pub path: Vec<Option<String>>,
    pub document: String,
    pub reason: String,
}

/// An image's plan (formats/lif/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#3-placement> and §4.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#43-image-arrays>): its name,
/// source metadata and array, its channels' colors and bits, its planes and bands, where its
/// data starts, its fields and their tiles, and its scales and units.
#[derive(Clone, Debug)]
pub struct ImagePlan {
    /// its element's `Name`, or of a project's image its document's
    pub name: Option<String>,
    /// its source metadata (formats/lif/spec.md §5.2
    /// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#52-the-images>), but a
    /// field's index and tile
    pub meta: Map<String, J>,
    pub data_type: &'static str,
    /// the bytes of a sample
    pub item: u64,
    pub interleaved: bool,
    pub axes: Vec<&'static str>,
    pub shape: Vec<u64>,
    pub chunk_shape: Vec<u64>,
    /// the channels' BytesInc, ascending, and each one's index in the XML
    pub offsets: Vec<u64>,
    pub order: Vec<usize>,
    /// each channel's color and bits, in `offsets`' order
    pub colors: Vec<&'static str>,
    pub resolution: Vec<u64>,
    /// (count, stride) of t and z (count 1 without the axis)
    pub t: (u64, u64),
    pub z: (u64, u64),
    pub rows: u64,
    pub row: u64,
    pub y_stride: u64,
    pub band: u64,
    /// where the image's data starts
    pub base: u64,
    /// the bytes of the block the image needs
    pub end: u64,
    /// the field dimensions' DimIDs, and each field's indexes and offset
    pub field_dims: Vec<u64>,
    pub fields: Vec<(Vec<u64>, u64)>,
    /// a mosaic's tiles' attributes, one for each field
    pub tiles: Vec<Map<String, J>>,
    /// the scale of each axis, as the OME metadata writes it (1 where none is known)
    pub scale: J,
    pub units: Map<String, J>,
    /// of a project's image, the element of the LOF that holds its block
    pub object: Option<u32>,
}

/// An attribute's decimal (whitespace trimmed), when finite.
fn decimal(v: Option<&str>) -> Option<f64> {
    crate::infra::xml::decimal_value(v?.trim_matches([' ', '\t', '\r', '\n']), false)
}

/// A unit symbol (conventions §5 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#5-units>):
/// its unit and, for a length, its size in meters.
fn unit(s: &str) -> Option<(&'static str, Option<f64>)> {
    Some(match s {
        "\u{b5}m" | "\u{3bc}m" | "um" => ("micrometer", Some(1e-6)),
        "nm" => ("nanometer", Some(1e-9)),
        "mm" => ("millimeter", Some(1e-3)),
        "cm" => ("centimeter", Some(1e-2)),
        "m" => ("meter", Some(1.0)),
        "\u{c5}" | "\u{212b}" => ("angstrom", Some(1e-10)),
        "pm" => ("picometer", Some(1e-12)),
        "in" => ("inch", Some(0.0254)),
        "ft" => ("foot", Some(0.3048)),
        "s" => ("second", None),
        "ms" => ("millisecond", None),
        "min" => ("minute", None),
        "h" => ("hour", None),
        _ => return None,
    })
}

/// A channel's color from its ChannelTag (1, 2, 3: red, green, blue) or its LUTName
/// (formats/lif/spec.md §4.3 <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#43-image-arrays>).
fn color(tag: Option<u64>, lut: Option<&str>) -> &'static str {
    match tag {
        Some(1) => return "FF0000",
        Some(2) => return "00FF00",
        Some(3) => return "0000FF",
        _ => {}
    }
    match lut.map(|l| l.to_ascii_lowercase()).as_deref() {
        Some("red") => "FF0000",
        Some("green") => "00FF00",
        Some("blue") => "0000FF",
        Some("cyan") => "00FFFF",
        Some("magenta") => "FF00FF",
        Some("yellow") => "FFFF00",
        _ => "FFFFFF",
    }
}

/// The source metadata of an image (formats/lif/spec.md §5.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#52-the-images>): the names down
/// to it, its parent block, attributes, `Memory`, dimensions and channels, as the XML writes them.
fn source_meta(im: &Image) -> Map<String, J> {
    let mut meta = Map::new();
    meta.insert("path".into(), json!(im.path));
    if let Some(parent) = &im.parent {
        meta.insert("parent".into(), J::String(parent.clone()));
    }
    meta.insert("attributes".into(), J::Object(im.attributes.clone()));
    if let Some(m) = &im.memory {
        meta.insert("memory".into(), J::Object(m.attributes.clone()));
    }
    meta.insert("dimensions".into(), J::Array(im.dimensions.iter().map(|d| J::Object(d.attributes.clone())).collect()));
    meta.insert("channels".into(), J::Array(im.channels.iter().map(|c| J::Object(c.attributes.clone())).collect()));
    meta
}

/// The `MemoryBlockID` an image's `Memory` names.
fn memory_block_id(im: &Image) -> Option<&str> {
    im.memory.as_ref().and_then(|m| m.memory_block_id.as_deref())
}

/// refkv's plan of a LIF, LOF or LIFEXT file's description: each image's layout and source
/// metadata (`images`), the series, and the file's version `V` (formats/lif/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#51-the-root>): its root's, or 2 of
/// an older writer's LOF, whose root has none and which is read as of version 2. Its budgets are
/// the caller's `limits` (the IR's, `crate::ir::Ir::limits`).
pub fn plan(description: &Description, limits: &Limits) -> crate::error::Res<Plan> {
    let (images, series) = images(description, 0, &rules::bound("lif", limits))?;
    Ok(Plan { images, series, version: description.version.unwrap_or(2) })
}

/// The images of a file's description, whose planes start `offset` bytes into their memory blocks'
/// data (a project's `Block`'s `Offset`; 0 of a file input), checked in document order against the
/// `rules` bound to the caller's limits; the series.
fn images(d: &Description, offset: u64, rules: &Bound) -> crate::error::Res<(Vec<ImagePlan>, u64)> {
    let lof = d.file == File::Lof;
    let size = d.size;
    let blocks = &d.blocks;
    let mut named: Vec<Option<usize>> = vec![None; blocks.len()];
    // the blocks of each ID, in the file's order (a null ID names no block)
    let mut by_id: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, b) in blocks.iter().enumerate() {
        if let Some(id) = b.id.as_deref() {
            by_id.entry(id).or_default().push(i);
        }
    }
    let mut out = Vec::new();
    let mut series = 0u64;
    for (k, im) in d.images.iter().enumerate() {
        let shown = im.name.clone().unwrap_or_default();
        let mut f = image(rules, k, &shown, im, lof, size)?;
        // a LOF's one block has no ID: its XML's MemoryBlockID, if it has one, names nothing
        let id = if lof { "of the LOF".to_string() } else { memory_block_id(im).unwrap_or_default().to_string() };
        let found: &[usize] = if lof { &[0] } else { by_id.get(id.as_str()).map_or(&[], Vec::as_slice) };
        let block = found.first().copied();
        let other = block.and_then(|b| named[b]);
        let held = block.map_or(0, |b| blocks[b].size);
        let need = f.end + offset as u128;
        rules.check(
            "memory",
            rules::env([
                ("k", num(k as f64)),
                ("name", text(&shown)),
                ("id", text(&id)),
                ("found", num(found.len() as f64)),
                ("other", other.map_or(V::Absent, |o| num(o as f64))),
                ("need", num(need as f64)),
                ("need_shown", text(&need.to_string())),
                ("held", num(held as f64)),
            ]),
        )?;
        let b = block.ok_or_else(|| Error::internal("no block"))?;
        named[b] = Some(k);
        f.place(blocks[b].data + offset);
        series += f.fields.len() as u64;
        rules.check("series", rules::env([("count", num(series as f64))]))?;
        out.push(image_plan(im, f, k));
    }
    Ok((out, series))
}

/// An image's checks and layout (formats/lif/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#3-placement>), of a file of `size`
/// bytes.
fn image(rules: &Bound, k: usize, name: &str, im: &Image, lof: bool, size: u64) -> crate::error::Res<Layout> {
    let base = |extra: Vec<(&'static str, V)>| {
        let mut v = rules::env([("k", num(k as f64)), ("name", text(name))]);
        for (a, b) in extra {
            v.insert(a, b);
        }
        v
    };
    rules.check(
        "image",
        base(vec![
            ("memory", flag(memory_block_id(im).is_some() || lof)),
            ("dimensions", num(im.dimensions.len() as f64)),
            ("channels", num(im.channels.len() as f64)),
        ]),
    )?;
    // (DimID, NumberOfElements, BytesInc)
    let mut dims: Vec<(u64, u64, u64)> = Vec::new();
    for (j, d) in im.dimensions.iter().enumerate() {
        rules.check(
            "dimension",
            base(vec![
                ("j", num(j as f64)),
                ("dim_id", given(&d.dim_id)),
                ("elements", given(&d.number_of_elements)),
                ("bytes_inc", given(&d.bytes_inc)),
                ("bit_inc", given(&d.bit_inc)),
            ]),
        )?;
        let int = |a: &Option<String>| integer(a.as_deref()).ok_or_else(|| Error::internal("a dimension's attribute is not an integer"));
        dims.push((int(&d.dim_id)?, int(&d.number_of_elements)?, int(&d.bytes_inc)?));
    }
    let mut channels: Vec<(u64, u64, u64)> = Vec::new(); // (DataType, item size, BytesInc)
    let mut resolutions = Vec::new();
    for (j, c) in im.channels.iter().enumerate() {
        rules.check(
            "channel",
            base(vec![
                ("j", num(j as f64)),
                ("data_type", given(&c.data_type)),
                ("resolution", given(&c.resolution)),
                ("bytes_inc", given(&c.bytes_inc)),
                ("bit_inc", given(&c.bit_inc)),
            ]),
        )?;
        let int = |a: &Option<String>| integer(a.as_deref()).ok_or_else(|| Error::internal("a channel's attribute is not an integer"));
        let (dt, res) = (int(&c.data_type)?, int(&c.resolution)?);
        channels.push((dt, item(res), int(&c.bytes_inc)?));
        resolutions.push(res);
    }
    let layout = Layout::of(rules, base(Vec::new()), &dims, &channels, &resolutions, im)?;
    // the references a run may make, refkv's budget `references` (project/refs.rs), which bound the
    // planes before they are listed: past it, the image is that budget's refusal
    let references = rules.limits().or("references", (1u64 << 22).saturating_add(size.saturating_mul(4)));
    if layout.planes > references as u128 {
        // the counts as the rules' messages show them (`rules::show`)
        let (planes, most) = (rules::show(&num(layout.planes as f64)), rules::show(&num(references as f64)));
        return Err(Error::over("references", format!("image {k} ({name}) has {planes} planes, more than the {most} references the file may have")));
    }
    Ok(layout)
}

/// An image's layout (formats/lif/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#3-placement>).
struct Layout {
    data_type: &'static str,
    item: u64,
    /// the channels' BytesInc, ascending, and each one's index in the XML
    offsets: Vec<u64>,
    order: Vec<usize>,
    interleaved: bool,
    axes: Vec<&'static str>,
    shape: Vec<u64>,
    chunk_shape: Vec<u64>,
    /// (count, stride) of t and z (count 1 without the axis)
    t: (u64, u64),
    z: (u64, u64),
    rows: u64,
    row: u64,
    y_stride: u64,
    band: u64,
    /// the field dimensions (index in the list, DimID, count, stride), and each field's
    /// indexes and offset
    field_dims: Vec<(usize, u64, u64, u64)>,
    fields: Vec<(Vec<u64>, u64)>,
    scale: Vec<J>,
    units: Map<String, J>,
    resolution: Vec<u64>,
    /// the bytes of the block the image needs
    end: u128,
    base: u64,
    /// the chunks of one row band: times, channels (1 when interleaved), depths and fields
    planes: u128,
}

impl Layout {
    fn of(rules: &Bound, mut env: rules::Vars<'static>, dims: &[(u64, u64, u64)], channels: &[(u64, u64, u64)],
          resolutions: &[u64], im: &Image) -> crate::error::Res<Layout> {
        let used: Vec<usize> = (0..dims.len()).filter(|&j| dims[j].1 > 1).collect();
        let x = used.iter().copied().find(|&j| dims[j].0 == 1).or_else(|| dims.iter().position(|d| d.0 == 1));
        let mut seen: HashMap<u64, usize> = HashMap::new();
        let repeated = used.iter().find_map(|&j| seen.insert(dims[j].0, j).map(|_| dims[j].0));
        let types: Vec<(u64, u64)> = {
            let mut v: Vec<(u64, u64)> = channels.iter().map(|c| (c.0, c.1)).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let (dt, item) = (channels[0].0, channels[0].1);
        let mut order: Vec<usize> = (0..channels.len()).collect();
        order.sort_by_key(|&j| (channels[j].2, j));
        let offsets: Vec<u64> = order.iter().map(|&j| channels[j].2).collect();
        let distinct = offsets.windows(2).all(|w| w[0] < w[1]);
        let m = channels.len() as u64;
        let sx = x.map_or(0, |j| dims[j].2);
        let nx = x.map_or(1, |j| dims[j].1);
        let interleaved = m > 1 && sx == m * item && offsets.iter().enumerate().all(|(j, &o)| o == j as u64 * item);
        let planar = sx == item;
        let y = used.iter().copied().find(|&j| dims[j].0 == 2);
        let (ny, sy) = y.map_or((1, 0), |j| (dims[j].1, dims[j].2));
        let row = nx.saturating_mul(sx);
        let rows_overlap = ny > 1 && sy < row;
        let find = |id: u64| used.iter().copied().find(|&j| dims[j].0 == id).map(|j| (dims[j].1, dims[j].2));
        let (t, z) = (find(4), find(3));
        let mut axes = Vec::new();
        let mut shape = Vec::new();
        let mut chunk = Vec::new();
        if let Some((n, _)) = t {
            axes.push("t");
            shape.push(n);
            chunk.push(1);
        }
        if m > 1 {
            axes.push("c");
            shape.push(m);
            chunk.push(if interleaved { m } else { 1 });
        }
        if let Some((n, _)) = z {
            axes.push("z");
            shape.push(n);
            chunk.push(1);
        }
        axes.extend(["y", "x"]);
        shape.extend([ny, nx]);
        chunk.extend([1, nx]);
        let biggest = shape.iter().copied().max().unwrap_or(1);
        let end: u128 = offsets.last().copied().unwrap_or(0) as u128
            + dims.iter().map(|d| (d.1.saturating_sub(1)) as u128 * d.2 as u128).sum::<u128>()
            + item as u128;
        let field_dims: Vec<(usize, u64, u64, u64)> =
            used.iter().copied().filter(|&j| !(1..=4).contains(&dims[j].0)).map(|j| (j, dims[j].0, dims[j].1, dims[j].2)).collect();
        // the counts are the XML's, and need few bytes of the block where the dimensions' samples
        // overlap (a BytesInc of 0, or a small one): a product of 2^128 or more stays at 2^128 - 1,
        // over both limits, where a plain one would wrap
        let field_count = field_dims.iter().fold(1u128, |n, d| n.saturating_mul(d.2 as u128));
        env.insert("x", flag(x.is_some()));
        env.insert("repeated", repeated.map_or(V::Absent, |r| num(r as f64)));
        env.insert("types", num(types.len() as f64));
        env.insert("distinct", flag(distinct));
        env.insert("offsets", text(&format!("{offsets:?}")));
        env.insert("x_bytes_inc", num(sx as f64));
        env.insert("arranged", flag(interleaved || planar));
        env.insert("rows_overlap", flag(rows_overlap));
        env.insert("row", num(row as f64));
        env.insert("y_bytes_inc", num(sy as f64));
        env.insert("extent", num(biggest as f64));
        env.insert("fields", num(field_count as f64));
        let chunked = if interleaved { 1 } else { m as u128 };
        let (times, depths) = (t.map_or(1, |p| p.0 as u128), z.map_or(1, |p| p.0 as u128));
        let planes = field_count.saturating_mul(chunked).saturating_mul(times).saturating_mul(depths);
        rules.check("layout", env)?;
        let data_type = match (dt, item) {
            (0, 1) => "uint8",
            (0, 2) => "uint16",
            (0, 4) => "uint32",
            (0, _) => "uint64",
            (_, 2) => "float16",
            (_, 4) => "float32",
            _ => "float64",
        };
        // scales and units (formats/lif/spec.md §4.3
        // <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#43-image-arrays>)
        let mut units = Map::new();
        let scale = axes
            .iter()
            .map(|&a| {
                let id = match a {
                    "t" => 4,
                    "z" => 3,
                    "y" => 2,
                    "x" => 1,
                    _ => return json!(1),
                };
                let Some(j) = used.iter().copied().find(|&j| dims[j].0 == id) else { return json!(1) };
                let d = &im.dimensions[j];
                let step = decimal(d.length.as_deref()).map(|l| (l / (dims[j].1 - 1) as f64).abs());
                let Some(step) = step.filter(|s| s.is_finite() && *s > 0.0) else { return json!(1) };
                match (unit(d.unit.as_deref().unwrap_or("")), a) {
                    (Some((_, Some(m))), "x" | "y" | "z") => {
                        let v = step * (m / 1e-6);
                        if !v.is_finite() || v <= 0.0 {
                            return json!(1);
                        }
                        units.insert(a.into(), json!("micrometer"));
                        json!(v)
                    }
                    (Some((u, None)), "t") => {
                        units.insert(a.into(), json!(u));
                        json!(step)
                    }
                    _ => json!(step),
                }
            })
            .collect();
        let mut resolution = vec![0; channels.len()];
        for (c, &j) in order.iter().enumerate() {
            resolution[c] = resolutions[j];
        }
        Ok(Layout {
            data_type,
            item,
            offsets,
            order,
            interleaved,
            axes,
            shape,
            chunk_shape: chunk,
            t: t.unwrap_or((1, 0)),
            z: z.unwrap_or((1, 0)),
            rows: ny,
            row,
            y_stride: if ny == 1 { row } else { sy },
            band: 1,
            field_dims,
            fields: Vec::new(),
            scale,
            units,
            resolution,
            end,
            base: 0,
            planes,
        })
    }

    /// The fields' offsets and the band height (formats/lif/spec.md §3.4
    /// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#34-rows-and-bands>), once
    /// the image is known to lie within its block, whose data starts at `base`.
    fn place(&mut self, base: u64) {
        self.base = base;
        let count: u64 = self.field_dims.iter().map(|d| d.2).product();
        self.fields = (0..count)
            .map(|f| {
                let mut rest = f;
                let mut idx = Vec::new();
                let mut off = 0;
                for d in &self.field_dims {
                    idx.push(rest % d.2);
                    off += rest % d.2 * d.3;
                    rest /= d.2;
                }
                (idx, off)
            })
            .collect();
        let (ny, row, sy) = (self.rows, self.row, self.y_stride);
        // the farthest plane: its last time, channel, depth and field
        let far = base
            + if self.interleaved { 0 } else { self.offsets.last().copied().unwrap_or(0) }
            + (self.t.0 - 1) * self.t.1
            + (self.z.0 - 1) * self.z.1
            + self.fields.last().map_or(0, |f| f.1);
        let most = (BAND / row.max(1)).clamp(1, ny);
        self.band = (1..=most)
            .rev()
            .find(|&b| ny % b == 0 && (sy == row || rows_payload(far + (ny - b) * sy, sy, row, b) <= MAX_PAYLOAD as u64))
            .unwrap_or(1);
        let n = self.chunk_shape.len();
        self.chunk_shape[n - 2] = self.band;
    }
}

/// The size of a varint (spec/zarrify.md §1.2
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>).
fn varint_size(v: u64) -> u64 {
    (64 - v.leading_zeros() as u64).div_ceil(7).max(1)
}

/// The reference payload of `count` ranges of `length` bytes, `stride` bytes apart from `start`
/// (each offset and length above 0, `stride` too), as `out::payload_size` gives it, counted by
/// the offsets' varint sizes rather than built.
fn rows_payload(start: u64, stride: u64, length: u64, count: u64) -> u64 {
    if count == 1 {
        return 2 + varint_size(start) + varint_size(length);
    }
    // each range a Concat entry: tag, its length (one byte), then 0x18 varint(o) 0x20 varint(n)
    let mut offsets = 0;
    let mut below = 0;
    for k in 1..=9u64 {
        let limit = 1u64 << (7 * k);
        let n = if start >= limit { 0 } else { count.min((limit - start).div_ceil(stride)) };
        offsets += (n - below) * k;
        below = n;
    }
    offsets += (count - below) * 10;
    count * (4 + varint_size(length)) + offsets
}

/// An image's plan: its source metadata and its layout, for the projection.
fn image_plan(im: &Image, f: Layout, k: usize) -> ImagePlan {
    // a mosaic's tiles: when its one field dimension is the mosaic's (DimID 10)
    let tiles: &[Map<String, J>] = match &im.tile_scan {
        Some(s) if f.field_dims.len() == 1 && f.field_dims[0].1 == 10 => &s.tiles,
        _ => &[],
    };
    let colors: Vec<&'static str> =
        f.order.iter().map(|&j| color(integer(im.channels[j].channel_tag.as_deref()), im.channels[j].lut_name.as_deref())).collect();
    let mut meta = Map::new();
    meta.insert("image".into(), json!(k));
    meta.extend(source_meta(im));
    if let Some(scan) = im.tile_scan.as_ref().filter(|_| !tiles.is_empty()) {
        meta.insert("tile_scan".into(), J::Object(scan.attributes.clone()));
    }
    ImagePlan {
        name: im.name.clone(),
        meta,
        data_type: f.data_type,
        item: f.item,
        interleaved: f.interleaved,
        axes: f.axes,
        shape: f.shape,
        chunk_shape: f.chunk_shape,
        offsets: f.offsets,
        order: f.order,
        colors,
        resolution: f.resolution,
        t: f.t,
        z: f.z,
        rows: f.rows,
        row: f.row,
        y_stride: f.y_stride,
        band: f.band,
        base: f.base,
        end: f.end as u64,
        field_dims: f.field_dims.iter().map(|d| d.1).collect(),
        fields: f.fields,
        tiles: tiles.to_vec(),
        scale: J::Array(f.scale),
        units: f.units,
        object: None,
    }
}

// ---- a LAS X project (formats/lif/spec.md §8
// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#8-las-x-documents>)

/// Why a document's image is not presented (formats/lif/spec.md §8.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#84-the-images>).
fn left_out(doc: &Document) -> String {
    let entries = &doc.entries;
    let Some(first) = entries.first() else {
        return "its Memory names no file".into();
    };
    let (file, tag) = (first.file.as_str(), first.tag.as_str());
    let suffix = file.rfind('.').map_or("", |k| &file[k..]).to_ascii_lowercase();
    let n = entries.len();
    let (s, verb) = if n == 1 { ("", "is") } else { ("s", "are") };
    format!("its {n} {tag}{s} of {suffix} file{s} {verb} not read: the profile presents one Block of a LOF")
}

/// refkv's plan of a LAS X project's description: each LOF's images and its `Block`'s checks,
/// then the walk over the documents, a document before those it names (formats/lif/spec.md §8.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#84-the-images>): the images it
/// presents (`images`), those it leaves out (`not_presented`), the LOFs no image uses (`unused`),
/// the series and the LOFs' blocks. Its budgets are the caller's `limits` (the IR's,
/// `crate::ir::Ir::limits`).
pub fn plan_set(d: &SetDescription, limits: &Limits) -> crate::error::Res<SetPlan> {
    let rules = rules::bound("lif", limits);
    let rules = &rules;
    let docs = d.documents.as_slice();
    let lofs = d.lofs.as_slice();
    // the `Block` that names a LOF: its document's one entry
    let block = |l: &Lof| docs[l.document].entries.first();
    // each LOF's images, checked as a file's, whose planes count from its Block's Offset
    let mut planned: Vec<Vec<ImagePlan>> = Vec::with_capacity(lofs.len());
    for l in lofs {
        let key = l.key.as_str();
        let offset = integer(block(l).and_then(|e| e.offset.as_deref())).unwrap_or(0);
        let (images, _) = images(&l.description, offset, rules).map_err(|e| e.context(|m| format!("the LOF {key:?}: {m}")))?;
        planned.push(images);
    }
    // each LOF against the Block that names it
    for (l, images) in lofs.iter().zip(&planned) {
        let doc = &docs[l.document];
        let e = block(l);
        let offset = integer(e.and_then(|e| e.offset.as_deref())).unwrap_or(0) as u128;
        let size = integer(e.and_then(|e| e.size.as_deref())).unwrap_or(0) as u128;
        let held = l.description.blocks.first().map_or(0, |b| b.size) as u128;
        let need = images.first().map_or(0, |im| im.end) as u128;
        let image = doc.image;
        rules.check(
            "block_fits",
            rules::env([
                ("document", text(&doc.key)),
                ("key", text(&l.key)),
                ("end", text(&(offset + size).to_string())),
                ("fits", flag(offset + size <= held)),
                ("held", text(&held.to_string())),
                ("size", text(&size.to_string())),
                ("need", text(&need.to_string())),
                ("covers", flag(!image || need <= size)),
            ]),
        )?;
    }
    let mut walk = Walk { rules, docs, lofs, planned, used: vec![false; lofs.len()], images: Vec::new(), not_presented: Vec::new(), series: 0 };
    let mut seen = HashSet::from([0usize]);
    let mut stack: Vec<(usize, usize)> = vec![(0, 0)];
    walk.visit(&stack)?;
    while let Some(top) = stack.last_mut() {
        let Some(r) = docs[top.0].references.get(top.1) else {
            stack.pop();
            continue;
        };
        top.1 += 1;
        let target = r.document;
        if !seen.insert(target) {
            continue;
        }
        if stack.len() as f64 >= crate::formats::lif::xlef::most_levels(rules) {
            return Err(crate::formats::lif::xlef::depth(rules));
        }
        stack.push((target, 0));
        walk.visit(&stack)?;
    }
    // the LOFs that no image's chunks reference, in the order they were found
    let listed = |key: &str| d.files.iter().position(|f| f == key).map_or(0, |i| i + 1);
    let mut unused: Vec<&Lof> = lofs.iter().zip(&walk.used).filter(|(_, u)| !**u).map(|(l, _)| l).collect();
    unused.sort_by_key(|l| listed(&l.key));
    let unused: Vec<(String, u64)> = unused.iter().map(|l| (l.key.clone(), l.size)).collect();
    let blocks: usize = lofs.iter().map(|l| l.description.blocks.len()).sum();
    Ok(SetPlan { images: walk.images, not_presented: walk.not_presented, unused, series: walk.series, blocks })
}

/// The walk over a project's documents.
struct Walk<'a> {
    rules: &'a Bound,
    docs: &'a [Document],
    lofs: &'a [Lof],
    /// each LOF's images, and whether an image of the output is its
    planned: Vec<Vec<ImagePlan>>,
    used: Vec<bool>,
    images: Vec<ImagePlan>,
    not_presented: Vec<NotPresented>,
    series: u64,
}

impl Walk<'_> {
    /// The document on the top of `stack`: its image's plan, or why it is not presented.
    fn visit(&mut self, stack: &[(usize, usize)]) -> crate::error::Res<()> {
        let d = stack.last().ok_or_else(|| Error::internal("no document"))?.0;
        let doc = &self.docs[d];
        if !doc.image {
            return Ok(());
        }
        let path: Vec<Option<String>> = stack.iter().map(|&(s, _)| self.docs[s].name.clone()).collect();
        let lof = doc.lof.filter(|&l| !self.used[l]);
        let Some(l) = lof else {
            self.not_presented.push(NotPresented { path, document: doc.key.clone(), reason: left_out(doc) });
            return Ok(());
        };
        self.used[l] = true;
        // a LOF's first image, which no other document presents (`used`)
        if self.planned[l].is_empty() {
            return Err(Error::internal("a presented LOF has no image"));
        }
        let mut image = self.planned[l].remove(0);
        let meta = &mut image.meta;
        meta.insert("image".into(), json!(self.images.len()));
        meta.insert("path".into(), json!(path));
        meta.insert("attributes".into(), J::Object(doc.attributes.clone()));
        if let Some(m) = &doc.memory {
            meta.insert("memory".into(), J::Object(m.clone()));
        }
        image.object = Some(self.lofs[l].object);
        image.name = doc.name.clone();
        self.series += image.fields.len() as u64;
        self.rules.check("series", rules::env([("count", num(self.series as f64))]))?;
        self.images.push(image);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::out::{payload_size, Part};

    #[test]
    fn rows_payload_is_the_references() {
        for (start, stride, length, count) in [(1, 9, 6, 1), (100, 9, 6, 50), (16000, 9, 6, 200), (73728, 9, 6, 8192), (1 << 40, 1 << 20, 3, 7), (5, 300, 200, 4096)] {
            let parts: Vec<Part> = (0..count).map(|r| Part::Src(start + r * stride, length)).collect();
            assert_eq!(rows_payload(start, stride, length, count), payload_size(&parts) as u64, "{start} {stride} {count}");
        }
    }
}
