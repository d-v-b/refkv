//! The H5J parser (src/formats/h5j/mod.rs, the HDF5 parser's last phase; formats/h5j/spec.md): one test per
//! rejected fixture, and the IR of an accepted one.

mod common;

use common::{fixtures_dir, rebuilt};
use refkv_core::ir::check;
use refkv_core::formats::h5j::H5jParser;

// one test per case of formats/h5j/conformance/rejects.json (build.rs), each the message its check gives
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        common::reject!($name, H5jParser, concat!("h5j/", $input), $msg);
    };
}
include!(concat!(env!("OUT_DIR"), "/rejects_h5j.rs"));

/// Each channel's MP4 file is in the IR in place of its dataset's data: the IR is valid, rebuilds
/// the file, and holds each sample as a data element of the H5J file's bytes; a channel the
/// profile records keeps its data element.
#[test]
fn a_channel_s_mp4_file_takes_the_place_of_its_data() {
    for (name, presented) in [("h5j_two_channels.h5j", vec!["Channel_0", "Channel_1"]), ("h5j_recorded.h5j", vec!["Channel_0"])] {
        let data = std::fs::read(fixtures_dir("h5j").join(name)).unwrap();
        let parsed = refkv_core::parse_typed::<H5jParser>(&data).unwrap();
        let (ir, file) = (&parsed.ir, parsed.description.file().unwrap());
        check::check(ir).unwrap();
        assert_eq!(rebuilt(ir, &data), data, "{name}");
        // every channel whose MP4 file reads is grafted, presented or not: its track's first sample
        // is an element of the channel's dataset
        for c in &refkv_core::formats::h5j::own(file).unwrap().unwrap().channels {
            let Some(mp4) = &c.mp4 else { continue };
            for t in &mp4.tracks {
                let first = t.elements.first.unwrap() as usize;
                assert!(ir.path(first as u32).ends_with("/data/samples/0/0"), "{name}: {}", ir.path(first as u32));
                assert!(ir.start[first] >= c.offset && ir.start[first] < c.offset + c.length, "{name}: a sample outside its channel");
            }
        }
        let planned = refkv_core::project::h5j::plan(file, &Default::default(), ir.limits()).unwrap();
        let got: Vec<&str> = planned.channels.iter().filter(|c| c.reason.is_none()).map(|c| c.name.as_str()).collect();
        assert_eq!(got, presented, "{name}");
        for c in planned.channels.iter().filter(|c| c.reason.is_none()) {
            let t = &c.presented.as_ref().unwrap().track;
            let (first, count) = (t.elements.first.unwrap() as usize, t.samples);
            for j in first..first + count {
                assert!(ir.path(j as u32).ends_with(&format!("/data/samples/0/{}", j - first)), "{}", ir.path(j as u32));
                assert!(ir.start[j] >= c.offset && ir.start[j] + ir.len[j] <= c.offset + c.length, "{name}: a sample outside its channel");
            }
        }
    }
}
