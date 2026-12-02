//! The PNM parser (src/formats/pnm/mod.rs; formats/pnm/spec.md): one test per rejected fixture, and the
//! accepted fixtures' descriptions against their stored arrays' descriptions.

mod common;

use refkv_core::formats::pnm::Pnm;

// one test per case of formats/pnm/conformance/rejects.json (build.rs), each the message its check gives
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        common::reject!($name, Pnm, concat!("pnm/", $input), $msg);
    };
}
include!(concat!(env!("OUT_DIR"), "/rejects_pnm.rs"));

/// A header past the limit is rejected as such by a run that was given the whole file at once, as by
/// one that was given what it asked for: what a host reads past a request decides nothing.
#[test]
fn a_whole_file_at_once_decides_nothing_else() {
    let bytes = std::fs::read(common::fixtures_dir("pnm").join("pnm_reject_header_long.pgm")).unwrap();
    let mut p = Pnm::new(bytes.len() as u64);
    p.step().unwrap();
    p.feed(0, bytes);
    let e = p.step().err().unwrap().to_string();
    assert!(e.contains("it does not end within the file's first 1048576 bytes"), "{e}");
}

/// Each accepted fixture's description (formats/pnm/spec.md §8.5
/// <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#85-the-description>) names its
/// array's stored description by its key, the `header` element, and the array's one unit, the
/// `data` element, whose extent is the raster's; its header and raster are what the file holds, and
/// the IR's leaves rebuild the file. It holds none of the output's decisions.
#[test]
fn every_accepted_fixtures_description_names_its_stored_array() {
    let mut files = 0;
    for e in std::fs::read_dir(common::fixtures_dir("pnm")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if name.contains("reject") {
            continue;
        }
        let bytes = std::fs::read(&p).unwrap();
        let (ir, d) = refkv_core::parse_bytes::<Pnm>(&bytes).unwrap();
        for decision in ["data_type", "axes", "chunks", "channels"] {
            assert!(d.get(decision).is_none(), "{name}: {decision}");
        }
        let (header, data) = (d["elements"]["header"].as_u64().unwrap() as u32, d["elements"]["data"].as_u64().unwrap() as u32);
        assert_eq!((ir.path(header).as_str(), ir.path(data).as_str()), ("header", "data"), "{name}");
        let (offset, length) = (d["raster"]["offset"].as_u64().unwrap(), d["raster"]["bytes"].as_u64().unwrap());
        assert_eq!((ir.start[data as usize], ir.len[data as usize]), (offset, length), "{name}");
        assert_eq!(ir.value_bytes(header), Some(&bytes[..offset as usize]), "{name}");
        let n = |k: &str| d[k].as_u64().unwrap();
        assert_eq!(n("width") * n("height") * n("samples") * n("item"), length, "{name}");
        let [a] = &ir.stored.arrays[..] else { panic!("{name}: {} descriptions", ir.stored.arrays.len()) };
        assert_eq!((a.element, a.index, a.grid.is_some()), (header, None, true), "{name}");
        assert_eq!((ir.stored.map.len(), ir.stored.map.element[0]), (1, Some(data)), "{name}");
        assert_eq!(common::rebuilt(&ir, &bytes), bytes, "{name}");
        files += 1;
    }
    assert!(files >= 22, "{files} files");
}
