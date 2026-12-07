//! The NDPI image projection (formats/ndpi/spec.md §3
//! <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>, §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image>) from a valid IR:
//! one array per level, whose chunk is the level's strip (with the level's size in its SOF0 when
//! the frame's differs), or, with McuStarts, `a × b` of the
//! strip's restart intervals as a JPEG stream of their own (`ndpi::plan::grid`); the plan holds the
//! sizes, the grids, scales and translation, and the IR the McuStarts values. A JPEG XR level's
//! chunks are its tiles (the members of its IFD's `tiles`), or its strip, each as it is, of the
//! data type and samples its streams' pixel format gives. Its `omero` is the RGB samples the
//! streams decode to, or the one channel, labeled with the slide's Fluorescence, each with its
//! type's whole range for a window. A level's planes are stacked along a `z` axis, each with
//! chunks of its own, when the plan's axes have one.

/// refkv's plan of a source (`plan.rs`, beside the parser's modules).
pub mod plan;
use crate::error::Error;

use super::tiled;
use crate::ir::Ir;
use crate::formats::tiff::description::Description;
use crate::formats::ndpi::description::EntryElements;
use crate::project::ndpi::plan::{NdpiPlan, NdpiPlane};
use crate::project::ndpi::plan::grid::Grid;
use crate::formats::ndpi::tag_values;
use crate::formats::tiff::refine::combine;
use crate::out::{array_json, omero_channel, omero_json, root_json, sample_channels, transpose_codec, type_window, Out, Part};
use crate::project::refs::Refs;
use serde_json::{json, Value as J};

/// A tag's integer values from the elements of its entry, as the IR holds them (None: its value
/// has no element).
fn values(ir: &Ir, f: Option<&EntryElements>) -> Option<Vec<u64>> {
    let f = f?;
    Some(tag_values(ir, f.value?, f.typ, f.high))
}

pub fn project(ir: &Ir, planned: &NdpiPlan, url: &str) -> crate::error::Res<Out> {
    let axes = &planned.axes;
    let (data_type, samples) = (planned.data_type, planned.samples);
    let codec = planned.codec;
    let mut codecs = if samples > 1 { vec![transpose_codec(axes)] } else { vec![] };
    codecs.push(json!({"name": codec}));
    let codecs = J::Array(codecs);
    let mut refs = Refs::new(ir, Out::new(url));
    let levels = &planned.levels;
    let mut shapes = Vec::with_capacity(levels.len());
    // planes stacked along `z`, each with chunks of its own (formats/ndpi/spec.md §4
    // <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image>)
    let stacked = axes.len() == 4;
    // the levels' planes are all JPEG XR's, of the codec `imagecodecs_jpegxr`, or all JPEG's: the
    // `level` role requires every level of the first's compression, and the `jpegxr` role every
    // JPEG XR level of a pixel format the codec decodes
    for (li, lv) in levels.iter().enumerate() {
        let (w, h) = (lv.w, lv.h);
        let planes = &lv.planes;
        let mut chunk = [samples, h, w];
        for (z, p) in planes.iter().enumerate() {
            let at = if stacked { format!("{li}/c/0/{z}/") } else { format!("{li}/c/0/") };
            chunk = match p {
                // a JPEG XR level: its tiles, or its strip, each a chunk as it is
                // (formats/ndpi/spec.md §7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>)
                &NdpiPlane::Jpegxr { tw, th, strip, length, tiles, .. } => {
                    match tiles {
                        None => refs.chunk(format!("{at}0/0"), vec![Part::Src(strip, length)])?,
                        Some(tiles) => {
                            let across = w.div_ceil(tw);
                            let per = across * h.div_ceil(th);
                            tiled::plane(&mut refs, &at, tiles.map(u64::from), per, across, |_, row, col| vec![row, col], |_, _, _, _| None)?;
                        }
                    }
                    [samples, th, tw]
                }
                // the strip, or, when its frame header is not the level's size, the strip with the
                // level's height and width in its SOF0 (formats/ndpi/spec.md §7
                // <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>)
                &NdpiPlane::Jpeg { strip, length, grid: None, frame, .. } => {
                    let parts = match frame {
                        Some(f) => {
                            let mut size = (h as u16).to_be_bytes().to_vec();
                            size.extend((w as u16).to_be_bytes());
                            vec![Part::Src(strip, f), Part::Lit(size), Part::Src(strip + f + 4, length - f - 4)]
                        }
                        None => vec![Part::Src(strip, length)],
                    };
                    refs.chunk(format!("{at}0/0"), parts)?;
                    [3, h, w]
                }
                NdpiPlane::Jpeg { length, grid: Some(grid), starts, high, .. } => {
                    let length = *length;
                    let starts = values(ir, starts.as_ref()).ok_or_else(|| Error::internal("no McuStarts in the IR"))?;
                    let high = values(ir, high.as_ref());
                    let g = Grid::from_planned(grid, combine(starts, high.as_deref()), length);
                    let (before, after) = g.pieces();
                    let (before, after) = (refs.out.shared(before), refs.out.shared(after));
                    let sof = g.sof(g.b);
                    let (down, across) = g.chunks();
                    for u in 0..down {
                        for v in 0..across {
                            let parts = g.parts(u, v, g.b, &before, &sof, &after);
                            refs.chunk(format!("{at}{u}/{v}"), parts)?;
                        }
                    }
                    g.chunk_shape()
                }
            };
        }
        let [cs, ch, cw] = chunk;
        let (shape, chunk) = if stacked {
            (vec![samples, planes.len() as u64, h, w], json!([cs, 1, ch, cw]))
        } else {
            (vec![samples, h, w], json!(chunk))
        };
        refs.out.json(&format!("{li}/zarr.json"), &array_json(&shape, data_type, chunk, codecs.clone(), axes));
        shapes.push(shape);
    }
    let mut out = refs.out;
    let mut ome = tiled::ome(axes, &planned.geometry, levels.len(), None)?;
    let window = type_window(data_type);
    ome["omero"] = omero_json(if samples == 1 {
        vec![omero_channel(planned.label.as_deref().unwrap_or("C0"), "FFFFFF", window.as_ref())]
    } else {
        sample_channels("", samples, true, &vec![window; samples as usize])
    });
    let own = Some(&planned.own).filter(|o| !o.is_empty()).map(|o| J::Object(o.clone()));
    out.json("zarr.json", &root_json(ome, "ndpi", url, own));
    let references = out.refs.len();
    out.summary = json!({"axes": axes, "levels": shapes, "references": references, "codec": codec});
    Ok(out)
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::ndpi::plan::NdpiPlan;
    fn plan(&self, ir: &Ir, description: &Description, _: &crate::out::Chunking) -> crate::error::Res<Self::Plan> {
        crate::project::ndpi::plan::plan(description, ir.limits())
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, _copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> crate::error::Res<Out> {
        let plan = crate::layouts::Convention::plan(self, ir, description, chunking)?;
        project(ir, &plan, url)
    }
    /// A file refkv's plan rejects (`crate::project::ndpi::plan::plan`), before the run is done.
    fn admit(&self, ir: &Ir, description: &Description, chunking: &crate::out::Chunking) -> crate::error::Res<()> {
        crate::layouts::Convention::plan(self, ir, description, chunking).map(drop)
    }
    fn gives_ome_image(&self) -> bool {
        true
    }
}
