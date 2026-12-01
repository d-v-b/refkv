//! Where the repository keeps a format's files, for the Rust tests: the templates of
//! tools/paths.json, which tools/paths.py writes, so that moving a kind of file is a change to
//! tools/paths.py alone. The core's integration tests have it through `common`, and the CLI's
//! unit tests include this file too (rust/refkv-cli/src/main.rs).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The repository's root, two levels above the crate's manifest (rust/<crate>/).
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// tools/paths.json, read once.
fn paths() -> &'static serde_json::Value {
    static PATHS: OnceLock<serde_json::Value> = OnceLock::new();
    PATHS.get_or_init(|| {
        let path = root().join("tools/paths.json");
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    })
}

/// The path of `kind` for the format `p`, as tools/paths.py's `template` (but absolute): `{p}` is
/// `p`, and `{m}` its module name, `p` with `-` as `_`; or, for the fixture directory `p` that is a
/// group of a format's inputs (tools/paths.json's `groups`), the kind's group template's, if it
/// has one, with `{p}` and `{m}` the format's and `{g}` the group's name in the format's home.
pub fn template(kind: &str, p: &str) -> PathBuf {
    let t = paths()["templates"][kind].as_str().unwrap_or_else(|| panic!("tools/paths.json: no template {kind:?}"));
    if let (Some(group), Some(g)) = (paths()["groups"][p].as_array(), paths()["group_templates"][kind].as_str()) {
        let part = |i: usize| group.get(i).and_then(|v| v.as_str()).unwrap_or_else(|| panic!("tools/paths.json: group {p:?}"));
        let (f, name) = (part(0), part(1));
        return root().join(g.replace("{p}", f).replace("{m}", &f.replace('-', "_")).replace("{g}", name));
    }
    root().join(t.replace("{p}", p).replace("{m}", &p.replace('-', "_")))
}

/// The fixture directory `dir`: a format's name, or a group of its inputs' (`dicom_series`).
pub fn fixtures_dir(dir: &str) -> PathBuf {
    template("fixtures", dir)
}

/// The fixture `key`, `<directory>/<name>` as the manifests and test tables name one (a store's
/// key may end in `/`), as tools/paths.py's `fixture`.
pub fn fixture(key: &str) -> PathBuf {
    match key.split_once('/') {
        Some((dir, rest)) if !rest.is_empty() => fixtures_dir(dir).join(rest),
        Some((dir, _)) => fixtures_dir(dir),
        None => fixtures_dir(key),
    }
}
