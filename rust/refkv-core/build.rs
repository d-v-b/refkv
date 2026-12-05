//! What each profile adds to the crate, generated from the profile registry,
//! ../../formats/<name>/profile.json beside the crates (one file per profile, at the repository's
//! root, and at the sdist's; tools/profiles.py validates it),
//! so that adding a format adds its own files and edits no shared list:
//!
//! - `modules.rs`, included by src/formats/mod.rs: `pub mod <m>` for every profile but a layout,
//!   from its directory's src/formats/<m>/mod.rs (`<m>` the profile's name, `-` as `_`);
//! - `projections.rs`, included by src/project/mod.rs: `pub mod <m>` for every profile with a
//!   projection module, src/formats/<m>/project.rs, which every profile that a run reads has;
//! - `formats.rs`, included by src/formats/mod.rs: `Format`, one variant per file profile (kind
//!   `file` or `both`), each with its module's `Profile`, the format (`crate::formats::File`), and the
//!   order in which a file's first bytes are tested (the registry's `sniff`, ties by name);
//! - `store_formats.rs`, included by src/formats/mod.rs: `StoreFormat`, one variant per profile with
//!   a `store_run`, each with its module's `Store`, the format (`crate::formats::Store`), and
//!   `StoreFormat::CHOSEN`, the keys that choose a store's format (the registry's
//!   `store_run.root_keys`), in their precedence order, which the hosts' `choose_profile` reads;
//! - `conventions.rs`, included by src/layouts/mod.rs: `Format::convention` and
//!   `StoreFormat::convention`, each format's projection's `Convention` or `StoreConvention`, refkv's
//!   convention of it (`crate::layouts::Convention`), with the checks that each reads the
//!   description its parser gives;
//! - `layouts.rs`, included by src/layouts/mod.rs: `pub mod <m>` for each layout of the registry
//!   (kind `layout`), from src/formats/<m>/mod.rs, and `BESIDE`, each one's `Layout`
//!   (`crate::layouts::Beside`), by name;
//! - `refinements.rs`, included by src/formats/mod.rs: for each container (a profile some profile's
//!   `chosen_by` names), the table of its refinements, by name, each its module's `Refinement`,
//!   which fills the hooks of the container's src/formats/<c>/refine.rs, and `chosen_by`, the
//!   container of a profile;
//! - `layers.rs`, included by src/project/mod.rs: for each container whose src/formats/<c>/layer.rs
//!   says what a refinement adds to refkv's convention, the table of its refinements, by name, each
//!   its projection's `Refinement`;
//! - `registry.rs`, included by src/out.rs: the registry's entries, by name;
//! - `schemas.rs`, included by src/rules.rs: the source models, src/formats/<m>/schema.json, by the
//!   profile's name;
//! - `rejects_<dir>.rs`, which the integration test tests/<dir>.rs includes (`-` as `_`): a
//!   `reject!(test, "input", "message")` line per case of the repository's table of the inputs
//!   in the fixture directory `<dir>` its profile rejects (where tools/paths.json's template
//!   `rejects` puts it), so that the Rust tests and the Python ones
//!   (python/tests/ir/test_rejects.py) read one table. Outside the repository (a packaged crate,
//!   which has no tools/paths.json) there are no tables, and none is written.

use std::fmt::Write;
use std::path::{Path, PathBuf};

struct Entry {
    name: String,
    title: String,
    kind: String,
    sniff: Option<i64>,
    /// the container this profile refines, whose parser reads it (and chooses it, for a profile
    /// with no signature or detector)
    chosen_by: Option<String>,
    store_run: Option<StoreRun>,
    path: PathBuf,
}

/// An entry's `store_run`: its `form`, the named file a rejection names, its `named`, and for a
/// listed run the keys that choose it, its `root_keys`.
struct StoreRun {
    form: String,
    named: Option<String>,
    case: bool,
    root_keys: Option<RootKeys>,
}

/// A listed store run's `root_keys`: its precedence, and the keys at the root any one of which
/// chooses it, or the suffix a key at any depth chooses it by.
struct RootKeys {
    precedence: i64,
    names: Vec<String>,
    suffix: Option<String>,
}

impl Entry {
    /// The module's name: the profile's, `-` as `_`.
    fn module(&self) -> String {
        self.name.replace('-', "_")
    }
    /// The variant's name: the profile's in upper camel case.
    fn variant(&self) -> String {
        self.name
            .split('-')
            .map(|w| {
                let mut c = w.chars();
                c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
            })
            .collect()
    }
}

/// A path as a Rust string literal.
fn lit(p: &Path) -> String {
    format!("{:?}", p.to_str().expect("a UTF-8 path"))
}

/// `StoreFormat`, one variant per entry with a `store_run`: the names, titles and named files the hosts
/// ask for, and the parser and projection in each profile's own modules.
fn store_formats(all: &[Entry]) -> String {
    let runs: Vec<(&Entry, &StoreRun)> = all.iter().filter_map(|e| Some((e, e.store_run.as_ref()?))).collect();
    let mut text = String::from(
        "/// A store run's format (a profile with a `store_run` in the registry), which a store run reads.\n\
         /// Generated by build.rs from the registry (formats/<name>/profile.json).\n\
         #[derive(Clone, Copy, PartialEq, Eq, Debug)]\npub enum StoreFormat {\n",
    );
    for (e, _) in &runs {
        writeln!(text, "    /// The {} profile's store run (formats/{}/spec.md).\n    {},", e.title, e.name, e.variant()).unwrap();
    }
    text.push_str("}\n\nimpl StoreFormat {\n    pub fn from_name(s: &str) -> Option<StoreFormat> {\n        match s {\n");
    for (e, _) in &runs {
        writeln!(text, "            {:?} => Some(StoreFormat::{}),", e.name, e.variant()).unwrap();
    }
    text.push_str("            _ => None,\n        }\n    }\n\n    /// The format's name: its profile's in the registry.\n    pub fn name(self) -> &'static str {\n        match self {\n");
    for (e, _) in &runs {
        writeln!(text, "            StoreFormat::{} => {:?},", e.variant(), e.name).unwrap();
    }
    text.push_str("        }\n    }\n\n    /// The format's title, as a rejection names it.\n    pub fn title(self) -> &'static str {\n        match self {\n");
    for (e, _) in &runs {
        writeln!(text, "            StoreFormat::{} => {:?},", e.variant(), e.title).unwrap();
    }
    text.push_str("        }\n    }\n\n    /// The named file, as a rejection names it; None for a store a listing finds.\n    pub fn named(self) -> Option<&'static str> {\n        match self {\n");
    for (e, run) in &runs {
        writeln!(text, "            StoreFormat::{} => {:?},", e.variant(), run.named.as_deref()).unwrap();
    }
    text.push_str("        }\n    }\n\n    /// Whether the format's writers name files in another case than they have.\n    pub fn case(self) -> bool {\n        match self {\n");
    for (e, run) in &runs {
        writeln!(text, "            StoreFormat::{} => {},", e.variant(), run.case).unwrap();
    }
    let mut chosen: Vec<(&Entry, &RootKeys)> = runs.iter().filter_map(|(e, r)| Some((*e, r.root_keys.as_ref()?))).collect();
    chosen.sort_by_key(|(_, k)| k.precedence);
    text.push_str("        }\n    }\n\n    /// The formats a store's keys choose (the registry's `store_run.root_keys`), in the order\n    /// they are tested: each with the keys at the root any one of which chooses it, or the\n    /// suffix of a key at any depth that does.\n    pub const CHOSEN: &'static [(StoreFormat, ChosenBy)] = &[\n");
    for (e, k) in &chosen {
        let by = match &k.suffix {
            Some(s) => format!("ChosenBy::Suffix({s:?})"),
            None => format!("ChosenBy::RootKeys(&{:?})", k.names),
        };
        writeln!(text, "        (StoreFormat::{}, {by}),", e.variant()).unwrap();
    }
    text.push_str("    ];\n\n    /// The format: its module's `Store`.\n    pub fn store(self) -> &'static dyn crate::formats::AnyStore {\n        match self {\n");
    for (e, _) in &runs {
        writeln!(text, "            StoreFormat::{} => &crate::formats::{}::Store,", e.variant(), e.module()).unwrap();
    }
    text.push_str("        }\n    }\n}\n");
    text
}

/// `conventions.rs`, which layouts/mod.rs includes: refkv's convention of each format of a file
/// (`Format::convention`) and of each store run (`StoreFormat::convention`), its projection's, with
/// the checks that each reads the description its parser gives. The formats themselves
/// (`formats.rs`, `store_formats.rs`) are the input side's, which names no projection.
fn conventions(files: &[&Entry], all: &[Entry]) -> String {
    let mut text = String::from("impl crate::formats::Format {\n    /// refkv's convention of the format: its projection's `Convention`.\n    pub fn convention(self) -> &'static dyn crate::layouts::AnyConvention {\n        match self {\n");
    for e in files {
        writeln!(text, "            crate::formats::Format::{} => &crate::project::{}::Convention,", e.variant(), e.module()).unwrap();
    }
    text.push_str("        }\n    }\n}\n\nimpl crate::formats::StoreFormat {\n    /// refkv's convention of the format: its projection's `StoreConvention`.\n    pub fn convention(self) -> &'static dyn crate::layouts::AnyConvention {\n        match self {\n");
    let runs: Vec<&Entry> = all.iter().filter(|e| e.store_run.is_some()).collect();
    for e in &runs {
        writeln!(text, "            crate::formats::StoreFormat::{} => &crate::project::{}::StoreConvention,", e.variant(), e.module()).unwrap();
    }
    text.push_str("        }\n    }\n}\n\n// each format's convention reads the description its parser gives\n");
    for e in files {
        let m = e.module();
        writeln!(text, "const _: () = crate::layouts::same_description::<crate::formats::{m}::Profile, crate::project::{m}::Convention>();").unwrap();
    }
    for e in &runs {
        let m = e.module();
        writeln!(text, "const _: () = crate::layouts::same_store_description::<crate::formats::{m}::Store, crate::project::{m}::StoreConvention>();").unwrap();
    }
    text
}

/// `layers.rs`: for each container `<c>` with src/formats/<c>/layer.rs (a module of its projection,
/// which defines the trait `Refine` of what a refinement adds to refkv's convention), the static `<C>`
/// (the container's module name in upper case): its refinements, by name, each with its projection's
/// `Refinement`, which implements that trait. Each must have a projection, src/formats/<m>/project.rs.
fn layers(all: &[Entry], src: &Path) -> String {
    let mut text = String::new();
    let mut containers: Vec<&str> = all.iter().filter_map(|e| e.chosen_by.as_deref()).collect();
    containers.sort();
    containers.dedup();
    for c in containers {
        let container = all.iter().find(|e| e.name == c).unwrap_or_else(|| panic!("chosen_by names no profile {c}"));
        let m = container.module();
        if !src.join("formats").join(&m).join("layer.rs").is_file() {
            continue;
        }
        writeln!(
            text,
            "\n/// What the refinements of {} (the profiles whose `chosen_by` is `{c}`) add to refkv's convention, by name.\npub static {}: &[(&str, &dyn crate::project::{m}::layer::Refine)] = &[",
            container.title,
            m.to_uppercase()
        )
        .unwrap();
        for e in all.iter().filter(|e| e.chosen_by.as_deref() == Some(c)) {
            let r = e.module();
            assert!(
                src.join("formats").join(&r).join("project.rs").is_file(),
                "the profile {} refines {c}, whose convention its projection adds to (src/formats/{m}/layer.rs), and has no src/formats/{r}/project.rs",
                e.name
            );
            writeln!(text, "    ({:?}, &crate::project::{r}::Refinement),", e.name).unwrap();
        }
        text.push_str("];\n");
    }
    text
}

/// `refinements.rs`: for each container `<c>`, whose module must have src/formats/<c>/refine.rs,
/// which defines the trait `Refine`, the static `<C>` (the container's module name in upper case): its
/// refinements (the profiles whose `chosen_by` is `<c>`), by name, each with its module's
/// `Refinement`, which implements that trait; and `chosen_by`, every profile's container.
fn refinements(all: &[Entry], src: &Path) -> String {
    let mut text = String::from(
        "/// The container the profile `name` refines (the registry's `chosen_by`), whose parser reads\n\
         /// it; None for a profile that refines none.\n\
         pub fn chosen_by(name: &str) -> Option<&'static str> {\n    match name {\n",
    );
    for e in all {
        if let Some(c) = &e.chosen_by {
            writeln!(text, "        {:?} => Some({c:?}),", e.name).unwrap();
        }
    }
    text.push_str("        _ => None,\n    }\n}\n");
    let mut containers: Vec<&str> = all.iter().filter_map(|e| e.chosen_by.as_deref()).collect();
    containers.sort();
    containers.dedup();
    for c in containers {
        let container = all.iter().find(|e| e.name == c).unwrap_or_else(|| panic!("chosen_by names no profile {c}"));
        let m = container.module();
        assert!(
            src.join("formats").join(&m).join("refine.rs").is_file(),
            "the profile {c} chooses others (`chosen_by`), and its module has no src/formats/{m}/refine.rs"
        );
        writeln!(
            text,
            "\n/// The refinements of {} (the profiles whose `chosen_by` is `{c}`), by name.\npub static {}: &[(&str, &dyn crate::formats::{m}::Refine)] = &[",
            container.title,
            m.to_uppercase()
        )
        .unwrap();
        for e in all.iter().filter(|e| e.chosen_by.as_deref() == Some(c)) {
            writeln!(text, "    ({:?}, &crate::formats::{}::Refinement),", e.name, e.module()).unwrap();
        }
        text.push_str("];\n");
    }
    text
}

/// The registry's files, formats/<name>/profile.json, by name.
fn registry_files(formats: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(formats)
        .unwrap_or_else(|e| panic!("the profile registry, {}: {e}", formats.display()))
        .map(|e| e.unwrap().path().join("profile.json"))
        .filter(|p| p.is_file())
        .collect();
    out.sort();
    assert!(!out.is_empty(), "the profile registry, {}, has no entry", formats.display());
    out
}

/// The registry's entries, by name.
fn entries(formats: &Path) -> Vec<Entry> {
    let mut out: Vec<Entry> = registry_files(formats)
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let name = v["name"].as_str().unwrap_or_else(|| panic!("{}: no name", path.display())).to_string();
            let dir = path.parent().and_then(Path::file_name).and_then(|d| d.to_str());
            assert_eq!(dir, Some(name.as_str()), "{}: not in its profile's directory", path.display());
            let kind = v["kind"].as_str().unwrap_or_else(|| panic!("{name}: no kind")).to_string();
            let sniff = v["sniff"].as_i64();
            let chosen_by = v["chosen_by"].as_str().map(str::to_string);
            let title = v["title"].as_str().unwrap_or_else(|| panic!("{name}: no title")).to_string();
            let store_run = v["store_run"].as_object().map(|run| StoreRun {
                form: run["form"].as_str().unwrap_or_else(|| panic!("{name}: no store run form")).to_string(),
                named: run.get("named").and_then(|n| n.as_str()).map(str::to_string),
                case: run.get("case").and_then(|c| c.as_bool()).unwrap_or(false),
                root_keys: run.get("root_keys").map(|k| RootKeys {
                    precedence: k["precedence"].as_i64().unwrap_or_else(|| panic!("{name}: no root_keys precedence")),
                    names: k.get("names").and_then(|n| n.as_array()).map_or_else(Vec::new, |n| {
                        n.iter().map(|s| s.as_str().unwrap_or_else(|| panic!("{name}: a root key is a string")).to_string()).collect()
                    }),
                    suffix: k.get("suffix").and_then(|s| s.as_str()).map(str::to_string),
                }),
            });
            Entry { name, title, kind, sniff, chosen_by, store_run, path }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    // the registry's files (formats/<p>/profile.json), and the modules a profile adds or removes;
    // not formats/ whole, which Cargo would watch to its last file, each format's fixtures and
    // documents with the profile. A profile added (a layout too) adds its module in src/, and is
    // seen in the repository's tools/paths.json, which lists every format's name: `just
    // profiles` writes it (and `just sections` fails until it does). The sdist has no
    // tools/paths.json, and builds once.
    let formats = root.join("../../formats");
    println!("cargo::rerun-if-changed=src");
    let paths = root.join("../../tools/paths.json");
    if paths.is_file() {
        println!("cargo::rerun-if-changed={}", paths.display());
    }
    let all = entries(&formats);
    for e in &all {
        println!("cargo::rerun-if-changed={}", e.path.display());
    }
    let src = root.join("src");

    let mut modules = String::new();
    let mut projections = String::new();
    for e in &all {
        let m = e.module();
        let file = src.join("formats").join(&m).join("mod.rs");
        assert!(file.is_file(), "the profile {} has no module src/formats/{m}/mod.rs", e.name);
        // a layout is no format: it is mounted under crate::layouts (`layouts.rs`)
        if e.kind != "layout" {
            writeln!(modules, "#[path = {}]\npub mod {m};", lit(&file)).unwrap();
        }
        let projection = src.join("formats").join(&m).join("project.rs");
        if projection.is_file() {
            writeln!(projections, "#[path = {}]\npub mod {m};", lit(&projection)).unwrap();
        } else {
            let written = e.kind == "file" || e.kind == "both" || e.store_run.is_some();
            assert!(!written, "the profile {} has no projection src/formats/{m}/project.rs, which holds refkv's convention of it", e.name);
        }
    }

    let files: Vec<&Entry> = all.iter().filter(|e| e.kind == "file" || e.kind == "both").collect();
    let mut sniffed: Vec<&Entry> = files.iter().copied().filter(|e| e.sniff.is_some()).collect();
    sniffed.sort_by(|a, b| (a.sniff, &a.name).cmp(&(b.sniff, &b.name)));
    let mut formats = String::from(
        "/// A file profile's format (a profile of kind `file` or `both` in the registry), which a\n\
         /// file run reads. Generated by build.rs from the registry (formats/<name>/profile.json).\n\
         #[derive(Clone, Copy, PartialEq, Eq, Debug)]\npub enum Format {\n",
    );
    for e in &files {
        writeln!(formats, "    /// The {} profile (formats/{}/spec.md).\n    {},", e.title, e.name, e.variant()).unwrap();
    }
    formats.push_str("}\n\nimpl Format {\n    /// Every file profile's format, by name.\n    pub const ALL: &'static [Format] = &[");
    formats.push_str(&files.iter().map(|e| format!("Format::{}", e.variant())).collect::<Vec<_>>().join(", "));
    formats.push_str("];\n\n    /// The formats with a detector, which a file of unknown format is tested for, in the registry's\n    /// `sniff` order (`crate::run::choose`).\n    pub const SNIFFED: &'static [Format] = &[");
    formats.push_str(&sniffed.iter().map(|e| format!("Format::{}", e.variant())).collect::<Vec<_>>().join(", "));
    formats.push_str("];\n\n    /// The format's name: its profile's in the registry, which hosts pass across every\n    /// boundary (there are no numbers).\n    pub fn name(self) -> &'static str {\n        match self {\n");
    for e in &files {
        writeln!(formats, "            Format::{} => {:?},", e.variant(), e.name).unwrap();
    }
    formats.push_str("        }\n    }\n\n    /// The format: its module's `Profile`.\n    pub fn file(self) -> &'static dyn crate::formats::AnyFile {\n        match self {\n");
    for e in &files {
        writeln!(formats, "            Format::{} => &crate::formats::{}::Profile,", e.variant(), e.module()).unwrap();
    }
    formats.push_str("        }\n    }\n\n    /// Whether the format's input, a file, is zarrified by a store run rather than a file\n    /// run (a file run of it only rejects, so a host hands it to its store run): the registry's\n    /// `store_run` form \"always\".\n    pub fn store_run(self) -> bool {\n        matches!(self, ");
    let always: Vec<String> = files.iter().filter(|e| e.store_run.as_ref().is_some_and(|r| r.form == "always")).map(|e| format!("Format::{}", e.variant())).collect();
    formats.push_str(&always.join(" | "));
    formats.push_str(")\n    }\n}\n");

    let mut layouts = String::new();
    for e in all.iter().filter(|e| e.kind == "layout") {
        writeln!(layouts, "#[path = {}]\npub mod {};", lit(&src.join("formats").join(e.module()).join("mod.rs")), e.module()).unwrap();
    }
    layouts.push_str(
        "/// Each layout of the registry (kind `layout`), written beside refkv's convention: its\n\
         /// module's `Layout`, by name. Generated by build.rs from the registry (formats/<name>/profile.json).\n\
         pub static BESIDE: &[&dyn Beside] = &[",
    );
    layouts.push_str(&all.iter().filter(|e| e.kind == "layout").map(|e| format!("&{}::Layout", e.module())).collect::<Vec<_>>().join(", "));
    layouts.push_str("];\n");

    let store_formats = store_formats(&all);
    let conventions = conventions(&files, &all);
    let refinements = refinements(&all, &src);
    let layers = layers(&all, &src);

    let mut registry = String::from("/// The registry's entries (formats/<name>/profile.json), by name.\nstatic REGISTRY_TEXT: &[&str] = &[\n");
    for e in &all {
        writeln!(registry, "    include_str!({}),", lit(&e.path)).unwrap();
    }
    registry.push_str("];\n");

    let schemas: Vec<(&str, PathBuf)> = all
        .iter()
        .map(|e| (e.name.as_str(), src.join("formats").join(e.module()).join("schema.json")))
        .filter(|(_, p)| p.is_file())
        .collect();
    let mut schema = format!("/// The source models (src/formats/<m>/schema.json), by profile name.\nconst SCHEMAS: [(&str, &str); {}] = [\n", schemas.len());
    for (name, p) in &schemas {
        writeln!(schema, "    ({name:?}, include_str!({})),", lit(p)).unwrap();
    }
    schema.push_str("];\n");

    let mut generated = vec![("modules.rs".to_string(), modules), ("projections.rs".into(), projections), ("formats.rs".into(), formats),
                             ("store_formats.rs".into(), store_formats), ("conventions.rs".into(), conventions), ("layouts.rs".into(), layouts),
                             ("refinements.rs".into(), refinements), ("layers.rs".into(), layers),
                             ("registry.rs".into(), registry), ("schemas.rs".into(), schema)];
    generated.extend(rejects(&root.join("../..")));
    // a table removed: its file goes, so that no test reads its cases
    for e in std::fs::read_dir(&out).unwrap() {
        let name = e.unwrap().file_name().into_string().unwrap_or_default();
        if name.starts_with("rejects_") && name.ends_with(".rs") && !generated.iter().any(|(n, _)| *n == name) {
            std::fs::remove_file(out.join(&name)).unwrap();
        }
    }
    for (name, text) in generated {
        let path = out.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&path, text).unwrap();
        }
    }
}

/// `rejects_<dir>.rs` for each table of rejected inputs under the repository `repo` (tools/paths.json's
/// template `rejects`, `<dir>` its `{p}` with `-` as `_`): a `reject!` line per case, the test's
/// name, the input (relative to the fixture directory) and the message, as string literals. None
/// without tools/paths.json: the sdist holds the crates and the registry alone.
///
/// Each table is watched, not a directory: formats/ holds the fixtures, and a format's
/// conformance/ its manifest, which `just outputs-update` rewrites. So a table added to a format
/// is read only at the next change of src/, of a profile or of tools/paths.json (`main` watches
/// them; a format added changes tools/paths.json); until then a test's `include!` of it fails to
/// build (touch src/ to rebuild). A table removed takes its file from `OUT_DIR` (`main`).
fn rejects(repo: &Path) -> Vec<(String, String)> {
    let paths = repo.join("tools/paths.json");
    let Ok(text) = std::fs::read_to_string(&paths) else { return Vec::new() };
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", paths.display()));
    let template = v["templates"]["rejects"].as_str().unwrap_or_else(|| panic!("{}: no template rejects", paths.display()));
    let mut out = Vec::new();
    for (dir, table) in each(repo, template) {
        println!("cargo::rerun-if-changed={}", table.display());
        let dir = dir.replace('-', "_");
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&table).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", table.display()));
        let mut text = format!("// Generated by build.rs from {}.
", table.display());
        for c in v["cases"].as_array().unwrap_or_else(|| panic!("{}: no cases", table.display())) {
            let field = |k: &str| c[k].as_str().unwrap_or_else(|| panic!("{}: a case has no {k}", table.display())).to_string();
            writeln!(text, "reject!({}, {:?}, {:?});", field("test"), field("input"), field("message")).unwrap();
        }
        out.push((format!("rejects_{dir}.rs"), text));
    }
    out
}

/// Every file of `template` under `repo`, by the name its `{p}` (or `{m}`) matches, sorted by path,
/// as tools/paths.py's `each`: the template's one placeholder is in one component of its path.
fn each(repo: &Path, template: &str) -> Vec<(String, PathBuf)> {
    // a second placeholder, anywhere, would be matched as its literal text, and find nothing
    let placeholders = template.matches("{p}").count() + template.matches("{m}").count();
    assert!(placeholders == 1, "{template}: {placeholders} placeholders, not one {{p}} or {{m}}");
    let parts: Vec<&str> = template.split('/').collect();
    let i = parts.iter().position(|c| c.contains("{p}") || c.contains("{m}")).unwrap();
    let (head, tail) = parts[i].split_once("{p}").or_else(|| parts[i].split_once("{m}")).unwrap();
    let parent = repo.join(parts[..i].join("/"));
    let rest = parts[i + 1..].join("/");
    let Ok(entries) = std::fs::read_dir(&parent) else { return Vec::new() };
    if rest.is_empty() {
        // the directory of the files alone, where one added shows; a directory above them (formats/)
        // would be watched to its last file, each format's fixtures with it
        println!("cargo::rerun-if-changed={}", parent.display());
    }
    let mut found = Vec::new();
    for e in entries {
        let Ok(name) = e.unwrap().file_name().into_string() else { continue };
        let Some(p) = name.strip_prefix(head).and_then(|n| n.strip_suffix(tail)).filter(|p| !p.is_empty()) else { continue };
        let path = if rest.is_empty() { parent.join(&name) } else { parent.join(&name).join(&rest) };
        if path.is_file() {
            found.push((p.to_string(), path));
        }
    }
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}
