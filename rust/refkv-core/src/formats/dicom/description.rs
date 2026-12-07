//! The DICOM profile's description of a file (formats/dicom/spec.md §7.8
//! <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#78-the-description>): its
//! transfer syntax, the attributes the profile reads of the image as it reads them, a palette's
//! tables, the pixel data's structure, the elements that key the stored arrays, the file in the
//! DICOM JSON Model, and its trailing bytes. refkv's plan (`plan.rs`) and projection
//! (`project.rs`) read it. Its JSON, a host's `description()`, is its `Serialize`'s.

use serde::{Serialize, Serializer};

/// The description. It holds none of the output's decisions: no axes, shape, chunks, data type,
/// scales, units, window or root source metadata.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub transfer_syntax: String,
    pub explicit: bool,
    pub little: bool,
    /// the transfer syntax's codec, `native` for none
    pub compression: &'static str,
    pub attributes: Attributes,
    pub palette: Option<Palette>,
    pub pixel_data: PixelData,
    pub elements: Elements,
    /// the file in the DICOM JSON Model, as source metadata (`json.rs`): as deep as the file nests
    /// items, so held as `deep::Json`
    pub dicom_json: crate::infra::deep::Json,
    pub trailing: Option<Span>,
}

impl crate::parsed::Description for Description {}

/// The attributes the profile reads of the image (formats/dicom/spec.md §2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#22-attributes>), as it reads
/// them, each null where the file has none: texts as Latin-1, a decimal string's values each null
/// where it is no finite number, and the Frame Increment Pointer as its tag's key.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Attributes {
    pub sop_class_uid: Option<String>,
    pub dimension_organization_type: Option<String>,
    pub samples_per_pixel: Option<u64>,
    pub photometric_interpretation: Option<String>,
    pub planar_configuration: Option<u64>,
    #[serde(serialize_with = "frames_json")]
    pub number_of_frames: Option<f64>,
    pub rows: Option<u64>,
    pub columns: Option<u64>,
    pub bits_allocated: Option<u64>,
    pub bits_stored: Option<u64>,
    pub high_bit: Option<u64>,
    pub pixel_representation: Option<u64>,
    pub window_center: Option<Vec<Option<f64>>>,
    pub window_width: Option<Vec<Option<f64>>>,
    pub rescale_intercept: Option<Vec<Option<f64>>>,
    pub rescale_slope: Option<Vec<Option<f64>>>,
    pub total_pixel_matrix_columns: Option<u64>,
    pub total_pixel_matrix_rows: Option<u64>,
    pub number_of_optical_paths: Option<u64>,
    pub total_pixel_matrix_focal_planes: Option<u64>,
    pub frame_increment_pointer: Option<String>,
    pub frame_time: Option<Vec<Option<f64>>>,
    pub pixel_spacing: Option<Vec<Option<f64>>>,
    pub spacing_between_slices: Option<Vec<Option<f64>>>,
}

/// Number of Frames as the description writes it: an integer where it is whole and below 9e15,
/// else a number (null where it is not finite).
fn frames_json<S: Serializer>(frames: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match frames {
        Some(f) if f.fract() == 0.0 && f.abs() < 9e15 => s.serialize_i64(*f as i64),
        Some(f) => s.serialize_f64(*f),
        None => s.serialize_none(),
    }
}

impl Attributes {
    /// Number of Frames, where it is a finite number.
    pub fn frames(&self) -> Option<f64> {
        self.number_of_frames.filter(|f| f.is_finite())
    }
}

/// A palette's lookup tables (formats/dicom/spec.md §4.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#41-the-palette>): their entries,
/// first mapped value, bits, an entry's bytes, and the red, green and blue tables' first bytes.
#[derive(Clone, Debug, Serialize)]
pub struct Palette {
    pub entries: u64,
    pub first_mapped: i64,
    pub bits: u64,
    pub cell: u64,
    pub tables: [u64; 3],
}

/// The top-level Pixel Data: its VR, where its value starts, its length, where it ends, whether
/// it is encapsulated, and its structure.
#[derive(Clone, Debug, Serialize)]
pub struct PixelData {
    pub vr: Option<String>,
    pub offset: u64,
    pub length: u32,
    pub end: u64,
    pub encapsulated: bool,
    pub structure: Structure,
}

/// The Pixel Data's structure: native frames' size, how many are stored and the bytes past them,
/// or an encapsulated one's items (item offset, data offset, data length), whether the Basic
/// Offset Table has offsets, the fragments of each frame (frame f's are `bounds[f]..bounds[f +
/// 1]`), where the sequence's delimiter is, and its Extended Offset Table.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Structure {
    Native {
        frame_size: u64,
        stored: u64,
        extra: Option<Span>,
    },
    Encapsulated {
        items: Vec<(u64, u64, u32)>,
        offset_table: bool,
        bounds: Vec<u64>,
        delimiter: Option<u64>,
        extended_offset_table: Option<Eot>,
    },
}

/// Each of `n` frames' ranges of data, in order, without empty ones: an Extended Offset Table's
/// (`eot`), or the data of the fragments `bounds` gives it, of the items after the Basic Offset
/// Table's (the parts before the JPEG color marker).
pub fn frame_ranges(eot: Option<&[(u64, u64)]>, items: &[(u64, u64, u32)], bounds: &[u64], n: u64) -> Vec<Vec<(u64, u64)>> {
    if let Some(data) = eot {
        return data.iter().map(|&r| if r.1 > 0 { vec![r] } else { vec![] }).collect();
    }
    let frags = &items[1..];
    bounds
        .windows(2)
        .take(n as usize)
        .map(|w| frags[w[0] as usize..w[1] as usize].iter().filter(|x| x.2 > 0).map(|&(_, o, m)| (o, m as u64)).collect())
        .collect()
}

/// An Extended Offset Table: each frame's (offset, length) of its data, whether their item
/// headers precede them, and whether bytes between their items are skipped.
#[derive(Clone, Debug, Serialize)]
pub struct Eot {
    pub frames: Vec<(u64, u64)>,
    pub headers: bool,
    pub skips: bool,
}

/// Bytes of the file: where they start, and how many.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Span {
    pub offset: u64,
    pub bytes: u64,
}

/// The elements that key the stored arrays (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): the top-level
/// Pixel Data's, the lookup tables', and each element that keys the Pixel Data of its items, with
/// how many (the last two once the IR's arrays are described).
#[derive(Clone, Debug, Serialize)]
pub struct Elements {
    pub pixel_data: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub palette_tables: Option<Vec<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nested: Option<Vec<Nested>>,
}

/// An element that keys the Pixel Data of its items, and how many.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Nested {
    pub element: u32,
    pub count: u64,
}
