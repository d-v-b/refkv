//! The IMS parser (src/formats/ims/mod.rs; formats/ims/spec.md): one test per rejected fixture, and the
//! walk.

mod common;

use common::{fixture, fixtures_dir, rebuilt};
use refkv_core::ir::check;
use refkv_core::formats::hdf5::description::Description;
use refkv_core::formats::ims::Ims;
use refkv_core::parsed::Refined;

// one test per case of formats/ims/conformance/rejects.json (build.rs), each the message its check gives: by the
// parser, or by refkv's convention
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        #[test]
        fn $name() {
            let m = rejection(concat!("ims/", $input));
            assert!(m.starts_with($msg), "{m}");
        }
    };
}

/// The rejection of the fixture `key`: by its parser, or by refkv's convention (`admit`).
fn rejection(key: &str) -> String {
    use refkv_core::layouts::Convention as _;
    let data = std::fs::read(common::fixture(key)).unwrap();
    refkv_core::parse_typed::<Ims>(&data)
        .and_then(|p| refkv_core::project::ims::Convention.admit(&p.ir, &p.description, &Default::default()))
        .err()
        .unwrap_or_else(|| panic!("{key} was accepted"))
        .to_string()
}
include!(concat!(env!("OUT_DIR"), "/rejects_ims.rs"));

/// Runs the IMS parser over bytes in memory under the caller's limits `set`.
fn ims_within(data: &[u8], set: &[(&str, u64)]) -> refkv_core::error::Res<(refkv_core::ir::Ir, Description)> {
    let mut p = Ims::new(data.len() as u64);
    refkv_core::Parser::limits(&mut p, &refkv_core::limits::Limits::new(set.iter().copied()).unwrap())?;
    loop {
        match p.step()? {
            refkv_core::parse::step::Step::Read(r) => {
                for (o, n) in r {
                    p.feed(o, data[o as usize..(o + n) as usize].to_vec());
                }
            }
            refkv_core::parse::step::Step::Beside => panic!("the file names siblings"),
            refkv_core::parse::step::Step::Done => break,
        }
    }
    let p = p.finish()?;
    Ok((p.ir, Description::Refined(Refined::new(p.description))))
}

/// Runs the IMS parser over bytes in memory at refkv's own limits.
fn ims(data: &[u8]) -> (refkv_core::ir::Ir, Description) {
    ims_within(data, &[]).unwrap()
}

/// The walk describes every structure it reads, heaps, B-trees and global heap collections of
/// objects outside the image among them: a file whose IR passes the caller's `records` is refused
/// naming it, and with the limit raised its IR is the one at the defaults.
#[test]
fn the_walk_describes_every_structure_within_the_irs_records() {
    // dense links and attributes (fractal heaps, version 2 B-trees), huge attributes, and
    // variable-length attributes (global heap collections)
    for (name, under) in [
        ("ims_latest_review2", "global_heaps/0/objects/"),
        ("ims_latest_dense_links", "/links/heap/blocks/"),
        ("ims_latest_dense_links", "/links/index/nodes/"),
        ("ims_latest_review2", "/attributes/heap/blocks/"),
        ("ims_latest_global_heaps", "global_heaps/2/"),
    ] {
        let data = std::fs::read(fixture(&format!("ims/{name}.ims"))).unwrap();
        let (all, _) = ims(&data);
        check::check(&all).unwrap();
        assert!(rebuilt(&all, &data) == data);
        assert!((0..all.len() as u32).any(|i| all.path(i).contains(under)), "{name}: no {under}");
        let refused = ims_within(&data, &[("records", all.len() as u64 / 2)]).err().unwrap();
        assert_eq!(refused.limit(), Some("records"), "{name}: {refused}");
        let (raised, _) = ims_within(&data, &[("records", 1 << 62)]).unwrap();
        assert_eq!(raised.digest(), all.digest(), "{name}");
    }
}

/// Every image dataset of an accepted fixture's facts names its description by the description's
/// key, the struct of the dataset's object, and the description's rows are the dataset's chunks.
#[test]
fn every_accepted_fixtures_images_name_their_descriptions() {
    let mut images = 0;
    for e in std::fs::read_dir(fixtures_dir("ims")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if name.contains("reject") || !name.ends_with(".ims") {
            continue;
        }
        let (ir, facts) = ims(&std::fs::read(&p).unwrap());
        let facts = serde_json::to_value(&facts).unwrap();
        let s = &ir.stored;
        let mut keys = std::collections::HashSet::new();
        for im in facts["data"].as_array().unwrap() {
            let key = im["object"].as_u64().unwrap_or_else(|| panic!("{name}: an image with no key")) as u32;
            assert!(keys.insert(key), "{name}: two images name one description");
            let described: Vec<usize> = (0..s.arrays.len()).filter(|&k| s.arrays[k].element == key).collect();
            let [k] = described[..] else { panic!("{name}: {} descriptions of an image", described.len()) };
            assert!(s.arrays[k].grid.is_some(), "{name}");
            let rows = (0..s.map.len()).filter(|&r| s.map.array[r] == k as u32).count();
            let chunks = im["chunks"].as_u64().map_or(0, |el| ir.members(el as u32).len());
            assert_eq!(rows, chunks, "{name}");
            images += 1;
        }
    }
    assert!(images >= 10, "{images} images");
}
