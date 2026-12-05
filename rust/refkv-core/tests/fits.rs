//! The FITS parser (src/formats/fits/mod.rs; formats/fits/spec.md): one test per rejected fixture.

mod common;

use refkv_core::array::{Param, Place};
use refkv_core::formats::fits::Fits;
use serde_json::{json, Value as J};

// FITS (formats/fits/spec.md §9.3
// <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#93-checks>): one per rejected
// fixture, each the message its check gives.
// one test per case of formats/fits/conformance/rejects.json (build.rs), each the message its check gives
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        common::reject!($name, Fits, concat!("fits/", $input), $msg);
    };
}
include!(concat!(env!("OUT_DIR"), "/rejects_fits.rs"));

/// Each HDU of an accepted fixture names its descriptions by their key, the element of its header
/// (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>): an image's
/// one, a table's two and a tile-compressed image's three, indexed from 0, and none for an HDU of
/// no axes. A tile's row is in an element of its HDU's heap, and every description is one an HDU
/// names. The description holds none of the output's decisions: no data type, no row struct, no
/// chunk of a tile-compressed image.
#[test]
fn every_accepted_fixtures_hdus_name_their_descriptions() {
    let (mut hdus, mut arrays, mut tiles) = (0, 0, 0);
    for e in std::fs::read_dir(common::fixtures_dir("fits")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if name.contains("reject") || !name.contains(".fits") {
            continue;
        }
        let (ir, facts) = refkv_core::parse_bytes::<Fits>(&std::fs::read(&p).unwrap()).unwrap();
        let s = &ir.stored;
        let mut named = 0;
        for (i, h) in facts["hdus"].as_array().unwrap().iter().enumerate() {
            let at = format!("{name} HDU {i}");
            let tiled = !h["compression"].is_null();
            let want = match h["kind"].as_str().unwrap() {
                "empty" => 0,
                "table" => 2,
                _ if tiled => 3,
                _ => 1,
            };
            hdus += 1;
            // the key is the header, of an HDU that holds data; the description says nothing else of it
            assert!(h.get("declared_by").is_none() && h.get("data_type").is_none(), "{at}");
            let key = h["elements"]["header"].as_u64().unwrap();
            if want == 0 {
                assert!(s.arrays.iter().all(|a| a.element != key as u32), "{at}");
                continue;
            }
            assert!(ir.path(key as u32).ends_with(&format!("hdus/{i}/header")), "{at}: {}", ir.path(key as u32));
            let described: Vec<usize> = (0..s.arrays.len()).filter(|&k| s.arrays[k].element == key as u32).collect();
            let indexes: Vec<Option<u64>> = described.iter().map(|&k| s.arrays[k].index).collect();
            assert_eq!(indexes, (0..want).map(Some).collect::<Vec<_>>(), "{at}");
            named += described.len();
            if tiled {
                // each tile the table holds is a row, a range of its chunk of the heap
                let node = ir.parent[key as usize];
                let chunks: Vec<u64> = (0..ir.len()).filter(|&e| ir.parent[e] == node && ir.names.get(ir.name[e]) == "heap/").map(|e| e as u64).collect();
                for k in ["data_type", "chunk_shape", "grid", "chunks"] {
                    assert!(h["compression"].get(k).is_none(), "{at}: {k}");
                }
                let rows: Vec<usize> = (0..s.map.len()).filter(|&r| s.map.array[r] == described[0] as u32).collect();
                assert_eq!(rows.len() as u64, h["compression"]["present"].as_u64().unwrap(), "{at}");
                assert!(rows.iter().all(|&r| chunks.contains(&(s.map.element[r].unwrap() as u64))), "{at}");
                tiles += rows.len();
            }
        }
        assert_eq!(named, s.arrays.len(), "{name}");
        arrays += named;
    }
    assert!(hdus >= 200 && arrays >= 200 && tiles >= 1000, "{hdus} HDUs, {arrays} arrays, {tiles} tiles");
}

/// A primary image of BITPIX `bitpix` and two pixels, with the cards `cards` (keyword, value)
/// after its axes.
fn image(bitpix: i64, cards: &[(&str, &str)]) -> Vec<u8> {
    let mut header = String::new();
    let mut card = |k: &str, v: &str| header.push_str(&format!("{:<80}", format!("{k:<8}= {v:>20}")));
    card("SIMPLE", "T");
    card("BITPIX", &bitpix.to_string());
    card("NAXIS", "1");
    card("NAXIS1", "2");
    for (k, v) in cards {
        card(k, v);
    }
    header.push_str(&format!("{:<80}", "END"));
    let mut bytes = header.into_bytes();
    bytes.resize(2880, b' ');
    bytes.resize(2880 * 2, 0);
    bytes
}

/// An image's `BSCALE` and `BZERO` are the value codec `scale_offset`, first in its chain
/// (formats/fits/stored-arrays.md): the places of their values' own bytes, each absent with its
/// card; to the integers of the other signedness where their numbers are, exactly, the standard's
/// conventions for them, however the cards write them; to big-endian binary64 otherwise; and none
/// where they are 1 and 0, absent, or not read.
#[test]
fn an_images_scale_is_its_value_codec() {
    let uint = |bits: u64| json!({"kind": "int", "bits": bits, "signed": false, "order": "big"});
    let float = json!({"kind": "float", "format": "binary64", "order": "big"});
    // (BITPIX, cards, the output and the bytes of the slope's and the intercept's places, or no codec)
    let cases: Vec<(i64, Vec<(&str, &str)>, Option<(J, Option<&str>, Option<&str>)>)> = vec![
        (16, vec![], None),
        (16, vec![("BSCALE", "1"), ("BZERO", "0")], None),
        (16, vec![("BSCALE", "1.0"), ("BZERO", "0.0")], None),
        (16, vec![("BZERO", "32768")], Some((uint(16), None, Some("32768")))),
        (16, vec![("BSCALE", "1"), ("BZERO", "32768 / unsigned")], Some((uint(16), Some("1"), Some("32768")))),
        (32, vec![("BZERO", "2147483648")], Some((uint(32), None, Some("2147483648")))),
        (64, vec![("BZERO", "9223372036854775808")], Some((uint(64), None, Some("9223372036854775808")))),
        (8, vec![("BZERO", "-128")], Some((json!({"kind": "int", "bits": 8, "signed": true, "order": null}), None, Some("-128")))),
        (16, vec![("BSCALE", "1.0"), ("BZERO", "32768")], Some((uint(16), Some("1.0"), Some("32768")))),
        (16, vec![("BZERO", "32768.")], Some((uint(16), None, Some("32768.")))),
        (16, vec![("BZERO", "3.2768E4")], Some((uint(16), None, Some("3.2768E4")))),
        (64, vec![("BSCALE", "1.0"), ("BZERO", "9223372036854775808.")], Some((uint(64), Some("1.0"), Some("9223372036854775808.")))),
        (8, vec![("BZERO", "-1.28D2")], Some((json!({"kind": "int", "bits": 8, "signed": true, "order": null}), None, Some("-1.28D2")))),
        (16, vec![("BSCALE", "1.0000000000000000001"), ("BZERO", "32768")], Some((float.clone(), Some("1.0000000000000000001"), Some("32768")))),
        (16, vec![("BZERO", "32768.5")], Some((float.clone(), None, Some("32768.5")))),
        (16, vec![("BZERO", "-32768")], Some((float.clone(), None, Some("-32768")))),
        (8, vec![("BZERO", "128")], Some((float.clone(), None, Some("128")))),
        (16, vec![("BSCALE", "0.5")], Some((float.clone(), Some("0.5"), None))),
        (-32, vec![("BSCALE", "2.5E-1/ a scale"), ("BZERO", "1.5D2")], Some((float.clone(), Some("2.5E-1"), Some("1.5D2")))),
        (16, vec![("BSCALE", "'2'"), ("BZERO", "3")], None),
        (16, vec![("BSCALE", "(1, 2)")], None),
        (16, vec![("BZERO", "T")], None),
        (16, vec![("BZERO", "1E400")], None),
        (16, vec![("BZERO", "10000000000000000000000000000000000000000")], Some((float.clone(), None, Some("10000000000000000000000000000000000000000")))),
        (16, vec![("BZERO", "0E99999999999999999999")], None),
    ];
    for (bitpix, cards, want) in cases {
        let at = format!("BITPIX {bitpix} {cards:?}");
        let (ir, _) = refkv_core::parse_bytes::<Fits>(&image(bitpix, &cards)).unwrap_or_else(|e| panic!("{at}: {e}"));
        let s = &ir.stored;
        let a = &s.arrays[0];
        let chain = &s.chains[a.chains[0] as usize];
        let Some((output, slope, intercept)) = want else {
            assert!(chain.is_empty(), "{at}: {chain:?}");
            continue;
        };
        let [codec] = &chain[..] else { panic!("{at}: {chain:?}") };
        assert_eq!(codec.name, "scale_offset", "{at}");
        assert!(matches!(&codec.parameters["output"], Param::Value(v) if *v == output), "{at}: {:?}", codec.parameters);
        let place = |name: &str| {
            codec.parameters.get(name).map(|p| match p {
                Param::Source(Place::Element { element, member: None, range: Some((o, n)) }) if *element == a.element => {
                    std::str::from_utf8(&ir.value_bytes(*element).unwrap()[*o as usize..(o + n) as usize]).unwrap().to_string()
                }
                other => panic!("{at}: {other:?}"),
            })
        };
        assert_eq!((place("slope").as_deref(), place("intercept").as_deref()), (slope, intercept), "{at}");
        assert_eq!(codec.parameters.len(), 1 + usize::from(slope.is_some()) + usize::from(intercept.is_some()), "{at}");
    }
}
