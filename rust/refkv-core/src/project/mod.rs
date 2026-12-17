//! The image projections (design/ARCHITECTURE.md §3.4
//! <https://github.com/d-v-b/refkv/blob/main/design/ARCHITECTURE.md#34-projections>): a valid IR and
//! its description into
//! today's Zarr hierarchy (formats/tiff/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#4-the-image>,
//! formats/czi/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#4-output>,
//! formats/nd2/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#4-the-image>, and ND2's root
//! source metadata of §5.1
//! <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>). A
//! projection's checks are refkv's convention's (its plan's, by the profile's rules), and it
//! reads nothing (the IR holds what it needs).
//!
//! Also the passes and routines of refkv's Zarr output that every projection shares: its shards
//! (`shard`), its `refkv_source` node (`source`), the references and data types it writes (`refs`,
//! `data_type`), the nodes of stored Zarr and HDF5 hierarchies, and the coding routines a layout
//! plugin calls (`routines`). Like every projection, they use the parse side and `out`, and no run
//! or host.

use crate::error::Error;

mod audio;
mod contiguous;
pub mod data_type;
pub mod geo;
pub mod hdf5_nodes;
pub mod refs;
pub mod routines;
pub mod shard;
pub mod source;
pub mod store;
pub mod zarr2_nodes;
pub mod zarr3_nodes;
mod tiled;
pub(crate) use tiled::MAX_NAME;
mod window;

// Every profile's projection (src/formats/<m>/project.rs), by the registry (formats/<name>/profile.json; build.rs)
include!(concat!(env!("OUT_DIR"), "/projections.rs"));

/// What the refinements of a container add to refkv's convention of it, where its `layer.rs` says
/// (build.rs): each refinement's projection's `Refinement`, by name, so that the container's
/// projection imports no refinement.
pub mod refinements {
    include!(concat!(env!("OUT_DIR"), "/layers.rs"));
}

use crate::ir::Ir;
use crate::layouts::{AnyConvention, Origin};
use crate::out::{Chunking, Out};
use crate::parsed::AnyDescription;
use serde_json::Value as J;
use std::fmt::Write;

/// The bytes of the source's ranges a projection copies into the archive, by (offset, length).
pub type Copied = std::collections::HashMap<(u64, u64), Vec<u8>>;

/// An edge chunk refkv's output holds as bytes, of a source range and its padding, which a
/// convention's hierarchy routine gives apart rather than reading it: its key, the range's offset
/// and length, and the padding's length.
pub type CopiedChunk = (String, u64, u64, u64);

/// The source's ranges the OME image of what `origin` read (`ome_image`) samples for its `omero`
/// windows, which a host reads before it asks for the image: those refkv's convention of the format
/// reads (`Convention::reads`), none of a store run's, which the run read. An error where the
/// convention refuses the input.
pub fn ome_image_reads(origin: Origin, ir: &Ir, description: &dyn AnyDescription) -> crate::error::Res<Vec<(u64, u64)>> {
    let convention = with_ome_image(origin)?;
    convention.admit(ir, description, &Chunking::default())?;
    match origin {
        Origin::File(_) => convention.reads(ir, description, &Chunking::default()),
        Origin::Store(_) => Ok(Vec::new()),
    }
}

/// refkv's convention of the format, which gives an OME image apart (`Convention::gives_ome_image`).
fn with_ome_image(origin: Origin) -> crate::error::Res<&'static dyn AnyConvention> {
    Some(origin.convention()).filter(|c| c.gives_ome_image()).ok_or_else(|| Error::internal(format!("no OME image of a {} input", origin.name())))
}

/// The OME-Zarr 0.5 image refkv's convention writes at the root of an input of a format whose
/// convention gives one apart (`Convention::gives_ome_image`, each format's own spec's section on its
/// image), as refkv's own output presents it but for the IR mirror: the convention's hierarchy
/// (`Convention::write`) of the parser's description. Its nodes: the root group, with
/// its attributes without refkv's declarations and its source metadata (`own`), then each level's
/// array, by path; and its documents and chunks, the arrays sharded as the plan asks
/// (`shard::apply_all`, ranges joined across inner chunks unless `checksums`). `copied` holds the
/// bytes of the ranges `ome_image_reads` gives. The root's document is declared for the URL `""`; a
/// caller declares it again for its own.
pub fn ome_image(origin: Origin, ir: &Ir, description: &dyn AnyDescription, copied: &Copied, checksums: bool) -> crate::error::Res<(Vec<J>, Out)> {
    let mut out = with_ome_image(origin)?.write(ir, description, "", copied, &Chunking::default())?;
    crate::project::shard::apply_all(&mut out, !checksums)?;
    let mut nodes = Vec::new();
    for (key, bytes) in &out.entries {
        let Some(path) = key.strip_suffix("zarr.json").map(|p| p.trim_end_matches('/')) else { continue };
        // as deep as the document nests (`deep::from_slice`), its members moved, not copied, and what
        // is left taken apart a level at a time
        use crate::infra::deep::{drop_json, from_slice, object};
        let mut doc: J = from_slice(bytes, &crate::infra::json::Within::OWN).map_err(|e| crate::error::Error::internal(e.to_string()))?;
        let mut attributes = match doc.get_mut("attributes").map(J::take) {
            Some(J::Object(m)) => m,
            other => {
                other.map(drop_json);
                serde_json::Map::new()
            }
        };
        let mut own = J::Null;
        if let Some(mut property) = attributes.remove(crate::out::CONVENTION_KEY) {
            own = property.get_mut(origin.name()).map(J::take).unwrap_or(J::Null);
            drop_json(property);
        }
        if let Some(c) = attributes.remove("zarr_conventions") {
            drop_json(c);
        }
        let mut node = object([("path", serde_json::json!(path)), ("attributes", J::Object(attributes)), ("own", own)]);
        if doc["node_type"] == "array" {
            node["array"] = serde_json::json!({});
        }
        drop_json(doc);
        nodes.push(node);
    }
    // the root first, then the levels in order
    nodes.sort_by_key(|n| n["path"].as_str().map(|p| (p.len(), p.to_string())));
    Ok((nodes, out))
}

// ---- reading the descriptions and plans (JSON)

/// A count or index of a description or plan (an integer, or a number written as a float).
fn n(v: &J) -> u64 {
    v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)).unwrap_or(0)
}

/// An array of a description or plan (empty when absent).
fn arr(v: &J) -> &[J] {
    v.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}





/// The value along axis `a` of the ones along `t`, `c`, `z`, `y` and `x` (any other axis: `x`'s).
fn along<T>(a: &str, [t, c, z, y, x]: [T; 5]) -> T {
    match a {
        "t" => t,
        "c" => c,
        "z" => z,
        "y" => y,
        _ => x,
    }
}

/// An image's axes: `t`, `c` and `z` when present, then `y` and `x`.
fn image_axes(t: bool, c: bool, z: bool) -> Vec<&'static str> {
    let mut axes: Vec<&'static str> = [("t", t), ("c", c), ("z", z)].iter().filter(|a| a.1).map(|a| a.0).collect();
    axes.extend(["y", "x"]);
    axes
}

/// A translation along `axes`: `x`, `y` and `z` along those, 0 along any other.
fn translation(axes: &[&str], [x, y, z]: [J; 3]) -> J {
    J::Array(axes.iter().map(|a| match *a {
        "x" => x.clone(),
        "y" => y.clone(),
        "z" => z.clone(),
        _ => serde_json::json!(0),
    }).collect())
}

/// A chunk key: `prefix` and the coordinates, joined by "/".
fn key(prefix: &str, coords: impl IntoIterator<Item = u64>) -> String {
    let mut k = String::from(prefix);
    for (i, c) in coords.into_iter().enumerate() {
        if i > 0 {
            k.push('/');
        }
        let _ = write!(k, "{c}");
    }
    k
}
