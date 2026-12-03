//! What the description of an object says of it, which refkv's hierarchy (`crate::project::hdf5_nodes`)
//! and the parser of a refinement (H5J's) both read: its dataset, netCDF-4's and HDF5's dimension
//! scales, and its fill value as JSON.

use super::description::{Dataset, Object};
use super::types::{self, Dt, Present};
use serde_json::{json, Value as J};

/// The start of the `NAME` of a netCDF-4 dimension scale that is no variable.
const NOT_A_VARIABLE: &str = "This is a netCDF dimension but not a netCDF variable";

/// An object's dataset description, when it reads.
pub fn dataset_of(o: &Object) -> Option<&Dataset> {
    match &o.dataset {
        Some(Ok(d)) => Some(d),
        _ => None,
    }
}

/// The text of the fixed-length string attribute `CLASS` or `NAME` that the dataset's dimension
/// scale structures give, to its first NUL.
fn scale_text(o: &Object, name: bool) -> Option<&str> {
    let s = dataset_of(o)?.dimension_scale.as_ref()?;
    if name { s.name.as_deref() } else { s.class.as_deref() }
}

/// Whether the dataset is the dimension scale netCDF-4 writes for a dimension with no variable,
/// whose `NAME` says so (formats/hdf5/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#3-datasets>).
pub fn dimension_only(o: &Object) -> bool {
    scale_text(o, true).is_some_and(|t| t.starts_with(NOT_A_VARIABLE))
}

/// Whether the dataset is a dimension scale (its `CLASS` is `DIMENSION_SCALE`).
pub fn is_scale(o: &Object) -> bool {
    scale_text(o, false) == Some("DIMENSION_SCALE")
}

/// The JSON fill value of a dataset of `dt` presented as `p`, from the fill value message's
/// bytes `f`; None when the data type has no JSON form of it.
pub fn fill_json(dt: &Dt, p: &Present, f: &[u8]) -> Option<J> {
    struct NoLookup;
    impl types::Lookup for NoLookup {
        fn heap(&self, _: u64, _: u64) -> Option<Vec<u8>> {
            None
        }
        fn path(&self, _: u64) -> Option<String> {
            None
        }
    }
    match p {
        Present::Strings | Present::References | Present::Records(_) => Some(json!("")),
        // a fixed-length string's bytes, each the one value
        Present::Typed(t) if types::is_text(t) => f.iter().all(|&b| b == f[0]).then(|| json!(f.first().copied().unwrap_or(0))),
        // an integer's exact value whatever its magnitude, as Zarr v3 writes one, at the top
        // level and as an enumeration's or a compound's member alike (formats/hdf5/spec.md §6
        // <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>)
        Present::Typed(_) => types::value_json(dt, f, &NoLookup),

    }
}
