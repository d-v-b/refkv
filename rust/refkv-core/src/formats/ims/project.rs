//! The IMS image projection (formats/ims/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#4-output>) from a valid IR: one
//! image at the root, an array per resolution level, each chunk the IR's data element of the
//! dataset's chunk (formats/ims/spec.md §7.8
//! <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#78-chunk-references>), made from
//! the parser's description of the file (§7.10
//! <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#710-the-description>) through
//! refkv's plan of it (`plan`).

use crate::error::Error;

use super::{along, key};
use crate::formats::ims::description::{Channel, Datatype, Description};
use crate::formats::hdf5;
use crate::ir::Ir;
use crate::formats::ims::{decimals, integer, own, timestamp, unit_rgb, WS};
use crate::out::{array_json, image_ome, omero_channel, omero_json, omero_window, root_json, Out, Part};
use crate::project::refs::Refs;
use crate::expr::V;
use crate::rules::{self, flag, num};
use serde_json::{json, Map, Value as J};
use std::collections::HashMap;

/// A level's image size (z, y, x), chunk shape and filters, as the description gives them.
type Level = ([u64; 3], [u64; 3], Vec<u64>);

/// The length unit of a `Unit` text (conventions §5
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#5-units>).
fn length_unit(s: &str) -> Option<&'static str> {
    Some(match s {
        "\u{b5}m" | "\u{3bc}m" | "um" => "micrometer",
        "nm" => "nanometer",
        "mm" => "millimeter",
        "cm" => "centimeter",
        "m" => "meter",
        "\u{c5}" | "\u{212b}" => "angstrom",
        "pm" => "picometer",
        "in" => "inch",
        "ft" => "foot",
        _ => return None,
    })
}

/// A JSON number: an integer when it is one (as Python writes an int), else a float.
fn jf(x: f64) -> J {
    json!(x)
}

/// The (Zarr data type, byte order or None for one byte, integer range) of the description's
/// datatype (formats/ims/spec.md §2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#22-the-imaris-layout>).
fn data_type(dt: Option<&Datatype>) -> (String, Option<String>, Option<(i64, i64)>) {
    let bits = 8 * dt.map_or(0, |d| d.size);
    let order = dt.and_then(|d| d.byte_order).unwrap_or("little").to_string();
    if dt.map_or(0, |d| d.class) != 0 {
        return ("float32".into(), Some(order), None);
    }
    let o = (bits > 8).then_some(order);
    if dt.is_some_and(|d| d.signed) {
        (format!("int{bits}"), o, Some((-(1i64 << (bits - 1)), (1i64 << (bits - 1)) - 1)))
    } else {
        (format!("uint{bits}"), o, Some((0, (1i64 << bits) - 1)))
    }
}

/// The finite numbers of `v`: the description's JSON writes no other.
fn finite(v: &[f64]) -> Vec<f64> {
    v.iter().copied().filter(|x| x.is_finite()).collect()
}

/// A channel's omero color (formats/ims/spec.md §4
/// <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#4-output>): the base color, or
/// the color table's top entry first when `ColorMode` is `TableColor`, else `FFFFFF`. A table
/// read from a dataset of more than `max_table` bytes has no table color.
fn color(ch: &Channel, max_table: u64) -> String {
    let base = ch.color.as_ref().and_then(|c| unit_rgb(Some(&finite(c))));
    let table_first = ch.color_mode.as_deref().is_some_and(|m| m.trim_matches(WS) == "TableColor");
    if base.is_some() && !table_first {
        return base.unwrap();
    }
    let text = ch.color_table.as_deref().filter(|_| ch.color_table_size.is_none_or(|n| n <= max_table));
    let table = integer(ch.color_table_length.as_deref()).and_then(|l| decimals(text, 3 * l));
    let top = table.as_ref().and_then(|t| unit_rgb(Some(&t[t.len() - 3..])));
    top.or(base).unwrap_or_else(|| "FFFFFF".into())
}

/// A level's array: its shape, chunk shape and codecs along the image's axes, and its image size
/// (z, y, x), chunk shape (z, y, x), and `trim`, the bytes of a chunk's Fletcher32 checksum.
#[derive(Clone, Debug)]
pub struct LevelArray {
    pub shape: Vec<u64>,
    pub chunks: Vec<u64>,
    pub codecs: Vec<J>,
    pub sizes: [u64; 3],
    pub chunk: [u64; 3],
    pub trim: u64,
}

/// refkv's plan of the image (formats/ims/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#3-metadata>, §4
/// <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#4-output>), from the description
/// alone: the axes, and the OME-NGFF units, scales, name, translations and omero channels as the
/// image's metadata writes them; the data type; each level's array; and the summary.
#[derive(Clone, Debug)]
pub struct Plan {
    pub axes: Vec<&'static str>,
    pub units: Map<String, J>,
    pub scales: Vec<J>,
    pub name: Option<String>,
    pub translations: Option<Vec<J>>,
    pub omero: Option<J>,
    pub dtype: String,
    pub arrays: Vec<LevelArray>,
    pub summary: J,
}

/// Whether a dataset's filters are among the pipelines the profile presents (formats/ims/spec.md §2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#22-the-imaris-layout>): shuffle if
/// any, then deflate or LZ4 if any, then Fletcher32 if any.
fn pipeline_ok(filters: &[u64]) -> bool {
    let mut rest = filters;
    if rest.first() == Some(&hdf5::SHUFFLE) {
        rest = &rest[1..];
    }
    if matches!(rest.first(), Some(&hdf5::DEFLATE | &hdf5::LZ4)) {
        rest = &rest[1..];
    }
    if rest.first() == Some(&hdf5::FLETCHER32) {
        rest = &rest[1..];
    }
    rest.is_empty()
}

/// Whether two datasets have one data type: class, size and sign, and byte order of more than one
/// byte.
fn same_type(a: &Datatype, b: &Datatype) -> bool {
    a.class == b.class && a.size == b.size && a.signed == b.signed && (b.size == 1 || a.byte_order == b.byte_order)
}

/// Refuses a file refkv's output cannot hold, whose parse the IR describes (formats/ims/spec.md §2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#22-the-imaris-layout>, §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#3-metadata>, §4
/// <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#4-output>): a dataset whose data type
/// the plan names no Zarr data type for, or whose filters are not a pipeline it presents; datasets
/// of different data types, or of one level that differ in size, chunk shape or filters, which one
/// array per level cannot hold; a chunk whose filter mask is not 0, which one codec chain cannot
/// decode; a level of more than one z plane where level 0 has one, which the
/// levels' one z axis cannot hold; and an extent that is not finite, which gives no scale.
/// Its rules are bound to the caller's `limits` (those the parse kept, `crate::ir::Ir::limits`).
pub fn admit(d: &Description, limits: &crate::limits::Limits) -> crate::error::Res<()> {
    let rules = crate::rules::bound("ims", limits);
    for data in &d.data {
        let dt = &data.datatype;
        let level = d.levels.get(data.level).ok_or_else(|| Error::internal(format!("a dataset of level {} past the levels", data.level)))?;
        rules.check("data_type", rules::env([("class", num(dt.class)), ("size", num(dt.size as f64))]))?;
        let filters = V::List(data.filters.iter().map(|&f| V::Num(f as f64)).collect());
        let same_level = (data.image_size, data.chunk, &data.filters) == (level.image_size, level.chunk, &level.filters);
        rules.check(
            "dataset",
            rules::env([
                ("level", num(data.level as f64)),
                ("filters", filters),
                ("pipeline", flag(pipeline_ok(&data.filters))),
                ("same_type", flag(d.datatype.as_ref().is_none_or(|first| same_type(first, dt)))),
                ("same_level", flag(same_level)),
                ("masked", num(data.masked as f64)),
            ]),
        )?;
    }
    let z0 = d.levels.first().map_or(1, |l| l.image_size[0]);
    let most = d.levels.iter().map(|l| l.image_size[0]).max().unwrap_or(1);
    rules.check("z_levels", rules::env([("z0", num(z0 as f64)), ("most", num(most as f64))]))?;
    let image = &d.info.image;
    for i in 0..3 {
        // as the description's JSON gives them: a number that is not finite is none
        if let (Some(lo), Some(hi)) = (image.ext_min[i].filter(|x| x.is_finite()), image.ext_max[i].filter(|x| x.is_finite())) {
            rules.check("extent", rules::env([("i", num(i as f64)), ("finite", flag((hi - lo).is_finite()))]))?;
        }
    }
    Ok(())
}

/// refkv's plan of the image `d` describes, under the caller's `limits` (those the parse kept,
/// `crate::ir::Ir::limits`).
pub fn plan(d: &Description, limits: &crate::limits::Limits) -> Plan {
    let rules = crate::rules::bound("ims", limits);
    let max_name = rules.limit("max_name") as usize;
    let level_info: Vec<Level> = d.levels.iter().map(|l| (l.image_size, l.chunk, l.filters.clone())).collect();
    let (levels, times, channels) = (level_info.len() as u64, d.times, d.channels);
    let data_type = data_type(d.datatype.as_ref());
    let info = &d.info;
    let image = &info.image;
    let ext = |min: bool, i: usize| if min { image.ext_min[i] } else { image.ext_max[i] }.filter(|x| x.is_finite());
    let name = image.name.as_deref().filter(|s| !s.is_empty() && s.len() <= max_name);
    // the channels' labels and colors, which refkv's convention presents for at most `max_omero`
    // channels: past them, none
    let presented = channels <= rules.limit("max_omero") as u64;
    let chs: &[Channel] = if presented { &info.channels } else { &[] };
    let max_table = rules.limit("max_color_table") as u64;
    let labels: Vec<String> = chs.iter().enumerate().map(|(c, ch)| match ch.name.as_deref() {
        Some(l) if !l.is_empty() && l.len() <= max_name => l.to_string(),
        _ => format!("Channel {c}"),
    }).collect();
    let mut period = None;
    if times > 1 {
        let tp = info.time_points.as_ref();
        if let (Some(f), Some(l)) = (timestamp(tp.and_then(|t| t.first.as_deref())), timestamp(tp.and_then(|t| t.last.as_deref()))) {
            let elapsed = (l.0 - f.0) as f64 + (l.1 - f.1);
            if elapsed > 0.0 {
                period = Some(elapsed / (times - 1) as f64);
            }
        }
    }

    let z0 = level_info.first().map_or(1, |i| i.0[0]);
    let has_z = z0 > 1 || level_info.iter().any(|i| i.1[0] > 1);
    let mut axes: Vec<&'static str> = Vec::new();
    if times > 1 {
        axes.push("t");
    }
    if channels > 1 {
        axes.push("c");
    }
    if has_z {
        axes.push("z");
    }
    axes.extend(["y", "x"]);
    let unit = match image.unit.as_deref() {
        None | Some("") => Some("micrometer"),
        Some(u) => length_unit(u),
    };
    let mut extent: HashMap<&str, f64> = HashMap::new();
    for (axis, i) in [("x", 0usize), ("y", 1), ("z", 2)] {
        if let (Some(lo), Some(hi)) = (ext(true, i), ext(false, i)) {
            let e = hi - lo;
            if e > 0.0 {
                extent.insert(axis, e);
            }
        }
    }
    let spatial: Vec<&str> = axes.iter().copied().filter(|a| matches!(*a, "z" | "y" | "x")).collect();
    let mut units = Map::new();
    units.insert("t".into(), period.map_or(J::Null, |_| json!("second")));
    for a in &spatial {
        units.insert((*a).into(), if extent.contains_key(a) { unit.map_or(J::Null, |u| json!(u)) } else { J::Null });
    }
    let mut scales = Vec::new();
    let mut arrays = Vec::new();
    for (sizes, chunk, filters) in &level_info {
        let along = |a: &str| match a {
            "z" => sizes[0],
            "y" => sizes[1],
            _ => sizes[2],
        };
        scales.push(J::Array(axes.iter().map(|a| match *a {
            "t" => period.map_or(json!(1), jf),
            "c" => json!(1),
            a => extent.get(a).map_or(json!(1), |e| jf(e / along(a) as f64)),
        }).collect()));
        let shape: Vec<u64> = axes.iter().map(|a| match *a {
            "t" => times,
            "c" => channels,
            a => along(a),
        }).collect();
        let chunks: Vec<u64> = axes.iter().map(|a| match *a {
            "t" | "c" => 1,
            "z" => chunk[0],
            "y" => chunk[1],
            _ => chunk[2],
        }).collect();
        let mut codecs = vec![match &data_type.1 {
            Some(e) => json!({"name": "bytes", "configuration": {"endian": e}}),
            None => json!({"name": "bytes"}),
        }];
        let item = data_type.1.as_ref().map_or(1, |_| if data_type.0.ends_with("16") { 2 } else { 4 });
        for f in filters {
            match *f {
                hdf5::SHUFFLE => codecs.push(json!({"name": "numcodecs.shuffle", "configuration": {"elementsize": item}})),
                hdf5::DEFLATE => codecs.push(json!({"name": "numcodecs.zlib", "configuration": {"level": 1}})),
                hdf5::LZ4 => codecs.push(json!({"name": "imagecodecs_lz4h5"})),
                _ => {}
            }
        }
        let trim = if filters.contains(&hdf5::FLETCHER32) { hdf5::CHECKSUM } else { 0 };
        arrays.push(LevelArray { shape, chunks, codecs, sizes: *sizes, chunk: *chunk, trim });
    }
    let translations = if spatial.iter().all(|a| extent.contains_key(a)) {
        let t: Vec<J> = axes.iter().map(|a| match *a {
            "x" => jf(ext(true, 0).unwrap_or(0.0)),
            "y" => jf(ext(true, 1).unwrap_or(0.0)),
            "z" => jf(ext(true, 2).unwrap_or(0.0)),
            _ => json!(0),
        }).collect();
        Some(vec![J::Array(t); levels as usize])
    } else {
        None
    };
    let mut omero = None;
    if presented {
        let mut out = Vec::new();
        for (k, label) in labels.iter().enumerate() {
            let rng = chs[k].color_range.as_deref().map(finite);
            let window = match (data_type.2, rng) {
                (Some((lo, hi)), Some(r)) => Some(omero_window(json!(lo), json!(hi), jf(r[0]), jf(r[1]))),
                (Some((lo, hi)), None) => Some(omero_window(json!(lo), json!(hi), json!(lo), json!(hi))),
                (None, Some(r)) => Some(omero_window(jf(r[0]), jf(r[1]), jf(r[0]), jf(r[1]))),
                (None, None) => None,
            };
            out.push(omero_channel(label, color(&chs[k], max_table).as_str(), window.as_ref()));
        }
        omero = Some(omero_json(out));
    }
    let first = level_info.first().cloned().unwrap_or(([1, 1, 1], [1, 1, 1], Vec::new()));
    let summary = json!({
        "levels": levels,
        "sizes": {"t": times, "c": channels, "z": first.0[0], "y": first.0[1], "x": first.0[2]},
        "dataType": data_type.0,
        "chunkShape": first.1,
        "compressed": level_info.iter().map(|i| !i.2.is_empty()).collect::<Vec<_>>(),
        "channels": labels,
    });
    Plan { axes, units, scales, name: name.map(str::to_string), translations, omero, dtype: data_type.0, arrays, summary }
}

/// The output of the file `description` describes, through refkv's plan of it, `planned`.
pub fn project(ir: &Ir, description: &Description, planned: Plan, url: &str) -> crate::error::Res<Out> {
    let axes = &planned.axes;
    let name = planned.name.as_ref().map_or(J::Null, |n| json!(n));
    let mut ome = image_ome(axes, &planned.units, &planned.scales, Some(&name), planned.translations.as_deref())?;
    if let Some(omero) = &planned.omero {
        ome["omero"] = omero.clone();
    }
    let mut out = Out::new(url);
    out.json("zarr.json", &root_json(ome, "ims", url, None));
    let dtype = planned.dtype.as_str();
    for (r, a) in planned.arrays.iter().enumerate() {
        out.json(&format!("{r}/zarr.json"), &array_json(&a.shape, dtype, json!(a.chunks), J::Array(a.codecs.clone()), axes));
    }
    let mut refs = Refs::new(ir, out);
    let arrays = &planned.arrays;
    let mut count = 0u64;
    for im in &description.data {
        let (r, t, c) = (im.level as u64, im.time as u64, im.channel as u64);
        let Some(el) = im.chunks else { continue };
        let grid = &im.grid;
        let level = arrays.get(r as usize).ok_or_else(|| Error::internal("no level"))?;
        let (sizes, chunk) = (&level.sizes, &level.chunk);
        let mut members = ir.members(el);
        members.sort_unstable();
        for (idx, start, length, form) in members {
            if form == u32::MAX {
                return Err(Error::internal("a chunk without a form"));
            }
            let coords = hdf5::unravel(idx as u128, grid);
            if (0..3).any(|i| coords[i] as u128 * chunk[i] as u128 >= sizes[i] as u128) {
                continue; // padding, wholly outside the image
            }
            let k = key(&format!("{r}/c/"), axes.iter().map(|a| along(a, [t, c, coords[0], coords[1], coords[2]])));
            // a Fletcher32 checksum, the chunk's last bytes, is left out (formats/ims/spec.md §7.8
            // <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#78-chunk-references>)
            let trim = level.trim;
            let parts = (trim > 0).then(|| vec![Part::Src(start, length.saturating_sub(trim))]);
            match parts {
                Some(parts) => refs.chunk(k, parts)?,
                None => refs.element(k, start, length, form)?,
            }
            count += 1;
        }
    }
    let mut out = refs.out;
    let mut summary = planned.summary;
    summary["chunks"] = json!(count);
    out.summary = summary;
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = crate::formats::hdf5::description::Description;
    type Plan = Plan;
    fn plan(&self, ir: &Ir, description: &Self::Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        let d = own(description)?;
        admit(d, ir.limits())?;
        Ok(plan(d, ir.limits()))
    }
    fn admit(&self, ir: &Ir, description: &Self::Description, _: &crate::out::Chunking) -> crate::error::Res<()> {
        admit(own(description)?, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &Self::Description, url: &str, _copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, own(description)?, plan, url)
    }
    fn gives_ome_image(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipelines_are_shuffle_then_a_compressor_then_a_checksum() {
        for good in [&[][..], &[1], &[2], &[3], &[32004], &[2, 1], &[2, 32004], &[1, 3], &[32004, 3], &[2, 1, 3], &[2, 32004, 3]] {
            assert!(pipeline_ok(good), "{good:?}");
        }
        for bad in [&[32001][..], &[1, 2], &[3, 1], &[1, 32004], &[2, 2], &[1, 1]] {
            assert!(!pipeline_ok(bad), "{bad:?}");
        }
    }

    /// An image of one level and no datasets whose x extent runs from `lo` to `hi`.
    fn extent(lo: f64, hi: f64) -> Description {
        use crate::formats::ims::description::{Image, Info, Level};
        let image = Image { ext_min: [Some(lo), None, None], ext_max: [Some(hi), None, None], unit: None, name: None };
        Description {
            levels: vec![Level { image_size: [1, 2, 2], chunk: [1, 2, 2], filters: Vec::new() }],
            datatype: None,
            times: 1,
            channels: 1,
            info: Info { image, channels: Vec::new(), time_points: None },
            data: Vec::new(),
            objects: 0,
        }
    }

    /// refkv's convention refuses an extent that is infinite (formats/ims/spec.md §7.7
    /// <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#77-rejection>): ExtMax − ExtMin
    /// past binary64, of two finite numbers.
    #[test]
    fn an_infinite_extent_is_refused() {
        assert!(admit(&extent(-3.0, 5.0), &crate::limits::Limits::default()).is_ok());
        let m = admit(&extent(-1e308, 1e308), &crate::limits::Limits::default()).unwrap_err().to_string();
        assert_eq!(m, "ExtMax0 - ExtMin0 is not finite");
    }

    #[test]
    fn length_units() {
        assert_eq!(length_unit("\u{3bc}m"), Some("micrometer"));
        assert_eq!(length_unit("s"), None);
    }
}
