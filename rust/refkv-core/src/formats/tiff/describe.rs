//! The description of a TIFF or of a refined file (formats/tiff/spec.md §7.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#76-the-description>): what the
//! parser found of the file's known structures, in TIFF's own terms, beside the IR. It holds every
//! IFD of the tree with the values of its tags the profile reads, the structures the first IFD's
//! ImageDescription and the file's header hold (OME-XML, an ImageJ hyperstack, a Micro-Manager
//! stack, an Aperio description), and the member a refinement adds to each IFD (a QPI description).
//! A refinement may describe the file itself instead (`refine::Refine::describe_file`, NDPI's).
//! It holds none of an output's decisions: which IFDs are levels or planes, the axes, the chunks
//! and their padding, the scales and the position are the projection's.

use super::*;
use super::description::{self as d, ByteOrder, Entry, Pairs};
use super::refine::Described;

/// A list of (name, value) pairs, in order.
fn pairs(p: &[(String, String)]) -> Pairs {
    Pairs(p.to_vec())
}

impl Tiff {
    /// The tags of the tree's IFDs whose values the description holds: the table's, but SubIFDs
    /// (which `subifds` holds), with the EER tags 65007 to 65009 where they are unsigned.
    fn described_tags(&self, k: usize, m: &Vals) -> Vec<Entry<Loaded>> {
        let f = &self.ifds[k];
        let mut tags: Vec<(u16, usize)> = f.first.iter().map(|(&t, &i)| (t, i)).collect();
        tags.sort_unstable_by_key(|x| x.1);
        let mut out = Vec::new();
        for (tag, i) in tags {
            let e = &f.entries[i];
            let value = match m.get(&tag) {
                Some(v) => v.clone(),
                None if matches!(tag, 65007..=65009) && unsigned(e.typ) => match self.ints(e, true) {
                    Some(v) => Loaded::Ints(v),
                    None => continue,
                },
                None => continue,
            };
            out.push(Entry { tag, typ: e.typ, count: e.count, value });
        }
        out
    }

    /// The short last strips of the tree's IFDs in LZW strips, each cut where its rows end and
    /// continued with zero rows to RowsPerStrip rows (`lzw::scan`, `lzw::tail`): for each IFD in
    /// strips of compression 5 whose last strip of a sample plane holds fewer rows than the others,
    /// that strip, read to at most 3 × its decoded size + 64 bytes. A strip whose zeros would
    /// pass `MAX_PADDING`, whose read would pass `MAX_TAIL_READ`, of no bytes or outside the file
    /// is left out, and so are the strips past the file's size in reads, in tree order; one within
    /// them past the caller's lower budget `max_padding` or `max_tail_read` refuses the input with
    /// a budget error. Asks for the bytes not read yet.
    fn lzw_tails(&self, tree: &[usize], vals: &HashMap<usize, Vals>) -> Got<Vec<d::LzwTail>> {
        let bytes = |x: u128| u64::try_from(x).unwrap_or(u64::MAX);
        let (max_padding, max_read) = (self.rules.limit_u64("max_padding"), self.rules.limit_u64("max_tail_read"));
        let mut need = Vec::new();
        let mut out = Vec::new();
        let mut read_total: u128 = 0;
        let mut budget: HashMap<(u64, u64), bool> = HashMap::new();
        for (i, &k) in tree.iter().enumerate() {
            let m = &vals[&k];
            if first_int(m, 259).unwrap_or(1) != 5 || self.tiled(k) {
                continue;
            }
            let (Some(w), Some(h)) = (first_int(m, 256), first_int(m, 257)) else { continue };
            let th = first_int(m, 278).unwrap_or(u32::MAX as u64).min(h);
            if th == 0 {
                continue;
            }
            let down = h.div_ceil(th);
            let short = h - th * (down - 1);
            if down < 2 || short == th {
                continue;
            }
            let bits = match m.get(&258) {
                Some(Loaded::Ints(v)) => v.first().copied().unwrap_or(1),
                _ => 1,
            };
            let spp = first_int(m, 277).unwrap_or(1);
            let planar = if spp > 1 { first_int(m, 284).unwrap_or(1) } else { 1 };
            let contig = spp > 1 && planar == 1;
            let samples = if spp > 1 && !contig { spp } else { 1 };
            let row = row_size(w, bits, if contig { spp } else { 1 });
            let missing = bytes((th - short) as u128 * row);
            let target = bytes(short as u128 * row);
            let (Some(Loaded::Ints(offsets)), Some(Loaded::Ints(counts))) = (m.get(&273), m.get(&279)) else { continue };
            for s in 0..samples {
                let j = (s * down + down - 1) as usize;
                let (Some(&o), Some(&c)) = (offsets.get(j), counts.get(j)) else { continue };
                let r = c.min(bytes(3 * target as u128 + 64));
                if c == 0 || missing > MAX_PADDING || r > MAX_TAIL_READ || !self.within(o, r) {
                    continue;
                }
                let at = self.ifds[k].offset;
                if missing > max_padding {
                    let what = format!("the image at {at} pads its last LZW strip with {missing} zero bytes, more than {max_padding}");
                    return Err(self.rules.over("max_padding", what).into());
                }
                if r > max_read {
                    let what = format!("the image at {at}'s last LZW strip would be read up to {r} bytes for its tail, more than {max_read}");
                    return Err(self.rules.over("max_tail_read", what).into());
                }
                // a range is counted once, and kept or left out wherever it recurs
                let fits = *budget.entry((o, r)).or_insert_with(|| {
                    let fits = read_total + r as u128 <= self.size as u128;
                    if fits {
                        read_total += r as u128;
                    }
                    fits
                });
                if !fits {
                    continue;
                }
                let Some(b) = self.heads.get(&(o, r)) else {
                    need.push((o, r));
                    continue;
                };
                let tail = match lzw::scan(b, target).and_then(|cut| lzw::tail(b, cut, missing)) {
                    Ok((prefix, tail)) => d::Tail::Tail { prefix, tail },
                    Err(e) => d::Tail::Problem { problem: e.to_string() },
                };
                out.push(d::LzwTail { ifd: i, strip: j, offset: o, read: r, tail });
            }
        }
        if need.is_empty() { Ok(out) } else { Err(Stop::Need(need)) }
    }

    /// The description of the file: its refinement's own, where it describes the file itself;
    /// else its header, its tree's IFDs with their tags, and the structures it holds, once the
    /// bytes they need are read. `imagej` is the hyperstack the layout found, which the IR's planes
    /// follow.
    pub(super) fn describe(&self, imagej: Option<&ImageJ>) -> Got<Description> {
        if let Some(r) = self.refinement() {
            match r.describe_file(self)? {
                Described::Tiff => {}
                Described::Own(description) => return Ok(Description::Refined(d::RefinedFile { refinement: r, description })),
                Described::Need(need) => return Err(Stop::Need(need)),
            }
        }
        let tree: Vec<usize> = (0..self.ifds.len()).filter(|&k| self.ifds[k].tree).collect();
        let index: HashMap<usize, usize> = tree.iter().enumerate().map(|(i, &k)| (k, i)).collect();
        // every tree IFD's values, and each one's ASCII ImageDescription, in one batch, unchecked:
        // the profile checks those of the IFDs its image uses
        let loaded = self.load_as(&tree, true, true, false)?;
        let vals: HashMap<usize, Vals> = tree.iter().copied().zip(loaded).collect();
        let tails = self.lzw_tails(&tree, &vals)?;
        let text_of = |k: usize| match vals[&k].get(&270) {
            Some(Loaded::Bytes(d)) if self.ifds[k].field(270).is_some_and(|e| e.typ == 2) => {
                std::str::from_utf8(d.split(|&c| c == 0).next().unwrap_or(&[])).ok().map(str::to_string)
            }
            _ => None,
        };
        let ifds: Vec<d::TiffIfd> = tree
            .iter()
            .map(|&k| {
                let f = &self.ifds[k];
                d::TiffIfd {
                    offset: f.offset,
                    element: f.el,
                    subifds: f.subs.iter().filter_map(|s| index.get(s).copied()).collect(),
                    tags: self.described_tags(k, &vals[&k]),
                    tiles: None,
                    strips: None,
                    refined: d::IfdMember(self.refinement().and_then(|r| Some((r.ifd_member()?, r.describe_ifd(text_of(k).as_deref()))))),
                }
            })
            .collect();
        let mut out = d::TiffFile {
            byte_order: if self.le { ByteOrder::Little } else { ByteOrder::Big },
            bigtiff: self.big,
            size: self.size,
            chain: self.chain.iter().filter_map(|k| index.get(k).copied()).collect(),
            ifds,
            lzw_tails: tails,
            structures: None,
        };
        if self.refined.is_some() {
            return Ok(Description::Tiff(Box::new(out)));
        }
        let description = self.chain.first().and_then(|&i0| text_of(i0));
        let ome = match description.as_deref() {
            Some(t) => read_ome(t, &self.rules)?,
            None => None,
        };
        let described_ome = ome.as_ref().map(|o| d::Ome {
            uuid: o.uuid.clone(),
            name: o.name.clone(),
            pixels: pairs(&o.pixels),
            tiff_data: o
                .tiff_data
                .iter()
                .enumerate()
                .map(|(k, (a, file))| d::TiffData { attributes: pairs(a), file: file.clone(), uuid: o.uuid_texts.get(&k).cloned() })
                .collect(),
            plane: o.plane.as_deref().map(pairs),
            channels: o.channels.iter().map(|c| pairs(c)).collect(),
        });
        let mm = if ome.is_none() && !self.chain.is_empty() { self.micromanager()? } else { None };
        out.structures = Some(d::Structures {
            ome: described_ome,
            micromanager: mm,
            imagej: imagej.map(|ij| d::ImageJ {
                images: ij.images,
                frames: ij.sizes.0,
                channels: ij.sizes.1,
                slices: ij.sizes.2,
                plane_bytes: ij.plane_bytes,
                planes: None,
            }),
            aperio: description.as_deref().and_then(aperio_fields).map(Pairs),
        });
        Ok(Description::Tiff(Box::new(out)))
    }

    /// The description with the IR's elements the layout's reads did not know yet: each IFD's
    /// `tiles` and `strips`, and an ImageJ hyperstack's planes; None before the layout described
    /// the file.
    pub(super) fn finished_description(&self) -> crate::error::Res<Option<Description>> {
        let Some(mut out) = self.description.clone() else { return Ok(None) };
        let tree: Vec<usize> = if self.chain_only() { self.chain.clone() } else { (0..self.ifds.len()).filter(|&k| self.ifds[k].tree).collect() };
        let units = |k: usize| self.set.tiles.get(&k).copied().unwrap_or((None, None));
        match &mut out {
            Description::Tiff(t) => {
                for (e, &k) in t.ifds.iter_mut().zip(&tree) {
                    (e.tiles, e.strips) = units(k);
                }
                if let Some(ij) = t.structures.as_mut().and_then(|s| s.imagej.as_mut()) {
                    // plane 0 is IFD 0's image; in one IFD, each later plane is its own struct,
                    // whose strips are IFD 0's shifted
                    let planes = self
                        .imagej_planes
                        .iter()
                        .zip(&self.imagej_strips)
                        .map(|((p, data), s)| d::ImageJPlane { element: *p, strips: *s, data: data.clone() })
                        .collect();
                    ij.planes = Some(planes);
                }
            }
            Description::Refined(r) => {
                let tiles: Vec<_> = tree.iter().map(|&k| units(k)).collect();
                r.description = r.refinement.finish_description(&r.description, &tiles)?;
            }
        }
        Ok(Some(out))
    }
}
