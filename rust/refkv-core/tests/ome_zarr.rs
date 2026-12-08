//! OME-Zarr's test of a Zarr v2 store (src/formats/ome_zarr/mod.rs) and its OME layer
//! (src/formats/ome_zarr/project.rs): every OME-Zarr fixture store it
//! accepts is OME-Zarr's, a valid store IR whose leaves rebuild each held document byte for byte
//! and whose output references the store's objects; a Zarr v2 store that does not declare OME-NGFF 0.4 stays Zarr v2's; one test per
//! rejected fixture (each the role of `src/formats/ome_zarr/schema.json`, or the Zarr v2 rule, that
//! rejects it); and the hostile probes.

mod common;

use common::{assert_source_referenced, assert_store_rebuilt, drive, listing, walk};
use std::path::{Path, PathBuf};
use refkv_core::run::store::{run_store, run_store_parsed, StoreFormat};

/// The store in `dir`: its files, and the output of the store and its IR, or its rejection.
type Zarrified = (std::collections::BTreeMap<String, Vec<u8>>, refkv_core::error::Res<(refkv_core::out::Out, refkv_core::ir::Ir)>);

fn zarrified(dir: &Path) -> Zarrified {
    let files = walk(dir);
    let bytes: Vec<&Vec<u8>> = files.values().collect();
    let r = run_store_parsed(StoreFormat::Zarr2, listing(&files), &|k| bytes[k].clone()).and_then(|p| {
        Ok((p.output("https://example.org/s/", false)?, p.ir))
    });
    (files, r)
}

/// The output of the store in `dir`, or its rejection.
fn output(dir: &Path) -> refkv_core::error::Res<refkv_core::out::Out> {
    zarrified(dir).1.map(|r| r.0)
}

fn stores(format: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(common::fixtures_dir(format)).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

/// Every OME-Zarr fixture store but the rejected ones is accepted as OME-Zarr's: its IR is valid,
/// its objects are the store's files and its held documents rebuild from their leaves, and its
/// output references the store's objects.
#[test]
fn accepted_stores_are_valid_store_irs_that_rebuild_their_documents() {
    let mut accepted = 0;
    for dir in stores("ome-zarr") {
        let name = dir.file_name().unwrap().to_str().unwrap().to_string();
        let (files, r) = zarrified(&dir);
        match r {
            Err(m) => assert!(name.contains("reject"), "{name}: {m}"),
            Ok((out, ir)) => {
                assert!(!name.contains("reject"), "{name} was accepted");
                assert_eq!(out.summary["format"], "ome-zarr", "{name}");
                refkv_core::ir::check::check(&ir).unwrap_or_else(|e| panic!("{name}: {e}"));
                assert!(!assert_store_rebuilt(&ir, &files).is_empty(), "{name}");
                assert_source_referenced(&out, &ir, "ome-zarr");
                accepted += 1;
            }
        }
    }
    assert_eq!(accepted, 16);
}

#[test]
fn zarr2_stores_stay_zarr2() {
    // Every accepted Zarr v2 fixture is Zarr v2's: the test of OME-NGFF 0.4 finds none.
    let mut n = 0;
    for dir in stores("zarr2") {
        let name = dir.file_name().unwrap().to_str().unwrap().to_string();
        if let Ok(out) = output(&dir) {
            assert_eq!(out.summary["format"], "zarr2", "{name}");
            n += 1;
        }
    }
    assert!(n > 0);
}

macro_rules! reject {
    ($name:ident, $input:literal, $msg:expr) => {
        #[test]
        fn $name() {
            match output(&common::fixtures_dir("ome-zarr").join($input)) {
                Err(m) => assert!(m.to_string().contains($msg), "{m}"),
                Ok(_) => panic!("{} was accepted", stringify!($name)),
            }
        }
    };
}

// one test per case of formats/ome-zarr/conformance/rejects.json (build.rs)
include!(concat!(env!("OUT_DIR"), "/rejects_ome_zarr.rs"));

#[test]
fn every_rejection_fixture_has_a_test() {
    let here = include_str!(concat!(env!("OUT_DIR"), "/rejects_ome_zarr.rs"));
    for dir in stores("ome-zarr") {
        let name = dir.file_name().unwrap().to_str().unwrap().to_string();
        if name.contains("_reject_") {
            assert!(here.contains(&format!("{name:?}")), "{name} has no test");
        }
    }
}

// ---- hostile probes (in the style of python/tests/ir/gen_probes.py): each store is refused
// or accepted, in bounded time

/// The output of a store held in memory (key -> bytes), or its rejection, and the time.
fn output_of(objects: &[(String, Vec<u8>)]) -> (Result<refkv_core::out::Out, String>, std::time::Duration) {
    let mut keys: Vec<(String, u64)> = objects.iter().map(|(k, b)| (k.clone(), b.len() as u64)).collect();
    keys.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let by: std::collections::HashMap<&str, &Vec<u8>> = objects.iter().map(|(k, b)| (k.as_str(), b)).collect();
    let k2 = keys.clone();
    let t = std::time::Instant::now();
    let r = run_store_parsed(StoreFormat::Zarr2, keys, &|k| by[k2[k].0.as_str()].clone())
        .and_then(|p| p.output("https://example.org/s/", false))
        .map_err(String::from);
    (r, t.elapsed())
}

fn doc(k: &str, v: serde_json::Value) -> (String, Vec<u8>) {
    (k.to_string(), v.to_string().into_bytes())
}

fn image(path: &str, levels: &[&str]) -> Vec<(String, Vec<u8>)> {
    let p = |k: &str| if path.is_empty() { k.to_string() } else { format!("{path}/{k}") };
    let mut v = vec![doc(&p(".zgroup"), serde_json::json!({"zarr_format": 2})), doc(&p(".zattrs"), serde_json::json!({"multiscales": [{
        "version": "0.4", "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}],
        "datasets": levels.iter().map(|l| serde_json::json!({"path": l, "coordinateTransformations": [{"type": "scale", "scale": [1, 1]}]})).collect::<Vec<_>>(),
    }]}))];
    for l in levels {
        v.push(doc(&p(&format!("{l}/.zarray")), serde_json::json!({"zarr_format": 2, "shape": [4, 4], "chunks": [2, 2], "dtype": "|u1",
            "order": "C", "compressor": null, "fill_value": 0, "filters": null})));
    }
    v
}

#[test]
fn probe_many_multiscales_naming_one_array_is_accepted_quickly() {
    // amplification: 20000 multiscales of one image, each naming the same level
    let ms: Vec<serde_json::Value> = (0..20000).map(|_| serde_json::json!({"version": "0.4",
        "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}],
        "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [1, 1]}]}]})).collect();
    let mut objects = image("", &["0"]);
    objects[1] = doc(".zattrs", serde_json::json!({"multiscales": ms}));
    let (r, t) = output_of(&objects);
    assert!(r.is_ok(), "{:?}", r.err());
    assert!(t.as_secs() < 10, "{t:?}");
}

#[test]
fn probe_a_long_chain_of_groups_that_are_not_ome_is_quick() {
    // amplification: 5000 label images, each the source of the next, the first with a level left
    // out: each group is found once
    let n = 5000;
    let mut objects = vec![doc(".zgroup", serde_json::json!({"zarr_format": 2}))];
    objects.push(doc(".zattrs", serde_json::json!({"multiscales": [{"version": "0.4",
        "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}],
        "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [1, 1]}]}]}]})));
    objects.push(doc("0/.zarray", serde_json::json!({"zarr_format": 2, "shape": [4, 4], "chunks": [2, 2], "dtype": "|O",
        "order": "C", "compressor": null, "fill_value": 0, "filters": null})));
    for i in 0..n {
        objects.push(doc(&format!("x{i}/.zgroup"), serde_json::json!({"zarr_format": 2})));
        let source = if i == 0 { "../".to_string() } else { format!("../x{}", i - 1) };
        objects.push(doc(&format!("x{i}/.zattrs"), serde_json::json!({"image-label": {"source": {"image": source}}, "multiscales": []})));
    }
    let (r, t) = output_of(&objects);
    let out = r.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out.summary["notOme"], n + 1, "{}", out.summary);
    assert!(t.as_secs() < 10, "{t:?}");
}

#[test]
fn probe_many_levels_are_accepted_quickly() {
    // huge counts: one multiscale of 20000 datasets, each its own array (each level's first
    // multiscale is found by a map, not by a scan of every level)
    let n = 20000;
    let levels: Vec<String> = (0..n).map(|i| format!("l{i}")).collect();
    let refs: Vec<&str> = levels.iter().map(|l| l.as_str()).collect();
    let (r, t) = output_of(&image("", &refs));
    assert_eq!(r.unwrap().summary["arrays"], n);
    assert!(t.as_secs() < 30, "{t:?}");
}

#[test]
fn probe_a_plate_listing_one_well_many_times_is_checked_quickly() {
    // huge counts: 20000 plate wells naming one well of 2000 fields, 2000 acquisitions
    let n = 2000;
    let mut objects = vec![doc(".zgroup", serde_json::json!({"zarr_format": 2})), doc(".zattrs", serde_json::json!({"plate": {
        "version": "0.4", "rows": [{"name": "A"}], "columns": [{"name": "1"}],
        "acquisitions": (0..n).map(|i| serde_json::json!({"id": i})).collect::<Vec<_>>(),
        "wells": (0..20000).map(|_| serde_json::json!({"path": "A/1", "rowIndex": 0, "columnIndex": 0})).collect::<Vec<_>>()}}))];
    objects.push(doc("A/.zgroup", serde_json::json!({"zarr_format": 2})));
    objects.push(doc("A/1/.zgroup", serde_json::json!({"zarr_format": 2})));
    objects.push(doc("A/1/.zattrs", serde_json::json!({"well": {"version": "0.4",
        "images": (0..n).map(|i| serde_json::json!({"path": format!("f{i}"), "acquisition": i})).collect::<Vec<_>>()}})));
    for i in 0..n {
        objects.extend(image(&format!("A/1/f{i}"), &["0"]));
    }
    let (r, t) = output_of(&objects);
    assert!(r.is_ok(), "{:?}", r.err());
    assert!(t.as_secs() < 30, "{t:?}");
}

#[test]
fn probe_documents_nested_past_the_limit_are_refused() {
    let deep = |d: usize| format!("{}{}", "[".repeat(d), "]".repeat(d));
    let mut objects = image("", &["0"]);
    objects.push(("labels/.zgroup".into(), b"{\"zarr_format\": 2}".to_vec()));
    objects.push(("labels/.zattrs".into(), format!("{{\"x\": {}}}", deep(255)).into_bytes()));
    assert!(output_of(&objects).0.is_ok());
    objects.pop();
    objects.push(("labels/.zattrs".into(), format!("{{\"x\": {}}}", deep(256)).into_bytes()));
    assert!(output_of(&objects).0.err().unwrap().contains("nests more than 256"));
}

#[test]
fn probe_a_label_image_that_is_its_own_source_is_accepted() {
    // a loop: the label image's source.image is itself
    let mut objects = image("", &["0"]);
    objects.extend(image("labels/a", &["0", "1"]));
    objects.retain(|(k, _)| k != "labels/a/.zattrs");
    let ms = serde_json::json!([{"version": "0.4", "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}],
        "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [1, 1]}]},
                     {"path": "1", "coordinateTransformations": [{"type": "scale", "scale": [2, 2]}]}]}]);
    objects.push(doc("labels/a/.zattrs", serde_json::json!({"multiscales": ms, "image-label": {"version": "0.4", "source": {"image": "."}}})));
    objects.push(doc("labels/.zgroup", serde_json::json!({"zarr_format": 2})));
    objects.push(doc("labels/.zattrs", serde_json::json!({"labels": ["a"]})));
    let (r, _) = output_of(&objects);
    assert_eq!(r.unwrap().summary["droppedLabelLevels"], 0);
}

#[test]
fn probe_many_chunk_objects_are_zarrified_in_bounded_time() {
    // huge counts: 200 x 500 chunk objects of one array, flat keys
    let mut objects = image("", &["0"]);
    objects[2] = doc("0/.zarray", serde_json::json!({"zarr_format": 2, "shape": [400, 1000], "chunks": [2, 2], "dtype": "|u1",
        "order": "C", "compressor": null, "fill_value": 0, "filters": null}));
    for i in 0..200 {
        for j in 0..500 {
            objects.push((format!("0/{i}.{j}"), vec![7u8; 4]));
        }
    }
    let (r, t) = output_of(&objects);
    let out = r.unwrap();
    assert_eq!(out.summary["chunks"], 100_000);
    assert!(t.as_secs() < 30, "{t:?}");
}

#[test]
fn probe_an_object_beside_a_directory_of_its_name_is_accepted() {
    // overlapping names: the object `0` and the directory `0/` (the level)
    let mut objects = image("", &["0"]);
    objects.push(("0".into(), b"not a chunk".to_vec()));
    let out = output_of(&objects).0.unwrap();
    assert!(out.refs.iter().any(|(k, _)| k == "refkv_source/objects/0"));
}

#[test]
fn ignored_keys_are_refkv_source_metadata() {
    // the recorded ignored keys are refkv_source's source metadata, sorted by their bytes
    let objects = image("", &["0"]);
    let keys: Vec<(String, u64)> = objects.iter().map(|(k, b)| (k.clone(), b.len() as u64)).collect();
    let mut r = refkv_core::run::store::StoreRun::new(StoreFormat::Zarr2, keys, 4).unwrap();
    r.refinement("ome-zarr").unwrap();
    r.ignore(vec!["z/./a".into(), "donn\u{e9}es/./x".into()], Vec::new()).unwrap();
    let bytes: Vec<&[u8]> = objects.iter().map(|o| o.1.as_slice()).collect();
    drive(&mut r, &bytes).unwrap();
    let out = r.into_output("https://example.org/s/", false).unwrap();
    assert!(!out.entries.iter().any(|e| e.0 == "refkv_source/ignored.json"));
    let doc: serde_json::Value = serde_json::from_slice(&out.entries.iter().find(|e| e.0 == "refkv_source/zarr.json").unwrap().1).unwrap();
    let own = &doc["attributes"]["refkv_zarrified"]["ome-zarr"];
    assert_eq!(own["ignored"], serde_json::json!(["donn\u{e9}es/./x", "z/./a"]));
}

#[test]
fn probe_a_document_the_test_reads_outside_the_batch() {
    // the plate's first well lies inside an array (`A`), so its `.zattrs` is no node document:
    // the detector reads it, and a run named ome-zarr reads it in a round of its own
    let base = |well: &[u8]| -> Vec<(String, Vec<u8>)> {
        let mut o = vec![doc(".zgroup", serde_json::json!({"zarr_format": 2})), doc(".zattrs", serde_json::json!({
            "bioformats2raw.layout": 3, "plate": {"wells": [{"path": "A/1"}]}}))];
        o.push(doc("A/.zarray", serde_json::json!({"zarr_format": 2, "shape": [4], "chunks": [2], "dtype": "|u1",
            "order": "C", "compressor": null, "fill_value": 0, "filters": null})));
        o.push(doc("A/1/.zgroup", serde_json::json!({"zarr_format": 2})));
        o.push(("A/1/.zattrs".into(), well.to_vec()));
        o
    };
    let keys = |o: &[(String, Vec<u8>)]| -> Vec<(String, u64)> {
        // in the order of their bytes, as output_of lists them; read by listing index, found in o by key
        let mut k: Vec<(String, u64)> = o.iter().map(|(k, b)| (k.clone(), b.len() as u64)).collect();
        k.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        k
    };
    // a well with no images: not OME-NGFF 0.4, so Zarr v2's, its run seeded with the root's
    // `.zattrs` and the well's, which the detector read, and one batch of its own; four objects
    // read in all (the `.zgroup` inside the array is no node's)
    let o = base(br#"{"well": {"images": []}}"#);
    let listing = keys(&o);
    let bytes = |k: usize| o.iter().find(|x| x.0 == listing[k].0).unwrap().1.clone();
    let (_, _, stats, _) = run_store(StoreFormat::Zarr2, listing.clone(), &bytes).unwrap();
    assert_eq!((stats["batches"].as_u64(), stats["objects"].as_u64()), (Some(1), Some(4)));
    assert_eq!(output_of(&o).0.unwrap().summary["format"], "zarr2");
    // a document the detector cannot parse fails the choice: unnamed, the store is rejected, to be
    // named; named Zarr v2, it is Zarr v2's, which reads no document inside an array; named
    // ome-zarr, the run reads it in a round of its own, and rejects the store
    let o = base(b"{not json");
    let e = output_of(&o).0.err().unwrap();
    assert!(e.starts_with("A/1/.zattrs: invalid JSON") && e.ends_with("name the input's profile"), "{e}");
    let listing = keys(&o);
    let objects: Vec<Vec<u8>> = listing.iter().map(|(k, _)| o.iter().find(|x| &x.0 == k).unwrap().1.clone()).collect();
    let mut r = refkv_core::run::store::StoreRun::new(StoreFormat::Zarr2, listing.clone(), 4).unwrap();
    r.named().unwrap();
    drive(&mut r, &objects).unwrap();
    assert_eq!(r.profile(), "zarr2");
    let mut r = refkv_core::run::store::StoreRun::new(StoreFormat::Zarr2, listing.clone(), 4).unwrap();
    r.refinement("ome-zarr").unwrap();
    let e = drive(&mut r, &objects).err().unwrap().to_string();
    assert!(e.starts_with("A/1/.zattrs: invalid JSON"), "{e}");
}

#[test]
fn a_run_is_the_profile_it_is_named() {
    // a Zarr v2 run is zarr2's, whatever its root declares, unless it names OME-Zarr: it is then
    // OME-Zarr's from its start
    let objects = image("", &["0"]);
    let keys: Vec<(String, u64)> = objects.iter().map(|(k, b)| (k.clone(), b.len() as u64)).collect();
    let bytes: Vec<&[u8]> = objects.iter().map(|o| o.1.as_slice()).collect();
    for named in [None, Some("ome-zarr")] {
        let mut r = refkv_core::run::store::StoreRun::new(StoreFormat::Zarr2, keys.clone(), 4).unwrap();
        if let Some(p) = named {
            r.refinement(p).unwrap();
        }
        let want = named.unwrap_or("zarr2");
        assert_eq!(r.profile(), want);
        drive(&mut r, &bytes).unwrap();
        assert_eq!(r.profile(), want);
    }
}

#[test]
fn a_run_named_ome_zarr_rejects_a_store_that_declares_no_ome_ngff_0_4() {
    let objects = vec![doc(".zgroup", serde_json::json!({"zarr_format": 2})), doc(".zattrs", serde_json::json!({}))];
    let keys: Vec<(String, u64)> = objects.iter().map(|(k, b)| (k.clone(), b.len() as u64)).collect();
    let mut r = refkv_core::run::store::StoreRun::new(StoreFormat::Zarr2, keys, 4).unwrap();
    r.refinement("ome-zarr").unwrap();
    let bytes: Vec<&[u8]> = objects.iter().map(|o| o.1.as_slice()).collect();
    let e = drive(&mut r, &bytes).err().unwrap().to_string();
    assert!(e.starts_with("not an OME-Zarr 0.4 store"), "{e}");
}

#[test]
fn a_layout_that_is_not_an_integer_is_not_3() {
    // B1: a layout that is not the integer 3 rejects as 2 does, never passing as an absent value
    for layout in ["\"3\"", "null", "3.5", "true"] {
        let dir = std::env::temp_dir().join(format!("vzip-ome-layout-{}-{}", std::process::id(), layout.replace('"', "q")));
        let _ = std::fs::remove_dir_all(&dir);
        let src = common::fixture("ome-zarr/ome_zarr_empty_xml");
        for (k, b) in walk(&src) {
            std::fs::create_dir_all(dir.join(&k).parent().unwrap()).unwrap();
            std::fs::write(dir.join(&k), b).unwrap();
        }
        std::fs::write(dir.join(".zattrs"), format!("{{\"bioformats2raw.layout\": {layout}}}")).unwrap();
        let r = output(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        match r {
            Err(m) => assert!(m.to_string().contains("bioformats2raw.layout is not 3"), "{m}"),
            Ok(_) => panic!("layout {layout} was accepted"),
        }
    }
}
