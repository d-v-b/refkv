//! zarrs' typed Zarr v3 metadata (the `zarrs` feature, `cargo test --features zarrs`): every array
//! document a file profile's projection writes for its accepted fixtures parses as zarrs'
//! `ArrayMetadataV3`, so that a Rust reader built on zarrs takes refkv's outputs.
#![cfg(feature = "zarrs")]

mod common;

use common::fixtures_dir;
use refkv_core::run::{run_finished, Format};
use zarrs_metadata::v3::ArrayMetadataV3;

#[test]
fn every_array_document_parses_as_zarrs_metadata() {
    let mut arrays = 0;
    for e in refkv_core::out::registry().iter().filter(|e| e["kind"] == "file") {
        let name = e["name"].as_str().unwrap();
        let f = Format::from_name(name).unwrap();
        if f.store_run() {
            continue;
        }
        let suffixes: Vec<&str> = e["suffixes"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
        let Ok(dir) = std::fs::read_dir(fixtures_dir(name)) else { continue };
        let mut paths: Vec<_> = dir.map(|d| d.unwrap().path())
            .filter(|p| suffixes.iter().any(|s| p.to_string_lossy().ends_with(s))).collect();
        paths.sort();
        for path in paths {
            let data = std::fs::read(&path).unwrap();
            // an input the run rejects has no output; one it accepts projects, with the bytes the
            // run read for its projection, or the test fails
            let Ok(run) = run_finished(f, &data) else { continue };
            let parse = refkv_core::layouts::Input { origin: refkv_core::layouts::Origin::File(run.format), ir: &run.ir, description: &*run.description };
            let options = refkv_core::layouts::Options { url: "u", copied: &run.copied, chunking: Default::default() };
            let mut out = refkv_core::layouts::write(&parse, &options, None)
                .unwrap_or_else(|e| panic!("{path:?}: {e}"));
            for (key, doc) in out.take_entries("") {
                if !key.ends_with("zarr.json") {
                    continue;
                }
                let v: serde_json::Value = serde_json::from_slice(&doc).unwrap();
                if v["node_type"] == "array" {
                    serde_json::from_value::<ArrayMetadataV3>(v).unwrap_or_else(|e| panic!("{path:?} {key}: {e}"));
                    arrays += 1;
                }
            }
        }
    }
    assert!(arrays > 0);
}
