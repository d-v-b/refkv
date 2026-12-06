//! The SAFE parser in both forms (src/formats/safe/; formats/safe/spec.md): every product fixture
//! it accepts is a valid IR that rebuilds its source from its leaves (a directory's held
//! documents, a zip file byte for byte), and whose output references the source's bytes; its band
//! files are described in place; and one test per rejected fixture (each the role the schema
//! names).

mod common;

use refkv_core::error::Error;
use common::{assert_source_referenced, assert_store_rebuilt, listing, walk};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use refkv_core::ir::check;
use refkv_core::ir::{Ir, OBJECT};
use refkv_core::out::Out;
use refkv_core::run::{run_bytes, run_finished, Format};
use refkv_core::run::store::{run_store, run_store_parsed, StoreFormat};

fn fixtures() -> PathBuf {
    common::fixtures_dir("safe")
}

/// The directory form's output, its IR, or the rejection.
fn directory(files: &BTreeMap<String, Vec<u8>>) -> refkv_core::error::Res<(Out, Ir)> {
    let keys = listing(files);
    let bytes: Vec<&Vec<u8>> = files.values().collect();
    let parsed = run_store_parsed(StoreFormat::Safe, keys, &|k| bytes[k].clone())?;
    Ok((parsed.output("https://example.org/p/", false)?, parsed.ir))
}

/// The zip form's output, its IR, or the rejection.
fn zip(data: &[u8]) -> refkv_core::error::Res<(Out, Ir)> {
    let f = run_finished(Format::Safe, data)?;
    Ok((f.output("https://example.org/p.SAFE.zip", &refkv_core::run::Options { written: true, ..Default::default() })?, f.ir))
}

/// The directory form's IR is valid, its objects are the product's files, and each held document
/// rebuilds from its leaves; the band files are described in place and the XML documents read
/// whole are held; the output references every file.
fn check_directory(path: &Path, files: &BTreeMap<String, Vec<u8>>, out: &Out, ir: &Ir) {
    check::check(ir).unwrap_or_else(|m| panic!("{path:?}: {m}"));
    assert!(!assert_store_rebuilt(ir, files).is_empty(), "{path:?}");
    let src = ir.sources();
    let jp2 = src.objects.iter().filter(|&&o| ir.in_place(o)).count();
    assert!(jp2 > 0 && src.objects.iter().all(|&o| ir.kind[o as usize] == OBJECT), "{path:?}");
    assert_source_referenced(out, ir, "safe");
}

/// The zip form's IR is valid and its leaves rebuild the file byte for byte; the output references
/// the file.
fn check_zip(path: &Path, data: &[u8], out: &Out, ir: &Ir) {
    check::check(ir).unwrap_or_else(|m| panic!("{path:?}: {m}"));
    assert!(common::rebuilt(ir, data) == data, "{path:?} does not rebuild");
    assert_source_referenced(out, ir, "safe");
}

#[test]
fn accepted_products_are_valid_irs_that_rebuild_them() {
    let (mut dirs, mut zips) = (0, 0);
    let mut paths: Vec<PathBuf> = std::fs::read_dir(fixtures()).unwrap().map(|e| e.unwrap().path()).collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().unwrap().to_str().unwrap();
        if name.contains("reject") {
            continue;
        }
        if path.is_dir() {
            let files = walk(&path);
            let (out, ir) = directory(&files).unwrap_or_else(|m| panic!("{path:?}: {m}"));
            check_directory(&path, &files, &out, &ir);
            dirs += 1;
        } else {
            let data = std::fs::read(&path).unwrap();
            let (out, ir) = zip(&data).unwrap_or_else(|m| panic!("{path:?}: {m}"));
            check_zip(&path, &data, &out, &ir);
            zips += 1;
        }
    }
    assert_eq!((dirs, zips), (10, 4));
}

/// Each band of an accepted product's description names its image's description by the description's
/// key, the band file's `codestream` struct (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>), in both forms:
/// a description with a grid, whose rows are the struct's `tiles/<k>`, one for each tile-part the
/// description gives.
#[test]
fn every_accepted_products_bands_name_their_descriptions() {
    let (mut bands, mut tiles) = (0, 0);
    let mut paths: Vec<PathBuf> = std::fs::read_dir(fixtures()).unwrap().map(|e| e.unwrap().path()).collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if name.contains("reject") {
            continue;
        }
        let (ir, facts) = if path.is_dir() {
            let files = walk(&path);
            let bytes: Vec<&Vec<u8>> = files.values().collect();
            let (ir, facts, _, _) = run_store(StoreFormat::Safe, listing(&files), &|k| bytes[k].clone()).unwrap();
            (ir, facts)
        } else {
            let (ir, facts, _) = run_bytes(Format::Safe, &std::fs::read(&path).unwrap()).unwrap();
            (ir, facts)
        };
        let s = &ir.stored;
        let listed = facts["bands"].as_array().unwrap();
        assert_eq!(s.arrays.len(), listed.len(), "{name}");
        for b in listed {
            let at = format!("{name} {}", b["key"]);
            let key = b["element"].as_u64().unwrap() as u32;
            let described: Vec<usize> = (0..s.arrays.len()).filter(|&k| s.arrays[k].element == key).collect();
            let [k] = described[..] else { panic!("{at}: {} descriptions", described.len()) };
            assert!(s.arrays[k].grid.is_some() && s.arrays[k].index.is_none(), "{at}");
            assert!(ir.path(key).ends_with("/codestream"), "{at}: {}", ir.path(key));
            let rows: Vec<usize> = (0..s.map.len()).filter(|&r| s.map.array[r] == k as u32).collect();
            assert_eq!(rows.len(), b["codestream"]["tiles"].as_array().unwrap().len(), "{at}");
            // a unit is a tile of the codestream: its `tiles/<k>` struct, whole
            assert!(rows.iter().all(|&r| ir.parent[s.map.element[r].unwrap() as usize] == key && s.map.range[r].is_none()), "{at}");
            bands += 1;
            tiles += rows.len();
        }
    }
    assert_eq!((bands, tiles), (203, 2628));
}

macro_rules! reject {
    ($name:ident, $file:expr, $msg:expr) => {
        #[test]
        fn $name() {
            let path = fixtures().join($file);
            let got = if path.is_dir() {
                directory(&walk(&path)).map(|_| ())
            } else {
                zip(&std::fs::read(&path).unwrap()).map(|_| ())
            };
            match got {
                Err(m) => assert_eq!(m.to_string(), $msg),
                Ok(_) => panic!("{} was accepted", $file),
            }
        }
    };
}

// one test per case of formats/safe/conformance/rejects.json (build.rs)
include!(concat!(env!("OUT_DIR"), "/rejects_safe.rs"));

#[test]
fn a_band_file_whose_main_header_passes_64_kib_is_refused_near_the_bound() {
    use refkv_core::formats::safe::jp2::BandReader;
    // a JP2 signature and file type, then a codestream whose main header after SIZ is COD, QCD
    // and COM segments, 4 MiB in all, then an SOT: refused once the walk passes 64 KiB, without
    // reading on
    let mut f = vec![0, 0, 0, 12, b'j', b'P', b' ', b' ', 13, 10, 0x87, 10];
    f.extend_from_slice(&[0, 0, 0, 20, b'f', b't', b'y', b'p', b'j', b'p', b'2', b' ', 0, 0, 0, 0, b'j', b'p', b'2', b' ']);
    f.extend_from_slice(&[0, 0, 0, 0, b'j', b'p', b'2', b'c', 0xFF, 0x4F, 0xFF, 0x51, 0, 41, 0, 0]);
    for v in [16u32, 16, 0, 0, 16, 16, 0, 0] {
        f.extend_from_slice(&v.to_be_bytes());
    }
    f.extend_from_slice(&[0, 1, 14, 1, 1]);
    f.extend_from_slice(&[0xFF, 0x52, 0, 12, 0, 0, 0, 1, 0, 0, 4, 4, 0, 0, 0xFF, 0x5C, 0, 4, 0, 0]);
    while f.len() < 4 << 20 {
        f.extend_from_slice(&[0xFF, 0x64, 0x03, 0xE8]);
        f.extend(std::iter::repeat_n(b'x', 1000 - 2));
    }
    f.extend_from_slice(&[0xFF, 0x90]);
    let mut r = BandReader::new(f.len() as u64);
    let rules = refkv_core::rules::defaults("safe");
    let e = loop {
        match r.step(&rules) {
            Ok(Some((o, n))) => r.feed(o, f[o as usize..(o + n) as usize].to_vec()),
            Ok(None) => panic!("accepted"),
            Err(e) => break e,
        }
    };
    assert_eq!(e, Error::over("safe.max_rest", "a band file's main header is more than 65536 bytes"));
    assert!(r.bytes <= 3 << 16, "{} bytes read of {}", r.bytes, f.len());
}

/// A one-component codestream of `width` × `height` in square tiles of `tile`, of `layers` layers
/// and one coding, whose tiles 0 and 1 are 14 bytes.
fn codestream(width: u64, height: u64, tile: u64, layers: u64, coding: refkv_core::formats::safe::jp2::Coding) -> refkv_core::formats::safe::jp2::Codestream {
    refkv_core::formats::safe::jp2::Codestream {
        n: 1 << 20, siz: vec![0; 43], width, height, tile_w: tile, tile_h: tile, components: 1, precision: 8, layers,
        coding: vec![coding], tiles: vec![(0, 14), (14, 14)], ..Default::default()
    }
}

#[test]
fn a_chunk_s_tail_is_bounded_by_the_budget() {
    use refkv_core::formats::safe::jp2::{chunk_parts, tail_length};
    // a 17 × 16 image in tiles of 16: the chunk of tile 1 has 15 empty tiles of 300 packets, a
    // tail of 2 + 15 × (14 + 300) = 4712 bytes
    let cs = codestream(17, 16, 16, 300, (0, vec![(15, 15)]));
    let over = |most: u64| Error::over("safe.max_tail", format!("the empty tiles of a chunk of tile 1 would take more than {most} bytes"));
    for (most, want) in [(4096, Err(over(4096))), (4711, Err(over(4711))), (4712, Ok(4712)), (1 << 62, Ok(4712))] {
        assert_eq!(tail_length(&cs, 1, most), want, "{most}");
    }
    assert_eq!(chunk_parts(&cs, 1, 4712).unwrap().3.len(), 4712);
}

#[test]
fn a_chunk_of_more_than_65535_tiles_is_rejected_whatever_the_budget() {
    // the chunk of tile 1 of a (2^20 + 1)-pixel-wide image in tiles of 2^20 is 1 pixel wide: 2^20 tiles
    let cs = codestream((1 << 20) + 1, 1 << 20, 1 << 20, 1, (0, vec![(15, 15)]));
    let want = Error::rejected("a chunk of tile 1 would have 1048576 tiles, more than 65535");
    assert_eq!(refkv_core::formats::safe::jp2::tail_length(&cs, 1, 1 << 62), Err(want));
}

#[test]
fn an_empty_tile_whose_psot_passes_2_32_is_rejected_whatever_the_budget() {
    // the chunk of tile 1 has one empty tile of 65535 × 2^19 × 2^20 packets
    let cs = codestream(3 << 19, 1 << 20, 1 << 20, 65535, (0, vec![(0, 0)]));
    let want = Error::rejected("the empty tile 1 of a chunk of tile 1 would have a Psot above 2^32 − 1");
    assert_eq!(refkv_core::formats::safe::jp2::tail_length(&cs, 1, 1 << 62), Err(want));
}

/// A product whose metadata nests far deeper than the default limit reads once the caller raises
/// `safe.max_xml_depth`, its tree written into the description, on a thread whose stack is small.
#[test]
fn a_deeply_nested_document_reads_with_its_depth_limit_raised() {
    let mut files = walk(&fixtures().join("safe_l1c"));
    common::on_small_stack(move || {
        let n = 20_000;
        // elements nested `n` deep as the first child of the product metadata's root
        let doc = files.get_mut("MTD_MSIL1C.xml").unwrap();
        let root = doc.windows(4).position(|w| w == b"<n1:").unwrap();
        let at = root + doc[root..].iter().position(|&c| c == b'>').unwrap() + 1;
        let nested = format!("{}{}", "<d>".repeat(n), "</d>".repeat(n));
        doc.splice(at..at, nested.into_bytes());
        let (out, description) = common::store_read(StoreFormat::Safe, &files, &[("safe.max_xml_depth", 1 << 62)]).unwrap();
        assert!(common::entry_text(&out, "zarr.json").contains(r#""safe""#));
        assert!(description.matches(r#"{"name":"d","attributes":[],"text":[],"children":"#).count() >= n);
        let refused = common::store_read(StoreFormat::Safe, &files, &[]).err();
        assert_eq!(refused.and_then(|e| e.limit()), Some("safe.max_xml_depth"));
    });
}
