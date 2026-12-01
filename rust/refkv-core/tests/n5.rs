//! The N5 store format (src/formats/n5/mod.rs, src/formats/n5/project.rs, src/formats/n5/schema.json; its documents read by
//! src/infra/json.rs, which tests/zarr2.rs and tests/json.rs test): every accepted fixture store is a
//! valid store IR whose objects are its listing and whose leaves rebuild its documents, and whose
//! output references the store's objects; one test per rejected fixture (each the role or rule that rejects it), and
//! one per other way a store is rejected.

mod common;

use common::{assert_source_referenced, assert_store_rebuilt, drive, listing, walk};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use refkv_core::ir::check::check;
use refkv_core::out::Out;
use refkv_core::run::store::{store_output, StoreFormat};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/n5")
}

/// The output of the N5 format over a store in memory, with the recorded ignored keys.
fn zarrify(files: &BTreeMap<String, Vec<u8>>, ignored: &[&str]) -> refkv_core::error::Res<(Out, refkv_core::ir::Ir)> {
    let keys = listing(files);
    let bytes: Vec<&Vec<u8>> = files.values().collect();
    let mut r = refkv_core::run::store::StoreRun::new(StoreFormat::N5, keys, 4)?;
    r.ignore(ignored.iter().map(|s| s.to_string()).collect(), Vec::new())?;
    drive(&mut r, &bytes)?;
    let (ir, facts, stats, read) = r.finish()?;
    Ok((store_output(StoreFormat::N5, &ir, &facts, stats, &read, "https://example.org/c.n5/", false)?, ir))
}

fn entry(out: &Out) -> impl Fn(&str) -> Option<Vec<u8>> + '_ {
    |k: &str| out.entries.iter().find(|e| e.0 == k).map(|e| e.1.clone())
}

fn doc(out: &Out, key: &str) -> serde_json::Value {
    serde_json::from_slice(&entry(out)(key).unwrap_or_else(|| panic!("no {key}"))).unwrap()
}

/// Every accepted fixture store is a valid store IR whose objects are its files and whose held
/// objects (its documents) rebuild from their leaves; its output references every object whole,
/// a chunk at its key and any other object under `refkv_source/objects/`.
#[test]
fn accepted_fixtures_are_valid_store_irs_that_rebuild_their_documents() {
    let mut accepted = 0;
    for p in std::fs::read_dir(fixtures()).unwrap().map(|e| e.unwrap().path()) {
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if name.starts_with("n5_reject_") {
            continue;
        }
        let files = walk(&p);
        let (out, ir) = zarrify(&files, &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
        check(&ir).unwrap_or_else(|e| panic!("{name}: {e}"));
        // the rebuild: the listing, and every node's document byte for byte
        let held = assert_store_rebuilt(&ir, &files);
        assert!(!held.is_empty(), "{name}");
        for k in &held {
            assert!(k.ends_with("attributes.json"), "{name}: {k} held");
        }
        assert_source_referenced(&out, &ir, "n5");
        // the root records no revision
        let root = doc(&out, "zarr.json");
        assert!(root["attributes"]["refkv_zarrified"].get("revision").is_none(), "{name}");
        // chunks at their keys, other objects under refkv_source/objects/, each whole
        for (k, parts) in &out.refs {
            let [refkv_core::out::Part::Obj(o, 0, n)] = parts.as_slice() else { panic!("{name}: {k}") };
            assert_eq!(*n, files[o].len() as u64);
            assert!(k == o || k.starts_with("refkv_source/objects/"), "{name}: {k}");
        }
        accepted += 1;
    }
    assert_eq!(accepted, 17);
}

/// The keys the listing ignored are recorded, in byte order, as `refkv_source`'s `ignored`.
#[test]
fn ignored_keys_are_recorded() {
    let files = walk(&fixtures().join("n5_cosem"));
    let (out, ir) = zarrify(&files, &["x/", "a//b"]).unwrap();
    let own = &doc(&out, "refkv_source/zarr.json")["attributes"]["refkv_zarrified"]["n5"];
    assert_eq!(own["ignored"], serde_json::json!(["a//b", "x/"]));
    assert_source_referenced(&out, &ir, "n5");
}

fn rejected(store: &str) -> String {
    let files = walk(&fixtures().join(store));
    match zarrify(&files, &[]) {
        Ok(_) => panic!("{store} accepted"),
        Err(e) => e.to_string(),
    }
}

macro_rules! reject {
    ($name:ident, $input:literal, $msg:expr) => {
        #[test]
        fn $name() {
            let e = rejected($input);
            assert!(e.contains($msg), "{}: {e}", stringify!($name));
        }
    };
}

// one test per case of conformance/zarrify/rejects/n5.json (build.rs)
include!(concat!(env!("OUT_DIR"), "/rejects_n5.rs"));

#[test]
fn a_document_over_16_mib_is_refused_before_it_is_read() {
    let mut files = walk(&fixtures().join("n5_hierarchy"));
    files.insert("big/attributes.json".into(), vec![b' '; (1 << 24) + 1]);
    let e = zarrify(&files, &[]).err().unwrap();
    assert!(e.to_string().contains("big/attributes.json: JSON document of 16777217 bytes exceeds 16777216"), "{e}");
}

#[test]
fn a_scale_that_is_not_finite_is_refused() {
    let mut files = walk(&fixtures().join("n5_viewer_downsampling"));
    files.insert("g/attributes.json".into(), br#"{"pixelResolution": [1e300, 1e300], "scales": [[1, 1], [1e300, 2]]}"#.to_vec());
    let e = zarrify(&files, &[]).err().unwrap();
    assert!(e.to_string().contains("g: a scale is not finite"), "{e}");
}

#[test]
fn a_candidate_inside_a_dataset_is_never_read() {
    let mut files = walk(&fixtures().join("n5_root_dataset"));
    files.insert("x/attributes.json".into(), b"not JSON".to_vec());
    let (out, _) = zarrify(&files, &[]).unwrap();
    assert!(out.refs.iter().any(|r| r.0 == "refkv_source/objects/x/attributes.json"));
}

/// A root dataset whose compression is `c`.
fn compressed(c: &str) -> String {
    let doc = format!(r#"{{"dimensions": [4], "blockSize": [2], "dataType": "uint16", "compression": {c}}}"#);
    let files = BTreeMap::from([("attributes.json".to_string(), doc.into_bytes())]);
    zarrify(&files, &[]).err().map(|e| e.to_string()).unwrap_or_default()
}

#[test]
fn a_level_that_is_a_list_is_refused() {
    assert!(compressed(r#"{"type": "zstd", "level": [5]}"#).contains("zstd level [5]"));
    assert!(compressed(r#"{"type": "gzip", "level": [1]}"#).contains("gzip level [1]"));
}

#[test]
fn a_blosc_clevel_that_is_a_list_is_refused() {
    assert!(compressed(r#"{"type": "blosc", "cname": "lz4", "clevel": [], "shuffle": 1}"#).contains("blosc clevel"));
}

#[test]
fn a_blosc_shuffle_that_is_a_list_is_refused() {
    assert!(compressed(r#"{"type": "blosc", "cname": "lz4", "clevel": 5, "shuffle": [2]}"#).contains("blosc shuffle"));
}

#[test]
fn a_blosc_blocksize_that_is_a_list_is_refused() {
    let e = compressed(r#"{"type": "blosc", "cname": "lz4", "clevel": 5, "shuffle": 1, "blocksize": [0]}"#);
    assert!(e.contains("blosc blocksize"), "{e}");
}

#[test]
fn a_node_at_refkv_source_is_refused_even_with_nothing_else_to_keep() {
    // refkv_source is the output's, always (spec/zarrify/n5.md §6
    // <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/n5.md#6-other-objects>)
    let files = BTreeMap::from([
        ("attributes.json".to_string(), b"{}".to_vec()),
        ("refkv_source/attributes.json".to_string(), b"{}".to_vec()),
    ]);
    let e = zarrify(&files, &[]).err().unwrap();
    assert!(e.to_string().contains("the node refkv_source is where"), "{e}");
}

/// A root dataset's output records the keys the listing ignored too.
#[test]
fn ignored_keys_under_a_root_dataset_are_recorded() {
    let files = walk(&fixtures().join("n5_root_dataset"));
    let (out, ir) = zarrify(&files, &["b/", "a//c"]).unwrap();
    let own = &doc(&out, "refkv_source/zarr.json")["attributes"]["refkv_zarrified"]["n5"];
    assert_eq!(own["ignored"], serde_json::json!(["a//c", "b/"]));
    assert_source_referenced(&out, &ir, "n5");
}

#[test]
fn a_document_of_more_than_4096_members_is_one_value() {
    // the root document's object is element 1 (the root is 0); a member named json is renamed
    for members in [4096usize, 4097] {
        let doc = format!("{{\"json\":0,{}}}", (1..members).map(|k| format!("\"m{k}\":{k}")).collect::<Vec<_>>().join(","));
        let n = doc.len() as u64;
        let files = BTreeMap::from([("attributes.json".to_string(), doc.into_bytes())]);
        let (out, ir) = zarrify(&files, &[]).unwrap();
        let kids: Vec<u32> = (0..ir.len() as u32).filter(|&i| ir.parent[i as usize] == 1).collect();
        let named = |i: u32| (ir.names.get(ir.name[i as usize]).to_string(), ir.nidx[i as usize]);
        if members > 4096 {
            assert_eq!(kids.len(), 1);
            assert_eq!((named(kids[0]).0.as_str(), ir.start[kids[0] as usize], ir.len[kids[0] as usize]), ("json", 0, n));
        } else {
            let values = kids.iter().filter(|&&i| ir.kind[i as usize] == refkv_core::ir::VALUE).count();
            assert_eq!(values, 4096);
            assert!(kids.iter().any(|&i| named(i) == ("json~".to_string(), 0)));
            assert!(!kids.iter().any(|&i| named(i).0 == "json"));
        }
        assert_eq!(out.summary["objects"], 1);
    }
}
