//! What the store projections share: the key of an object under `refkv_source/objects/`
//! (spec/zarrify.md §1.1
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>, **The
//! source's bytes**), a node's declaration, the canonical decimal of a chunk index, and the output
//! keys the archive allows. Zarr v2 (`src/formats/zarr2/`) uses them, and so do the other store
//! formats.

use crate::error::Error;

use crate::infra::json::Jv;
use crate::out::{convention, root_property, CONVENTION_KEY};
use serde_json::Value as J;

/// The prefix of the other objects' keys.
pub const OBJECTS: &str = "refkv_source/objects/";

/// The hierarchy's key of the object `key`: under `refkv_source/objects/`, with `~` appended to
/// a last segment that is `zarr.json`, `.zarray` or `.zgroup` followed by any number of `~`, so
/// that no Zarr reader opens a node there (spec/conventions.md §8
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes>, **Escaping**).
pub fn object_key(key: &str) -> String {
    let last = key.rsplit('/').next().unwrap_or("");
    let base = last.trim_end_matches('~');
    let tilde = matches!(base, "zarr.json" | ".zarray" | ".zgroup");
    format!("{OBJECTS}{key}{}", if tilde { "~" } else { "" })
}

/// A node's attributes: the convention declared when the node is the root (`url`) or has
/// source metadata `s` (conventions
/// §2 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>).
pub fn declare(profile: &str, url: Option<&str>, s: Option<Jv>) -> Jv {
    let mut value = match url {
        Some(u) => Jv::from_j(&J::Object(root_property(profile, u))),
        None => Jv::obj(vec![]),
    };
    if let Some(s) = s.filter(|s| !s.is_empty_object()) {
        value.set(profile, s);
    }
    if value.is_empty_object() {
        return value;
    }
    Jv::obj(vec![("zarr_conventions", Jv::Arr(vec![Jv::from_j(&convention(profile))])), (CONVENTION_KEY, value)])
}

/// A decimal integer without leading zeros, below `limit`.
pub fn canonical_index(s: &str, limit: u64) -> bool {
    !s.is_empty() && s.len() <= 17 && s.bytes().all(|c| c.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
        && s.parse::<u64>().is_ok_and(|v| v < limit)
}

/// Is `rest` (a key below an array) one of the array's chunk keys, as Zarr v2 and Zarr v3's `v2`
/// encoding write them (formats/zarr2/spec.md
/// §3.2 <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#32-chunks>)?
pub fn v2_chunk(rest: &str, grid: &[u64], sep: &str) -> bool {
    if grid.is_empty() {
        return rest == "0";
    }
    if sep == "." && rest.contains('/') {
        return false;
    }
    let parts: Vec<&str> = rest.split(sep).collect();
    parts.len() == grid.len() && parts.iter().zip(grid).all(|(s, &n)| canonical_index(s, n))
}

/// Rejects the output keys spec/bindings/vzip.md does not allow.
pub fn check_key(key: &str) -> crate::error::Res<()> {
    if key.len() > 65535 {
        return Err(Error::rejected("an output key is longer than 65535 bytes"));
    }
    if key.starts_with("__vz__/") {
        return Err(Error::rejected(format!("output key {key:?} is in the reserved __vz__/ space")));
    }
    Ok(())
}
