//! The NIfTI parser (src/formats/nifti/mod.rs; formats/nifti/spec.md): one test per rejected fixture.

mod common;

use refkv_core::parse::step::Step;
use std::collections::BTreeMap;
use refkv_core::formats::nifti::Nifti;
use refkv_core::layouts::Convention as _;
use refkv_core::out::{Chunking, Part};
use refkv_core::run::Format;
use refkv_core::run::store::{StoreFormat, StoreRun};

// one test per case of formats/nifti/conformance/rejects.json (build.rs), each the message its check gives:
// a file's by its parser or refkv's convention, a header-and-image pair's by a store run, the file beside it
// found in the directory
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        #[test]
        fn $name() {
            let m = rejection($input);
            assert!(m.starts_with($msg), "{m}");
        }
    };
}

fn fixture(key: &str) -> Option<Vec<u8>> {
    std::fs::read(common::fixtures_dir("nifti").join(key)).ok()
}

/// The rejection of the input `key` of formats/nifti/fixtures: by its parser, or by refkv's
/// convention (`admit`).
fn rejection(key: &str) -> String {
    let data = fixture(key).unwrap();
    if refkv_core::formats::nifti::detect_pair(&data).is_some() {
        return run_pair(key, &data, fixture).err().expect("the pair was accepted").to_string();
    }
    refkv_core::parse_typed::<Nifti>(&data)
        .and_then(|p| refkv_core::project::nifti::Convention.admit(&p.ir, &p.description, &Chunking::default()))
        .err()
        .expect("the file was accepted")
        .to_string()
}

/// A file that only refkv's convention refuses (a sixth or seventh dimension, or colour data with
/// a fifth) is read: its voxel data is the product of every dimension's size and the voxel's bytes.
#[test]
fn a_file_only_refkvs_convention_refuses_is_read_whole() {
    for (key, bytes) in [("nifti_reject_dim6.nii", 12), ("nifti_reject_dim7.nii", 12), ("nifti_reject_rgb_5d.nii", 36)] {
        let p = refkv_core::parse_typed::<Nifti>(&fixture(key).unwrap()).unwrap();
        assert_eq!((p.description.voxels.offset, p.description.voxels.bytes), (352, bytes), "{key}");
    }
}

/// A store run of the pair whose header file is `key`, the image file found by `beside`.
fn run_pair(key: &str, data: &[u8], beside: impl Fn(&str) -> Option<Vec<u8>>) -> refkv_core::error::Res<refkv_core::out::Out> {
    parse_pair(key, data, beside)?.output("https://example.org/nifti/", false)
}

/// The store IR, the description, the run's counts and what it read for the projection, of the
/// pair whose header file is `key`, the image file found by `beside`.
fn parse_pair(key: &str, data: &[u8], beside: impl Fn(&str) -> Option<Vec<u8>>) -> refkv_core::error::Res<refkv_core::run::store::StoreParsed> {
    parse_pair_cut(key, data, beside, Chunking::default())
}

/// As `parse_pair`, cut as `chunking` has it.
fn parse_pair_cut(key: &str, data: &[u8], beside: impl Fn(&str) -> Option<Vec<u8>>, chunking: Chunking) -> refkv_core::error::Res<refkv_core::run::store::StoreParsed> {
    let mut run = StoreRun::with_chunking(StoreFormat::Nifti, vec![(key.to_string(), data.len() as u64)], 4, chunking)?;
    while let Some(reqs) = run.poll()? {
        if reqs.is_empty() {
            for k in run.probes().to_vec() {
                run.found(beside(&k).map(|d| d.len() as u64))?;
            }
            continue;
        }
        for (k, q) in reqs.iter().enumerate() {
            let object = if q.key == key { data.to_vec() } else { beside(&q.key).unwrap() };
            run.complete(k, q.spans.iter().map(|&(a, b)| object[a as usize..b as usize].to_vec()).collect())?;
        }
    }
    run.finish()
}

include!(concat!(env!("OUT_DIR"), "/rejects_nifti.rs"));

/// A file with the pair's magic names a sibling: its file run ends there, and a store run reads it.
#[test]
fn a_file_with_the_pairs_magic_starts_over_as_a_store() {
    let data = fixture("nifti_pair_n1_le_int16.hdr").unwrap();
    assert_eq!(Format::sniff(&data).map(|f| f.name()), Some("nifti"));
    let mut parser = Nifti::new(data.len() as u64);
    while let Step::Read(ranges) = parser.step().unwrap() {
        for (o, n) in ranges {
            parser.feed(o, data[o as usize..(o + n) as usize].to_vec());
        }
    }
    assert!(matches!(parser.step().unwrap(), Step::Beside));
}

/// Every pair the fixtures hold is accepted, as many arrays as a single file's: one.
#[test]
fn accepted_pairs_have_one_array() {
    let mut accepted = 0;
    for entry in std::fs::read_dir(common::fixtures_dir("nifti")).unwrap() {
        let key = entry.unwrap().file_name().into_string().unwrap();
        if key.starts_with("nifti_pair_") && key.to_lowercase().ends_with(".hdr") {
            let out = run_pair(&key, &fixture(&key).unwrap(), fixture).unwrap();
            assert!(out.entries.iter().any(|e| e.0 == "0/zarr.json"), "{key}");
            accepted += 1;
        }
    }
    assert_eq!(accepted, 9);
}

/// A pair's chunk is a range of its image file, its image file's bytes before the voxels passed
/// over; and the output references both files whole, which no chunk does.
#[test]
fn a_pairs_chunks_are_ranges_of_its_image_file() {
    let key = "nifti_pair_n1_le_offset.hdr";
    let data = fixture(key).unwrap();
    let out = run_pair(key, &data, fixture).unwrap();
    let image = fixture("nifti_pair_n1_le_offset.img").unwrap().len() as u64;
    assert_eq!(out.refs, vec![
        ("0/c/0/0/0".to_string(), vec![Part::Obj("nifti_pair_n1_le_offset.img".into(), 16, 24)]),
        common::kept(key, data.len() as u64),
        common::kept("nifti_pair_n1_le_offset.img", image),
    ]);
}

/// An edge chunk whose padding does not fit in a reference is copied, from the image file: the
/// fixture's pair, its dimensions (NIfTI-2's `dim`) 47 slices of 30 rows of 100 bytes.
#[test]
fn a_pairs_copied_edge_chunk_is_of_its_image_file() {
    let key = "nifti_pair_edge_chunk.hdr";
    let mut data = fixture(key).unwrap();
    for (i, v) in [3i64, 100, 30, 47, 1, 1, 1, 1].into_iter().enumerate() {
        data[16 + 8 * i..24 + 8 * i].copy_from_slice(&v.to_le_bytes());
    }
    let image: Vec<u8> = (0..141_000u32).map(|i| (i % 251) as u8).collect();
    let beside = |k: &str| (k == "nifti_pair_edge_chunk.img").then(|| image.clone());
    let chunk = |chunking| {
        let out = parse_pair_cut(key, &data, beside, chunking).unwrap().output("https://example.org/nifti/", false).unwrap();
        out.entries.iter().find(|e| e.0 == "0/c/1/0/0").map(|e| e.1.to_vec())
    };
    let mut want = image[72_000..].to_vec();
    want.resize(72_000, 0);
    assert_eq!(chunk(Chunking::default()), None);
    assert!(chunk(Chunking::new(Some(64), None, None)) == Some(want));
}

/// A header file past the budget of what the parser holds, `nifti.max_header`, is refused as that
/// budget; no fixture is that long.
#[test]
fn a_header_file_past_the_budget_is_refused() {
    let mut data = fixture("nifti_pair_n1_le_int16.hdr").unwrap();
    data.resize((1 << 24) + 1, 0);
    let m = run_pair("long.hdr", &data, fixture).err().unwrap();
    assert_eq!(m.limit(), Some("nifti.max_header"));
    assert!(m.to_string().starts_with("budget: the header file \"long.hdr\" of 16777217 bytes"), "{m}");
}

/// A gzip stream that holds a pair's header file matches no signature, as it has no image file to read.
#[test]
fn a_gzipped_header_file_is_of_no_format() {
    let data = refkv_core::out::gzip(&fixture("nifti_pair_n1_le_int16.hdr").unwrap());
    assert_eq!(Format::sniff(&data).map(|f| f.name()), None);
}

/// A file gzipped whole is chosen by what its first bytes inflate to, and read at its start and
/// its trailer alone, however long its stream (formats/nifti/spec.md §7.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#74-gzipped-files>).
#[test]
fn a_gzipped_file_is_read_at_its_start_and_its_trailer() {
    let mut plain = vec![0u8; 352];
    plain[0..4].copy_from_slice(&348i32.to_le_bytes());
    for (at, value) in [(40, 2i16), (42, 1024), (44, 1024), (70, 2), (72, 8)] {
        plain[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }
    plain[108..112].copy_from_slice(&352f32.to_le_bytes());
    plain[344..348].copy_from_slice(b"n+1\0");
    // voxels that do not compress, so that the stream is far longer than a read
    let mut state = 88172645463325252u64;
    plain.extend((0..1 << 20).map(|_| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state as u8
    }));
    let file = refkv_core::out::gzip(&plain);
    let size = file.len() as u64;
    assert!(size > 1 << 19);
    assert_eq!(Format::sniff(&file[..552]).map(|f| f.name()), Some("nifti"));

    let mut parser = Nifti::new(size);
    let mut reads = Vec::new();
    while let Step::Read(ranges) = parser.step().unwrap() {
        for (o, n) in ranges {
            reads.push((o, n));
            parser.feed(o, file[o as usize..(o + n) as usize].to_vec());
        }
    }
    assert!(reads.iter().all(|&(o, n)| o + n <= 1 << 16 || (o, n) == (size - 4, 4)), "{reads:?}");
    let facts = parser.finish().unwrap().description;
    assert_eq!(facts.gzip.map(|g| g.skip), Some(352));
}

/// Every accepted fixture's description (formats/nifti/spec.md §7.6
/// <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#76-the-description>) names its
/// voxels' stored description by its key (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): the `header`
/// element of a single file, or of a pair's header file, and of a gzipped file its one element, its
/// stream. The IR's one stored description is keyed by it, with no index, and its one row's element
/// is the description's `voxels`. It holds none of the output's decisions.
#[test]
fn every_accepted_fixtures_description_names_its_stored_array() {
    let (mut single, mut gzipped, mut pairs) = (0, 0, 0);
    for entry in std::fs::read_dir(common::fixtures_dir("nifti")).unwrap() {
        let key = entry.unwrap().file_name().into_string().unwrap();
        let lower = key.to_lowercase();
        if key.contains("reject") || lower.ends_with(".img") {
            continue;
        }
        let data = fixture(&key).unwrap();
        let (ir, facts, declaring) = if lower.ends_with(".hdr") {
            pairs += 1;
            let (ir, facts, _, _) = parse_pair(&key, &data, fixture).unwrap().into_json().unwrap();
            (ir, facts, format!("{key}/header"))
        } else {
            let (ir, facts) = refkv_core::parse_bytes::<Nifti>(&data).unwrap();
            let stream = lower.ends_with(".gz");
            assert_eq!(facts["gzip"].is_object(), stream, "{key}");
            gzipped += stream as u32;
            single += !stream as u32;
            (ir, facts, if stream { "voxels" } else { "header" }.to_string())
        };
        for decision in ["declared_by", "copy_threshold", "data_type", "axes", "start", "length"] {
            assert!(facts.get(decision).is_none(), "{key}: {decision}");
        }
        let elements = &facts["elements"];
        let declared = elements[if declaring == "voxels" { "voxels" } else { "header" }].as_u64().unwrap() as u32;
        assert_eq!(ir.path(declared), declaring, "{key}");
        let s = &ir.stored;
        assert_eq!(s.arrays.len(), 1, "{key}");
        assert_eq!((s.arrays[0].element, s.arrays[0].index), (declared, None), "{key}");
        assert!(s.arrays[0].grid.is_some(), "{key}");
        assert_eq!(s.map.len(), 1, "{key}");
        assert_eq!(s.map.element[0].map(u64::from), elements["voxels"].as_u64(), "{key}");
    }
    assert_eq!((single, gzipped, pairs), (70, 5, 9));
}

/// The keys a host's listing ignored reach the description as its last member, `ignored`, and
/// `refkv_source` through it (`Description::unlisted`), as a store run's of any format.
#[test]
fn the_ignored_keys_are_the_descriptions_last_member() {
    let dir = common::fixtures_dir("nifti");
    let files: BTreeMap<String, Vec<u8>> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file())
        .map(|p| (p.file_name().unwrap().to_str().unwrap().to_string(), std::fs::read(&p).unwrap())).collect();
    let key = "nifti_pair_edge_chunk.hdr";
    let ignored = vec!["a/./b".to_string(), "c//".to_string()];
    let mut run = StoreRun::new(StoreFormat::Nifti, vec![(key.to_string(), files[key].len() as u64)], 4).unwrap();
    run.ignore(ignored.clone(), Vec::new()).unwrap();
    while let Some(reqs) = run.poll().unwrap() {
        if reqs.is_empty() {
            for k in run.probes().to_vec() {
                run.found(files.get(&k).map(|d| d.len() as u64)).unwrap();
            }
            continue;
        }
        for (k, q) in reqs.iter().enumerate() {
            let data = &files[&q.key];
            run.complete(k, q.spans.iter().map(|&(a, b)| data[a as usize..b as usize].to_vec()).collect()).unwrap();
        }
    }
    let parsed = run.finish().unwrap();
    assert_eq!(parsed.description.unlisted().ignored, ignored);
    let description = parsed.description.to_json().unwrap();
    let (last, value) = description.as_object().unwrap().iter().last().unwrap();
    assert_eq!((last.as_str(), value), ("ignored", &serde_json::json!(ignored)));
}
