//! refkv's plan of a DICOM file's image (formats/dicom/spec.md §3
//! <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#3-the-image> and §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#4-output>): the decisions of
//! refkv's convention, made from the parser's description of the file (§7.8
//! <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#78-the-description>) and nothing
//! else: whether it is a whole-slide image and how its tiles are arranged, the frames' axis, the
//! axes, shape and chunk shape, the data type, the scales and units, the omero window, how the
//! frames are referenced, and a JPEG's color transform. `admit` refuses the files refkv's output
//! cannot hold, and `parts_of` makes a frame's reference. The plan is public data, which the
//! convention's projection (`src/formats/dicom/project.rs`) reads; it belongs to refkv's
//! convention, not to the IR.

use crate::formats::dicom::description::{frame_ranges, Attributes, Description, Structure};
use crate::formats::dicom::sample_type;
use crate::project::data_type;
use crate::stored_type::Order;
use crate::out::{payload_size, Part};
use crate::limits::Limits;
use crate::rules::{self, flag, num};
use serde::Serialize;

/// SOI and the Adobe APP14 marker, without its last byte, the color transform
/// (formats/dicom/spec.md §7.5 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>).
pub const ADOBE: [u8; 17] = [0xFF, 0xD8, 0xFF, 0xEE, 0x00, 0x0E, 0x41, 0x64, 0x6F, 0x62, 0x65, 0x00, 0x64, 0x00, 0x00, 0x00, 0x00];
/// The last byte of the Adobe marker: the color transform (0 for RGB, 1 for YCbCr).
pub fn adobe_marker(photometric: &str) -> u8 {
    u8::from(photometric != "RGB")
}

/// A frame's reference parts: its ranges, the first made explicit about its color
/// transform when `adobe` gives it.
pub fn parts_of(ranges: &[(u64, u64)], adobe: Option<u8>) -> Vec<Part> {
    let mut parts: Vec<Part> = ranges.iter().map(|&(o, m)| Part::Src(o, m)).collect();
    if let (Some(t), Some(&(o, m))) = (adobe, ranges.first()) {
        let mut lit = ADOBE.to_vec();
        lit.push(t);
        parts[0] = Part::Src(o + 2, m - 2);
        parts.insert(0, Part::Lit(lit));
    }
    parts
}

/// The color transform of the Adobe marker an image's frames start with: a JPEG's of three samples.
fn adobe(d: &Description) -> Option<u8> {
    let a = &d.attributes;
    (d.compression == "jpeg" && a.samples_per_pixel.unwrap_or(1) == 3).then(|| adobe_marker(a.photometric_interpretation.as_deref().unwrap_or("")))
}

/// Refuses a file refkv's output cannot hold: one whose window is not finite (the `window` role),
/// or with a frame whose reference's payload is past the limit (`payload`), checked against the
/// rules bound to the caller's `limits` (the IR's, `crate::ir::Ir::limits`).
pub fn admit(d: &Description, limits: &Limits) -> crate::error::Res<()> {
    let r = rules::bound("dicom", limits);
    r.check("window", &mut rules::env([("finite", flag(window(&d.attributes).1))]))?;
    let Structure::Encapsulated { items, bounds, extended_offset_table, .. } = &d.pixel_data.structure else { return Ok(()) };
    let eot = extended_offset_table.as_ref().map(|e| &e.frames[..]);
    for (f, ranges) in frame_ranges(eot, items, bounds, frames(&d.attributes)).iter().enumerate() {
        let payload = payload_size(&parts_of(ranges, adobe(d)));
        r.check("payload", &mut rules::env([("f", num(f as f64)), ("payload", num(payload as f64))]))?;
    }
    Ok(())
}

/// The image's frames, 1 without a Number of Frames.
fn frames(a: &Attributes) -> u64 {
    a.frames().unwrap_or(1.0) as u64
}

/// An end of the omero window: the stored values' range's, an integer, or the VOI window's
/// mapped back through the rescale, a number.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum End {
    Integer(i64),
    Number(f64),
}

/// The omero window (§4 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#4-output>):
/// the stored values' range, and where it starts and ends.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Window {
    pub min: i64,
    pub max: i64,
    pub start: End,
    pub end: End,
}

/// The omero window of the image, from the attributes of a description, and whether its ends are
/// finite: the stored values' range, and, of one sample, the VOI window mapped back through the
/// rescale.
pub fn window(a: &Attributes) -> (Window, bool) {
    let (bits_stored, representation, spp) = (a.bits_stored.unwrap_or(0), a.pixel_representation.unwrap_or(0), a.samples_per_pixel.unwrap_or(0));
    let (low, high): (i64, i64) = if representation == 0 {
        (0, (1i64 << bits_stored) - 1)
    } else {
        (-(1i64 << (bits_stored - 1)), (1i64 << (bits_stored - 1)) - 1)
    };
    let mut finite = true;
    let mut window = Window { min: low, max: high, start: End::Integer(low), end: End::Integer(high) };
    if spp == 1 {
        let first = |v: &Option<Vec<Option<f64>>>| v.as_ref().map(|v| v.first().copied().flatten());
        if let (Some(Some(c)), Some(Some(w))) = (first(&a.window_center), first(&a.window_width)) {
            let k = first(&a.rescale_intercept).unwrap_or(Some(0.0));
            let s = first(&a.rescale_slope).unwrap_or(Some(1.0));
            if let (true, Some(k), Some(s)) = (w >= 1.0, k, s) {
                if s != 0.0 {
                    let (mut lo, mut hi) = ((c - w / 2.0 - k) / s, (c + w / 2.0 - k) / s);
                    if s < 0.0 {
                        std::mem::swap(&mut lo, &mut hi);
                    }
                    finite = lo.is_finite() && hi.is_finite();
                    window.start = End::Number(lo);
                    window.end = End::Number(hi);
                }
            }
        }
    }
    (window, finite)
}

/// How the frames are referenced: native frames, an Extended Offset Table's, or fragments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    Native,
    Eot,
    Fragments,
}

/// refkv's plan of the image a description describes: `whole_slide`, and its `across`, the tiles
/// of a row; `frame_axis`; `axes`, `shape` and `chunk_shape`; `data_type`; `scale` and `units`
/// (each axis's that has one, in the axes' order); `window`; `count`, the stored elements the
/// chunks reference; `planar`, whether a native frame's samples are planes; `layout`, how the
/// frames are referenced, and `bounds`, the fragments of each frame; and `adobe`, the color
/// transform of a JPEG frame of three samples.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plan {
    pub whole_slide: bool,
    pub across: u64,
    pub frame_axis: &'static str,
    pub axes: Vec<&'static str>,
    pub shape: Vec<u64>,
    pub chunk_shape: Vec<u64>,
    pub data_type: String,
    pub scale: Vec<f64>,
    pub units: Vec<(&'static str, &'static str)>,
    pub window: Window,
    pub count: u64,
    pub planar: bool,
    pub layout: Layout,
    pub bounds: Vec<u64>,
    pub adobe: Option<u8>,
}

/// The data type of samples of `bits` bits, Bits Allocated, signed where `signed`: their stored
/// type's (`dicom::sample_type`, whose byte order the data type does not name), but `bool` for 1
/// bit, the convention's own choice, which `packbits` unpacks (formats/dicom/spec.md §4
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#4-output>).
pub fn data_type_of(bits: u64, signed: bool) -> String {
    if bits == 1 {
        return "bool".into();
    }
    let zarr = sample_type(bits, signed, Order::Little).and_then(|t| data_type::of(&t).ok()).map(data_type::Dtype::take_zarr);
    // a size the profile's rules refuse: its own name, rather than another size's
    zarr.as_ref().and_then(serde_json::Value::as_str).map_or_else(|| format!("{}int{bits}", if signed { "" } else { "u" }), str::to_string)
}

/// refkv's plan of the image the description `d` describes.
pub fn plan(d: &Description) -> Plan {
    let a = &d.attributes;
    let (spp, rows, columns) = (a.samples_per_pixel.unwrap_or(1), a.rows.unwrap_or(0), a.columns.unwrap_or(0));
    let bits_allocated = a.bits_allocated.unwrap_or(8);
    let n = frames(a);
    let codec = d.compression;
    let native = codec == "native";

    // formats/dicom/spec.md §3 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#3-the-image>
    let whole_slide = a.sop_class_uid.as_deref() == crate::formats::dicom::rules().table("whole_slide").as_str();
    let (width, height, across) = match (whole_slide, a.total_pixel_matrix_columns, a.total_pixel_matrix_rows) {
        (true, Some(w), Some(h)) => (w, h, w.div_ceil(columns.max(1))),
        _ => (columns, rows, 1),
    };

    // formats/dicom/spec.md §4 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#4-output>
    let pointer = a.frame_increment_pointer.as_deref();
    let fa = if matches!(pointer, Some("00181063" | "00181065")) { "t" } else { "z" };
    let mut axes = Vec::new();
    if spp == 3 {
        axes.push("c");
    }
    if !whole_slide && n > 1 {
        axes.push(fa);
    }
    axes.extend(["y", "x"]);
    let spacing = a.pixel_spacing.as_ref();
    let usable = spacing.is_some_and(|s| s.len() == 2 && s.iter().all(|x| x.is_some_and(|x| x > 0.0)));
    let first = |v: &Option<Vec<Option<f64>>>| v.as_ref().and_then(|b| b.first().copied().flatten()).filter(|x| *x > 0.0);
    let step = first(&a.spacing_between_slices);
    let period = if pointer == Some("00181063") { first(&a.frame_time).map(|x| x / 1000.0) } else { None };
    let scale_of = |x: &str| -> f64 {
        match x {
            "z" => step.unwrap_or(1.0),
            "t" => period.unwrap_or(1.0),
            "y" if usable => spacing.unwrap()[0].unwrap(),
            "x" if usable => spacing.unwrap()[1].unwrap(),
            _ => 1.0,
        }
    };
    let scale: Vec<f64> = axes.iter().map(|x| scale_of(x)).collect();
    let mut units = Vec::new();
    for &x in &axes {
        let u = match x {
            "z" if step.is_some() => "millimeter",
            "t" if period.is_some() => "second",
            "y" | "x" if usable => "millimeter",
            _ => continue,
        };
        units.push((x, u));
    }
    let (window, _) = window(a);

    // the stored elements: native frames, or every 1-bit frame together, or encapsulated frames
    let structure = &d.pixel_data.structure;
    let count = match structure {
        Structure::Native { stored, .. } if native => *stored,
        _ => n,
    };
    let planar = native && spp == 3 && a.planar_configuration == Some(1);
    let frames_per_chunk = if count == 1 { n } else { 1 };
    let shape: Vec<u64> = axes.iter().map(|x| match *x { "c" => 3, "y" => height, "x" => width, _ => n }).collect();
    let chunk: Vec<u64> = axes.iter().map(|x| match *x { "c" => if planar { 1 } else { 3 }, "y" => rows, "x" => columns, _ => frames_per_chunk }).collect();
    let data_type = data_type_of(bits_allocated, a.pixel_representation == Some(1));
    let (layout, bounds) = match structure {
        _ if native => (Layout::Native, Vec::new()),
        Structure::Encapsulated { extended_offset_table: Some(_), bounds, .. } => (Layout::Eot, bounds.clone()),
        Structure::Encapsulated { bounds, .. } => (Layout::Fragments, bounds.clone()),
        Structure::Native { .. } => (Layout::Fragments, Vec::new()),
    };
    Plan {
        whole_slide, across, frame_axis: fa,
        axes, shape, chunk_shape: chunk, data_type,
        scale, units, window,
        count, planar, layout, bounds,
        adobe: adobe(d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::dicom::description::{Elements, Eot, PixelData};

    /// Samples take their stored type's data type, but 1-bit ones are the convention's `bool`.
    #[test]
    fn samples_take_their_stored_types_data_type() {
        let names = [(1, false), (8, false), (8, true), (16, false), (16, true), (32, false), (32, true)].map(|(b, s)| data_type_of(b, s));
        assert_eq!(names, ["bool", "uint8", "int8", "uint16", "int16", "uint32", "int32"]);
    }

    /// A size the rules refuse keeps its own name rather than reading as another size's type: one
    /// no Zarr data type has fails where it is written, and one Zarr has names what the file declares.
    #[test]
    fn samples_of_a_size_the_rules_refuse_keep_their_own_name() {
        assert_eq!([data_type_of(12, false), data_type_of(64, true)], ["uint12", "int64"]);
    }

    /// An image of one JPEG frame of three samples, in `fragments` fragments.
    fn jpeg(fragments: u64, attributes: Attributes) -> Description {
        let items = (0..=fragments).map(|k| (100 + 20 * k, 108 + 20 * k, if k == 0 { 0 } else { 12 })).collect();
        Description {
            transfer_syntax: "1.2.840.10008.1.2.4.50".into(),
            explicit: true,
            little: true,
            compression: "jpeg",
            attributes: Attributes {
                samples_per_pixel: Some(3), photometric_interpretation: Some("YBR_FULL_422".into()),
                bits_stored: Some(8), pixel_representation: Some(0), ..attributes
            },
            palette: None,
            pixel_data: PixelData {
                vr: None, offset: 100, length: u32::MAX, end: 128 + 20 * fragments, encapsulated: true,
                structure: Structure::Encapsulated { items, offset_table: false, bounds: vec![0, fragments], delimiter: None, extended_offset_table: None },
            },
            elements: Elements { pixel_data: 0, palette_tables: None, nested: None },
            dicom_json: Default::default(),
            trailing: None,
        }
    }

    /// The most fragments of `jpeg`'s frame whose reference fits.
    const MOST: u64 = 8_288;

    /// Frames whose references fit: in as many fragments as fit, by an Extended Offset Table
    /// (whose one range fits, whatever its items), and native.
    #[test]
    fn a_frame_whose_reference_fits_is_admitted() {
        let mut table = jpeg(MOST + 1, Attributes::default());
        if let Structure::Encapsulated { extended_offset_table, .. } = &mut table.pixel_data.structure {
            *extended_offset_table = Some(Eot { frames: vec![(128, 12)], headers: true, skips: false });
        }
        let mut native = jpeg(1, Attributes::default());
        native.compression = "native";
        native.pixel_data.structure = Structure::Native { frame_size: 12, stored: 1, extra: None };
        for d in [jpeg(1, Attributes::default()), jpeg(MOST, Attributes::default()), table, native] {
            assert_eq!(admit(&d, &Limits::default()), Ok(()));
        }
    }

    #[test]
    fn a_frame_of_too_many_fragments_is_refused() {
        assert_eq!(
            admit(&jpeg(MOST + 1, Attributes::default()), &Limits::default()),
            Err(crate::error::Error::rejected("frame 0's reference payload exceeds 65519 bytes")),
        );
    }

    #[test]
    fn a_window_that_is_not_finite_is_refused() {
        let one = |x| Some(vec![Some(x)]);
        let mut d = jpeg(2, Attributes {
            window_center: one(1e300), window_width: one(1e300), rescale_slope: one(1e-300), ..Default::default()
        });
        d.attributes.samples_per_pixel = Some(1);
        assert_eq!(admit(&d, &Limits::default()), Err(crate::error::Error::rejected("the VOI window is not finite")));
    }
}
