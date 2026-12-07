//! OME-Zarr, a refinement of the Zarr v2 store format (formats/ome-zarr/spec.md): whether a Zarr
//! v2 store's root declares OME-NGFF 0.4 (spec/zarrify.md §1.4
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>), its detector, which
//! the store chooser asks before any parser, and a run that names OME-Zarr asks again
//! (`crate::formats::zarr2::refine`). What refkv's convention writes of such a store,
//! the OME groups, the checks of formats/ome-zarr/spec.md §4
//! <https://github.com/d-v-b/refkv/blob/main/formats/ome-zarr/spec.md#4-validation> and the OME
//! layer, is its projection's (`project.rs`, `crate::project::ome_zarr`).

use crate::ir::Res;
use crate::infra::json::Jv;
use crate::formats::zarr2::refine::Claim;

pub(crate) fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_string() } else { format!("{parent}/{name}") }
}

/// What the claim reads of a JSON value, as the frozen profile's Python reads it.
pub(crate) trait Read {
    /// The text of a string with no unpaired surrogate (a string with one names no key and
    /// equals no constant).
    fn s(&self) -> Option<&str>;
    fn as_arr(&self) -> Option<&Vec<Jv>>;
}

impl Read for Jv {
    fn s(&self) -> Option<&str> {
        match self {
            Jv::Str(s) if s.lone.is_empty() => Some(&s.text),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&Vec<Jv>> {
        match self {
            Jv::Arr(a) => Some(a),
            _ => None,
        }
    }
}

/// A relative path (§3 <https://github.com/d-v-b/refkv/blob/main/formats/ome-zarr/spec.md#3-ome-groups>): one or more segments separated by `/`, none empty, `.` or `..`.
pub fn rel_path(p: Option<&Jv>) -> bool {
    p.and_then(|v| v.s()).is_some_and(|s| !s.is_empty() && s.split('/').all(|x| !x.is_empty() && x != "." && x != ".."))
}

fn multiscales_04(a: &Jv) -> bool {
    a.get("multiscales").and_then(|m| m.as_arr()).is_some_and(|ms| ms.iter().any(|m| m.get("version").and_then(|v| v.s()) == Some("0.4")))
}
fn version_04(a: &Jv, k: &str) -> bool {
    a.get(k).is_some_and(|v| v.is_obj() && v.get("version").and_then(|v| v.s()) == Some("0.4"))
}

/// The OME-Zarr refinement of Zarr v2 to its parser (its registry `chosen_by` is `zarr2`): a store
/// whose root declares OME-NGFF 0.4 is OME-Zarr's ([`declares_04`]). Its layer is its projection's
/// (`crate::project::ome_zarr::Refinement`).
pub struct Refinement;

impl crate::formats::zarr2::Refine for Refinement {
    fn claims(&self, listed: &dyn Fn(&str) -> bool, doc: &mut dyn FnMut(&str) -> Option<Res<Jv>>) -> Res<Claim> {
        declares_04(listed, doc)
    }
    fn unclaimed(&self) -> crate::error::Error {
        crate::error::Error::rejected(
            "not an OME-Zarr 0.4 store: the Zarr v2 store format found no OME-NGFF 0.4 image, plate or bioformats2raw layout at its root",
        )
    }
}

/// Does the root of a Zarr v2 store declare OME-NGFF 0.4 (spec/zarrify.md §1.4
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>)? `doc(key)` is
/// a document's value (Err: the rejection), or None while it is not read.
fn declares_04(listed: &dyn Fn(&str) -> bool, doc: &mut dyn FnMut(&str) -> Option<Res<Jv>>) -> Res<Claim> {
    if listed(".zarray") {
        return Ok(Claim::No);
    }
    // a group's attributes, when it has .zgroup and .zattrs and they are an object
    let mut attrs = |path: &str| -> Res<Result<Option<Jv>, String>> {
        if !listed(&join(path, ".zgroup")) || !listed(&join(path, ".zattrs")) {
            return Ok(Ok(None));
        }
        let k = join(path, ".zattrs");
        match doc(&k) {
            None => Ok(Err(k)),
            Some(r) => Ok(Ok(Some(r?).filter(|a| a.is_obj()))),
        }
    };
    macro_rules! got {
        ($e:expr) => {
            match $e? {
                Ok(v) => v,
                Err(k) => return Ok(Claim::Need(k)),
            }
        };
    }
    let Some(a) = got!(attrs("")) else { return Ok(Claim::No) };
    if multiscales_04(&a) || version_04(&a, "plate") || version_04(&a, "well") {
        return Ok(Claim::Yes);
    }
    if !a.has("bioformats2raw.layout") {
        return Ok(Claim::No);
    }
    let mut q = None;
    if let Some(plate) = a.get("plate") {
        let w0 = plate.get("wells").and_then(|w| w.as_arr()).and_then(|w| w.first()).filter(|w| w.is_obj());
        if let Some(w0) = w0.filter(|w| rel_path(w.get("path"))) {
            let w = w0.get("path").and_then(|p| p.s()).unwrap().to_string();
            let wa = got!(attrs(&w));
            let well = wa.as_ref().and_then(|wa| wa.get("well")).filter(|x| x.is_obj());
            let i0 = well.and_then(|x| x.get("images")).and_then(|i| i.as_arr()).and_then(|i| i.first()).filter(|i| i.is_obj());
            if let Some(i0) = i0.filter(|i| rel_path(i.get("path"))) {
                q = Some(join(&w, i0.get("path").and_then(|p| p.s()).unwrap()));
            }
        }
    } else {
        q = Some("0".to_string());
        let oa = got!(attrs("OME"));
        let s0 = oa.as_ref().and_then(|o| o.get("series")).and_then(|s| s.as_arr()).and_then(|s| s.first()).cloned();
        if let Some(s0) = s0.filter(|s| rel_path(Some(s))) {
            q = Some(s0.s().unwrap().to_string());
        }
    }
    let Some(q) = q else { return Ok(Claim::No) };
    let qa = got!(attrs(&q));
    Ok(if qa.is_some_and(|qa| multiscales_04(&qa)) { Claim::Yes } else { Claim::No })
}
