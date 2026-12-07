//! The GRIB parser (src/formats/grib/; formats/grib/spec.md): every input it accepts is a valid store IR
//! whose objects (the GRIB file, described in place, and an index beside it, held) rebuild from
//! their leaves, and whose output references the source's bytes; its index is a hint, so an input zarrifies the same with or without it; its fields are laid out as the
//! convention says (the values are checked against ecCodes by formats/grib/tests/test_grib.py); and
//! one test per rejected fixture (each the role the schema names), the run driven as a host
//! drives it, its probe answered from the fixture directory.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use refkv_core::error::Error;
use refkv_core::ir::check;
use refkv_core::ir::{Ir, OBJECT};
use refkv_core::limits::Limits;
use refkv_core::out::{Chunking, Out, Part};
use refkv_core::run::store::{StoreFormat, StoreRun};
use serde_json::Value as J;

/// A run's output, its IR, and the files it made objects, by key.
type Ran = (Out, Ir, BTreeMap<String, Vec<u8>>);

fn fixtures() -> PathBuf {
    common::fixtures_dir("grib")
}

/// Runs the GRIB store format on the file `key` of `files` (by key), probing for an index among
/// them: (the output, the IR, the files the run made objects), or the rejection.
fn run_files(key: &str, files: BTreeMap<String, Vec<u8>>) -> refkv_core::error::Res<Ran> {
    run_limited(key, files, &Limits::default())
}

/// [`run_files`], under the caller's `limits`.
fn run_limited(key: &str, mut files: BTreeMap<String, Vec<u8>>, limits: &Limits) -> refkv_core::error::Res<Ran> {
    let keys = vec![(key.to_string(), files[key].len() as u64)];
    let mut run = StoreRun::with_limits(StoreFormat::Grib, keys, 4, Chunking::default(), limits)?;
    while let Some(reqs) = run.poll()? {
        if reqs.is_empty() {
            for k in run.probes().to_vec() {
                run.found(files.get(&k).map(|d| d.len() as u64))?;
            }
            continue;
        }
        for (k, q) in reqs.iter().enumerate() {
            let data = &files[&q.key];
            run.complete(k, q.spans.iter().map(|&(a, b)| data[a as usize..b as usize].to_vec()).collect())?;
        }
    }
    let parsed = run.finish()?;
    let out = parsed.output("https://example.org/grib/", false)?;
    let ir = parsed.ir;
    let objects: std::collections::HashSet<String> = ir.sources().objects.iter().map(|&o| ir.key(o)).collect();
    files.retain(|k, _| objects.contains(k));
    Ok((out, ir, files))
}

/// The file at `path` alone, or with the files of its directory beside it (`beside`).
fn files_of(path: &Path, beside: bool) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    files.insert(name.clone(), std::fs::read(path).unwrap());
    if beside {
        for e in std::fs::read_dir(path.parent().unwrap()).unwrap() {
            let p = e.unwrap().path();
            let k = p.file_name().unwrap().to_str().unwrap().to_string();
            if p.is_file() && k.starts_with(name.split('.').next().unwrap()) {
                files.entry(k).or_insert_with(|| std::fs::read(&p).unwrap());
            }
        }
    }
    files
}

fn entry(out: &Out) -> impl Fn(&str) -> Option<Vec<u8>> + '_ {
    |k: &str| out.entries.iter().find(|e| e.0 == k).map(|e| e.1.clone())
}

pub fn doc(out: &Out, k: &str) -> J {
    serde_json::from_slice(&entry(out)(k).unwrap_or_else(|| panic!("no {k}"))).unwrap()
}

/// The GRIB file (the root's source) is described in place and referenced; an index is held and
/// not referenced by the fields; the leaves rebuild every file from its own bytes, the output
/// references the source's bytes, and every reference lies within a file of the input.
pub fn check_input(path: &Path, files: &BTreeMap<String, Vec<u8>>, out: &Out, ir: &Ir) {
    check::check(ir).unwrap_or_else(|m| panic!("{path:?}: {m}"));
    let src = ir.sources();
    assert_eq!(src.objects.len(), files.len(), "{path:?}");
    // the fields' references: those outside `refkv_source`
    let referenced: std::collections::HashSet<&str> = out.refs.iter().filter(|r| !r.0.starts_with("refkv_source/")).flat_map(|r| &r.1)
        .filter_map(|p| if let Part::Obj(k, _, _) = p { Some(k.as_str()) } else { None }).collect();
    let root = doc(out, "zarr.json");
    let url = root["attributes"]["refkv_zarrified"]["source"]["url"].as_str().unwrap();
    let grib = url.rsplit('/').next().unwrap().to_string();
    for &o in &src.objects {
        let key = ir.key(o);
        let is_grib = key == grib;
        assert!(ir.kind[o as usize] == OBJECT && ir.in_place(o) == is_grib, "{path:?}: {key} is held or not as it should be");
        assert_eq!(referenced.contains(key.as_str()), is_grib, "{path:?}: {key}");
    }
    let mut rebuilt: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (mut v, mut n) in check::leaves(ir).unwrap() {
        while n > 0 {
            let (o, base) = src.at(ir, v).unwrap();
            let key = ir.key(o);
            let x = (v - base) as usize;
            let take = (n as usize).min(ir.len[o as usize] as usize - x);
            rebuilt.entry(key.clone()).or_default().extend_from_slice(&files[&key][x..x + take]);
            v += take as u64;
            n -= take as u64;
        }
    }
    for (k, b) in files {
        assert!(rebuilt.get(k).is_some_and(|r| r == b), "{path:?}: {k} is not rebuilt");
    }
    common::assert_source_referenced(out, ir, "grib");
    for (k, parts) in &out.refs {
        for p in parts {
            if let Part::Obj(key, o, n) = p {
                let size = files.get(key).map(|b| b.len() as u64).unwrap_or_else(|| panic!("{path:?}: {k} references {key}, not a file of the input"));
                assert!(o + n <= size, "{path:?}: {k} references [{o}, {}) of the {size}-byte {key}", o + n);
            }
        }
    }
}

/// An output's documents and references.
type Layout = (Vec<(String, Vec<u8>)>, Vec<(String, Vec<Part>)>);

/// The output's documents and references, but `refkv_source`'s (which references the index when
/// there is one) and the root's (which holds the summary's counts).
fn layout(out: &Out) -> Layout {
    let keep = |k: &str| !k.starts_with(refkv_core::out::SOURCE_NODE) && k != "zarr.json";
    (out.entries.iter().filter(|e| keep(&e.0)).cloned().collect(), out.refs.iter().filter(|r| keep(&r.0)).cloned().collect())
}

/// The accepted fixtures, and any GRIB files named by `REFKV_GRIB` (a path list, for files that
/// are not checked in): each is a valid store IR as `check_input` says, and its layout is the same
/// with the index beside it as without.
#[test]
fn accepted_inputs_are_valid() {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(fixtures()).map(|d| d.map(|e| e.unwrap().path()).collect()).unwrap_or_default();
    paths.retain(|p| p.extension().is_some_and(|x| x == "grib2") && !p.file_name().unwrap().to_str().unwrap().contains("_reject_"));
    if let Ok(extra) = std::env::var("REFKV_GRIB") {
        paths.extend(std::env::split_paths(&extra));
    }
    paths.sort();
    for path in &paths {
        let (out, ir, files) = run_files(path.file_name().unwrap().to_str().unwrap(), files_of(path, true))
            .unwrap_or_else(|e| panic!("{path:?}: {e}"));
        check_input(path, &files, &out, &ir);
        let (alone, _, _) = run_files(path.file_name().unwrap().to_str().unwrap(), files_of(path, false))
            .unwrap_or_else(|e| panic!("{path:?}: {e}"));
        assert_eq!(layout(&out), layout(&alone), "{path:?}: the index changes the layout");
        if std::env::var("REFKV_GRIB_SHOW").is_ok() {
            eprintln!("{path:?}: {}", serde_json::to_string_pretty(&out.summary).unwrap());
        }
    }
}

/// Runs the fixture at `path`, the files of its directory beside it.
fn run(path: &Path) -> refkv_core::error::Res<Ran> {
    run_files(path.file_name().unwrap().to_str().unwrap(), files_of(path, true))
}

macro_rules! reject {
    ($name:ident, $file:expr, $msg:expr) => {
        #[test]
        fn $name() {
            match run(&fixtures().join($file)) {
                Err(m) => assert!(m.to_string().starts_with($msg), "{m}"),
                Ok(_) => panic!("{} was accepted", $file),
            }
        }
    };
}

// one test per case of formats/grib/conformance/rejects.json (build.rs)
include!(concat!(env!("OUT_DIR"), "/rejects_grib.rs"));

/// Every `grib_reject_*` fixture has a test above.
#[test]
fn every_reject_fixture_has_a_test() {
    let src = include_str!(concat!(env!("OUT_DIR"), "/rejects_grib.rs"));
    for e in std::fs::read_dir(fixtures()).unwrap() {
        let name = e.unwrap().file_name().to_str().unwrap().to_string();
        if name.contains("_reject_") {
            assert!(src.contains(&format!("{name:?}")), "{name} has no case in formats/grib/conformance/rejects.json");
        }
    }
}

/// The checks no fixture breaks, in files made here: a file with no message (padding alone, the
/// rest of it at most 4096 bytes).
#[test]
fn reject_no_message() {
    let files = BTreeMap::from([("f.grib2".to_string(), vec![0u8; 100])]);
    let m = run_files("f.grib2", files).err().unwrap();
    assert!(m.to_string().starts_with("no GRIB message"), "{m}");
}

/// A section past the budget grib.max_section, and padding past grib.max_padding (here after the
/// last message, longer than the first read, so that it is looked through a window at a time), are
/// refused naming the budget; raised to their length, the file reads.
#[test]
fn sections_and_padding_are_bounded_by_their_budgets() {
    let simple = std::fs::read(fixtures().join("grib_simple.grib2")).unwrap();
    let s1 = u32::from_be_bytes(simple[16..20].try_into().unwrap()) as usize;
    let at = 16 + s1;
    let local = 5 + (1 << 20);
    let mut long = simple[..at].to_vec();
    long.extend_from_slice(&(local as u32).to_be_bytes());
    long.push(2);
    long.resize(at + local, 0);
    long.extend_from_slice(&simple[at..]);
    let total = long.len() as u64;
    long[8..16].copy_from_slice(&total.to_be_bytes());
    let mut padded = simple.clone();
    padded.resize(simple.len() + 70000, 0);
    // each refusal states the limit in force: the default, or the caller's
    let section = |most: u64| Error::over("grib.max_section", format!("the section 2 of the GRIB message at byte 0 has 1048581 octets, more than {most}"));
    let padding = |most: u64| Error::over("grib.max_padding", format!("the bytes at byte {} are not a GRIB message, nor padding of at most {most} bytes", simple.len()));
    let cases: [(&Vec<u8>, Option<(&str, u64)>, Option<Error>); 8] = [
        (&long, None, Some(section(1048576))),
        (&long, Some(("grib.max_section", 1048580)), Some(section(1048580))),
        (&long, Some(("grib.max_section", 1048581)), None),
        (&long, Some(("grib.max_section", 1 << 62)), None),
        (&padded, None, Some(padding(4096))),
        (&padded, Some(("grib.max_padding", 69999)), Some(padding(69999))),
        (&padded, Some(("grib.max_padding", 70000)), None),
        (&padded, Some(("grib.max_padding", 1 << 62)), None),
    ];
    for (b, limit, want) in cases {
        let limits = Limits::new(limit).unwrap();
        let got = run_limited("f.grib2", BTreeMap::from([("f.grib2".to_string(), b.clone())]), &limits).err();
        assert_eq!(got, want, "{limit:?}");
    }
}

/// Padding between two messages is looked through a window at a time: the next message is found
/// wherever it starts, in the first window or a later one, or with its `GRIB` across the end of a
/// window, within the file's first read or past it (where the window's rest is asked for first).
/// Each file reads as the two messages with no padding between them do, every reference of the
/// second message shifted by the padding.
#[test]
fn the_message_after_padding_is_found_in_any_window() {
    let simple = std::fs::read(fixtures().join("grib_simple.grib2")).unwrap();
    let n = simple.len() as u64;
    let joined = [simple.clone(), simple.clone()].concat();
    let limits = Limits::new(Some(("grib.max_padding", 1 << 20))).unwrap();
    let ran = |b: Vec<u8>| run_limited("f.grib2", BTreeMap::from([("f.grib2".to_string(), b)]), &limits).unwrap().0;
    let (docs, refs) = layout(&ran(joined));
    // the windows end 4100, 8200, 16400 ... 65600, 131200 bytes past the padding's start, and each
    // window after the first is looked through from 3 bytes before its start: `GRIB` across the
    // first's end and the second's, starting 2 bytes before the end or 3 (which only an overlap of
    // 3 bytes finds), within the first, in a later window, and past the first read of 64 KiB, in a
    // window and across the end of one
    for pad in [4098u64, 4097, 8198, 8197, 100, 20000, 70000, 65598, 65597] {
        let padded = [simple.clone(), vec![0; pad as usize], simple.clone()].concat();
        let (got_docs, got_refs) = layout(&ran(padded));
        let shifted: Vec<(String, Vec<Part>)> = got_refs
            .into_iter()
            .map(|(k, parts)| {
                let parts = parts
                    .into_iter()
                    .map(|p| match p {
                        Part::Obj(key, o, len) if o >= n + pad => Part::Obj(key, o - pad, len),
                        Part::Obj(_, o, _) => {
                            assert!(o < n, "{pad}: a reference into the padding at {o}");
                            p
                        }
                        other => other,
                    })
                    .collect();
                (k, parts)
            })
            .collect();
        assert_eq!((&got_docs, &shifted), (&docs, &refs), "{pad} bytes of padding");
    }
}

/// Whether the file agrees with its index at a listed offset is decided within the caller's limits
/// (formats/grib/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#82-finding-the-messages>): a
/// listed message past grib.max_section refuses the input, naming it, and with the budget raised
/// the index is used.
#[test]
fn an_index_is_checked_within_the_callers_limits() {
    let simple = std::fs::read(fixtures().join("grib_simple.grib2")).unwrap();
    let s1 = u32::from_be_bytes(simple[16..20].try_into().unwrap()) as usize;
    let at = 16 + s1;
    // the message with a section 2 of `local` octets
    let with_local = |local: usize| {
        let mut m = simple[..at].to_vec();
        m.extend_from_slice(&(local as u32).to_be_bytes());
        m.push(2);
        m.resize(at + local, 0);
        m.extend_from_slice(&simple[at..]);
        let total = m.len() as u64;
        m[8..16].copy_from_slice(&total.to_be_bytes());
        m
    };
    let run = |second: &[u8], limit: Option<(&str, u64)>| {
        let mut file = simple.clone();
        file.extend_from_slice(second);
        let idx = format!("1:0:d=2020010100:A:x:\n2:{}:d=2020010100:B:x:\n", simple.len());
        let files = BTreeMap::from([("f.grib2".to_string(), file), ("f.grib2.idx".to_string(), idx.into_bytes())]);
        run_limited("f.grib2", files, &Limits::new(limit).unwrap())
    };
    let used = |r: &Ran| String::from_utf8_lossy(&entry(&r.0)("zarr.json").unwrap()).contains("\"index\":\"f.grib2.idx\"");
    // within the default limits the index is used, at the default and at a raised value
    let small = with_local(200);
    assert!(used(&run(&small, None).unwrap()));
    assert!(used(&run(&small, Some(("grib.max_section", 1 << 62))).unwrap()));
    // past the budget the input is refused; raised, the index is used
    let long = with_local(5 + (1 << 20));
    let section = |n: u64, most: u64| Error::over("grib.max_section", format!("the section 2 of the GRIB message at byte {} has {n} octets, more than {most}", simple.len()));
    assert_eq!(run(&long, None).err(), Some(section(1048581, 1048576)));
    for most in [1048581, 1 << 62] {
        assert!(used(&run(&long, Some(("grib.max_section", most))).unwrap()), "{most}");
    }
    assert_eq!(run(&small, Some(("grib.max_section", 199))).err(), Some(section(200, 199)));
}

/// An ECMWF index's JSON line is read within the caller's `json_depth` (formats/grib/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#82-finding-the-messages>): one
/// nested past serde_json's 128 levels is used, and one past the limit is used with it raised.
#[test]
fn an_index_line_is_read_within_the_callers_json_depth() {
    let simple = std::fs::read(fixtures().join("grib_simple.grib2")).unwrap();
    let run = |n: usize, limits: &Limits| {
        let index = format!("{{\"_offset\": 0, \"x\": {}1{}}}\n", "[".repeat(n), "]".repeat(n));
        let files = BTreeMap::from([("f.grib2".to_string(), simple.clone()), ("f.index".to_string(), index.into_bytes())]);
        run_limited("f.grib2", files, limits)
    };
    let used = |r: &Ran| String::from_utf8_lossy(&entry(&r.0)("zarr.json").unwrap()).contains("\"index\":\"f.index\"");
    assert!(used(&run(200, &Limits::default()).unwrap()));
    assert!(used(&run(300, &Limits::new([("json_depth", 512)]).unwrap()).unwrap()));
}

#[test]
fn an_index_line_past_json_depth_refuses_the_input() {
    let simple = std::fs::read(fixtures().join("grib_simple.grib2")).unwrap();
    let index = format!("{{\"_offset\": 0, \"x\": {}1{}}}\n", "[".repeat(300), "]".repeat(300));
    let files = BTreeMap::from([("f.grib2".to_string(), simple), ("f.index".to_string(), index.into_bytes())]);
    assert_eq!(run_limited("f.grib2", files, &Limits::default()).err(),
               Some(Error::over("json_depth", "f.index: JSON nests more than 256 deep")));
}

/// The fixture `name` with `patch` applied to its section 3 (its bytes from its length on): the
/// rejection of a file whose one field is then not presented.
fn rejection_with_section3(name: &str, patch: impl Fn(&mut Vec<u8>)) -> String {
    run_files("f.grib2", BTreeMap::from([("f.grib2".to_string(), with_section3(name, patch))])).err().expect("the file was accepted").to_string()
}

/// The fixture `name` with its section 3 patched by `patch`.
fn with_section3(name: &str, patch: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
    let b = std::fs::read(fixtures().join(name)).unwrap();
    let ind = refkv_core::formats::grib::sections::indicator(&b).unwrap();
    let all = refkv_core::formats::grib::sections::sections(&b, ind.length).unwrap();
    let s = all.iter().find(|s| s.number == 3).unwrap();
    let (at, end) = (s.offset as usize, (s.offset + s.length) as usize);
    let mut s3 = b[at..end].to_vec();
    patch(&mut s3);
    let n = s3.len() as u32;
    s3[..4].copy_from_slice(&n.to_be_bytes());
    let mut out = b[..at].to_vec();
    out.extend_from_slice(&s3);
    out.extend_from_slice(&b[end..]);
    let total = out.len() as u64;
    out[8..16].copy_from_slice(&total.to_be_bytes());
    out
}

/// The message that says the file's one field is not presented, for `reason`.
fn none_presented(reason: &str) -> String {
    format!("none of the 1 GRIB fields can be presented: {reason}")
}

/// Sets the 4 octets at octet `at` of a section.
fn set4(s: &mut [u8], at: usize, v: u32) {
    s[at - 1..at + 3].copy_from_slice(&v.to_be_bytes());
}

/// A Gaussian grid whose N is 0.
#[test]
fn gaussian_of_no_parallels_is_not_presented() {
    let m = rejection_with_section3("grib_gaussian.grib2", |s| set4(s, 68, 0));
    assert_eq!(m, none_presented("gaussian"));
}

/// A Gaussian grid of more parallels than grib.max_parallels: refused at the default, naming it;
/// with the budget raised, read, its `La1` then not one of its rows. One whose `La1` is past a pole
/// is not presented at any budget, so it is not refused: that check computes no latitude.
#[test]
fn gaussian_past_its_parallels_budget_refuses() {
    let m = rejection_with_section3("grib_gaussian.grib2", |s| set4(s, 68, 8193));
    let over = Error::over("grib.max_parallels", "a Gaussian grid of 8193 parallels between a pole and the equator, more than 8192");
    assert_eq!(m, over.to_string());
    let file = with_section3("grib_gaussian.grib2", |s| set4(s, 68, 8193));
    let raised = run_limited("f.grib2", BTreeMap::from([("f.grib2".to_string(), file)]), &Limits::new(Some(("grib.max_parallels", 8193))).unwrap());
    assert_eq!(raised.err().map(|e| e.to_string()), Some(none_presented("gaussian")));
    let past_a_pole = rejection_with_section3("grib_gaussian.grib2", |s| {
        set4(s, 68, 8193);
        set4(s, 47, 95_000_000);
    });
    assert_eq!(past_a_pole, none_presented("gaussian"));
}

/// `b` with octet `at` of its section `number` set to `v`.
fn with_octet(mut b: Vec<u8>, number: u8, at: usize, v: u8) -> Vec<u8> {
    let ind = refkv_core::formats::grib::sections::indicator(&b).unwrap();
    let all = refkv_core::formats::grib::sections::sections(&b, ind.length).unwrap();
    let offset = all.iter().find(|s| s.number == number).unwrap().offset as usize;
    b[offset + at - 1] = v;
    b
}

/// A Gaussian grid past grib.max_parallels in a field whose reference time is no date (month 13):
/// the field's rejection is the time's, as it is where the grid is within the budget, and not the
/// budget's.
#[test]
fn gaussian_past_its_parallels_budget_is_checked_after_the_rest_of_the_field() {
    let reject = |n: u32| {
        let file = with_octet(with_section3("grib_gaussian.grib2", |s| set4(s, 68, n)), 1, 15, 13);
        run_files("f.grib2", BTreeMap::from([("f.grib2".to_string(), file)])).err().expect("the file was accepted")
    };
    let (within, past) = (reject(8), reject(8193));
    assert_eq!(past.limit(), None, "{past}");
    assert_eq!(past.to_string(), within.to_string());
}

/// A Gaussian grid whose first latitude is halfway between two rows.
#[test]
fn gaussian_off_its_rows_is_not_presented() {
    let m = rejection_with_section3("grib_gaussian.grib2", |s| set4(s, 47, 75_000_000));
    assert_eq!(m, none_presented("gaussian"));
}

/// A Gaussian grid whose rows run past a pole: scanning north from the first row.
#[test]
fn gaussian_past_its_pole_is_not_presented() {
    let m = rejection_with_section3("grib_gaussian.grib2", |s| s[71] = 0x40);
    assert_eq!(m, none_presented("gaussian"));
}

/// A polar stereographic grid of an Earth the profile cannot model.
#[test]
fn polar_of_another_earth_is_not_presented() {
    let m = rejection_with_section3("grib_polar.grib2", |s| s[14] = 200);
    assert_eq!(m, none_presented("earth"));
}

/// A bipolar polar stereographic grid.
#[test]
fn polar_bipolar_is_not_presented() {
    let m = rejection_with_section3("grib_polar.grib2", |s| s[63] = 0x40);
    assert_eq!(m, none_presented("earth"));
}

/// A polar stereographic grid whose LaD is in the other hemisphere.
#[test]
fn polar_of_the_other_hemisphere_is_not_presented() {
    let m = rejection_with_section3("grib_polar.grib2", |s| s[63] = 0x80);
    assert_eq!(m, none_presented("projection"));
}

/// A polar stereographic grid whose increments are missing.
#[test]
fn polar_without_increments_is_not_presented() {
    let m = rejection_with_section3("grib_polar.grib2", |s| set4(s, 56, u32::MAX));
    assert_eq!(m, none_presented("projection"));
}

/// A Mercator grid true to scale at a pole.
#[test]
fn mercator_at_a_pole_is_not_presented() {
    let m = rejection_with_section3("grib_mercator.grib2", |s| set4(s, 48, 90_000_000));
    assert_eq!(m, none_presented("projection"));
}

/// A Mercator grid of an Earth the profile cannot model.
#[test]
fn mercator_of_another_earth_is_not_presented() {
    let m = rejection_with_section3("grib_mercator.grib2", |s| s[14] = 200);
    assert_eq!(m, none_presented("earth"));
}

/// A rotated grid of an Earth the profile cannot model, which its CRS would need.
#[test]
fn rotated_of_another_earth_is_not_presented() {
    let m = rejection_with_section3("grib_rotated.grib2", |s| s[14] = 200);
    assert_eq!(m, none_presented("earth"));
}

/// A reduced grid whose list gives the points along meridians.
#[test]
fn reduced_along_meridians_is_not_presented() {
    let m = rejection_with_section3("grib_reduced_ll.grib2", |s| s[11] = 2);
    assert_eq!(m, none_presented("reduced"));
}

/// A reduced grid whose list does not add up to its points.
#[test]
fn reduced_of_another_sum_is_not_presented() {
    let m = rejection_with_section3("grib_reduced_ll.grib2", |s| {
        let at = 72 + usize::from(s[10]) - 1;
        s[at] += 1;
    });
    assert_eq!(m, none_presented("reduced"));
}

/// A reduced grid whose list is cut short: fewer numbers than rows.
#[test]
fn reduced_of_a_short_list_is_not_presented() {
    let m = rejection_with_section3("grib_reduced_ll.grib2", |s| {
        s.truncate(s.len() - 1);
    });
    assert_eq!(m, none_presented("reduced"));
}

/// A reduced grid whose rows do not go round the Earth: its last longitude moved.
#[test]
fn reduced_of_an_area_is_not_presented() {
    let m = rejection_with_section3("grib_reduced_ll.grib2", |s| set4(s, 60, 90_000_000));
    assert_eq!(m, none_presented("reduced"));
}

/// A reduced grid on a template that has no list.
#[test]
fn reduced_on_another_template_is_not_presented() {
    let m = rejection_with_section3("grib_polar.grib2", |s| {
        s[10] = 2;
        s[11] = 1;
    });
    assert_eq!(m, none_presented("reduced"));
}

/// An unstructured grid of no points.
#[test]
fn unstructured_of_no_points_is_not_presented() {
    let m = rejection_with_section3("grib_unstructured.grib2", |s| set4(s, 7, 0));
    assert_eq!(m, none_presented("grid_size"));
}

/// A section 3 too short for each new template (formats/grib/spec.md §8.4
/// <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#84-checks-and-rejection>).
#[test]
fn reject_short_sections_of_each_template() {
    for (name, want) in [
        ("grib_gaussian.grib2", "template 3.40 has 71 octets, fewer than 72"),
        ("grib_rotated.grib2", "template 3.1 has 83 octets, fewer than 84"),
        ("grib_polar.grib2", "template 3.20 has 64 octets, fewer than 65"),
        ("grib_mercator.grib2", "template 3.10 has 71 octets, fewer than 72"),
        ("grib_unstructured.grib2", "template 3.101 has 34 octets, fewer than 35"),
    ] {
        let need: usize = want.split("fewer than ").nth(1).unwrap().parse().unwrap();
        let m = rejection_with_section3(name, |s| s.truncate(need - 1));
        assert!(m.contains(&format!("a GRIB section 3 of {want}")), "{name}: {m}");
    }
}

/// The IR and the facts of the GRIB file `key` of `files`, with the index beside it.
fn parsed(key: &str, files: &BTreeMap<String, Vec<u8>>) -> (Ir, J) {
    let mut run = StoreRun::new(StoreFormat::Grib, vec![(key.to_string(), files[key].len() as u64)], 4).unwrap();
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
    let (ir, facts, _, _) = run.finish().unwrap().into_json().unwrap();
    (ir, facts)
}

/// Each field of an accepted fixture names the description of its values by its key
/// (spec/stored-array.md §7 <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>):
/// `element`, the element of its message, and `array`, its index among the arrays the message
/// declares; and by `mask` the bitmap that says which points its values are, a description of
/// 1-bit elements of that message. The description so names every description, each message's indexed
/// from 0, and a field's row is in its own section 7.
#[test]
fn every_accepted_fixtures_fields_name_their_descriptions() {
    let (mut fields, mut masked, mut rows) = (0, 0, 0);
    for e in std::fs::read_dir(fixtures()).unwrap() {
        let path = e.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if !name.ends_with(".grib2") || name.contains("_reject_") {
            continue;
        }
        let (ir, facts) = parsed(&name, &files_of(&path, true));
        let s = &ir.stored;
        let at = |element: u32, index: u64| {
            let found: Vec<usize> = (0..s.arrays.len()).filter(|&k| s.arrays[k].element == element && s.arrays[k].index == Some(index)).collect();
            assert_eq!(found.len(), 1, "{name}: the arrays keyed ({element}, {index})");
            found[0]
        };
        let mut named = std::collections::BTreeSet::new();
        for f in facts["fields"].as_array().unwrap() {
            let (message, field) = (f["message"].as_u64().unwrap(), f["field"].as_u64().unwrap());
            let here = format!("{name} message {message} field {field}");
            let key = f["element"].as_u64().unwrap() as u32;
            assert_eq!(ir.path(key), format!("{name}/messages/{message}"), "{here}");
            let k = at(key, f["array"].as_u64().unwrap());
            named.insert(k);
            fields += 1;
            // its unit, where the source holds one, is of the message's section 7 of that field
            let units: Vec<usize> = (0..s.map.len()).filter(|&r| s.map.array[r] == k as u32).collect();
            assert!(units.len() <= 1, "{here}");
            for r in units {
                let section = s.map.element[r].unwrap();
                assert!(ir.path(section).starts_with(&format!("{name}/messages/{message}/sections/")), "{here}");
                let form: J = serde_json::from_str(&ir.form(section).unwrap().text()).unwrap();
                assert_eq!(form["codec"]["field"].as_u64(), Some(field), "{here}");
                rows += 1;
            }
            let indicator = f["bitmap"].as_u64().unwrap();
            match f["mask"].as_u64() {
                Some(mask) => {
                    assert!(matches!(indicator, 0 | 254), "{here}");
                    let b = at(key, mask);
                    assert_eq!(s.arrays[b].item_bits, Some(1), "{here}");
                    assert!(mask < f["array"].as_u64().unwrap(), "{here}");
                    named.insert(b);
                    masked += 1;
                }
                None => assert_ne!(indicator, 0, "{here}"),
            }
        }
        assert_eq!(named.len(), s.arrays.len(), "{name}: descriptions no field names");
        // each message's arrays are indexed from 0
        let mut by_message: BTreeMap<u32, Vec<u64>> = BTreeMap::new();
        for a in &s.arrays {
            by_message.entry(a.element).or_default().push(a.index.unwrap());
        }
        for (element, indexes) in by_message {
            assert_eq!(indexes, (0..indexes.len() as u64).collect::<Vec<_>>(), "{name}: element {element}");
        }
    }
    assert!(fields >= 79 && masked >= 9 && rows >= 76, "{fields} fields, {masked} under a bitmap, {rows} rows");
}
