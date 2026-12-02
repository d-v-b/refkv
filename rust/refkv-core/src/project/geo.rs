//! The GeoZarr conventions' metadata objects, which several formats' hierarchies declare
//! (formats/safe/spec.md §5 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#5-georeferencing-geozarr>,
//! formats/grib/spec.md).

use serde_json::{json, Value as J};

pub fn proj_cmo() -> J {
    json!({"uuid": "f17cb550-5864-4468-aeb7-f3180cfb622f",
           "schema_url": "https://raw.githubusercontent.com/zarr-conventions/proj/refs/tags/v0.1/schema.json",
           "spec_url": "https://github.com/zarr-conventions/proj/blob/v0.1/README.md",
           "name": "proj", "description": "Coordinate reference system information for geospatial data"})
}

pub fn spatial_cmo() -> J {
    json!({"uuid": "689b58e2-cf7b-45e0-9fff-9cfc0883d6b4",
           "schema_url": "https://raw.githubusercontent.com/zarr-conventions/spatial/refs/tags/v0.1/schema.json",
           "spec_url": "https://github.com/zarr-conventions/spatial/blob/v0.1/README.md",
           "name": "spatial", "description": "Spatial coordinate information"})
}
