//! The stored array of a PNM file (spec/stored-array.md §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): the one array
//! its header declares, keyed by the `header` value, its raster one unit, the `data` element, as it
//! is. Its declarations are the magic, which gives a pixel's samples, and the maxval, which gives a
//! sample's bytes.

use crate::array::{AxisUnits, Chain, ChunkMap, Edge, Grid, Place, Row, StoredArray};
use crate::ir::Res;

/// The magic's range of the header.
const MAGIC: (u64, u64) = (0, 2);

/// What the array's description is built from, as the parser read the header.
pub(super) struct Reached {
    /// the `header` value
    pub header: u32,
    /// the `data` element
    pub data: u32,
    /// the maxval's range of the header
    pub maxval: (u64, u64),
    pub width: u64,
    pub height: u64,
    /// the samples of a pixel: a third axis where they are several
    pub samples: u64,
    /// the bytes of a sample
    pub item: u64,
}

/// The array's description, its chain and its one row. PNM has no fill value.
pub(super) fn described(r: &Reached) -> Res<(Vec<StoredArray>, Vec<Chain>, ChunkMap)> {
    let mut shape = vec![r.height, r.width];
    // the header gives the width first
    let mut axes = vec![1, 0];
    if r.samples > 1 {
        shape.push(r.samples);
        axes.push(2);
    }
    let place = |range| Place::Element { element: r.header, member: None, range: Some(range) };
    let mut map = ChunkMap::default();
    map.push(Row { array: 0, coords: vec![0; shape.len()], element: Some(r.data), ..Row::default() })?;
    let array = StoredArray {
        element: r.header,
        index: None,
        declarations: vec![place(MAGIC), place(r.maxval)],
        grid: Some(Grid { axes: shape.iter().map(|&n| AxisUnits::Each(n)).collect(), edge: Edge::Short, sparse: None }),
        shape: Some(shape),
        axes: Some(axes),
        item_bits: Some(r.item * 8),
        pad_from: None,
        chains: vec![0],
        unit_parameters: Vec::new(),
    };
    Ok((vec![array], vec![Chain::new()], map))
}
