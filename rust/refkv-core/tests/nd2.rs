//! The ND2 parser (src/formats/nd2/mod.rs; formats/nd2/spec.md): one test per rejected fixture.

mod common;

use refkv_core::formats::nd2::Nd2;

// one test per case of formats/nd2/conformance/rejects.json (build.rs), each the message its check gives: by the
// parser, or by refkv's convention
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        #[test]
        fn $name() {
            let m = rejection(concat!("nd2/", $input));
            assert!(m.starts_with($msg), "{m}");
        }
    };
}

/// The rejection of the fixture `key`: by its parser, or by refkv's convention (`admit`).
fn rejection(key: &str) -> String {
    use refkv_core::layouts::Convention as _;
    let data = std::fs::read(common::fixture(key)).unwrap();
    refkv_core::parse_typed::<Nd2>(&data)
        .and_then(|p| refkv_core::project::nd2::Convention.admit(&p.ir, &p.description, &Default::default()))
        .err()
        .unwrap_or_else(|| panic!("{key} was accepted"))
        .to_string()
}
include!(concat!(env!("OUT_DIR"), "/rejects_nd2.rs"));

/// Each accepted fixture's descriptions are keyed by their chunks (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): the
/// `ImageAttributesLV!` chunk keys the one array of the frames the loops count (their counts'
/// product, its first axis), whose rows are each a frame's `pixels`; and the `frames` element keys
/// an array, indexed from 0, for each frame chunk past them, whose rows are of a frame's `data`.
#[test]
fn every_accepted_fixtures_descriptions_are_keyed_by_their_chunks() {
    let (mut files, mut past_arrays, mut rows) = (0, 0, 0);
    for e in std::fs::read_dir(common::fixtures_dir("nd2")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if name.contains("reject") || !name.ends_with(".nd2") {
            continue;
        }
        let (ir, description) = refkv_core::parse_bytes::<Nd2>(&std::fs::read(&p).unwrap()).unwrap();
        let s = &ir.stored;
        let by_path = |path: &str| (0..ir.len() as u32).find(|&i| ir.path(i) == path).unwrap();
        let key = by_path("chunks/ImageAttributesLV!");
        let image: Vec<usize> = (0..s.arrays.len()).filter(|&k| s.arrays[k].element == key).collect();
        let [k] = image[..] else { panic!("{name}: {} descriptions of the frames", image.len()) };
        assert!(s.arrays[k].index.is_none() && s.arrays[k].grid.is_some(), "{name}");
        let counted: u64 = description["loops"].as_array().unwrap().iter().map(|l| l["count"].as_u64().unwrap()).product();
        assert_eq!(s.arrays[k].shape.as_ref().unwrap()[0], counted, "{name}");
        // the frame chunks the IR holds data of, by their numbers: `frames/<f>` with `pixels` (a
        // frame the loops count) or `data` (one past them)
        let frames_element = by_path("frames");
        let held = |part: &str, has: bool| -> std::collections::BTreeSet<u64> {
            let mut out = std::collections::BTreeSet::new();
            for &c in ir.children(frames_element) {
                if ir.nidx[c as usize] != u64::MAX && ir.children(c).iter().any(|&d| ir.name_of(d) == part) == has {
                    let first = ir.nidx[c as usize];
                    out.extend((0..ir.run(c).map_or(1, |r| r.0)).map(|j| first + j));
                }
            }
            out
        };
        // past the loops: every frame chunk without pixels, with data or none (no readable head,
        // no magic, or no data within the file), as each has an array
        let (placed, past) = (held("pixels", true), held("pixels", false));
        let with_data = held("data", true);
        let of = |k: usize| (0..s.map.len()).filter(move |&r| s.map.array[r] == k as u32);
        assert!(of(k).all(|r| ir.path(s.map.element[r].unwrap()).ends_with("/pixels")), "{name}");
        let frames: std::collections::BTreeSet<u64> = of(k).map(|r| s.map.coords_of(r)[0]).collect();
        assert_eq!(frames, placed, "{name}");
        assert!(placed.iter().all(|&f| f < counted) && with_data.iter().all(|&f| f >= counted), "{name}");
        rows += of(k).count();
        let beyond: Vec<usize> = (0..s.arrays.len()).filter(|&k| s.arrays[k].element == frames_element).collect();
        let indexes: Vec<Option<u64>> = beyond.iter().map(|&k| s.arrays[k].index).collect();
        assert_eq!(indexes, (0..past.len() as u64).map(Some).collect::<Vec<_>>(), "{name}");
        assert_eq!(1 + beyond.len(), s.arrays.len(), "{name}");
        for &k in &beyond {
            assert!(of(k).all(|r| ir.path(s.map.element[r].unwrap()).ends_with("/data") && s.map.range[r].is_some()), "{name}");
        }
        files += 1;
        past_arrays += beyond.len();
    }
    assert!(files >= 30 && past_arrays >= 5 && rows >= 14000, "{files} files, {past_arrays} arrays past the count, {rows} rows");
}

/// An LV record's name (formats/nd2/spec.md §2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#22-lite-variant>): its length in
/// characters with the terminator, then UTF-16LE.
fn lv_name(name: &str) -> Vec<u8> {
    let mut out = vec![name.encode_utf16().count() as u8 + 1];
    out.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    out
}

/// An LV record of a 32-bit unsigned integer.
fn lv_u32(name: &str, v: u32) -> Vec<u8> {
    let mut out = vec![3];
    out.extend(lv_name(name));
    out.extend(v.to_le_bytes());
    out
}

/// An LV level of `members`, as `level` of formats/nd2/generators/write_fixtures.py writes it.
fn lv_level(name: &str, members: &[Vec<u8>]) -> Vec<u8> {
    let mut head = vec![11];
    head.extend(lv_name(name));
    let body: Vec<u8> = members.concat();
    let mut out = head.clone();
    out.extend((members.len() as u32).to_le_bytes());
    out.extend(((head.len() + 12 + body.len()) as u64).to_le_bytes());
    out.extend(body);
    out.extend(vec![0; 8 * members.len()]);
    out
}

/// An ND2 file (format version 3, §7.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#71-chunks>) of `chunks`, with its
/// chunk map, as `Nd2` of formats/nd2/generators/write_fixtures.py writes it.
fn nd2_file(chunks: &[(&str, Vec<u8>)]) -> Vec<u8> {
    const MAGIC: u32 = 0x0ABE_CEDA;
    let header = |out: &mut Vec<u8>, name_len: usize, data_len: usize| {
        out.extend(MAGIC.to_le_bytes());
        out.extend((name_len as u32).to_le_bytes());
        out.extend((data_len as u64).to_le_bytes());
    };
    let mut out = Vec::new();
    header(&mut out, 32, 64);
    out.extend(b"ND2 FILE SIGNATURE CHUNK NAME01!");
    let mut version = b"Ver3.0".to_vec();
    version.resize(64, 0);
    out.extend(version);
    let mut map = Vec::new();
    for (name, data) in chunks {
        let offset = out.len();
        let mut raw = name.as_bytes().to_vec();
        raw.resize(4072, 0);
        header(&mut out, raw.len(), data.len());
        out.extend(raw);
        out.extend(data);
        map.extend(name.as_bytes());
        map.extend((offset as u64).to_le_bytes());
        map.extend((data.len() as u64).to_le_bytes());
    }
    let sig = b"ND2 CHUNK MAP SIGNATURE 0000001!";
    map.extend(sig);
    map.extend([0; 16]);
    let offset = out.len();
    let name = b"ND2 FILEMAP SIGNATURE NAME 0001!";
    header(&mut out, name.len(), map.len());
    out.extend(name);
    out.extend(map);
    out.extend(sig);
    out.extend((offset as u64).to_le_bytes());
    out
}

/// A file whose image attributes hold a member nested `n` levels deep reads with the budget
/// `nd2.lv_depth` raised past `n`, its frame in the output; within the default the budget is
/// named.
#[test]
fn a_deeply_nested_file_reads_with_its_depth_limit_raised() {
    // fewer records than the root's JSON of a chunk is made for (formats/nd2/spec.md §5.1
    // <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>), so that
    // the chunk's JSON is made too
    let n = 5_000;
    let (h, w) = (3u32, 4u32);
    let mut inner = lv_u32("x", 1);
    for _ in 0..n {
        inner = lv_level("d", &[inner]);
    }
    let attributes = lv_level("SLxImageAttributes", &[
        lv_u32("uiWidth", w), lv_u32("uiHeight", h), lv_u32("uiWidthBytes", w * 2), lv_u32("uiComp", 1),
        lv_u32("uiBpcInMemory", 16), lv_u32("uiBpcSignificant", 16), inner,
    ]);
    let mut frame = 1.5f64.to_le_bytes().to_vec();
    frame.extend((0..h * w * 2).map(|i| i as u8));
    let data = nd2_file(&[("ImageAttributesLV!", attributes), ("ImageDataSeq|0!", frame)]);
    let read = data.clone();
    let (out, description) = common::on_small_stack(move || {
        common::file_read(refkv_core::run::Format::Nd2, &read, &[("nd2.lv_depth", 1 << 62)]).unwrap()
    });
    assert!(out.entries.iter().any(|e| e.0.ends_with("zarr.json") && e.0.contains('/')), "{:?}",
        out.entries.iter().map(|e| &e.0).collect::<Vec<_>>());
    assert!(!description.is_empty());
    let refused = common::on_small_stack(move || common::file_read(refkv_core::run::Format::Nd2, &data, &[]).err().unwrap());
    assert!(refused.to_string().contains("nd2.lv_depth"), "{refused}");
}

/// The source metadata decodes a chunk as deep as the budget `nd2.lv_depth` allows, as the profile
/// does (formats/nd2/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>): a chunk nested
/// deeper than the default reads with the budget raised past its levels, decoded, the same output at
/// every raised value; a chunk only the source metadata reads, past a lower value, refuses the input
/// with the budget's error.
#[test]
fn the_source_metadata_decodes_within_the_depth_limit() {
    let (h, w) = (3u32, 4u32);
    let file = |n: usize| {
        let mut inner = lv_u32("x", 1);
        for _ in 0..n {
            inner = lv_level("d", &[inner]);
        }
        let attributes = lv_level("SLxImageAttributes", &[
            lv_u32("uiWidth", w), lv_u32("uiHeight", h), lv_u32("uiWidthBytes", w * 2), lv_u32("uiComp", 1),
            lv_u32("uiBpcInMemory", 16), lv_u32("uiBpcSignificant", 16), inner,
        ]);
        let mut frame = 1.5f64.to_le_bytes().to_vec();
        frame.extend((0..h * w * 2).map(|i| i as u8));
        nd2_file(&[("ImageAttributesLV!", attributes), ("ImageDataSeq|0!", frame)])
    };
    // the output's documents and the description
    let read = |data: &[u8], depth: u64| {
        let (out, description) = common::file_read(refkv_core::run::Format::Nd2, data, &[("nd2.lv_depth", depth)]).unwrap();
        (out.entries, description)
    };
    let decoded = |entries: &[(String, Vec<u8>)]| {
        let root = &entries.iter().find(|e| e.0 == "zarr.json").unwrap().1;
        String::from_utf8_lossy(root).contains("SLxImageAttributes")
    };
    for n in [3, 150] {
        let data = file(n);
        let (low, high) = (read(&data, 200), read(&data, 1 << 62));
        assert!(decoded(&low.0), "{n}");
        assert_eq!(low, high);
    }
    let refused = common::file_read(refkv_core::run::Format::Nd2, &file(150), &[]).err().unwrap();
    assert_eq!(refused, refkv_core::error::Error::over("nd2.lv_depth", "LV levels nested more than 100 deep"));
    // another chunk, which only the source metadata decodes, past a lower budget: the budget's refusal
    let mut other = lv_u32("x", 1);
    for _ in 0..6 {
        other = lv_level("d", &[other]);
    }
    let mut frame = 1.5f64.to_le_bytes().to_vec();
    frame.extend((0..h * w * 2).map(|i| i as u8));
    let attributes = lv_level("SLxImageAttributes", &[
        lv_u32("uiWidth", w), lv_u32("uiHeight", h), lv_u32("uiWidthBytes", w * 2), lv_u32("uiComp", 1),
        lv_u32("uiBpcInMemory", 16), lv_u32("uiBpcSignificant", 16),
    ]);
    let data = nd2_file(&[("ImageAttributesLV!", attributes), ("OtherLV!", other), ("ImageDataSeq|0!", frame)]);
    assert_eq!(read(&data, 100), read(&data, 1 << 62));
    let refused = common::file_read(refkv_core::run::Format::Nd2, &data, &[("nd2.lv_depth", 3)]).err().unwrap();
    assert_eq!(refused, refkv_core::error::Error::over("nd2.lv_depth", "LV levels nested more than 3 deep"));
}

/// The source metadata's chunks are decoded in full within its budgets (formats/nd2/spec.md §5.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>): chunks of
/// more bytes than `nd2.source_bytes`, and an XML variant nested deeper than `nd2.xml_depth`, each
/// refuse the input, naming the budget, and with it raised the chunk is decoded, the same output at
/// every raised value.
#[test]
fn the_source_metadata_past_a_budget_refuses_and_raised_reads_in_full() {
    let (h, w) = (3u32, 4u32);
    let attributes = lv_level("SLxImageAttributes", &[
        lv_u32("uiWidth", w), lv_u32("uiHeight", h), lv_u32("uiWidthBytes", w * 2), lv_u32("uiComp", 1),
        lv_u32("uiBpcInMemory", 16), lv_u32("uiBpcSignificant", 16),
    ]);
    let mut frame = 1.5f64.to_le_bytes().to_vec();
    frame.extend((0..h * w * 2).map(|i| i as u8));
    // a chunk of 20 records, and an XML variant whose value is 3 levels deep
    let records: Vec<Vec<u8>> = (0..20).map(|i| lv_u32(&format!("r{i}"), i)).collect();
    let many = lv_level("Many", &records);
    let xml = b"<variant><a><b><c runtype=\"lx_int32\" value=\"7\"/></b></a></variant>".to_vec();
    let data = nd2_file(&[("ImageAttributesLV!", attributes), ("ManyLV!", many), ("CustomDataVar|Deep!", xml),
                          ("ImageDataSeq|0!", frame)]);
    let read = |limits: &[(&str, u64)]| common::file_read(refkv_core::run::Format::Nd2, &data, limits);
    let at_defaults = read(&[]).unwrap();
    let root = String::from_utf8_lossy(&at_defaults.0.entries.iter().find(|e| e.0 == "zarr.json").unwrap().1).to_string();
    assert!(root.contains("r19") && root.contains("\"c\":7"), "{root}");
    for (limit, low, message) in [
        ("nd2.source_bytes", 100, "the source metadata's chunks take more than 100 bytes"),
        ("nd2.xml_depth", 2, "XML variant elements nested more than 2 deep"),
    ] {
        assert_eq!(read(&[(limit, low)]).err(), Some(refkv_core::error::Error::over(limit, message)), "{limit}");
        assert_eq!(read(&[(limit, 1 << 62)]).unwrap().0.entries, at_defaults.0.entries, "{limit}");
    }
}

#[test]
fn a_stream_that_does_not_inflate_is_charged_what_it_inflated_to() {
    // formats/nd2/spec.md §5.1 <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>:
    // a CustomData chunk of 65012 bytes that starts as a compressed LV record, but whose stream is
    // not zlib, is charged the bytes it inflated to (none), not 1032 times its bytes, so that the
    // chunk after it decodes within the default nd2.source_bytes
    let (h, w) = (3u32, 4u32);
    let attributes = lv_level("SLxImageAttributes", &[
        lv_u32("uiWidth", w), lv_u32("uiHeight", h), lv_u32("uiWidthBytes", w * 2), lv_u32("uiComp", 1),
        lv_u32("uiBpcInMemory", 16), lv_u32("uiBpcSignificant", 16),
    ]);
    let mut frame = 1.5f64.to_le_bytes().to_vec();
    frame.extend((0..h * w * 2).map(|i| i as u8));
    let mut noise = vec![0x4cu8];
    noise.extend(std::iter::repeat_n(0u8, 11));
    let mut x = 1u32;
    noise.extend((0..65000).map(|_| {
        x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (x >> 16) as u8
    }));
    let data = nd2_file(&[("ImageAttributesLV!", attributes), ("CustomData|X!", noise),
                          ("CustomData|Ok!", lv_u32("a", 1)), ("ImageDataSeq|0!", frame)]);
    let out = common::file_read(refkv_core::run::Format::Nd2, &data, &[]).unwrap();
    let root = String::from_utf8_lossy(&out.0.entries.iter().find(|e| e.0 == "zarr.json").unwrap().1).to_string();
    assert!(root.contains("\"CustomData|Ok!\"") && !root.contains("\"CustomData|X!\""), "{root}");
}
