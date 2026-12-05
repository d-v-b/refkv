//! The QPTIFF profile (formats/qptiff/spec.md), read by the TIFF parser: QPTIFF chosen as
//! QPTIFF, the facts its descriptions give, and one test per rejected fixture.

mod common;

use common::fixture;

// one test per rejected fixture, each the message its check gives
// one test per case of formats/qptiff/conformance/rejects.json (build.rs), each the message its check gives
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        common::reject_tiff!($name, concat!("qptiff/", $input), $msg);
    };
}
include!(concat!(env!("OUT_DIR"), "/rejects_qptiff.rs"));

/// A QPTIFF is chosen as QPTIFF and read as QPTIFF's (formats/qptiff/spec.md §7
/// <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#7-qptiff-profile>): each
/// accepted QPTIFF fixture's facts name the profile, its channels and levels; a TIFF's and an
/// NDPI's do not.
#[test]
fn a_qptiff_is_chosen_and_read_as_qptiff() {
    for (file, channels, levels) in [
        ("qptiff/qptiff_fl_uint8_lzw.qptiff", 3, 3),
        ("qptiff/qptiff_fl_uint16_lzw_bigtiff.qptiff", 2, 2),
        ("qptiff/qptiff_bf_rgb_jpeg.qptiff", 1, 2), // its JPEG level in strips, short at the end, is no level
        ("qptiff/qptiff_bf_rgb_uncompressed.qptiff", 1, 2),
        ("qptiff/qptiff_component_float32_strips.qptiff", 2, 1),
        ("qptiff/qptiff_fl_lzw_narrow_eoi.qptiff", 1, 1),
    ] {
        let data = std::fs::read(fixture(file)).unwrap();
        let (_, _, facts) = common::tiff_plan(&data).unwrap();
        assert_eq!(facts["profile"], "qptiff", "{file}");
        assert_eq!(facts["channels"].as_array().unwrap().len(), channels, "{file}");
        assert_eq!(facts["levels"].as_array().unwrap().len(), levels, "{file}");
    }
    for file in ["tiff/jpeg_gray.tif", "ndpi/ndpi_levels.ndpi"] {
        let data = std::fs::read(fixture(file)).unwrap();
        let (_, _, facts) = common::tiff_plan(&data).unwrap();
        assert_ne!(facts["profile"], "qptiff", "{file}");
    }
}

/// The channels' names and colors, the image name and the levels' tiling, as the layout reads
/// them (formats/qptiff/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#3-images-and-channels>): an
/// entity reference decoded, a Name nested in the ScanProfile not taken, the smallest level in
/// strips.
#[test]
fn qptiff_facts_read_the_descriptions() {
    let data = std::fs::read(fixture("qptiff/qptiff_fl_uint8_lzw.qptiff")).unwrap();
    let (_, _, facts) = common::tiff_plan(&data).unwrap();
    let names: Vec<&str> = facts["channels"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["DAPI", "Cy3 & TRITC", "Opal 520"]);
    assert_eq!(facts["channels"][1]["color"], "255, 60, 157");
    assert_eq!(facts["name"], "Fixture-Slide");
    assert_eq!(facts["axes"], serde_json::json!(["c", "y", "x"]));
    let strips: Vec<bool> = facts["levels"].as_array().unwrap().iter().map(|l| l["strips"].as_bool().unwrap()).collect();
    assert_eq!(strips, [false, false, true]);
    assert_eq!(facts["levels"][2]["th"], 16);
    // the last strip (8 rows of 16) is padded by a literal tail spliced into its LZW stream
    let pads = facts["levels"][2]["pad"]["lzw"].as_array().unwrap();
    assert_eq!(pads.len(), 3);
    assert!(pads.iter().all(|p| p["k"] == 1 && p["prefix"].as_u64().unwrap() > 0 && !p["tail"].as_array().unwrap().is_empty()));
    assert_eq!(facts["translation"], serde_json::json!([0, 484400.0, 88600.0]));
}

/// A run that names QPTIFF rejects a file the QPTIFF test does not claim (formats/qptiff/spec.md
/// §7 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#7-qptiff-profile>), such
/// as a TIFF, rather than reading it as TIFF's.
#[test]
fn a_run_named_qptiff_rejects_a_tiff() {
    let data = std::fs::read(fixture("tiff/jpeg_gray.tif")).unwrap();
    let e = refkv_core::run::run_bytes(refkv_core::run::Format::from_name("qptiff").unwrap(), &data).err().unwrap();
    assert!(e.to_string().starts_with("not a QPTIFF file"), "{e}");
}
