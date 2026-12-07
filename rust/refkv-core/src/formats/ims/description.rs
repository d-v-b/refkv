//! The IMS profile's description of a file (formats/ims/spec.md §7.10
//! <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#710-the-description>): what the
//! layout read of the image, which refkv's plan and projection read (`project.rs`). Its JSON, a
//! host's `description()`, is its `Serialize`'s. A run holds it in the HDF5 parser's description,
//! as a refinement's (`crate::formats::hdf5::description::Description::Refined`), whichever parser
//! read the file.

use serde::Serialize;

/// The description: each resolution level, the first Data dataset's datatype, the time points and
/// channels, the metadata groups' attributes, each Data dataset, and the objects walked.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub levels: Vec<Level>,
    /// the first Data dataset's datatype; None when there is none
    pub datatype: Option<Datatype>,
    pub times: u64,
    pub channels: u64,
    pub info: Info,
    pub data: Vec<Data>,
    pub objects: usize,
}

/// A description of its own too: `Ims::finish` gives it, which the IMS parser's `Parser` impl holds
/// in the HDF5 parser's.
impl crate::parsed::Description for Description {}

/// A resolution level's image size (z, y, x), chunk shape and filters: its first dataset's.
#[derive(Clone, Debug, Serialize)]
pub struct Level {
    pub image_size: [u64; 3],
    pub chunk: [u64; 3],
    pub filters: Vec<u64>,
}

/// A Data dataset's datatype: its class, size, sign (of a fixed-point datatype; else false) and
/// byte order (of a fixed- or floating-point datatype; else None, as other classes' bit fields
/// mean other things).
#[derive(Clone, Debug, Serialize)]
pub struct Datatype {
    pub class: u8,
    pub size: u64,
    pub signed: bool,
    pub byte_order: Option<&'static str>,
}

/// The metadata groups' attributes the plan reads, as text, or as the numbers they write.
#[derive(Clone, Debug, Serialize)]
pub struct Info {
    pub image: Image,
    pub channels: Vec<Channel>,
    /// the first and last time points, of more than one
    pub time_points: Option<TimePoints>,
}

/// `DataSetInfo/Image`'s extents, unit and name.
#[derive(Clone, Debug, Serialize)]
pub struct Image {
    pub ext_min: [Option<f64>; 3],
    pub ext_max: [Option<f64>; 3],
    pub unit: Option<String>,
    pub name: Option<String>,
}

/// `DataSetInfo/Channel <c>`'s name, colors and color range.
#[derive(Clone, Debug, Serialize)]
pub struct Channel {
    pub name: Option<String>,
    pub color: Option<Vec<f64>>,
    pub color_mode: Option<String>,
    pub color_table_length: Option<String>,
    /// the color table, as text, when the color is not decided without it
    pub color_table: Option<String>,
    /// the bytes of the data of the dataset that holds the color table; None for an attribute's
    pub color_table_size: Option<u64>,
    pub color_range: Option<Vec<f64>>,
}

/// `DataSetInfo/TimeInfo`'s first and last time points.
#[derive(Clone, Debug, Serialize)]
pub struct TimePoints {
    pub first: Option<String>,
    pub last: Option<String>,
}

/// A Data dataset: its level, time point and channel, the struct of its chunks (None when it has
/// none allocated), its chunk grid, its object's struct, its datatype, and its image size (z, y,
/// x), chunk shape and filters, and how many of its allocated chunks have a filter mask that is not
/// 0. A level's (`Level`) are its first dataset's, and the description's datatype the first
/// dataset's.
#[derive(Clone, Debug, Serialize)]
pub struct Data {
    pub level: usize,
    pub time: usize,
    pub channel: usize,
    pub chunks: Option<u32>,
    pub grid: [u64; 3],
    pub object: Option<u32>,
    pub datatype: Datatype,
    pub image_size: [u64; 3],
    pub chunk: [u64; 3],
    pub filters: Vec<u64>,
    pub masked: u64,
}
