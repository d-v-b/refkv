//! The chunks of contiguous values (conventions §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#7-source-values-as-arrays>), as
//! the projections that cut them with `out::grid_chunks` write them (NIfTI, MRC, FITS, and NRRD's
//! store run through `padded`): the copy threshold, the source's ranges of the
//! edge chunks a projection copies, and the chunks' references, copies and bytes. A reference's
//! zero padding is a range of the output's zero data source (spec/zarrify.md §1.2
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>), not a literal.

use crate::error::Error;

use super::{key, Copied};
use crate::ir::Ir;
use crate::out::{grid_chunks, payload_size, Chunk, Out, Part};
use crate::project::refs::Refs;

/// The one chunk of an array of `shape` that a compressed stream `(start, length)` holds whole:
/// its grid, and the chunk.
pub fn whole_stream(shape: &[u64], (start, length): (u64, u64)) -> (Vec<u64>, Vec<(Vec<u64>, Chunk)>) {
    (shape.to_vec(), vec![(vec![0; shape.len()], Chunk::Ranges(vec![Part::Src(start, length)]))])
}

/// The chunk shape and chunks of contiguous elements of `bits` bits each (fewer than 8) at
/// `offset`, packed as the `packbits` codec reads them: cut by elements, each counted as a byte,
/// then each run of elements `[s, s + m)` the bytes `[s k / 8, (s + m) k / 8)`, padded to the
/// whole chunk's. `None` when a run does not start on a byte, or the data cannot be cut.
pub fn packed_chunks(offset: u64, shape: &[u64], bits: u64, limit: u64, threshold: usize) -> Option<(Vec<u64>, Vec<(Vec<u64>, Chunk)>)> {
    let (grid, chunks) = grid_chunks(0, shape, 1, limit, usize::MAX)?;
    let per: u64 = grid.iter().product();
    let full = (per * bits).div_ceil(8);
    let runs: Option<Vec<(Vec<u64>, u64, u64)>> = chunks.into_iter().map(|(c, k)| match k {
        Chunk::Ranges(parts) => match parts.first() {
            Some(&Part::Src(s, m)) if (s * bits).is_multiple_of(8) => Some((c, s, m)),
            _ => None,
        },
        _ => None,
    }).collect();
    let chunks = runs?.into_iter().map(|(c, s, m)| {
        let (start, length) = (offset + s * bits / 8, (m * bits).div_ceil(8));
        let pad = full - length;
        let chunk = if pad == 0 {
            Chunk::Ranges(vec![Part::Src(start, length)])
        } else {
            let parts = vec![Part::Src(start, length), Part::Lit(vec![0; pad as usize])];
            if payload_size(&parts) > threshold { Chunk::Copy(start, length, pad) } else { Chunk::Ranges(parts) }
        };
        (c, chunk)
    }).collect();
    Some((grid, chunks))
}

/// The source's ranges of the chunks a projection copies (`Chunk::Copy`), which the run reads
/// after the parser.
pub fn copy_reads(chunks: &[(Vec<u64>, Chunk)]) -> impl Iterator<Item = (u64, u64)> + '_ {
    chunks.iter().filter_map(|(_, k)| match k {
        Chunk::Copy(o, n, _) => Some((*o, *n)),
        _ => None,
    })
}

/// `copy_reads`, as a store run reads them: by virtual offset (design/IR.md §4
/// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>), of chunks whose ranges are
/// of the object that holds element `e`.
pub fn object_reads(ir: &Ir, e: u32, chunks: &[(Vec<u64>, Chunk)]) -> crate::error::Res<Vec<(u64, u64)>> {
    let base = object_base(ir, e)?;
    Ok(copy_reads(chunks).map(|(o, n)| (base + o, n)).collect())
}

/// The virtual offset of the object of a store IR that holds element `e`.
pub fn object_base(ir: &Ir, e: u32) -> crate::error::Res<u64> {
    let sources = ir.sources();
    let o = sources.of.get(e as usize).filter(|&&o| o != crate::ir::NONE).ok_or_else(|| Error::internal("an element in no object"))?;
    Ok(sources.base[*o as usize])
}

/// The zero padding of a chunk's reference: its literal of zero bytes after its range, as
/// `out::grid_chunks` and `out::blob_chunks` pad an edge chunk.
fn padding_of(chunk: &Chunk) -> Option<u64> {
    match chunk {
        Chunk::Ranges(parts) => zero_tail(parts),
        _ => None,
    }
}

/// The bytes of a reference's zero literal after its one range, if it ends so.
pub fn zero_tail(parts: &[Part]) -> Option<u64> {
    match parts {
        [Part::Src(..), Part::Lit(z)] if z.iter().all(|&b| b == 0) => Some(z.len() as u64),
        _ => None,
    }
}

/// The output's zero data source: as many zero bytes as the most padding a reference of its
/// chunks holds, each padded reference naming a prefix; added at its first use.
pub struct Zeros {
    size: u64,
    index: Option<u32>,
}

impl Zeros {
    /// The zero data source of an output of `chunks` (every array's).
    pub fn of<'a>(chunks: impl IntoIterator<Item = &'a (Vec<u64>, Chunk)>) -> Zeros {
        Zeros { size: chunks.into_iter().filter_map(|(_, c)| padding_of(c)).max().unwrap_or(0), index: None }
    }

    /// A zero data source of `size` bytes, the most padding of an output's references.
    pub fn sized(size: u64) -> Zeros {
        Zeros { size, index: None }
    }

    /// The range of its first `n` bytes, the source added to `out` at its first use.
    pub fn range(&mut self, out: &mut Out, n: u64) -> crate::error::Res<Part> {
        if n > self.size {
            return Err(Error::internal("a chunk's padding is past the zero data source"));
        }
        let i = match self.index {
            Some(i) => i,
            None => {
                let Part::Data(i, ..) = out.shared(&vec![0; self.size as usize]) else {
                    return Err(Error::internal("a shared range of no data source"));
                };
                *self.index.insert(i)
            }
        };
        Ok(Part::Data(i, 0, n))
    }
}

/// A chunk's reference `parts` with its zero padding, a literal of zero bytes after its range (as
/// `padding_of` reads it), as a range of the output's zero data source `zeros`; any other `parts`
/// as they are.
pub fn padded(mut parts: Vec<Part>, zeros: &mut Zeros, out: &mut Out) -> crate::error::Res<Vec<Part>> {
    if let Some(n) = zero_tail(&parts) {
        parts.pop();
        parts.push(zeros.range(out, n)?);
    }
    Ok(parts)
}

/// Writes `chunks`: the i-th at the key of each of `prefixes` and `coords` of its coordinates
/// (`project::key`). A chunk of ranges is a reference, charged to the budget at the first key and
/// the same ranges, not charged, at the others, its zero padding a range of the output's zero data
/// source `zeros`; a copied chunk is its bytes of `copied` (by virtual offset, in a store run) then
/// its zero padding, and a chunk of bytes its bytes, at every key.
pub fn emit(refs: &mut Refs, chunks: Vec<(Vec<u64>, Chunk)>, copied: &Copied,
            prefixes: &[&str], coords: impl Fn(Vec<u64>) -> Vec<u64>, zeros: &mut Zeros) -> crate::error::Res<()> {
    for (c, chunk) in chunks {
        let c = coords(c);
        let keys: Vec<String> = prefixes.iter().map(|p| key(p, c.iter().copied())).collect();
        let Some((first, rest)) = keys.split_first() else { return Err(Error::internal("a chunk without a key")) };
        let bytes = match chunk {
            Chunk::Ranges(parts) => {
                let parts = padded(parts, zeros, &mut refs.out)?;
                let same = (!rest.is_empty()).then(|| parts.clone());
                refs.chunk(first.clone(), parts)?;
                for k in rest {
                    refs.out.refs(k, same.clone().unwrap_or_default());
                }
                continue;
            }
            // an edge chunk whose padding does not fit in a reference: its bytes, then the padding
            Chunk::Copy(o, len, pad) => {
                let mut b = copied
                    .get(&(refs.base() + o, len))
                    .ok_or_else(|| Error::rejected("a copied chunk's bytes were not read: project a run's IR with the bytes its last batch read"))?
                    .clone();
                b.resize(b.len() + pad as usize, 0);
                b
            }
            Chunk::Bytes(b) => b,
        };
        let (last, before) = keys.split_last().unwrap_or((first, &[]));
        for k in before {
            refs.out.bytes(k, bytes.clone());
        }
        refs.out.bytes(last, bytes);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two arrays' chunks, written by two calls with one `Zeros`, the first at two keys: each
    /// zero padding is a prefix of the one data source, of the larger padding, at every key; a
    /// literal of other bytes stays a literal.
    #[test]
    fn padding_is_a_prefix_of_one_zero_data_source() {
        let ir = Ir::new(100);
        let mut refs = Refs::new(&ir, Out::new("u"));
        let a = vec![(vec![0], Chunk::Ranges(vec![Part::Src(0, 8)])), (vec![1], Chunk::Ranges(vec![Part::Src(8, 2), Part::Lit(vec![0; 6])]))];
        let b = vec![(vec![0], Chunk::Ranges(vec![Part::Src(10, 4), Part::Lit(vec![0; 2])])), (vec![1], Chunk::Ranges(vec![Part::Src(14, 4), Part::Lit(vec![7])]))];
        let mut zeros = Zeros::of(a.iter().chain(&b));
        emit(&mut refs, a, &Copied::new(), &["a/c/", "d/c/"], |c| c, &mut zeros).unwrap();
        emit(&mut refs, b, &Copied::new(), &["b/c/"], |c| c, &mut zeros).unwrap();
        let got: Vec<(&str, &[Part])> = refs.out.refs.iter().map(|(k, p)| (k.as_str(), p.as_slice())).collect();
        assert_eq!(got, vec![
            ("a/c/0", &[Part::Src(0, 8)][..]),
            ("d/c/0", &[Part::Src(0, 8)][..]),
            ("a/c/1", &[Part::Src(8, 2), Part::Data(1, 0, 6)][..]),
            ("d/c/1", &[Part::Src(8, 2), Part::Data(1, 0, 6)][..]),
            ("b/c/0", &[Part::Src(10, 4), Part::Data(1, 0, 2)][..]),
            ("b/c/1", &[Part::Src(14, 4), Part::Lit(vec![7])][..]),
        ]);
        assert_eq!(refs.out.data, vec![vec![0; 6]]);
    }

    /// A padding past the zero data source, of chunks `Zeros` was not made from, is an error,
    /// and adds no source.
    #[test]
    fn rejects_a_padding_past_the_zero_data_source() {
        let ir = Ir::new(100);
        let mut refs = Refs::new(&ir, Out::new("u"));
        let mut zeros = Zeros::of(&[(vec![0], Chunk::Ranges(vec![Part::Src(0, 2), Part::Lit(vec![0; 2])]))]);
        let wider = vec![(vec![0], Chunk::Ranges(vec![Part::Src(0, 2), Part::Lit(vec![0; 6])]))];
        let got = emit(&mut refs, wider, &Copied::new(), &["a/c/"], |c| c, &mut zeros);
        assert_eq!(got, Err(Error::internal("a chunk's padding is past the zero data source")));
        assert!(refs.out.data.is_empty());
    }
}
