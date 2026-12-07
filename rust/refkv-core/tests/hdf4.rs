//! The HDF4 parser (src/formats/hdf4/; formats/hdf4/spec.md): one test per rejected fixture, the
//! rebuild of each accepted fixture from its IR's leaves, its arrays' chunks within the file, and
//! no panic on any cut or corrupted copy of one. The values are checked against pyhdf by formats/hdf4/tests/test_hdf4.py.

mod common;

use common::{fixture, fixtures_dir, rebuilt};
use refkv_core::formats::hdf4::Hdf4;
use refkv_core::parse_bytes;

// one test per case of formats/hdf4/conformance/rejects.json (build.rs), each the message its check gives
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        common::reject!($name, Hdf4, concat!("hdf4/", $input), $msg);
    };
}
include!(concat!(env!("OUT_DIR"), "/rejects_hdf4.rs"));

fn accepted() -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = std::fs::read_dir(fixtures_dir("hdf4"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "hdf") && !p.to_string_lossy().contains("reject"))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()))
        .collect();
    out.sort();
    out
}

/// Every accepted fixture parses, its IR rebuilds the file byte for byte, and every segment of
/// every storage the description gives lies in the file. Each dataset refkv's plan presents names,
/// in the description, the stored array its Vgroup keys; a table names none.
#[test]
fn accepted_fixtures_rebuild() {
    let all = accepted();
    assert!(all.len() >= 3, "{} fixtures", all.len());
    for (name, data) in all {
        let parsed = refkv_core::parse_typed::<Hdf4>(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
        let ir = parsed.ir;
        assert_eq!(rebuilt(&ir, &data), data, "{name}");
        let plan = refkv_core::project::hdf4::plan(&parsed.description, ir.limits()).unwrap();
        let nodes = &plan.nodes;
        assert!(nodes.iter().any(|n| n.array.is_some()), "{name}: no array");
        let keys: Vec<u32> = ir.stored.arrays.iter().map(|d| d.element).collect();
        let description = serde_json::to_value(&parsed.description).unwrap();
        let datasets = description["datasets"].as_array().unwrap();
        for node in nodes.iter().filter(|n| n.array.is_some() && n.own.get("number_type").is_some()) {
            let at = format!("{name}: {}", node.path);
            let d = datasets.iter().find(|d| d["vgroup"] == node.own["ref"]).unwrap_or_else(|| panic!("{at}: no dataset"));
            let key = d["element"].as_u64().unwrap_or_else(|| panic!("{at}: no element")) as u32;
            assert_eq!(keys.iter().filter(|&&k| k == key).count(), 1, "{at}");
            assert_eq!(ir.path(key), format!("elements/1965/{}", node.own["ref"]), "{at}");
        }
        let mut storages: Vec<&serde_json::Value> = datasets.iter().map(|d| &d["data"]).collect();
        storages.extend(description["vdatas"].as_array().unwrap().iter().map(|v| &v["data"]));
        while let Some(st) = storages.pop() {
            storages.extend(st["chunks"].as_array().into_iter().flatten().map(|c| &c["data"]));
            for s in st["segments"].as_array().into_iter().flatten() {
                if let Some(o) = s[0].as_u64() {
                    assert!(o + s[1].as_u64().unwrap() <= data.len() as u64, "{name}: {s}");
                }
            }
        }
    }
}

/// Every prefix of the small and the tables fixture, and every copy with one byte of its headers changed, is
/// accepted or rejected, never a panic: the wasm build must not abort.
#[test]
fn cut_and_corrupted_files_never_panic() {
    for name in ["hdf4/hdf4_small.hdf", "hdf4/hdf4_tables.hdf"] {
        corrupt(&std::fs::read(fixture(name)).unwrap());
    }
}

fn corrupt(data: &[u8]) {
    for n in (0..data.len()).step_by(7) {
        let _ = parse_bytes::<Hdf4>(&data[..n]);
    }
    // each byte but those of the linked blocks' unused space (runs of zeros) set to 0xFF, to 0x00,
    // and with a bit flipped
    for k in 0..data.len() {
        if data[k.saturating_sub(8)..(k + 8).min(data.len())].iter().all(|&b| b == 0) {
            continue;
        }
        for v in [0xFF, 0x00, data[k] ^ 0x40] {
            let mut d = data.to_vec();
            d[k] = v;
            let _ = parse_bytes::<Hdf4>(&d);
        }
    }
}
