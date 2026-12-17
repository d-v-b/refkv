//! The HDF5 parser (src/formats/hdf5/file.rs; formats/hdf5/spec.md): one test per rejected fixture, an
//! Imaris file handed to the IMS parser, the rebuild of each accepted fixture from its IR's
//! leaves, and the description's datasets and their stored arrays.

mod common;

use common::{fixture, fixtures_dir, rebuilt};
use refkv_core::formats::hdf5::Hdf5;
use refkv_core::Parser;

// one test per case of formats/hdf5/conformance/rejects.json (build.rs), each the message its check
// gives: the parser's, or, for a dataset whose elements do not read, the hierarchy's that presents it
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        #[test]
        fn $name() {
            let data = std::fs::read(common::fixture(concat!("hdf5/", $input))).unwrap();
            let got = refkv_core::parse_typed::<Hdf5>(&data).and_then(|p| refkv_core::project::hdf5_nodes::nodes(p.description.file()?, p.ir.limits()).map(|_| ()));
            match got {
                Err(m) => assert!(m.to_string().starts_with($msg), "{m}"),
                Ok(_) => panic!("{} was accepted", $input),
            }
        }
    };
}
include!(concat!(env!("OUT_DIR"), "/rejects_hdf5.rs"));

/// Every accepted fixture parses, and its IR rebuilds the file byte for byte.
/// The parse of a file on its own, the siblings it names found absent.
fn alone(data: &[u8]) -> refkv_core::error::Res<(refkv_core::ir::Ir, serde_json::Value)> {
    let mut p = Hdf5::new(data.len() as u64);
    p.resolve(Default::default());
    while let refkv_core::parse::step::Step::Read(r) = p.step()? {
        for (o, n) in r {
            p.feed(o, data[o as usize..(o + n) as usize].to_vec());
        }
    }
    p.finish()?.erase().into_json()
}

#[test]
fn accepted_fixtures_rebuild() {
    let mut n = 0;
    for e in std::fs::read_dir(fixtures_dir("hdf5")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if name.contains("reject") || !(name.ends_with(".h5") || name.ends_with(".nwb")) {
            continue;
        }
        let data = std::fs::read(&p).unwrap();
        let (ir, facts) = alone(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(facts["objects"].as_array().is_some_and(|n| !n.is_empty()), "{name}");
        assert_eq!(rebuilt(&ir, &data), data, "{name}");
        n += 1;
    }
    assert!(n >= 10, "{n} fixtures");
}

/// Every dataset of an accepted fixture's description has one stored-array description, keyed by
/// the struct of its object (`objects/<i>`, `i` its position among the description's objects), and
/// its storage element, where it has one, lies in that struct.
#[test]
fn every_accepted_fixtures_datasets_have_their_descriptions() {
    let mut datasets = 0;
    for e in std::fs::read_dir(fixtures_dir("hdf5")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if name.contains("reject") || !(name.ends_with(".h5") || name.ends_with(".nwb")) {
            continue;
        }
        let (ir, facts) = alone(&std::fs::read(&p).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
        let keys: Vec<u32> = ir.stored.arrays.iter().map(|d| d.element).collect();
        for (i, o) in facts["objects"].as_array().unwrap().iter().enumerate() {
            if o["kind"] != "dataset" {
                continue;
            }
            let at = format!("{name}: {}", o["segments"]);
            let found: Vec<u32> = keys.iter().copied().filter(|&k| ir.path(k) == format!("objects/{i}")).collect();
            assert_eq!(found.len(), 1, "{at}");
            if let Some(el) = o["storage"]["element"].as_u64() {
                assert!(ir.path(el as u32).starts_with(&format!("objects/{i}/")), "{at}");
            }
            datasets += 1;
        }
    }
    assert!(datasets >= 100, "{datasets} datasets");
}

/// In a store run, the description of each file holds its datasets' storage elements as the store
/// IR numbers them, each in the file's object.
#[test]
fn a_store_runs_datasets_name_their_storage_in_their_objects() {
    use refkv_core::run::store::{StoreFormat, StoreRun};
    let dir = fixtures_dir("hdf5");
    let key = "hdf5_external.h5".to_string();
    let mut files = std::collections::BTreeMap::from([(key.clone(), std::fs::read(dir.join(&key)).unwrap())]);
    let mut run = StoreRun::new(StoreFormat::Hdf5, vec![(key.clone(), files[&key].len() as u64)], 4).unwrap();
    while let Some(reqs) = run.poll().unwrap() {
        if reqs.is_empty() {
            for k in run.probes() {
                let data = std::fs::read(dir.join(&k)).ok();
                run.found(data.as_ref().map(|d| d.len() as u64)).unwrap();
                files.extend(data.map(|d| (k, d)));
            }
            continue;
        }
        for (k, q) in reqs.iter().enumerate() {
            let data = &files[&q.key];
            run.complete(k, q.spans.iter().map(|&(a, b)| data[a as usize..b as usize].to_vec()).collect()).unwrap();
        }
    }
    let (ir, facts, _, _) = run.finish().unwrap().into_json().unwrap();
    let mut objects = std::collections::BTreeSet::new();
    for (key, d) in facts["files"].as_object().unwrap() {
        for o in d["objects"].as_array().unwrap() {
            let Some(el) = o["storage"]["element"].as_u64() else { continue };
            let object = o["storage"]["object"].as_u64().unwrap() as u32;
            let mut up = el as u32;
            while up != 0 && up != object {
                up = ir.parent[up as usize];
            }
            assert_eq!(up, object, "{key}: {}", o["segments"]);
            objects.insert(object);
        }
    }
    assert_eq!(objects.len(), 2, "datasets of the named file and of a linked one");
}

/// The parse of `data` with `strings_before` strings counted toward the budget, fed as it asks,
/// round by round, or (`whole`) the file fed at once, before it asks, under the caller's limits
/// `set`.
fn counted_within(data: &[u8], strings_before: u128, whole: bool, set: &[(&str, u64)]) -> refkv_core::error::Res<serde_json::Value> {
    let mut p = Hdf5::new(data.len() as u64);
    p.resolve(Default::default());
    p.limits(&refkv_core::limits::Limits::new(set.iter().copied()).unwrap())?;
    p.strings_before = strings_before;
    if whole {
        p.feed(0, data.to_vec());
    }
    while let refkv_core::parse::step::Step::Read(r) = p.step()? {
        for (o, n) in r {
            p.feed(o, data[o as usize..(o + n) as usize].to_vec());
        }
    }
    Ok(p.finish()?.erase().into_json()?.1)
}

/// The budget of strings refuses the input at the same dataset however the file is read, whether
/// the parse takes its rounds or has the file at once, naming `hdf5.max_strings` and stating the
/// limit in force; raised, every dataset of strings is read.
#[test]
fn the_string_budget_refuses_at_the_same_dataset_whatever_the_rounds() {
    let data = std::fs::read(fixture("hdf5/hdf5_strings.h5")).unwrap();
    // the file's string datasets in canonical order: `ascii` (4), `chunked` (100), `grid` (6), ...
    let before = 1_048_576 - 104;
    let refused = |whole| counted_within(&data, before, whole, &[]).err().unwrap();
    let (rounds, whole) = (refused(false), refused(true));
    assert_eq!(rounds, whole);
    assert_eq!(rounds, refkv_core::error::Error::over("hdf5.max_strings", "more than 1048576 strings"));
    let strings = |d: &serde_json::Value| -> Vec<(String, bool)> {
        d["objects"].as_array().unwrap().iter()
            .filter(|o| o["datatype"]["class"] == "vlen_string")
            .map(|o| (o["segments"].to_string(), o["values"].get("spans").is_some()))
            .collect()
    };
    let raised = [("hdf5.max_strings", 1 << 62)];
    let read = strings(&counted_within(&data, before, false, &raised).unwrap());
    assert_eq!(read, strings(&counted_within(&data, before, true, &raised).unwrap()));
    assert!(read.len() > 2 && read.iter().all(|s| s.1), "{read:?}");
}

/// A dataset of strings past a lower `hdf5.max_strings` the caller sets refuses the input, naming
/// it and stating that value.
#[test]
fn a_lower_string_budget_refuses() {
    let data = std::fs::read(fixture("hdf5/hdf5_strings.h5")).unwrap();
    let lowered = counted_within(&data, 0, false, &[("hdf5.max_strings", 50)]).err().unwrap();
    assert_eq!(lowered, refkv_core::error::Error::over("hdf5.max_strings", "more than 50 strings"));
}

/// An Imaris file is the IMS parser's: the HDF5 parser finds it and hands it over, and the IR
/// is the IMS parser's.
#[test]
fn an_imaris_file_is_found_to_be_ims() {
    let data = std::fs::read(fixture("ims/ims_earliest_uint16_deflate.ims")).unwrap();
    let mut p = Hdf5::new(data.len() as u64);
    loop {
        match p.step().unwrap() {
            refkv_core::parse::step::Step::Read(r) => {
                for (o, n) in r {
                    p.feed(o, data[o as usize..(o + n) as usize].to_vec());
                }
            }
            refkv_core::parse::step::Step::Beside => panic!("the file names siblings"),
            refkv_core::parse::step::Step::Done => break,
        }
    }
    assert_eq!(Parser::chosen(&p), Some("ims"));
    let facts = serde_json::to_value(p.finish().unwrap().description).unwrap();
    let (_, direct) = refkv_core::parse_bytes::<refkv_core::formats::ims::Ims>(&data).unwrap();
    assert_eq!(facts["levels"], direct["levels"]);
}
