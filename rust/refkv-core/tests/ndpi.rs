//! The NDPI profile (formats/ndpi/spec.md), read by the TIFF parser: one test per rejected
//! fixture.

mod common;


// one test per rejected fixture, each the message its check gives
// one test per case of formats/ndpi/conformance/rejects.json (build.rs), each the message its check gives
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        common::reject_tiff!($name, concat!("ndpi/", $input), $msg);
    };
}
include!(concat!(env!("OUT_DIR"), "/rejects_ndpi.rs"));

/// Each plane of each level of an accepted NDPI fixture names its description by the
/// description's key, the element of the plane's IFD (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): a main-chain
/// IFD's, with a grid, whose rows' elements are the IFD's strip or tiles.
#[test]
fn every_accepted_fixtures_planes_name_their_descriptions() {
    let (mut planes, mut cut) = (0, 0);
    for e in std::fs::read_dir(common::fixtures_dir("ndpi")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if name.contains("reject") || !name.ends_with(".ndpi") {
            continue;
        }
        let (ir, _, facts) = common::tiff_plan(&std::fs::read(&p).unwrap()).unwrap();
        let s = &ir.stored;
        for (l, lv) in facts["levels"].as_array().unwrap().iter().enumerate() {
            let (units, keys) = (lv["planes"].as_array().unwrap(), lv["declared_by"].as_array().unwrap());
            assert_eq!(units.len(), keys.len(), "{name} level {l}");
            assert!(lv.get("ifds").is_none(), "{name} level {l}");
            for (p, key) in keys.iter().enumerate() {
                let at = format!("{name} level {l} plane {p}");
                let key = key.as_u64().unwrap() as u32;
                let described: Vec<usize> = (0..s.arrays.len()).filter(|&k| s.arrays[k].element == key).collect();
                let [k] = described[..] else { panic!("{at}: {} descriptions", described.len()) };
                assert!(s.arrays[k].grid.is_some(), "{at}");
                assert!(ir.path(key).rsplit('/').nth(1).is_some_and(|n| n == "ifds"), "{at}: {}", ir.path(key));
                let rows: Vec<usize> = (0..s.map.len()).filter(|&r| s.map.array[r] == k as u32).collect();
                assert!(!rows.is_empty(), "{at}");
                // a unit is a strip or a tile of the IFD, or a range of its one strip
                assert!(rows.iter().all(|&r| ir.parent[ir.parent[s.map.element[r].unwrap() as usize] as usize] == key), "{at}");
                planes += 1;
                cut += usize::from(rows.iter().any(|&r| s.map.range[r].is_some()));
            }
        }
    }
    assert!(planes >= 30 && cut >= 10, "{planes} planes, {cut} cut into intervals");
}

/// A JPEG XR level's stream header is read within the budget `ndpi.max_stream_read`
/// (formats/ndpi/spec.md §7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>):
/// a raised budget reads the same output and description, and a header past a lowered one
/// refuses the input with a budget error naming it.
#[test]
fn a_stream_header_is_read_within_its_budget_and_a_lower_one_refuses() {
    let data = std::fs::read(common::fixture("ndpi/ndpi_jpegxr_cy5.ndpi")).unwrap();
    let read = |set: &[(&str, u64)]| common::file_read(refkv_core::run::Format::from_name("ndpi").unwrap(), &data, set);
    let default = read(&[]).unwrap();
    for most in [1 << 16, 1 << 20, 1 << 62] {
        let raised = read(&[("ndpi.max_stream_read", most)]).unwrap();
        assert_eq!((&raised.0.entries, &raised.1), (&default.0.entries, &default.1), "{most}");
    }
    let e = read(&[("ndpi.max_stream_read", 8)]).err().unwrap();
    assert_eq!(e.limit(), Some("ndpi.max_stream_read"));
    assert_eq!(
        e.to_string(),
        "budget: an NDPI level's JPEG XR stream's container header continues past the 8 bytes read for it (limit \"ndpi.max_stream_read\")"
    );
}

/// A JPEG strip's frame header, of a level without McuStarts, is read within the budget
/// `ndpi.max_frame_read` (formats/ndpi/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>): a raised budget
/// reads the same output and description, and a header past a lowered one refuses the input with a
/// budget error naming it.
#[test]
fn a_frame_header_is_read_within_its_budget_and_a_lower_one_refuses() {
    let data = std::fs::read(common::fixture("ndpi/edge_ndpi_frames.ndpi")).unwrap();
    let read = |set: &[(&str, u64)]| common::file_read(refkv_core::run::Format::from_name("ndpi").unwrap(), &data, set);
    let default = read(&[]).unwrap();
    for most in [1 << 21, 1 << 62] {
        let raised = read(&[("ndpi.max_frame_read", most)]).unwrap();
        assert_eq!((&raised.0.entries, &raised.1), (&default.0.entries, &default.1), "{most}");
    }
    let e = read(&[("ndpi.max_frame_read", 8)]).err().unwrap();
    assert_eq!(e.limit(), Some("ndpi.max_frame_read"));
    let text = e.to_string();
    assert!(text.starts_with("budget: the JPEG frame header of the NDPI strip at "), "{text}");
    assert!(text.ends_with(" continues past the 8 bytes read for it (limit \"ndpi.max_frame_read\")"), "{text}");
}

/// A run that names NDPI rejects a file the NDPI test does not claim (formats/ndpi/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>), such as a
/// TIFF, rather than reading it as TIFF's.
#[test]
fn a_run_named_ndpi_rejects_a_tiff() {
    let data = std::fs::read(common::fixture("tiff/jpeg_gray.tif")).unwrap();
    let e = refkv_core::run::run_bytes(refkv_core::run::Format::from_name("ndpi").unwrap(), &data).err().unwrap();
    assert!(e.to_string().starts_with("not an NDPI file"), "{e}");
}
