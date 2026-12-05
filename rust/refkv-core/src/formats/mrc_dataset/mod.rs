//! The MRC dataset layout (formats/mrc-dataset/spec.md
//! <https://github.com/d-v-b/refkv/blob/main/formats/mrc-dataset/spec.md>): the group `dataset`
//! beside MRC's image (formats/mrc/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#4-the-image>), in the same
//! hierarchy, which xarray opens as a dataset with named dimensions and coordinates in angstroms.
//! Its data variable's chunks are the image's, so it is written into the hierarchy of refkv's
//! convention of the file, each of its entries beside the image's entry it repeats.

use crate::error::{Error, Res};
use crate::formats::mrc::description::Description;
use crate::formats::Format;
use crate::layouts::{Input, Options, Origin};
use crate::out::{declared_group, gzip_array, Chunking, Out};
use crate::project::mrc::{image, index, Image};
use serde_json::{json, Map, Value as J};

/// The dataset's group, a child of the root (§1
/// <https://github.com/d-v-b/refkv/blob/main/formats/mrc-dataset/spec.md#1-declaration>).
const DATASET: &str = "dataset";
/// The most values of a chunk of a coordinate variable (conventions §9
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>).
const COORD_CHUNK: u64 = 1 << 17;

/// The MRC dataset layout, of a parse of an MRC file.
pub struct Layout;

impl crate::layouts::Beside for Layout {
    fn node(&self) -> &'static str {
        DATASET
    }
    fn of(&self, origin: Origin) -> bool {
        origin == Origin::File(Format::Mrc)
    }
    /// Every MRC file.
    fn admit(&self, _: &Input, _: &Chunking) -> Res<()> {
        Ok(())
    }
    /// Nothing: its chunks are the image's.
    fn reads(&self, _: &Input, _: &Chunking) -> Res<Vec<(u64, u64)>> {
        Ok(Vec::new())
    }
    fn write_into(&self, input: &Input, options: &Options, out: &mut Out) -> Res<()> {
        let description: &Description = input.description.get()?;
        let plan = crate::project::mrc::plan(input.ir, description, &options.chunking)?;
        let Image { own, array, voxel, origin, placed, range, .. } = image(input.ir, description, &plan)?;
        // the data variable: the image's array under the dataset's dimension names (§2
        // <https://github.com/d-v-b/refkv/blob/main/formats/mrc-dataset/spec.md#2-the-data-variable>)
        let names = &plan.names;
        let dims: Vec<&str> = match plan.kind {
            "image" => names[1..].to_vec(),
            "image_stack" => std::iter::once("section").chain(names[1..].iter().copied()).collect(),
            "volume_stack" => std::iter::once("volume").chain(names.iter().copied()).collect(),
            _ => names.clone(),
        };
        let mut data = array;
        data["dimension_names"] = json!(dims);
        if let Some((lo, hi)) = range {
            data["attributes"]["actual_range"] = json!([lo, hi]);
        }
        // the group (§1
        // <https://github.com/d-v-b/refkv/blob/main/formats/mrc-dataset/spec.md#1-declaration>), and
        // the data variable, after the image's array
        let group = declared_group(Map::new(), "mrc-dataset", Some(options.url), Some(J::Object(own)));
        let mut documents = vec![
            (format!("{DATASET}/zarr.json"), crate::infra::json::to_text(&group).into_bytes()),
            (format!("{DATASET}/data/zarr.json"), crate::infra::json::to_text(&data).into_bytes()),
        ];
        // each of its chunks: the same reference, or the same copied bytes, as the image's
        let chunk = |k: &str| k.strip_prefix("0/c/").map(|c| format!("{DATASET}/data/c/{c}"));
        out.splice_entries(|k, v| match (k, chunk(k)) {
            ("0/zarr.json", _) => std::mem::take(&mut documents),
            (_, Some(at)) => vec![(at, v.to_vec())],
            _ => Vec::new(),
        })?;
        if !documents.is_empty() {
            return Err(Error::internal("the MRC dataset beside a hierarchy without the image's array"));
        }
        out.splice_refs(|k, parts| chunk(k).map(|at| vec![(at, parts.to_vec())]).unwrap_or_default())?;
        // the coordinates (§3
        // <https://github.com/d-v-b/refkv/blob/main/formats/mrc-dataset/spec.md#3-coordinates>):
        // the index along each spatial dimension with a voxel size, which CF's scale_factor and
        // add_offset make o + i * s; delta-coded and deflated (conventions §9
        // <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>)
        for (k, a) in dims.iter().enumerate() {
            let Some(s) = ["x", "y", "z"].contains(a).then(|| voxel[index(a)]).flatten() else { continue };
            let o = if placed { origin[index(a)] } else { 0.0 };
            let filters = vec![json!({"name": "numcodecs.delta", "configuration": {"dtype": "<u4"}})];
            let attributes = json!({"units": "angstrom", "scale_factor": s, "add_offset": o});
            gzip_array(out, &format!("{DATASET}/{a}"), "uint32", plan.shape[k], COORD_CHUNK, a, filters, attributes, |q, c| index_chunk(q * c, c));
        }
        Ok(())
    }
}

/// The values of a chunk of an index coordinate (conventions §9
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>): the indexes
/// `first .. first + count` (the ramp goes on past the array's end, into the padding), as
/// numcodecs' delta codes them (the first as it is, then each less the one before), as
/// little-endian u32.
fn index_chunk(first: u64, count: u64) -> Vec<u8> {
    let mut raw = Vec::with_capacity((count * 4) as usize);
    raw.extend_from_slice(&(first as u32).to_le_bytes());
    for _ in 1..count {
        raw.extend_from_slice(&1u32.to_le_bytes());
    }
    raw
}
