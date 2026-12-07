//! Choosing a file's profile apart from parsing it (src/run/choose.rs; spec/zarrify.md §1.2
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): over every file fixture a
//! manifest gives a profile, the chooser, from the file's bytes alone, gives that profile. A profile
//! with no detector of its own (no place in the registry's `sniff` order) is still chosen by its
//! container's parser (its `chosen_by`), so the chooser gives the container for its files, until it
//! has one.

mod common;

use std::io::{Read, Seek, SeekFrom};

use refkv_core::formats::refinements::chosen_by;
use refkv_core::run::choose::choose;
use refkv_core::run::Format;

/// The profile the chooser should give a file the manifest gives `profile`: the profile itself,
/// when it has a detector; its container, when its container's parser still chooses it; None for a
/// profile no file input has.
fn expected(profile: &str) -> Option<&'static str> {
    let f = Format::from_name(profile)?;
    if Format::SNIFFED.contains(&f) {
        return Some(f.name());
    }
    chosen_by(profile).and_then(Format::from_name).filter(|c| Format::SNIFFED.contains(c)).map(Format::name)
}

#[test]
fn the_chooser_gives_each_file_fixture_its_manifests_profile() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for e in std::fs::read_dir(common::root().join("formats")).unwrap() {
        let manifest = e.unwrap().path().join("conformance/manifest.jsonl");
        let Ok(text) = std::fs::read_to_string(&manifest) else { continue };
        for line in text.lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let (Some(key), Some(profile)) = (v["input"].as_str(), v["plain"]["profile"].as_str()) else { continue };
            let path = common::fixture(key);
            if !path.is_file() {
                continue;
            }
            let Some(want) = expected(profile) else { continue };
            let mut file = std::fs::File::open(&path).unwrap();
            let size = file.metadata().unwrap().len();
            let got = choose(size, |o, n| {
                let mut b = vec![0; n as usize];
                file.seek(SeekFrom::Start(o)).unwrap();
                file.read_exact(&mut b).unwrap();
                Ok(b)
            });
            checked += 1;
            match got {
                Ok(Some((f, _))) if f.name() == want => {}
                other => wrong.push(format!("{key}: {:?}, not {want}", other.map(|c| c.map(|(f, _)| f.name())))),
            }
        }
    }
    assert!(checked > 1000, "only {checked} file fixtures");
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Drives a chooser over `data`, the host holding its first `held` bytes: the ranges it read, and
/// its choice.
fn driven(data: &[u8], held: usize) -> (Vec<(u64, u64)>, Option<&'static str>) {
    use refkv_core::run::choose::{Choice, Chooser};
    let mut c = Chooser::new(data[..held].to_vec(), data.len() as u64);
    let mut reads = Vec::new();
    loop {
        match c.step().unwrap() {
            Choice::Read(r) => {
                for (o, n) in r {
                    reads.push((o, n));
                    c.feed(o, data[o as usize..(o + n) as usize].to_vec(), 0.0).unwrap();
                }
            }
            Choice::Chosen(f) => return (reads, Some(f.name())),
            Choice::None => return (reads, None),
        }
    }
}

#[test]
fn the_chooser_reads_the_first_bytes_it_needs_past_those_held() {
    let tiff = std::fs::read(common::fixture("tiff/bilevel.tif")).unwrap();
    let none = vec![0u8; 100_000];
    let cases: [(&[u8], usize, Option<(u64, u64)>, Option<&str>); 7] = [
        // a signature: the first 552 bytes, past those held
        (&tiff, 0, Some((0, 552.min(tiff.len() as u64))), Some("tiff")),
        (&tiff, 8, Some((8, 552.min(tiff.len() as u64) - 8)), Some("tiff")),
        (&tiff, tiff.len(), None, Some("tiff")),
        // no profile: the first 552 bytes, then the first 65,600 for the late signatures
        (&none, 0, Some((0, 552)), None),
        (&none, 1000, Some((1000, 64_600)), None),
        (&none, 70_000, None, None),
        // a file shorter than 552 bytes: all of it
        (&none[..10], 0, Some((0, 10)), None),
    ];
    for (data, held, first, want) in cases {
        let (reads, got) = driven(data, held);
        assert_eq!(got, want, "held {held}");
        assert_eq!(reads.first().copied(), first, "held {held}");
        assert!(reads.iter().all(|&(o, _)| o >= held as u64), "held {held}: {reads:?} reads held bytes");
        if data.len() == none.len() && held < 552 {
            assert_eq!(reads.len(), 2, "held {held}: {reads:?}");
        }
    }
}

#[test]
fn a_host_that_gives_fewer_bytes_than_asked_is_an_internal_error() {
    use refkv_core::run::choose::{Choice, Chooser};
    let mut c = Chooser::new(Vec::new(), 100_000);
    assert_eq!(c.step().unwrap(), Choice::Read(vec![(0, 552)]));
    let e = c.feed(0, vec![0; 100], 0.0).unwrap_err();
    assert!(matches!(e, refkv_core::error::Error::Internal(_)) && e.to_string().contains("the host gave 100 of the 552 bytes asked at 0"), "{e}");
}

#[test]
fn a_host_that_gives_bytes_not_asked_for_is_an_internal_error() {
    use refkv_core::run::choose::{Choice, Chooser};
    let mut c = Chooser::new(Vec::new(), 100_000);
    assert_eq!(c.step().unwrap(), Choice::Read(vec![(0, 552)]));
    let e = c.feed(1000, vec![0; 552], 0.0).unwrap_err();
    assert!(matches!(e, refkv_core::error::Error::Internal(_)) && e.to_string().contains("at 1000, which the chooser did not ask for"), "{e}");
}

#[test]
fn a_host_that_steps_before_giving_the_bytes_asked_is_an_internal_error() {
    use refkv_core::run::choose::{Choice, Chooser};
    let mut c = Chooser::new(Vec::new(), 100_000);
    assert_eq!(c.step().unwrap(), Choice::Read(vec![(0, 552)]));
    let e = c.step().unwrap_err();
    assert!(matches!(e, refkv_core::error::Error::Internal(_)) && e.to_string().contains("the host did not give the ranges asked"), "{e}");
}

#[test]
fn a_host_that_gives_a_store_document_not_asked_for_is_an_internal_error() {
    use refkv_core::run::choose::{StoreChoice, StoreChooser};
    let files = ome_image("null");
    let mut c = StoreChooser::new(common::listing(&files), &Default::default());
    let StoreChoice::Read(keys) = c.step().unwrap() else { panic!("no read") };
    let other = files.keys().find(|k| !keys.contains(k)).unwrap().clone();
    let e = c.feed(&other, files[&other].clone()).unwrap_err();
    assert!(matches!(e, refkv_core::error::Error::Internal(_)) && e.to_string().contains("which the chooser did not ask for"), "{e}");
}

#[test]
fn a_host_that_steps_before_giving_the_store_document_asked_is_an_internal_error() {
    use refkv_core::run::choose::{StoreChoice, StoreChooser};
    let files = ome_image("null");
    let mut c = StoreChooser::new(common::listing(&files), &Default::default());
    assert!(matches!(c.step().unwrap(), StoreChoice::Read(_)));
    let e = c.step().unwrap_err();
    assert!(matches!(e, refkv_core::error::Error::Internal(_)) && e.to_string().contains("did not give"), "{e}");
}

/// The profile the store chooser gives the store whose objects are `files`, and the documents it
/// read.
fn choose_store(files: &std::collections::BTreeMap<String, Vec<u8>>) -> (Option<&'static str>, Vec<String>) {
    choose_store_within(files, &[]).unwrap()
}

/// `choose_store`, within the caller's limits `set`.
fn choose_store_within(files: &std::collections::BTreeMap<String, Vec<u8>>, set: &[(&str, u64)])
    -> refkv_core::error::Res<(Option<&'static str>, Vec<String>)> {
    use refkv_core::run::choose::{StoreChoice, StoreChooser};
    let limits = refkv_core::limits::Limits::new(set.iter().copied()).unwrap();
    let mut c = StoreChooser::new(common::listing(files), &limits);
    let mut read = Vec::new();
    loop {
        match c.step()? {
            StoreChoice::Read(keys) => {
                for k in keys {
                    c.feed(&k, files[&k].clone())?;
                    read.push(k);
                }
            }
            StoreChoice::Chosen(p) => return Ok((Some(p), read)),
            StoreChoice::None => return Ok((None, read)),
        }
    }
}

/// An OME-NGFF 0.4 image at the store's root, whose root attributes also hold `pad` (JSON text).
fn ome_image(pad: &str) -> std::collections::BTreeMap<String, Vec<u8>> {
    let doc = |v: serde_json::Value| v.to_string().into_bytes();
    let multiscales = serde_json::json!([{
        "version": "0.4", "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}],
        "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [1, 1]}]}],
    }]);
    std::collections::BTreeMap::from([
        (".zgroup".to_string(), doc(serde_json::json!({"zarr_format": 2}))),
        (".zattrs".to_string(), format!("{{\"pad\": {pad}, \"multiscales\": {multiscales}}}").into_bytes()),
        ("0/.zarray".to_string(), doc(serde_json::json!({"zarr_format": 2, "shape": [4, 4], "chunks": [2, 2], "dtype": "|u1",
            "order": "C", "compressor": null, "fill_value": 0, "filters": null}))),
    ])
}

/// JSON text nested `d` levels deep.
fn nested(d: usize) -> String {
    format!("{}{}", "[".repeat(d), "]".repeat(d))
}

/// The store chooser reads within the caller's limits, as the run it seeds does: the image's root
/// attributes, nested past the default depth (which refuses them, naming `json_depth`), are read
/// with that limit raised, so that the store is OME-Zarr's; the limits it reads within do not
/// change the choice of a store within them.
#[test]
fn the_store_chooser_reads_within_the_callers_limits() {
    let cases: [(String, &[(&str, u64)], &str); 4] = [
        ("null".into(), &[], "ome-zarr"),
        ("null".into(), &[("json_bytes", 1 << 10), ("requests", 1), ("bytes_read", 1 << 10)], "ome-zarr"),
        (nested(300), &[("json_depth", 400)], "ome-zarr"),
        (nested(300), &[("json_bytes", 1 << 25), ("json_depth", 400)], "ome-zarr"),
    ];
    for (pad, set, profile) in cases {
        let files = ome_image(&pad);
        let (got, read) = choose_store_within(&files, set).unwrap();
        assert_eq!((got, read), (Some(profile), vec![".zattrs".to_string()]), "{set:?}");
    }
}

/// The limit a store choice within the caller's limits `set` is refused past.
fn refused(files: &std::collections::BTreeMap<String, Vec<u8>>, set: &[(&str, u64)]) -> Option<&'static str> {
    choose_store_within(files, set).err().and_then(|e| e.limit())
}

/// A document a store detector needs but cannot read fails the choice: the store is rejected, to be
/// read by naming its profile, and is never chosen as another profile for it (an OME-Zarr image
/// whose root attributes are not JSON, or are empty, is not taken for a plain Zarr v2 store).
#[test]
fn a_document_a_store_detector_cannot_read_fails_the_choice() {
    for attrs in [b"{not json".to_vec(), Vec::new()] {
        let mut files = ome_image("null");
        files.insert(".zattrs".into(), attrs);
        let e = choose_store_within(&files, &[]).err().expect("the choice fails");
        assert!(e.is_rejection() && e.limit().is_none(), "{e}");
        assert!(e.to_string().starts_with(".zattrs: ") && e.to_string().ends_with("name the input's profile"), "{e}");
    }
}

#[test]
fn a_store_document_longer_than_the_callers_json_bytes_is_refused_unread() {
    assert_eq!(refused(&ome_image("null"), &[("json_bytes", 16)]), Some("json_bytes"));
}

#[test]
fn a_store_document_nested_past_the_callers_json_depth_is_refused() {
    assert_eq!(refused(&ome_image(&nested(20)), &[("json_depth", 8)]), Some("json_depth"));
    assert_eq!(refused(&ome_image(&nested(300)), &[]), Some("json_depth"));
}

#[test]
fn a_store_document_past_the_callers_bytes_read_is_refused_unread() {
    assert_eq!(refused(&ome_image("null"), &[("bytes_read", 16)]), Some("bytes_read"));
}

#[test]
fn a_store_document_past_the_callers_requests_is_refused_unread() {
    assert_eq!(refused(&ome_image("null"), &[("requests", 0)]), Some("requests"));
}

/// Over every store fixture a manifest gives a profile the core runs, the store chooser, from the
/// store's keys and the documents its detectors read, gives that profile: OME-Zarr's detector
/// chooses an OME-Zarr store, which Zarr v2's root keys would choose otherwise.
#[test]
fn the_store_chooser_gives_each_store_fixture_its_manifests_profile() {
    use refkv_core::run::store::StoreFormat;
    let mut wrong = Vec::new();
    let mut checked = 0;
    let mut ome = 0;
    for e in std::fs::read_dir(common::root().join("formats")).unwrap() {
        let manifest = e.unwrap().path().join("conformance/manifest.jsonl");
        let Ok(text) = std::fs::read_to_string(&manifest) else { continue };
        for line in text.lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let (Some(key), Some(profile)) = (v["input"].as_str(), v["plain"]["profile"].as_str()) else { continue };
            // a store input of a profile the core runs: a store format's, or one of its family's
            let runs = StoreFormat::from_name(profile).or_else(|| chosen_by(profile).and_then(StoreFormat::from_name));
            if !key.ends_with('/') || runs.is_none() {
                continue;
            }
            let path = common::fixture(key);
            if !path.is_dir() {
                continue;
            }
            let (got, _) = choose_store(&common::walk(&path));
            checked += 1;
            ome += usize::from(profile == "ome-zarr");
            if got != Some(profile) {
                wrong.push(format!("{key}: {got:?}, not {profile}"));
            }
        }
    }
    assert!(checked > 50 && ome > 5, "only {checked} store fixtures, {ome} of OME-Zarr");
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
}

/// A chooser over `data` within the caller's limits `set`, the host holding none of its bytes,
/// driven until it chooses: the chooser and the ranges it read.
fn chosen_within(data: &[u8], set: &[(&str, u64)]) -> refkv_core::error::Res<(refkv_core::run::choose::Chooser, Vec<(u64, u64)>)> {
    use refkv_core::run::choose::{Choice, Chooser};
    let limits = refkv_core::limits::Limits::new(set.iter().copied()).unwrap();
    let mut c = Chooser::limited(Vec::new(), data.len() as u64, &limits);
    let mut reads = Vec::new();
    loop {
        match c.step()? {
            Choice::Read(r) => {
                for (o, n) in r {
                    reads.push((o, n));
                    c.feed(o, data[o as usize..(o + n) as usize].to_vec(), 0.0)?;
                }
            }
            Choice::Chosen(_) => return Ok((c, reads)),
            Choice::None => panic!("no profile chosen"),
        }
    }
}

/// Drives the file run `r` over `data`: the requests it made, each its spans.
fn driven_run(r: &mut refkv_core::run::Run, data: &[u8]) -> refkv_core::error::Res<Vec<Vec<(u64, u64)>>> {
    let mut made = Vec::new();
    while let Some(reqs) = r.poll()? {
        for (k, q) in reqs.iter().enumerate() {
            made.push(q.spans.clone());
            r.complete(k, Some(q.spans.iter().map(|&(a, b)| data[a as usize..b as usize].to_vec()).collect()), 0.0)?;
        }
    }
    Ok(made)
}

/// The run of the profile a chooser chose reads through the chooser's reader: what the chooser
/// read is served to the parser with no request, as bytes the host seeds are, and counts once in
/// the run's `requests` and `bytes`, over each of several fixtures, the host holding none of their
/// bytes.
#[test]
fn a_chosen_run_serves_and_counts_the_choosers_reads_once() {
    use refkv_core::{out::Chunking, run::Run};
    for key in ["flac/flac_blocks.flac", "tiff/bilevel_deflate.tif", "npy/npy_bool.npy"] {
        let data = std::fs::read(common::fixture(key)).unwrap();
        let (c, reads) = chosen_within(&data, &[]).unwrap();
        let format = c.chosen().unwrap();
        let mut chosen = Run::chosen(c, false, 4, Chunking::default()).unwrap();
        let made = driven_run(&mut chosen, &data).unwrap();
        // the same run, the chooser's reads seeded as bytes the host holds
        let mut seeded = Run::new(format, data.len() as u64, false, 4);
        for &(o, n) in &reads {
            seeded.planner.seed(o, data[o as usize..(o + n) as usize].to_vec());
        }
        assert_eq!(made, driven_run(&mut seeded, &data).unwrap(), "{key}: the chosen run reads again what the chooser read");
        let (requests, bytes) = (reads.len() as u64, reads.iter().map(|r| r.1).sum::<u64>());
        let (s, plain) = (chosen.stats(), seeded.stats());
        assert_eq!(s["requests"].as_u64().unwrap(), plain["requests"].as_u64().unwrap() + requests, "{key}");
        assert_eq!(s["bytes"].as_u64().unwrap(), plain["bytes"].as_u64().unwrap() + bytes, "{key}");
    }
}

/// The chooser reads within the caller's limits: a read past `bytes_read` is a budget error
/// naming it.
#[test]
fn a_choosers_read_past_the_callers_limits_is_a_budget_error() {
    let data = std::fs::read(common::fixture("flac/flac_blocks.flac")).unwrap();
    let e = chosen_within(&data, &[("bytes_read", 100)]).err().expect("the chooser's first read passes the limit");
    assert_eq!(e.limit(), Some("bytes_read"), "{e}");
}

/// The chooser's reads count toward the limits of the run it hands them to: with the limit
/// `requests` at the chooser's own requests, the choice is made, and the run's first request is a
/// budget error naming it.
#[test]
fn a_chosen_runs_first_read_past_what_the_chooser_spent_is_a_budget_error() {
    use refkv_core::{out::Chunking, run::Run};
    let data = std::fs::read(common::fixture("flac/flac_blocks.flac")).unwrap();
    let (_, reads) = chosen_within(&data, &[]).unwrap();
    let (c, _) = chosen_within(&data, &[("requests", reads.len() as u64)]).unwrap();
    let mut run = Run::chosen(c, false, 4, Chunking::default()).unwrap();
    let e = driven_run(&mut run, &data).err().expect("the run's first request passes the limit");
    assert_eq!(e.limit(), Some("requests"), "{e}");
}

/// The store chooser's reads count toward the limits of the store run it hands them to: with the
/// limit `requests` at the chooser's own requests, the choice is made, and the run's first
/// request is a budget error naming it.
#[test]
fn a_chosen_store_runs_first_read_past_what_the_chooser_spent_is_a_budget_error() {
    use refkv_core::run::choose::{StoreChoice, StoreChooser};
    use refkv_core::run::store::StoreRun;
    let files = ome_image("null");
    let (_, read) = choose_store(&files);
    let limits = refkv_core::limits::Limits::new([("requests", read.len() as u64)]).unwrap();
    let mut c = StoreChooser::new(common::listing(&files), &limits);
    while let StoreChoice::Read(keys) = c.step().unwrap() {
        for k in keys {
            c.feed(&k, files[&k].clone()).unwrap();
        }
    }
    let mut run = StoreRun::chosen(c, 4, Default::default()).unwrap();
    let e = run.poll().err().expect("the run's first request passes the limit");
    assert_eq!(e.limit(), Some("requests"), "{e}");
}
