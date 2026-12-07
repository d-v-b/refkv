//! The goal of making every profile its own format (d-v-b/refkv#459): no format is a child of
//! another's parser. A format reads its inputs with its own parser, description, projection and
//! detector; code several formats share is a routine (a module named `read` in a format's module,
//! on the parse side, or `write` in its projection's), which enforces no format's rules and names
//! no parser, store run, profile or description, or a shared module of the projection
//! (`src/project/<x>.rs`), which names no format's code but its routines. One input may still be
//! readable by several formats (an Imaris file is an HDF5 file): the chooser picks one by its
//! detectors' precedence, and naming a format reads the input with that format alone.
//!
//! Today three families are not flat: a parent whose parser a child refines (the registry's
//! `chosen_by`, the parent's `Refine` hooks and the generated `refinements` and `layers` tables),
//! and children that use the parent's parser or projection. `PENDING` lists the families and
//! `PENDING_USES` the uses of one format's code by another's (or by a routine or a shared module);
//! each change that makes a family flat, or ends a use, removes it, and an entry that is no longer
//! true fails the test, so both lists stay true.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use refkv_core::run::store::{StoreFormat, StoreRun};
use refkv_core::run::{Format, Run};

/// A family of formats that was a parent and its children, by profile.
struct Family {
    parent: &'static str,
    children: &'static [&'static str],
}

const FAMILIES: &[Family] = &[
    Family { parent: "tiff", children: &["ndpi", "qptiff"] },
    Family { parent: "hdf5", children: &["h5j", "ims"] },
    Family { parent: "zarr2", children: &["ome-zarr"] },
];

/// The families that are not flat yet, by their parent's profile.
const PENDING: &[&str] = &["tiff", "hdf5", "zarr2"];

/// The uses of a format's code (its module, or its projection's) other than its routines, by a
/// module that is not that format's: each the user and the used, as `unit_of` names them.
const PENDING_USES: &[(&str, &str)] = &[
    // the families' (d-v-b/refkv#459), each ended by the change that makes its family flat
    ("ndpi", "tiff"),
    ("qptiff", "tiff"),
    ("project::tiled", "tiff"),
    ("h5j", "hdf5"),
    ("ims", "hdf5"),
    ("project::hdf5_nodes", "hdf5"),
    ("ome_zarr", "zarr2"),
    ("project::zarr2_nodes", "zarr2"),
    ("project::zarr3_nodes", "zarr3"),
    // the others, which wait on whether the rule covers them: a format that reads another's
    // container or embeds its stream, a layout of a format, a format's parsing shared with the
    // projection, and the codec routines by name
    ("vsi", "tiff"),
    ("h5j", "mp4"),
    ("mrc_dataset", "mrc"),
    ("formats::zarr_stored", "npy"),
    ("project::data_type", "npy"),
    ("project::zarr2_nodes", "npy"),
    ("project::routines", "czi"),
    ("project::routines", "dicom"),
    ("project::routines", "npy"),
    ("project::routines", "tiff"),
    ("project::routines", "vsi"),
];

/// The segment after a format's module that names its routine module: `read` in
/// `formats::<m>`, `write` in `project::<m>`.
fn routine(root: &str) -> &'static str {
    if root == "project" { "write" } else { "read" }
}

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// A registry entry (formats/<name>/profile.json).
struct Entry {
    name: String,
    module: String,
    chosen_by: Option<String>,
    root_keys: bool,
}

fn registry() -> Vec<Entry> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(common::root().join("formats")).unwrap() {
        let Ok(text) = std::fs::read_to_string(e.unwrap().path().join("profile.json")) else { continue };
        let j: serde_json::Value = serde_json::from_str(&text).unwrap();
        let name = j["name"].as_str().unwrap().to_string();
        v.push(Entry {
            module: name.replace('-', "_"),
            chosen_by: j["chosen_by"].as_str().map(str::to_string),
            root_keys: !j["store_run"]["root_keys"].is_null(),
            name,
        });
    }
    v.sort_by(|a, b| a.name.cmp(&b.name));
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
    v.sort();
    v
}

/// The module path of the source at `path` (relative to `src/`), as build.rs mounts it: a format's
/// `project.rs` is `project::<m>` and its `layer.rs` `project::<m>::layer`; its other files are under
/// `formats::<m>` (`layouts::<m>` for a layout, which is no format, but `unit_of` names both alike).
fn module_of(path: &Path) -> Vec<String> {
    let mut parts: Vec<String> = path.iter().map(|s| s.to_str().unwrap().to_string()).collect();
    let file = parts.pop().unwrap();
    let stem = file.strip_suffix(".rs").unwrap().to_string();
    if parts.len() == 2 && parts[0] == "formats" && (stem == "project" || stem == "layer") {
        let mut m = vec!["project".to_string(), parts[1].clone()];
        if stem == "layer" {
            m.push(stem);
        }
        return m;
    }
    if stem != "mod" {
        parts.push(stem);
    }
    parts
}

/// The unit a path (from the crate's root) is in: `<m>` for a format's code (its module or its
/// projection's), `<m>::read` / `<m>::write` for its routines, `project::<x>` / `formats::<x>` for
/// a shared module, None for anything else.
fn unit_of(path: &[String], modules: &BTreeSet<String>) -> Option<String> {
    let (root, m) = (path.first()?.as_str(), path.get(1)?);
    if !["formats", "layouts", "project"].contains(&root) {
        return None;
    }
    if modules.contains(m) {
        let r = routine(root);
        return Some(if path.get(2).is_some_and(|s| s == r) { format!("{m}::{r}") } else { m.clone() });
    }
    let dir = if root == "layouts" { "formats" } else { root };
    src().join(dir).join(format!("{m}.rs")).is_file().then(|| format!("{dir}::{m}"))
}

#[derive(PartialEq, Debug)]
enum Token {
    Ident(String),
    Path,
    Open,
    Close,
    Comma,
    Other,
}

/// The tokens of `text` that paths are made of, without comments.
fn tokens(text: &str) -> Vec<Token> {
    let mut v = Vec::new();
    for line in text.lines() {
        let code = line.split("//").next().unwrap();
        let mut chars = code.chars().peekable();
        while let Some(c) = chars.next() {
            if c.is_ascii_alphabetic() || c == '_' {
                let mut id = c.to_string();
                while let Some(&d) = chars.peek().filter(|d| d.is_ascii_alphanumeric() || **d == '_') {
                    id.push(d);
                    chars.next();
                }
                v.push(Token::Ident(id));
            } else if c == ':' && chars.peek() == Some(&':') {
                chars.next();
                v.push(Token::Path);
            } else if c == '{' {
                v.push(Token::Open);
            } else if c == '}' {
                v.push(Token::Close);
            } else if c == ',' {
                v.push(Token::Comma);
            } else if !c.is_whitespace() {
                v.push(Token::Other);
            }
        }
    }
    v
}

/// The path at `t[*at..]` after `prefix`, with each of its groups (`::{a, b::c, self}`) expanded,
/// into `out`; `*at` moves past it.
fn path(t: &[Token], at: &mut usize, prefix: Vec<String>, out: &mut Vec<Vec<String>>) {
    let mut p = prefix;
    loop {
        match t.get(*at) {
            Some(Token::Ident(id)) => {
                if id != "self" {
                    p.push(id.clone());
                }
                *at += 1;
            }
            Some(Token::Open) => {
                *at += 1;
                while !matches!(t.get(*at), Some(Token::Close) | None) {
                    if t[*at] == Token::Comma {
                        *at += 1;
                        continue;
                    }
                    let before = *at;
                    path(t, at, p.clone(), out);
                    while !matches!(t.get(*at), Some(Token::Comma | Token::Close) | None) {
                        *at += 1;
                    }
                    if *at == before {
                        *at += 1;
                    }
                }
                *at += 1;
                return;
            }
            _ => break,
        }
        if t.get(*at) == Some(&Token::Path) {
            *at += 1;
        } else {
            break;
        }
    }
    out.push(p);
}

/// The paths in `text`, from the crate's root, that start at `crate`, `super`, `self` or a top
/// module that holds formats, in the module `module`.
fn paths(text: &str, module: &[String]) -> Vec<Vec<String>> {
    let t = tokens(text);
    let mut out = Vec::new();
    let mut at = 0;
    while at < t.len() {
        let starts = at == 0 || t[at - 1] != Token::Path;
        let base = match &t[at] {
            Token::Ident(id) if starts && t.get(at + 1) == Some(&Token::Path) => match id.as_str() {
                "crate" => Some((Vec::new(), at + 2)),
                "self" => Some((module.to_vec(), at + 2)),
                "super" => {
                    let mut m = module.to_vec();
                    let mut k = at;
                    while t.get(k) == Some(&Token::Ident("super".into())) && t.get(k + 1) == Some(&Token::Path) {
                        m.pop();
                        k += 2;
                    }
                    Some((m, k))
                }
                "formats" | "layouts" | "project" => Some((Vec::new(), at)),
                _ => None,
            },
            _ => None,
        };
        match base {
            Some((prefix, from)) => {
                at = from;
                path(&t, &mut at, prefix, &mut out);
            }
            None => at += 1,
        }
    }
    out
}

/// Whether `unit` is a shared module (`unit_of`'s `project::<x>` or `formats::<x>`).
fn shared(unit: &str) -> bool {
    unit.starts_with("project::") || unit.starts_with("formats::")
}

/// Each use of a format's code but its routines, or of a shared module, by a module that is not
/// that unit: the user's and the used's units, and where. The users are the sources under
/// `src/formats` and `src/project` but the modules that mount the formats (`formats/mod.rs`,
/// `project/mod.rs`), which name every format and share nothing.
fn uses(modules: &BTreeSet<String>) -> BTreeMap<(String, String), Vec<String>> {
    let mut found: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for dir in ["formats", "project"] {
        for (path, text) in sources(&src().join(dir)) {
            let rel = path.strip_prefix(src()).unwrap();
            let Some(user) = unit_of(&module_of(rel), modules) else { continue };
            for p in paths(&text, &module_of(rel)) {
                let Some(used) = unit_of(&p, modules) else { continue };
                if (modules.contains(&used) || shared(&used)) && used != user {
                    let at = format!("{}: {}", rel.display(), p.join("::"));
                    found.entry((user.clone(), used)).or_default().push(at);
                }
            }
        }
    }
    found
}

/// The modules of the registry's profiles.
fn modules(registry: &[Entry]) -> BTreeSet<String> {
    registry.iter().map(|e| e.module.clone()).collect()
}

/// No format's code is used by another format's, by a routine or by a shared module, but the uses
/// `PENDING_USES` lists, each of which is still made.
#[test]
fn no_format_uses_another_formats_code_but_its_routines() {
    let modules = modules(&registry());
    let mut found = uses(&modules);
    found.retain(|(_, used), _| modules.contains(used));
    let pending: BTreeSet<(String, String)> =
        PENDING_USES.iter().map(|&(a, b)| (a.to_string(), b.to_string())).collect();
    let mut wrong = Vec::new();
    for ((user, used), at) in &found {
        if !pending.contains(&(user.clone(), used.clone())) {
            wrong.push(format!("{user} uses {used}:\n    {}", at.join("\n    ")));
        }
    }
    for (user, used) in &pending {
        if !found.contains_key(&(user.clone(), used.clone())) {
            wrong.push(format!("{user} no longer uses {used}, so it is no longer PENDING_USES"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The sources that hold a parent's hooks for its children: a `Refine` trait, or a use of the
/// generated `refinements` or `layers` tables.
fn hooks() -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in sources(&src()) {
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap();
            if code.contains("trait Refine") || code.contains("refinements::") || code.contains("layers.rs") {
                found.push(format!("{}:{}", path.strip_prefix(src()).unwrap().display(), n + 1));
            }
        }
    }
    found
}

/// What keeps `f` from being flat: a child the registry still gives a parent, a use between a child
/// and the parent (either way, or through a shared module), and a child with no format of its own
/// that a detector chooses.
fn not_flat(f: &Family, registry: &[Entry], uses: &BTreeMap<(String, String), Vec<String>>) -> Vec<String> {
    let mut why = Vec::new();
    let uses_ = |a: &str, b: &str| uses.contains_key(&(a.to_string(), b.to_string()));
    let parent = f.parent.replace('-', "_");
    for child in f.children {
        let e = registry.iter().find(|e| e.name == *child).unwrap();
        if let Some(by) = &e.chosen_by {
            why.push(format!("formats/{child}/profile.json: chosen_by {by}"));
        }
        let m = e.module.as_str();
        if uses_(m, &parent) || uses_(&parent, m) {
            why.push(format!("{m} and {parent}: one uses the other"));
        }
        for ((user, through), _) in uses.iter().filter(|((_, used), _)| shared(used)) {
            if (user == m && uses_(through, &parent)) || (user == &parent && uses_(through, m)) {
                why.push(format!("{user} uses {through}, which uses {}", if user == m { &parent } else { m }));
            }
        }
        let own = match Format::from_name(child) {
            Some(format) => Format::SNIFFED.contains(&format),
            None => StoreFormat::from_name(child).is_some() && e.root_keys,
        };
        if !own {
            why.push(format!("{child}: no format of its own that a detector chooses"));
        }
    }
    why
}

/// Every family is flat but those `PENDING` lists, and each of those is not flat yet; no profile
/// names a parent outside the families; while no family is pending, no parent's hooks remain.
#[test]
fn every_profile_is_its_own_format() {
    let registry = registry();
    let uses = uses(&modules(&registry));
    let mut wrong = Vec::new();
    for e in &registry {
        if let Some(by) = &e.chosen_by
            && !FAMILIES.iter().any(|f| f.parent == by.as_str() && f.children.contains(&e.name.as_str()))
        {
            wrong.push(format!("formats/{}/profile.json: chosen_by {by}, a parent no family lists", e.name));
        }
    }
    for f in FAMILIES {
        let why = not_flat(f, &registry, &uses);
        match (PENDING.contains(&f.parent), why.is_empty()) {
            (true, true) => wrong.push(format!("{}: flat, so no longer PENDING", f.parent)),
            (false, false) => wrong.push(format!("{}: not flat:\n  {}", f.parent, why.join("\n  "))),
            _ => {}
        }
    }
    let hooks = hooks();
    match (PENDING.is_empty(), hooks.is_empty()) {
        (true, false) => wrong.push(format!("no family is pending, but hooks remain:\n  {}", hooks.join("\n  "))),
        (false, true) => wrong.push("no hooks remain, so PENDING is empty".to_string()),
        _ => {}
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The fixtures a manifest gives `profile`, each its key and path.
fn fixtures_of(profile: &str) -> Vec<(String, PathBuf)> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(common::root().join("formats")).unwrap() {
        let Ok(text) = std::fs::read_to_string(e.unwrap().path().join("conformance/manifest.jsonl")) else { continue };
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let j: serde_json::Value = serde_json::from_str(line).unwrap();
            let (Some(key), Some(p)) = (j["input"].as_str(), j["plain"]["profile"].as_str()) else { continue };
            let path = common::fixture(key);
            if p == profile && path.exists() {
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
/// file that names siblings is read so. A probe is found at its key, or at a sibling whose name
/// differs only in case.
fn beside_named(format: Format, path: &Path) -> refkv_core::error::Res<&'static str> {
    let store = StoreFormat::from_name(format.name())
        .ok_or_else(|| refkv_core::error::Error::internal(format!("{} has no store run", format.name())))?;
    let dir = path.parent().unwrap();
    let names: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_str().unwrap().to_string()).collect();
    let read = |key: &str| std::fs::read(dir.join(key)).ok();
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    let size = std::fs::metadata(path).unwrap().len();
    let mut r = StoreRun::new(store, vec![(name, size)], 4)?;
    r.named()?;
    while let Some(reqs) = r.poll()? {
        if reqs.is_empty() {
            for k in r.probes() {
                match names.iter().find(|n| n.eq_ignore_ascii_case(&k)) {
                    Some(n) if *n == k => r.found(Some(std::fs::metadata(dir.join(n)).unwrap().len()))?,
                    Some(n) => r.found_as(std::fs::metadata(dir.join(n)).unwrap().len(), n)?,
                    None => r.found(None)?,
                }
            }
            continue;
        }
        for (k, q) in reqs.iter().enumerate() {
            let object = read(&q.key)
                .ok_or_else(|| refkv_core::error::Error::internal(format!("no object {:?}", q.key)))?;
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
/// the child. (So either format can be asked for, whatever detector would choose.) Each child has
/// fixtures, and the parent reads some of each family's.
#[test]
fn naming_a_parent_reads_its_childrens_inputs_as_its_own() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for f in FAMILIES {
        let mut read = 0;
        for child in f.children {
            let fixtures = fixtures_of(child);
            if fixtures.is_empty() {
                wrong.push(format!("{child}: no fixtures"));
            }
            for (key, path) in fixtures {
                let got = match (Format::from_name(f.parent), StoreFormat::from_name(f.parent)) {
                    (Some(format), _) if path.is_file() => file_named(format, &path),
                    (_, Some(format)) if path.is_dir() => store_named(format, &path),
                    _ => Err(format!("failed: {} reads no input like {key}", f.parent)),
                };
                checked += 1;
                match got {
                    Ok(p) if p == f.parent => read += 1,
                    Err(e) if e.starts_with("rejected") => {}
                    other => wrong.push(format!("{key} named {}: {other:?}", f.parent)),
                }
            }
        }
        if read == 0 {
            wrong.push(format!("{} reads none of its children's fixtures", f.parent));
        }
    }
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
}

/// The scan resolves paths from the crate's root (`super`, `self`, groups, a bare top module, not
/// comments), mounts sources as build.rs does, and names each path's unit.
#[test]
fn the_scan_resolves_paths_mounts_sources_and_names_units() {
    let p = |s: &str| s.split("::").map(str::to_string).collect::<Vec<_>>();
    let text = "use super::super::tiff::{self, plan::{A, B}};\n\
                let n = super::frame(b); // crate::formats::mp4\n\
                let r = crate::formats::zarr2::Refine;\n\
                use crate::{formats::{npy, dicom::syntax}, ir::Ir};\n\
                use self::x::Y;\n\
                let c = a::b::c; let d = formats::hdf5::read::X;";
    let want: Vec<Vec<String>> = [
        "formats::tiff", "formats::tiff::plan::A", "formats::tiff::plan::B", "formats::ndpi::frame",
        "formats::zarr2::Refine", "formats::npy", "formats::dicom::syntax", "ir::Ir",
        "formats::ndpi::describe::x::Y", "formats::hdf5::read::X",
    ].iter().map(|s| p(s)).collect();
    assert_eq!(paths(text, &p("formats::ndpi::describe")), want);

    for (path, module) in [
        ("formats/h5j/project.rs", "project::h5j"),
        ("formats/zarr2/layer.rs", "project::zarr2::layer"),
        ("formats/ndpi/plan/grid.rs", "formats::ndpi::plan::grid"),
        ("formats/h5j/mod.rs", "formats::h5j"),
        ("project/tiled.rs", "project::tiled"),
    ] {
        assert_eq!(module_of(Path::new(path)), p(module), "{path}");
    }

    let modules = modules(&registry());
    for (path, unit) in [
        ("formats::hdf5::Hdf5", Some("hdf5")),
        ("formats::hdf5::read::X", Some("hdf5::read")),
        ("project::hdf5::write::X", Some("hdf5::write")),
        ("project::hdf5::read::X", Some("hdf5")),
        ("project::mrc::image", Some("mrc")),
        ("layouts::mrc_dataset::X", Some("mrc_dataset")),
        ("project::tiled::X", Some("project::tiled")),
        ("formats::zarr_stored::X", Some("formats::zarr_stored")),
        ("project::along", None),
        ("ir::Ir", None),
    ] {
        assert_eq!(unit_of(&p(path), &modules).as_deref(), unit, "{path}");
    }
}
