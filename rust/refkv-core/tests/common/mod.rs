//! What the per-format parser tests share: the fixtures, a rebuild from an IR's leaves,
//! `reject!`, one test per rejected fixture, and a store in memory: its files, listing and run.
#![allow(dead_code, unused_macros, unused_imports)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use refkv_core::run::store::StoreRun;

pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// The source's bytes again, from the leaves of its IR.
pub fn rebuilt(ir: &refkv_core::ir::Ir, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for (o, n) in refkv_core::ir::check::leaves(ir).unwrap() {
        out.extend_from_slice(&data[o as usize..(o + n) as usize]);
    }
    out
}

/// A directory's regular files, by `/`-separated key, keys in byte order.
pub fn walk(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let e = e.unwrap();
            let t = e.file_type().unwrap();
            if t.is_dir() {
                stack.push(e.path());
            } else if t.is_file() {
                let rel = e.path().strip_prefix(root).unwrap().to_path_buf();
                let k = rel.iter().map(|c| c.to_str().unwrap()).collect::<Vec<_>>().join("/");
                out.insert(k, std::fs::read(e.path()).unwrap());
            }
        }
    }
    out
}

/// A store's listing, (key, size) in the order of `files`.
pub fn listing(files: &BTreeMap<String, Vec<u8>>) -> Vec<(String, u64)> {
    files.iter().map(|(k, v)| (k.clone(), v.len() as u64)).collect()
}

/// Answers each read a store run asks for from `objects` (its listing's bytes, by index) until
/// it has no more to ask.
pub fn drive(r: &mut StoreRun, objects: &[impl AsRef<[u8]>]) -> refkv_core::error::Res<()> {
    while let Some(reqs) = r.poll()? {
        for (k, q) in reqs.iter().enumerate() {
            let b = objects[q.object].as_ref();
            r.complete(k, q.spans.iter().map(|&(a, e)| b[a as usize..e as usize].to_vec()).collect())?;
        }
    }
    Ok(())
}

/// A test that parser `$p` rejects the fixture `$file` with a message that starts with `$msg`
/// (the role the schema names).
macro_rules! reject {
    ($name:ident, $p:ty, $file:expr, $msg:expr) => {
        #[test]
        fn $name() {
            let data = std::fs::read($crate::common::fixtures().join($file)).unwrap();
            match refkv_core::parse_bytes::<$p>(&data) {
                Err(m) => assert!(m.to_string().starts_with($msg), "{m}"),
                Ok(_) => panic!("{} was accepted", $file),
            }
        }
    };
}
pub(crate) use reject;

/// The TIFF parser's IR and description of a file, and refkv's plan of it (`tiff::plan::plan`),
/// of the profile the parser found: Err with the parser's rejection, or the plan's.
pub fn tiff_plan(data: &[u8]) -> refkv_core::error::Res<(refkv_core::ir::Ir, serde_json::Value, serde_json::Value)> {
    use refkv_core::run::step::Step;
    let mut p = refkv_core::formats::tiff::Tiff::new(data.len() as u64);
    loop {
        match p.step()? {
            Step::Read(r) => {
                for (o, n) in r {
                    p.feed(o, data[o as usize..(o + n) as usize].to_vec());
                }
            }
            Step::Beside => return Err(refkv_core::error::Error::rejected("the file names siblings, which its bytes alone cannot give")),
            Step::Done => break,
        }
    }
    let profile = if p.ndpi { "ndpi" } else if p.qptiff { "qptiff" } else { "tiff" };
    let parsed = p.finish()?;
    let plan = refkv_core::formats::tiff::plan::plan(profile, &parsed.description)?;
    let plan = serde_json::to_value(&plan).map_err(refkv_core::error::Error::internal)?;
    let (ir, description) = parsed.erase().into_json()?;
    Ok((ir, description, plan))
}

/// A test that the TIFF parser or refkv's plan rejects the fixture `$file` with a message that
/// starts with `$msg` (the role the schema names).
macro_rules! reject_tiff {
    ($name:ident, $file:expr, $msg:expr) => {
        #[test]
        fn $name() {
            let data = std::fs::read($crate::common::fixtures().join($file)).unwrap();
            match $crate::common::tiff_plan(&data) {
                Err(m) => assert!(m.to_string().starts_with($msg), "{m}"),
                Ok(_) => panic!("{} was accepted", $file),
            }
        }
    };
}
pub(crate) use reject_tiff;

/// The output references the source's bytes as spec/conventions.md §8
/// <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes> says:
/// a file IR's output, the whole file at `refkv_source/file`, and the file's size as the root's
/// `source.size`; a store IR's, every object that is not empty by one reference to it whole (under
/// `refkv_source/objects/` unless another entry does so already), and the keys of the empty ones as
/// `refkv_source`'s source metadata member `empty`, under the profile `profile`.
pub fn assert_source_referenced(out: &refkv_core::out::Out, ir: &refkv_core::ir::Ir, profile: &str) {
    use refkv_core::out::Part;
    if !ir.store {
        let want = if ir.size > 0 { Some(vec![Part::Src(0, ir.size)]) } else { None };
        assert_eq!(out.reference(refkv_core::run::source::FILE).map(|p| p.to_vec()), want, "the file's reference");
        assert!(!out.refs.iter().any(|r| r.0.starts_with("refkv_source/objects/")), "a file's output has no objects");
        let root = out.entries.iter().find(|e| e.0 == "zarr.json").map(|e| serde_json::from_slice::<serde_json::Value>(&e.1).unwrap());
        let size = root.as_ref().map(|r| r["attributes"]["refkv_zarrified"]["source"]["size"].clone());
        assert_eq!(size, Some(serde_json::json!(ir.size)), "the root's source.size");
        return;
    }
    let mut whole: BTreeMap<(String, u64), Vec<String>> = BTreeMap::new();
    for (k, parts) in &out.refs {
        for p in parts {
            if let Part::Obj(key, 0, n) = p {
                whole.entry((key.clone(), *n)).or_default().push(k.clone());
            }
        }
    }
    let mut empty = Vec::new();
    for o in ir.sources().objects {
        let (key, size) = (ir.key(o), ir.len[o as usize]);
        if size == 0 {
            empty.push(key);
            continue;
        }
        let at = whole.get(&(key.clone(), size)).unwrap_or_else(|| panic!("{key} is not referenced whole"));
        let kept = refkv_core::project::store::object_key(&key);
        // under refkv_source/objects/ only when no other entry references it whole
        assert!(at.len() == 1 || !at.contains(&kept), "{key} is referenced whole at {at:?}");
    }
    empty.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let doc = out.entries.iter().find(|e| e.0 == "refkv_source/zarr.json")
        .map(|e| serde_json::from_slice::<serde_json::Value>(&e.1).unwrap());
    let recorded: Vec<String> = doc.as_ref()
        .and_then(|d| d["attributes"]["refkv_zarrified"][profile]["empty"].as_array().cloned())
        .unwrap_or_default().into_iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(recorded, empty, "the empty objects' keys");
}

/// A store IR's objects are the store's files, by key and size, and each held object's leaves
/// (`check::held_leaves`) rebuild its file byte for byte: the keys of the held objects, in id order.
pub fn assert_store_rebuilt(ir: &refkv_core::ir::Ir, files: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let objects: BTreeMap<String, u64> = ir.sources().objects.iter().map(|&o| (ir.key(o), ir.len[o as usize])).collect();
    let sizes: BTreeMap<String, u64> = files.iter().map(|(k, b)| (k.clone(), b.len() as u64)).collect();
    assert_eq!(objects, sizes, "the IR's objects are not the store's files");
    let mut held = Vec::new();
    for (o, ranges) in refkv_core::ir::check::held_leaves(ir).unwrap() {
        let key = ir.key(o);
        let b = &files[&key];
        let mut rebuilt = Vec::new();
        for (a, n) in ranges {
            rebuilt.extend_from_slice(&b[a as usize..(a + n) as usize]);
        }
        assert!(&rebuilt == b, "{key} is not rebuilt from its leaves");
        held.push(key);
    }
    held
}

/// The reference to the whole `size`-byte object `key` that `refkv_source` keeps when no other
/// entry references it whole.
pub fn kept(key: &str, size: u64) -> (String, Vec<refkv_core::out::Part>) {
    (refkv_core::project::store::object_key(key), vec![refkv_core::out::Part::Obj(key.to_string(), 0, size)])
}
