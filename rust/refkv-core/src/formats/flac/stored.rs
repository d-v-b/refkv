//! The stored array of a FLAC stream (spec/stored-array.md §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): its samples,
//! keyed by the STREAMINFO block, a frame a unit, in a `flac` chain whose `setup` is that block.

use crate::array::{AxisUnits, Chain, ChunkMap, Codec, Edge, Grid, Param, Place, Row, Run, Stored, StoredArray};
use crate::ir::Res;

/// The time axis of frames of these samples per channel (the parser checked that there is one at
/// least), in canonical form under `Short`: `Each` of the first frame's when every frame but the
/// last holds as many and the last no more, as in a fixed block size stream; else, in a variable
/// block size stream, the list of each frame's, each run of equal ones as one `Repeat`.
fn time_axis(lengths: &[u64]) -> AxisUnits {
    let first = lengths.first().copied().unwrap_or(0);
    let (last, rest) = lengths.split_last().unwrap_or((&first, &[]));
    if rest.iter().all(|&l| l == first) && *last <= first {
        return AxisUnits::Each(first);
    }
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for &l in lengths {
        match runs.last_mut() {
            Some((v, c)) if *v == l => *c += 1,
            _ => runs.push((l, 1)),
        }
    }
    AxisUnits::List(runs.into_iter().map(|(v, c)| if c > 1 { Run::Repeat(v, c) } else { Run::One(v) }).collect())
}

/// The description of a stream whose STREAMINFO block is the value `info`, of `channels`
/// channels and samples of `bits` bits, and whose frames are `frames`, each its element and its
/// samples, in order: the parser checked that there is one at least.
pub(crate) fn described(info: u32, channels: u64, bits: u64, frames: &[(u32, u64)]) -> Res<Stored> {
    let samples: u64 = frames.iter().map(|f| f.1).sum();
    let lengths: Vec<u64> = frames.iter().map(|f| f.1).collect();
    let streaminfo = Place::whole(info);
    let setup = Param::Source(streaminfo.clone());
    let chain: Chain = vec![Codec::new("flac", [("setup", setup)])];
    let mut map = ChunkMap::default();
    for (j, &(element, _)) in frames.iter().enumerate() {
        map.push(Row { array: 0, coords: vec![j as u64, 0], element: Some(element), ..Row::default() })?;
    }
    let array = StoredArray {
        element: info,
        index: None,
        declarations: vec![streaminfo],
        shape: Some(vec![samples, channels]),
        axes: None,
        // each sample in whole bytes, as STREAMINFO's MD5 takes it (RFC 9639 §8.2)
        item_bits: Some(bits.div_ceil(8) * 8),
        pad_from: None,
        // every frame is stored: FLAC has no fill value
        grid: Some(Grid::dense(vec![time_axis(&lengths), AxisUnits::Each(channels)], Edge::Short)),
        chains: vec![0],
        unit_parameters: Vec::new(),
        stored_type: None,
    };
    Ok(Stored { arrays: vec![array], chains: vec![chain], map, ..Stored::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The samples, then the channels; a frame a unit, the last one shorter; each sample in whole
    /// bytes; the STREAMINFO block both the declaration and the codec's setup.
    #[test]
    fn a_frame_is_a_unit_of_the_samples_and_their_channels() {
        for (bits, item) in [(8, 8), (12, 16), (16, 16), (20, 24), (24, 24), (32, 32)] {
            let Stored { arrays, chains, map, .. } = described(3, 2, bits, &[(10, 1024), (11, 1024), (12, 100)]).unwrap();
            let a = &arrays[0];
            assert_eq!((a.element, a.shape.as_ref(), a.item_bits), (3, Some(&vec![2148, 2]), Some(item)), "{bits}");
            assert_eq!(a.grid, Some(Grid::dense(vec![AxisUnits::Each(1024), AxisUnits::Each(2)], Edge::Short)));
            assert_eq!(a.declarations, vec![Place::whole(3)]);
            assert_eq!(chains[0][0].name, "flac");
            assert_eq!(chains[0][0].parameters["setup"], Param::Source(Place::whole(3)));
            assert_eq!((map.len(), map.element.clone(), map.coords_of(2)), (3, vec![Some(10), Some(11), Some(12)], &[2u64, 0][..]));
        }
    }

    /// Frames not of one block size, in a variable block size stream: the list of each frame's, a
    /// run of equal ones one `Repeat`; and frames of one length but a shorter last (or one), `Each`.
    #[test]
    fn the_time_axis_lists_frames_of_different_lengths() {
        let cases: [(&[u64], AxisUnits); 5] = [
            (&[64, 32, 32, 100], AxisUnits::List(vec![Run::One(64), Run::Repeat(32, 2), Run::One(100)])),
            (&[16, 64], AxisUnits::List(vec![Run::One(16), Run::One(64)])),
            (&[64, 64, 32, 64], AxisUnits::List(vec![Run::Repeat(64, 2), Run::One(32), Run::One(64)])),
            (&[64, 64, 7], AxisUnits::Each(64)),
            (&[9], AxisUnits::Each(9)),
        ];
        for (lengths, want) in cases {
            let frames: Vec<(u32, u64)> = lengths.iter().enumerate().map(|(k, &n)| (10 + k as u32, n)).collect();
            let Stored { arrays, .. } = described(3, 1, 16, &frames).unwrap();
            assert_eq!(arrays[0].grid.as_ref().unwrap().axes[0], want, "{lengths:?}");
            assert_eq!(arrays[0].shape, Some(vec![lengths.iter().sum(), 1]), "{lengths:?}");
        }
    }

    /// One frame: the axis's one unit is the axis.
    #[test]
    fn a_single_frame_is_one_unit() {
        let Stored { arrays, .. } = described(1, 1, 16, &[(2, 220)]).unwrap();
        assert_eq!(arrays[0].grid.as_ref().unwrap().axes[0], AxisUnits::Each(220));
    }
}
