//! The FITS profile's description of a file (spec/zarrify/fits.md §9.6
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/fits.md#96-the-description>): what the
//! parser found, which refkv's plan and projection read (`project.rs`) and the stored arrays are
//! built from (`stored.rs`). Its JSON, a host's `description()`, is its `Serialize`'s.

use serde::Serialize;

/// The description: each HDU as its header and the IR give it, and a compressed file's stream. It
/// holds none of the output's decisions (a data type, a row's struct, the chunks of a
/// tile-compressed image), which the projection makes.
#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub hdus: Vec<Hdu>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<Stream>,
}

impl crate::parsed::Description for Description {}

/// A compressed file's stream (spec/zarrify/fits.md §2.1
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/fits.md#21-a-compressed-file>): its
/// method (`gzip`, `bzip2`), the file's bytes, and the bytes it decodes to.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Stream {
    pub method: &'static str,
    pub length: u64,
    pub size: u64,
}

/// What an HDU holds: an image (a tile-compressed image too), a table, or no data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Image,
    Table,
    Empty,
}

impl Kind {
    /// The kind's name, as the description, the root's table and the summary write it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Image => "image",
            Kind::Table => "table",
            Kind::Empty => "empty",
        }
    }
}

/// An HDU: its index, its type (`primary`, or its XTENSION in lower case), its kind, its extent
/// in the file (or in what a compressed file decodes to), its mandatory keywords, its EXTNAME and
/// EXTVER, a table's layout, a tile-compressed image's compression, and its elements.
#[derive(Clone, Debug, Serialize)]
pub struct Hdu {
    pub index: u64,
    #[serde(rename = "type")]
    pub hdu_type: String,
    pub kind: Kind,
    pub offset: u64,
    pub header_bytes: u64,
    /// the cards before END
    pub cards: usize,
    pub data_offset: u64,
    pub data_bytes: u64,
    pub pad: u64,
    pub bitpix: i64,
    /// NAXIS1 to NAXISn
    pub naxis: Vec<u64>,
    pub pcount: i64,
    pub gcount: i64,
    pub name: Option<String>,
    pub version: Option<i64>,
    pub table: Option<Table>,
    pub compression: Option<Compression>,
    pub elements: Elements,
}

/// A table's layout: its fields and their forms, its rows (`row_bytes` each), and where its heap
/// is after them.
#[derive(Clone, Debug, Serialize)]
pub struct Table {
    pub tfields: i128,
    pub tform: Vec<String>,
    pub row_bytes: u64,
    pub rows: u64,
    pub theap: i128,
    pub gap: u64,
    pub heap: u64,
}

impl Table {
    /// The main table's bytes, its rows'.
    pub fn bytes(&self) -> u64 {
        self.row_bytes * self.rows
    }
}

/// A tile-compressed image (spec/zarrify/fits.md §3.3
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/fits.md#33-tile-compressed-images>): its
/// algorithm and its parameters, its pixels' BITPIX, its shape and its tiles' (slowest axis first),
/// its quantization, its blank value, its table's columns, rows and tiles.
#[derive(Clone, Debug, Serialize)]
pub struct Compression {
    #[serde(rename = "type")]
    pub codec: String,
    pub parameters: Parameters,
    pub zbitpix: i64,
    pub shape: Vec<u64>,
    pub tile: Vec<u64>,
    pub quantize: String,
    pub dither_seed: Option<i64>,
    pub zblank: Option<i64>,
    pub columns: Columns,
    pub row_bytes: u64,
    pub rows: u64,
    pub tiles: usize,
    pub present: usize,
    /// the heap's elements, one per chunk the projection cuts (`tile_cut`), which `stored.rs`
    /// reads to place each tile; the description's JSON leaves them out, and the projection finds
    /// them in the IR
    #[serde(skip)]
    pub chunks: Vec<HeapChunk>,
}

/// The algorithm's parameters.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Parameters {
    #[serde(rename = "BLOCKSIZE")]
    pub blocksize: i64,
    #[serde(rename = "BYTEPIX")]
    pub bytepix: i64,
}

/// Where the tile table's columns are in a row: a descriptor column's offset and whether it is
/// `Q` (64-bit), and the offsets of the scale, zero and blank columns.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Columns {
    #[serde(rename = "COMPRESSED_DATA")]
    pub compressed: Option<Descriptor>,
    #[serde(rename = "GZIP_COMPRESSED_DATA")]
    pub gzip: Option<Descriptor>,
    #[serde(rename = "ZSCALE")]
    pub zscale: Option<u64>,
    #[serde(rename = "ZZERO")]
    pub zzero: Option<u64>,
    #[serde(rename = "ZBLANK")]
    pub zblank: Option<u64>,
}

/// A descriptor column: its offset in a row, and whether it is `Q` (64-bit).
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Descriptor {
    pub offset: u64,
    pub q: bool,
}

/// A chunk of a tile-compressed image's heap: its coordinates, its first tile and its tiles, and
/// the element that holds them (None: none of them is present).
#[derive(Clone, Debug)]
pub struct HeapChunk {
    pub coords: Vec<u64>,
    pub first: u64,
    pub count: u64,
    pub element: Option<u32>,
}

/// An HDU's elements: its header, and an image's data, a tile-compressed image's main table, a
/// table's rows, the gap after either, a table's heap, and the padding to the block's end, each
/// where the HDU has it.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Elements {
    pub header: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heap: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pad: Option<u32>,
}
