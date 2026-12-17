//! The DICOM parser (src/formats/dicom/; formats/dicom/spec.md): one test per rejected fixture, a
//! long fragment chain built here, files that are read and that refkv's output refuses, and a range
//! asked for and not fed.

mod common;

use common::{fixture, fixtures_dir, rebuilt};
use refkv_core::ir::check;
use refkv_core::formats::dicom::Dicom;

// one test per rejected fixture, each the message its check gives
// one test per case of formats/dicom/conformance/rejects.json (build.rs), each the message its check gives
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        common::reject!($name, Dicom, concat!("dicom/", $input), $msg);
    };
}
include!(concat!(env!("OUT_DIR"), "/rejects_dicom.rs"));

/// A DICOM file in explicit VR little endian: `body` after the File Meta Information.
fn dicom(syntax: &str, body: &[u8]) -> Vec<u8> {
    let mut uid = syntax.as_bytes().to_vec();
    if uid.len() % 2 == 1 {
        uid.push(0);
    }
    let mut out = vec![0u8; 128];
    out.extend_from_slice(b"DICM");
    out.extend(short(2, 0x10, b"UI", &uid));
    out.extend_from_slice(body);
    out
}

/// One element of a short VR in explicit VR little endian.
fn short(g: u16, e: u16, vr: &[u8; 2], v: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    for x in [g, e] {
        b.extend_from_slice(&x.to_le_bytes());
    }
    b.extend_from_slice(vr);
    b.extend_from_slice(&(v.len() as u16).to_le_bytes());
    b.extend_from_slice(v);
    b
}

/// A JPEG 2000 codestream's SOC and SIZ (ISO/IEC 15444-1 A.5.1), of one unsigned component of 8
/// bits, which the profile reads of each frame.
fn siz() -> Vec<u8> {
    let mut b = vec![0xFF, 0x4F, 0xFF, 0x51, 0, 41];
    b.extend([0u8; 34]);
    b.extend([0, 1, 7, 1, 1]);
    b
}

#[test]
fn a_long_fragment_chain_is_walked_to_its_end() {
    // 600 frames of 70,000 bytes, without an offset table: each fragment's item header is
    // past the window that read the one before, so a round each
    let n = 600u32;
    let mut body = Vec::new();
    for (e, v) in [(2u16, 1u16), (0x10, 1), (0x11, 1), (0x100, 8), (0x101, 8), (0x103, 0)] {
        body.extend(short(0x28, e, b"US", &v.to_le_bytes()));
    }
    body.extend(short(0x28, 4, b"CS", b"MONOCHROME2 "));
    body.extend(short(0x28, 8, b"IS", n.to_string().as_bytes()));
    body.extend_from_slice(&[0xE0, 0x7F, 0x10, 0x00, b'O', b'B', 0, 0, 0xFF, 0xFF, 0xFF, 0xFF]);
    body.extend_from_slice(&[0xFE, 0xFF, 0x00, 0xE0, 0, 0, 0, 0]);
    for _ in 0..n {
        body.extend_from_slice(&[0xFE, 0xFF, 0x00, 0xE0]);
        body.extend_from_slice(&70_000u32.to_le_bytes());
        body.extend(siz());
        body.extend(std::iter::repeat_n(0u8, 70_000 - siz().len()));
    }
    body.extend_from_slice(&[0xFE, 0xFF, 0xDD, 0xE0, 0, 0, 0, 0]);
    let data = dicom("1.2.840.10008.1.2.4.90", &body);
    let (ir, _, _) = refkv_core::run::run_bytes(refkv_core::run::Format::Dicom, &data).unwrap();
    check::check(&ir).unwrap();
    assert!(rebuilt(&ir, &data) == data);
    // the parser's counts, which a run takes apart from the description
    let (_, parsed) = refkv_core::parse_bytes::<refkv_core::formats::dicom::Dicom>(&data).unwrap();
    assert!(parsed["rounds"].as_u64().unwrap() > n as u64);
}

/// The VOI window mapped back through the rescale overflows: the file is read, and refkv's output
/// refuses it.
#[test]
fn a_file_whose_window_is_not_finite_is_read_and_refkvs_output_refuses_it() {
    let mut body = Vec::new();
    for (e, v) in [(2u16, 1u16), (0x10, 1), (0x11, 2), (0x100, 8), (0x101, 8), (0x103, 0)] {
        body.extend(short(0x28, e, b"US", &v.to_le_bytes()));
    }
    body.extend(short(0x28, 4, b"CS", b"MONOCHROME2 "));
    for (e, v) in [(0x1050u16, b"1e300 "), (0x1051, b"1e300 "), (0x1052, b"0     "), (0x1053, b"1e-300")] {
        body.extend(short(0x28, e, b"DS", v));
    }
    body.extend_from_slice(&[0xE0, 0x7F, 0x10, 0x00, b'O', b'B', 0, 0, 2, 0, 0, 0, 1, 2]);
    read_and_refused(&dicom("1.2.840.10008.1.2.1", &body), "the VOI window is not finite");
}

/// A frame in more fragments than a reference holds: the file is read, and refkv's output refuses it.
#[test]
fn a_file_whose_frame_has_too_many_fragments_is_read_and_refkvs_output_refuses_it() {
    let mut body = Vec::new();
    for (e, v) in [(2u16, 1u16), (0x10, 1), (0x11, 1), (0x100, 8), (0x101, 8), (0x103, 0)] {
        body.extend(short(0x28, e, b"US", &v.to_le_bytes()));
    }
    body.extend(short(0x28, 4, b"CS", b"MONOCHROME2 "));
    body.extend_from_slice(&[0xE0, 0x7F, 0x10, 0x00, b'O', b'B', 0, 0, 0xFF, 0xFF, 0xFF, 0xFF]);
    body.extend_from_slice(&[0xFE, 0xFF, 0x00, 0xE0, 0, 0, 0, 0]);
    // the frame's stream, two bytes a fragment, starts with SIZ
    let mut stream = siz();
    stream.resize(20_000, 1);
    for pair in stream.chunks(2) {
        body.extend_from_slice(&[0xFE, 0xFF, 0x00, 0xE0, 2, 0, 0, 0]);
        body.extend_from_slice(pair);
    }
    body.extend_from_slice(&[0xFE, 0xFF, 0xDD, 0xE0, 0, 0, 0, 0]);
    read_and_refused(&dicom("1.2.840.10008.1.2.4.90", &body), "frame 0's reference payload exceeds 65519 bytes");
}

/// The parser reads `data`, and a run for refkv's output rejects it with `message`.
fn read_and_refused(data: &[u8], message: &str) {
    assert!(refkv_core::parse_typed::<Dicom>(data).is_ok());
    let refused = refkv_core::run::run_bytes(refkv_core::run::Format::Dicom, data).map(drop);
    assert_eq!(refused, Err(refkv_core::error::Error::rejected(message)));
}

#[test]
fn rejects_a_dicom_range_asked_for_and_not_fed() {
    use refkv_core::parse::step::Step;
    let err = |r: refkv_core::error::Res<Step>| match r {
        Err(m) => m,
        Ok(_) => panic!("stepped on"),
    };
    let data = std::fs::read(fixture("dicom/dicom_implicit_mono16.dcm")).unwrap();
    // fed short: one byte less than asked
    let mut p = Dicom::new(data.len() as u64);
    let Step::Read(r) = p.step().unwrap() else { panic!("no batch") };
    let (o, n) = r[0];
    p.feed(o, data[o as usize..(o + n - 1) as usize].to_vec());
    assert_eq!(err(p.step()), refkv_core::error::Error::internal(format!("the range ({o}, {n}) was asked for and not fed")));
    // not fed at all
    let mut p = Dicom::new(data.len() as u64);
    assert!(p.step().is_ok());
    assert!(err(p.step()).to_string().ends_with("was asked for and not fed"));
}

/// Each accepted fixture's description (formats/dicom/spec.md §7.8
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#78-the-description>) names its
/// stored arrays by their keys (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): `pixel_data` the
/// top-level Pixel Data's element, `palette_tables` the lookup tables' elements, and `nested` each
/// element that keys the Pixel Data of its items, indexed from 0. The keys are all the IR describes,
/// and the Pixel Data with a grid has a row for each unit refkv's plan counts. The description
/// holds none of the output's decisions.
#[test]
fn every_accepted_fixtures_description_names_its_stored_arrays() {
    let (mut files, mut cut, mut tables, mut items) = (0, 0, 0, 0);
    for e in std::fs::read_dir(fixtures_dir("dicom")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if name.contains("reject") || !name.ends_with(".dcm") {
            continue;
        }
        let parsed = refkv_core::parse_typed::<Dicom>(&std::fs::read(&p).unwrap()).unwrap();
        let planned = refkv_core::project::dicom::plan::plan(&parsed.description);
        let (ir, facts) = parsed.into_json_typed().unwrap();
        let s = &ir.stored;
        for decision in ["axes", "shape", "chunk_shape", "data_type", "scale", "units", "window", "declared_by", "stored"] {
            assert!(facts.get(decision).is_none(), "{name}: {decision}");
        }
        let elements = &facts["elements"];
        let key = elements["pixel_data"].as_u64().unwrap() as u32;
        assert_eq!(ir.path(key), "dataset/7FE00010", "{name}");
        let mut named: Vec<(u32, Option<u64>)> = vec![(key, None)];
        for (c, table) in elements["palette_tables"].as_array().into_iter().flatten().enumerate() {
            let table = table.as_u64().unwrap() as u32;
            assert_eq!(ir.path(table), format!("dataset/0028120{}", c + 1), "{name}");
            named.push((table, None));
            tables += 1;
        }
        for n in elements["nested"].as_array().unwrap() {
            let (sequence, count) = (n["element"].as_u64().unwrap() as u32, n["count"].as_u64().unwrap());
            assert!(ir.path(sequence).starts_with("dataset/") && count >= 1, "{name}");
            named.extend((0..count).map(|i| (sequence, Some(i))));
            items += count;
        }
        let described: Vec<(u32, Option<u64>)> = s.arrays.iter().map(|a| (a.element, a.index)).collect();
        named.sort();
        assert_eq!(named, described, "{name}");
        let k = s.arrays.iter().position(|a| a.element == key).unwrap();
        let rows = (0..s.map.len()).filter(|&r| s.map.array[r] == k as u32).count() as u64;
        let units = if s.arrays[k].grid.is_some() { planned.count } else { 0 };
        assert_eq!(rows, units, "{name}");
        cut += u64::from(units > 0);
        files += 1;
    }
    assert!(files >= 77 && cut >= 76 && tables >= 12 && items >= 2, "{files} files, {cut} with a grid, {tables} tables, {items} items");
}

/// A group of the format's inputs (tools/paths.json's `groups`) is found by its key, where the
/// group's template puts it.
#[test]
fn a_series_fixture_by_its_key() {
    assert!(fixture("dicom_series/slices/a.dcm").is_file());
}

/// A file whose sequences nest far deeper than the default limit reads once the caller raises
/// `dicom.max_depth`, its output and description written, on a thread whose stack is small: with
/// one item in each sequence, and with the outermost holding more items than a sequence is
/// gathered of, which reads it a second time.
#[test]
fn a_deeply_nested_file_reads_with_its_depth_limit_raised() {
    common::on_small_stack(|| {
        let n = 1_000;
        // Referenced Image Sequence (0008,1140), each item of undefined length holding the next
        let (sequence, item) = ([0x08, 0x00, 0x40, 0x11, b'S', b'Q', 0, 0, 0xFF, 0xFF, 0xFF, 0xFF], [0xFE, 0xFF, 0x00, 0xE0, 0xFF, 0xFF, 0xFF, 0xFF]);
        let (item_end, sequence_end) = ([0xFE, 0xFF, 0x0D, 0xE0, 0, 0, 0, 0], [0xFE, 0xFF, 0xDD, 0xE0, 0, 0, 0, 0]);
        for more in [0, 64] {
            let mut body = Vec::new();
            for _ in 0..n {
                body.extend_from_slice(&sequence);
                body.extend_from_slice(&item);
            }
            for k in 0..n {
                body.extend_from_slice(&item_end);
                if k == n - 1 {
                    for _ in 0..more {
                        body.extend_from_slice(&item);
                        body.extend_from_slice(&item_end);
                    }
                }
                body.extend_from_slice(&sequence_end);
            }
            for (e, v) in [(2u16, 1u16), (0x10, 2), (0x11, 1), (0x100, 8), (0x101, 8), (0x103, 0)] {
                body.extend(short(0x28, e, b"US", &v.to_le_bytes()));
            }
            body.extend(short(0x28, 4, b"CS", b"MONOCHROME2 "));
            body.extend_from_slice(&[0xE0, 0x7F, 0x10, 0x00, b'O', b'B', 0, 0, 2, 0, 0, 0, 7, 9]);
            let data = dicom("1.2.840.10008.1.2.1", &body);
            let (out, description) = common::file_read(refkv_core::run::Format::Dicom, &data, &[("dicom.max_depth", 1 << 62)]).unwrap();
            assert!(common::entry_text(&out, "0/zarr.json").contains("\"uint8\""), "{more}");
            assert!(description.contains("\"00081140\""), "{more}");
            if more == 0 {
                assert!(description.matches("\"00081140\"").count() >= n);
            }
            let refused = common::file_read(refkv_core::run::Format::Dicom, &data, &[]).err();
            assert_eq!(refused.and_then(|e| e.limit()), Some("dicom.max_depth"), "{more}");
        }
    });
}

/// A sequence of defined length that the profile does not walk is read within the budget
/// `dicom.max_depth` (formats/dicom/spec.md §5.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#52-the-datasets-as-json>): one
/// nested past the default refuses the input with the budget's error, not its bytes, and with the
/// budget raised every level of it is translated, the same output and description at every value
/// past its levels; a lower value refuses it too.
#[test]
fn a_sequence_the_profile_does_not_walk_is_read_within_the_depth_limit() {
    let n = 70;
    // Referenced Image Sequence (0008,1140) of defined length, each item holding the next
    let mut content = short(0x08, 0x100, b"SH", b"AB");
    for _ in 0..n {
        let mut item = vec![0xFE, 0xFF, 0x00, 0xE0];
        item.extend((content.len() as u32).to_le_bytes());
        item.extend(content);
        content = vec![0x08, 0x00, 0x40, 0x11, b'S', b'Q', 0, 0];
        content.extend((item.len() as u32).to_le_bytes());
        content.extend(item);
    }
    let mut body = content;
    for (e, v) in [(2u16, 1u16), (0x10, 2), (0x11, 1), (0x100, 8), (0x101, 8), (0x103, 0)] {
        body.extend(short(0x28, e, b"US", &v.to_le_bytes()));
    }
    body.extend(short(0x28, 4, b"CS", b"MONOCHROME2 "));
    body.extend_from_slice(&[0xE0, 0x7F, 0x10, 0x00, b'O', b'B', 0, 0, 2, 0, 0, 0, 7, 9]);
    let data = dicom("1.2.840.10008.1.2.1", &body);
    let attempt = |set: &[(&str, u64)]| common::file_read(refkv_core::run::Format::Dicom, &data, set);
    let read = |set: &[(&str, u64)]| {
        let (out, description) = attempt(set).unwrap();
        (out.entries, description)
    };
    let refused = attempt(&[]).err().unwrap();
    assert_eq!(refused, refkv_core::error::Error::over("dicom.max_depth", "items nested more than 64 deep"));
    // raised, every level is translated
    let raised = read(&[("dicom.max_depth", 100)]);
    assert_eq!(raised.1.matches("\"00081140\"").count(), n, "{}", raised.1);
    assert_eq!(read(&[("dicom.max_depth", 1 << 62)]), raised);
    let lower = attempt(&[("dicom.max_depth", 10)]).err().unwrap();
    assert_eq!(lower, refkv_core::error::Error::over("dicom.max_depth", "items nested more than 10 deep"));
}

/// After Pixel Data, a sequence of undefined length is read within the budget `dicom.max_depth`
/// (formats/dicom/spec.md §5.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#52-the-datasets-as-json>): within
/// it, translated, the same output and description at the default and a raised value; nested past
/// it, the input is refused with the budget's error rather than left to the trailing bytes, and
/// with the budget raised the sequence is translated.
#[test]
fn a_sequence_after_pixel_data_is_read_within_the_depth_limit() {
    // the file with Referenced Image Sequence (0008,1140) of undefined length after Pixel Data,
    // each item holding the next, `n` levels deep
    let file = |n: usize| {
        let mut content = short(0x08, 0x100, b"SH", b"AB");
        for _ in 0..n {
            let mut item = vec![0xFE, 0xFF, 0x00, 0xE0, 0xFF, 0xFF, 0xFF, 0xFF];
            item.extend(content);
            item.extend([0xFE, 0xFF, 0x0D, 0xE0, 0, 0, 0, 0]);
            content = vec![0x08, 0x00, 0x40, 0x11, b'S', b'Q', 0, 0, 0xFF, 0xFF, 0xFF, 0xFF];
            content.extend(item);
            content.extend([0xFE, 0xFF, 0xDD, 0xE0, 0, 0, 0, 0]);
        }
        let mut body = Vec::new();
        for (e, v) in [(2u16, 1u16), (0x10, 2), (0x11, 1), (0x100, 8), (0x101, 8), (0x103, 0)] {
            body.extend(short(0x28, e, b"US", &v.to_le_bytes()));
        }
        body.extend(short(0x28, 4, b"CS", b"MONOCHROME2 "));
        body.extend_from_slice(&[0xE0, 0x7F, 0x10, 0x00, b'O', b'B', 0, 0, 2, 0, 0, 0, 7, 9]);
        body.extend(content);
        dicom("1.2.840.10008.1.2.1", &body)
    };
    let attempt = |data: &[u8], set: &[(&str, u64)]| common::file_read(refkv_core::run::Format::Dicom, data, set);
    let read = |data: &[u8], set: &[(&str, u64)]| {
        let (out, description) = attempt(data, set).unwrap();
        (out.entries, description)
    };
    // within the budget: translated, at the default and a raised value
    let shallow = file(20);
    let default = read(&shallow, &[]);
    assert!(default.1.contains("\"00081140\""), "{}", default.1);
    assert_eq!(read(&shallow, &[("dicom.max_depth", 1 << 62)]), default);
    // past it: refused, and raised, translated
    let deep = file(70);
    let refused = attempt(&deep, &[]).err().unwrap();
    assert_eq!(refused, refkv_core::error::Error::over("dicom.max_depth", "items nested more than 64 deep"));
    let raised = read(&deep, &[("dicom.max_depth", 100)]);
    assert!(raised.1.contains("\"00081140\""), "{}", raised.1);
    assert_eq!(read(&deep, &[("dicom.max_depth", 1 << 62)]), raised);
    let lower = attempt(&shallow, &[("dicom.max_depth", 10)]).err().unwrap();
    assert_eq!(lower, refkv_core::error::Error::over("dicom.max_depth", "items nested more than 10 deep"));
}
