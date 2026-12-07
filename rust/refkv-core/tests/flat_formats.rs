//! The goal of making every profile its own format (d-v-b/refkv#459): no format is a child of
//! another's parser. A format reads its inputs with its own parser, description, projection and
//! detector; code several formats share is a routine (a module named `read`, on the parse side, or
//! `write`, on the projection side), which enforces no format's rules and names no parser, store run,
//! profile or description. One input may still be readable by several formats (an Imaris file is an
//! HDF5 file): the chooser picks one by its detectors' precedence, and naming a format reads the
//! input with that format alone.
//!
//! Today three families are not flat: a parent whose parser a child refines (the registry's
//! `chosen_by`, the parent's `refine.rs` and `layer.rs` hooks), and children that use the parent's
//! parser or projection. `PENDING` lists them; each change that makes a family flat removes it,
//! and a family listed there that is flat already fails the test, so the list stays true.

mod common;

use std::path::{Path, PathBuf};

use refkv_core::run::store::{StoreFormat, StoreRun};
use refkv_core::run::{Format, Run};

/// A family of formats that was a parent and its children: the parent's profile, the modules of
/// its code (under `src/formats/` and `src/project/`), and the children's profiles.
struct Family {
    parent: &'static str,
    modules: &'static [&'static str],
    children: &'static [&'static str],
}

const FAMILIES: &[Family] = &[
    Family { parent: "tiff", modules: &["tiff"], children: &["ndpi", "qptiff"] },
    Family { parent: "hdf5", modules: &["hdf5", "hdf5_nodes"], children: &["h5j", "ims"] },
    Family { parent: "zarr2", modules: &["zarr2", "zarr2_nodes"], children: &["ome-zarr"] },
];

/// The families that are not flat yet, by their parent's profile.
const PENDING: &[&str] = &["tiff", "hdf5", "zarr2"];

/// The segments after a family's module that name a routine module, which a child may import.
const ROUTINES: &[&str] = &["read", "write"];

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// The registry entries (formats/<name>/profile.json), each its name and its `chosen_by`.
fn registry() -> Vec<(String, Option<String>)> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(common::root().join("formats")).unwrap() {
        let Ok(text) = std::fs::read_to_string(e.unwrap().path().join("profile.json")) else { continue };
        let j: serde_json::Value = serde_json::from_str(&text).unwrap();
        v.push((j["name"].as_str().unwrap().to_string(), j["chosen_by"].as_str().map(str::to_string)));
    }
    v.sort();
    v
}

/// The Rust sources under `dir`, each its path and text.
fn sources(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut v = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return v };
    for e in entries {
        let p = e.unwrap().path();
        if p.is_dir() {
            v.extend(sources(&p));
        } else if p.extension().is_some_and(|x| x == "rs") {
            v.push((p.clone(), std::fs::read_to_string(&p).unwrap()));
        }
    }
    v
}

/// The paths in `text` into one of `modules` under `formats::` or `project::` whose next segment is
/// not a routine module's: each the line and the path. (A bare `formats::<m>` imports the module.)
fn non_routine_uses(text: &str, modules: &[&str]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (n, line) in text.lines().enumerate() {
        for root in ["formats::", "project::"] {
            for (at, _) in line.match_indices(root) {
                let rest = &line[at + root.len()..];
                let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                if !modules.contains(&name.as_str()) {
                    continue;
                }
                let after = &rest[name.len()..];
                let next: String = after.strip_prefix("::").unwrap_or("").chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                if !ROUTINES.contains(&next.as_str()) {
                    found.push((n + 1, format!("{root}{name}{}", if next.is_empty() { String::new() } else { format!("::{next}") })));
                }
            }
        }
    }
    found
}

/// What keeps `f` from being flat: a child the registry still gives a parent, the parent's hooks
/// for its children, a child's use of the parent's code other than its routines, and a child with
/// no format of its own that a detector chooses.
fn not_flat(f: &Family, registry: &[(String, Option<String>)]) -> Vec<String> {
    let mut why = Vec::new();
    for (name, by) in registry {
        if f.children.contains(&name.as_str()) && by.is_some() {
            why.push(format!("formats/{name}/profile.json: chosen_by {by:?}"));
        }
    }
    for hook in ["refine.rs", "layer.rs"] {
        let p = src().join("formats").join(f.parent).join(hook);
        if p.exists() {
            why.push(format!("src/formats/{}/{hook}: the parent's hooks for its children", f.parent));
        }
    }
    for child in f.children {
        let dir = src().join("formats").join(child.replace('-', "_"));
        for (path, text) in sources(&dir) {
            for (line, used) in non_routine_uses(&text, f.modules) {
                why.push(format!("{}:{line}: {used}", path.strip_prefix(src()).unwrap().display()));
            }
        }
        let own = match Format::from_name(child) {
            Some(format) => Format::SNIFFED.contains(&format),
            None => StoreFormat::from_name(child).is_some(),
        };
        if !own {
            why.push(format!("{child}: no format of its own that a detector chooses"));
        }
    }
    why
}

/// Every family is flat but those `PENDING` lists, and each of those is not flat yet; no profile
/// names a parent outside the families.
#[test]
fn every_profile_is_its_own_format() {
    let registry = registry();
    let mut wrong = Vec::new();
    for (name, by) in &registry {
        if let Some(by) = by && !FAMILIES.iter().any(|f| f.parent == by.as_str() && f.children.contains(&name.as_str())) {
            wrong.push(format!("formats/{name}/profile.json: chosen_by {by}, a parent no family lists"));
        }
    }
    for f in FAMILIES {
        let why = not_flat(f, &registry);
        match (PENDING.contains(&f.parent), why.is_empty()) {
            (true, true) => wrong.push(format!("{}: flat, so no longer PENDING", f.parent)),
            (false, false) => wrong.push(format!("{}: not flat:\n  {}", f.parent, why.join("\n  "))),
            _ => {}
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The fixtures a manifest gives one of `children`, each its key and path.
fn fixtures_of(children: &[&str]) -> Vec<(String, PathBuf)> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(common::root().join("formats")).unwrap() {
        let Ok(text) = std::fs::read_to_string(e.unwrap().path().join("conformance/manifest.jsonl")) else { continue };
        for line in text.lines() {
            let j: serde_json::Value = serde_json::from_str(line).unwrap();
            let (Some(key), Some(profile)) = (j["input"].as_str(), j["plain"]["profile"].as_str()) else { continue };
            let path = common::fixture(key);
            if children.contains(&profile) && path.exists() {
                v.push((key.to_string(), path));
            }
        }
    }
    v.sort();
    v
}

/// The format a file run of `format`, named, reads the file at `path` as, or its rejection.
fn file_named(format: Format, path: &Path) -> Result<&'static str, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).unwrap();
    let run = |file: &mut std::fs::File| -> refkv_core::error::Res<&'static str> {
        let mut r = Run::new(format, file.metadata().unwrap().len(), false, 4);
        r.named()?;
        while let Some(reqs) = r.poll()? {
            for (k, q) in reqs.iter().enumerate() {
                let parts = q.spans.iter().map(|&(a, e)| {
                    let mut b = vec![0; (e - a) as usize];
                    file.seek(SeekFrom::Start(a)).unwrap();
                    file.read_exact(&mut b).unwrap();
                    b
                }).collect();
                r.complete(k, Some(parts), 0.0)?;
            }
        }
        if r.beside() {
            return beside_named(format, path);
        }
        Ok(r.finish_copied()?.format.name())
    };
    run(&mut file).map_err(|e| if e.is_rejection() { format!("rejected: {e}") } else { format!("failed: {e}") })
}

/// The profile a store run of `format`, named, reads the file at `path` as, with the files beside
/// it that it names (spec/zarrify.md §1.9
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>): a
/// file that names siblings is read so.
fn beside_named(format: Format, path: &Path) -> refkv_core::error::Res<&'static str> {
    let store = StoreFormat::from_name(format.name())
        .ok_or_else(|| refkv_core::error::Error::internal(format!("{} has no store run", format.name())))?;
    let dir = path.parent().unwrap();
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    let read = |key: &str| std::fs::read(dir.join(key)).ok();
    let data = read(&name).unwrap();
    let mut r = StoreRun::new(store, vec![(name, data.len() as u64)], 4)?;
    r.named()?;
    while let Some(reqs) = r.poll()? {
        if reqs.is_empty() {
            for k in r.probes() {
                r.found(read(&k).map(|d| d.len() as u64))?;
            }
            continue;
        }
        for (k, q) in reqs.iter().enumerate() {
            let object = read(&q.key).unwrap();
            r.complete(k, q.spans.iter().map(|&(a, e)| object[a as usize..e as usize].to_vec()).collect())?;
        }
    }
    Ok(r.profile())
}

/// The profile a store run of `format`, named, reads the store at `path` as, or its rejection.
fn store_named(format: StoreFormat, path: &Path) -> Result<&'static str, String> {
    let files = common::walk(path);
    let objects: Vec<&Vec<u8>> = files.values().collect();
    let run = || -> refkv_core::error::Res<&'static str> {
        let mut r = StoreRun::new(format, common::listing(&files), 4)?;
        r.named()?;
        common::drive(&mut r, &objects)?;
        Ok(r.profile())
    };
    run().map_err(|e| if e.is_rejection() { format!("rejected: {e}") } else { format!("failed: {e}") })
}

/// Naming a family's parent reads each of its children's fixtures with the parent's parser alone:
/// the run is the parent's, or the parent rejects the input by its own rules; it is never a run of
/// the child. (So either format can be asked for, whatever detector would choose.)
#[test]
fn naming_a_parent_reads_its_childrens_inputs_as_its_own() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for f in FAMILIES {
        for (key, path) in fixtures_of(f.children) {
            let got = match (Format::from_name(f.parent), StoreFormat::from_name(f.parent)) {
                (Some(format), _) if path.is_file() => file_named(format, &path),
                (_, Some(format)) if path.is_dir() => store_named(format, &path),
                _ => continue,
            };
            checked += 1;
            match got {
                Ok(p) if p == f.parent => {}
                Err(e) if e.starts_with("rejected") => {}
                other => wrong.push(format!("{key} named {}: {other:?}", f.parent)),
            }
        }
    }
    assert!(checked > 50, "only {checked} fixtures of the families' children");
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
}
