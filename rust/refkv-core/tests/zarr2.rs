//! The Zarr v2 store format (src/formats/zarr2/mod.rs, src/formats/zarr2/project.rs; formats/zarr2/spec.md): one
//! test over the fixture stores it accepts (their hierarchies' counts, their IRs rebuilding every
//! document read, and their outputs referencing the stores' objects), one of the JSON documents it
//! reads, and one test per rejected fixture
//! store, each with the reason (the schema's message where a role rejects it).

mod common;

use common::{assert_source_referenced, assert_store_rebuilt, drive, listing, walk};
use std::collections::BTreeMap;
use std::path::PathBuf;
use refkv_core::infra::json;
use refkv_core::out::{Out, Part};
use refkv_core::project::store::object_key;
use refkv_core::project::store::v2_chunk;
use refkv_core::error::Error;
use refkv_core::limits::Limits;
use refkv_core::out::Chunking;
use refkv_core::run::store::{run_store, run_store_parsed, StoreFormat, StoreRun};

fn fixtures() -> PathBuf {
    common::fixtures_dir("zarr2")
}

/// The output of the store `files`, and its IR.
fn output_and_ir(files: &BTreeMap<String, Vec<u8>>) -> refkv_core::error::Res<(Out, refkv_core::ir::Ir)> {
    let keys = listing(files);
    let bytes: Vec<&Vec<u8>> = files.values().collect();
    let p = run_store_parsed(StoreFormat::Zarr2, keys, &|k| bytes[k].clone())?;
    Ok((p.output("https://data.test/s/", false)?, p.ir))
}

/// The output of the store `files`.
fn output(files: &BTreeMap<String, Vec<u8>>) -> refkv_core::error::Res<Out> {
    output_and_ir(files).map(|r| r.0)
}

fn run(name: &str) -> refkv_core::error::Res<Out> {
    output(&walk(&fixtures().join(name)))
}

fn doc(out: &Out, key: &str) -> serde_json::Value {
    let b = &out.entries.iter().find(|e| e.0 == key).unwrap_or_else(|| panic!("no {key}")).1;
    serde_json::from_slice(b).unwrap()
}

#[test]
fn the_fixture_stores_have_their_hierarchies_and_rebuild() {
    let cases: [(&str, serde_json::Value); 11] = [
        ("zarr2_types", serde_json::json!({"arrays": 17, "chunks": 13})),
        ("zarr2_codecs", serde_json::json!({"arrays": 16, "chunks": 16})),
        ("zarr2_left_out", serde_json::json!({"arrays": 1, "notPresented": 7, "otherObjects": 7})),
        ("zarr2_compressors", serde_json::json!({"arrays": 10, "groups": 1, "chunks": 12})),
        ("zarr2_dtypes", serde_json::json!({"arrays": 14})),
        ("zarr2_fill_values", serde_json::json!({"emptyChunks": 1, "chunks": 10})),
        ("zarr2_scalar_root", serde_json::json!({"arrays": 1, "groups": 0, "chunks": 1})),
        ("zarr2_hierarchy", serde_json::json!({"arrays": 5, "groups": 6, "chunks": 5})),
        ("zarr2_ome_attrs", serde_json::json!({"groups": 8})),
        ("zarr2_source_metadata", serde_json::json!({"arrays": 10, "otherObjects": 0})),
        ("zarr2_objects", serde_json::json!({"chunks": 3, "otherObjects": 6})),
    ];
    for (name, want) in cases {
        let out = run(name).unwrap_or_else(|e| panic!("{name}: {e}"));
        for (k, v) in want.as_object().unwrap() {
            assert_eq!(&out.summary[k], v, "{name} {k}: {}", out.summary);
        }
    }
    let c = run("zarr2_compressors").unwrap();
    assert_eq!(doc(&c, "zlib_f/zarr.json")["codecs"], serde_json::json!([
        {"name": "transpose", "configuration": {"order": [2, 1, 0]}},
        {"name": "bytes", "configuration": {"endian": "little"}},
        {"name": "numcodecs.zlib", "configuration": {"level": 1}},
    ]));
    assert_eq!(doc(&c, "blosc_autoshuffle_i2/zarr.json")["codecs"][1],
               serde_json::json!({"name": "blosc", "configuration": {"cname": "lz4hc", "clevel": 2, "shuffle": "shuffle", "typesize": 2, "blocksize": 0}}));
    let f = run("zarr2_fill_values").unwrap();
    let fills: Vec<_> = ["nan", "inf", "neg_inf", "null_int", "null_bool"].iter().map(|p| doc(&f, &format!("{p}/zarr.json"))["fill_value"].clone()).collect();
    assert_eq!(fills, serde_json::json!(["NaN", "Infinity", "-Infinity", 0, false]).as_array().unwrap().clone());
    // chunks at their keys, other objects under refkv_source/objects/ (escaped), each one object whole
    let h = run("zarr2_hierarchy").unwrap();
    let refs: Vec<&str> = h.refs.iter().map(|r| r.0.as_str()).collect();
    assert!(refs.contains(&"a/c/0/0") && refs.contains(&"refkv_source/objects/.zmetadata"), "{refs:?}");
    for (k, parts) in &h.refs {
        let [Part::Obj(key, 0, _)] = parts.as_slice() else { panic!("{k}: {parts:?}") };
        assert!(k == key || k.starts_with("refkv_source/objects/"), "{k} {key}");
    }
    // every accepted store's IR is valid, its objects are the listing and its leaves rebuild the
    // documents read; its output references every object
    let mut accepted = 0;
    for e in std::fs::read_dir(fixtures()).unwrap() {
        let p = e.unwrap().path();
        let files = walk(&p);
        let Ok((out, ir)) = output_and_ir(&files) else { continue };
        accepted += 1;
        refkv_core::ir::check::check(&ir).unwrap_or_else(|e| panic!("{p:?}: {e}"));
        assert_store_rebuilt(&ir, &files);
        assert_source_referenced(&out, &ir, out.summary["format"].as_str().unwrap());
    }
    assert!(accepted >= 14, "{accepted}");
}

#[test]
fn documents_are_read_as_json_by_the_store_rules() {
    // integers keep every digit; a repeated member is the last one, in the first one's place
    let d = json::parse(br#"{"a": 123456789012345678901234567890, "b": -0, "a": [1.5e3, "\ud800x"]}"#, &json::Within::PLAIN).unwrap();
    assert_eq!(d.value.text(), r#"{"a":[1500.0,"\ud800x"],"b":0}"#);
    assert_eq!(d.members.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["a", "b", "a"]);
    for (bad, why) in [
        (&b"\xef\xbb\xbf{}"[..], "byte order mark"),
        (b"{\"a\": NaN}", "NaN"),
        (b"[1e400]", "not finite"),
        (b"{\"a\": 1,}", "invalid JSON"),
        (b"\"\xff\"", "not UTF-8"),
        (b"{\"a\": \"\x01\"}", "control character"),
    ] {
        let e = json::parse(bad, &json::Within::PLAIN).err().unwrap();
        assert!(e.to_string().contains(why), "{bad:?}: {e}");
    }
    // an unpaired surrogate escape is a key of its own, not the text its marker reads as
    let d = json::parse(br#"{"\ud800": 1, "\ufffdd800": 2, "\uD800": 3}"#, &json::Within::PLAIN).unwrap();
    assert_eq!(d.value.text(), r#"{"\ud800":3,"\ufffdd800":2}"#);
    let d = json::parse(br#"{"\ud800\ufffdd800": 1, "\ufffdd800\ud800": 2}"#, &json::Within::PLAIN).unwrap();
    assert_eq!(d.value.members().len(), 2);
    // a .zattrs nesting 256 deep is a node's attributes, which its source metadata nests deeper
    let mut files = walk(&fixtures().join("zarr2_hierarchy"));
    files.insert(".zattrs".into(), format!("{{\"a\":{}{}}}", "[".repeat(255), "]".repeat(255)).into_bytes());
    output(&files).unwrap();
    // a document of many members is a value per member, and rebuilds as any other
    for (n, values) in [(4096usize, 4096usize), (4097, 4097)] {
        let mut files = walk(&fixtures().join("zarr2_hierarchy"));
        let doc = format!("{{{}}}", (0..n).map(|i| format!("\"k{i}\":{i}")).collect::<Vec<_>>().join(","));
        files.insert(".zattrs".into(), doc.into_bytes());
        let keys = listing(&files);
        let bytes: Vec<&Vec<u8>> = files.values().collect();
        let (ir, _, _, _) = run_store(StoreFormat::Zarr2, keys, &|k| bytes[k].clone()).unwrap();
        let o = (0..ir.len() as u32).find(|&i| ir.kind[i as usize] == refkv_core::ir::OBJECT && ir.key(i) == ".zattrs").unwrap();
        let kids: Vec<u32> = ir.children(o).iter().copied().filter(|&c| ir.kind[c as usize] == refkv_core::ir::VALUE).collect();
        assert_eq!(kids.len(), values, "{n}");
        assert!(assert_store_rebuilt(&ir, &files).iter().any(|k| k == ".zattrs"), "{n}");
    }
    let deep = format!("{}{}", "[".repeat(257), "]".repeat(257));
    assert!(json::parse(deep.as_bytes(), &json::Within::PLAIN).err().unwrap().to_string().contains("nests more than 256"));
}

/// A store's documents are read within the caller's limits `json_bytes` and `json_depth`: the
/// root's or a group's past one refuses the store naming it, and raised, the store reads as at the
/// defaults. An array's below the root too: past the default refuses the store naming the limit,
/// and raised, the array is presented.
#[test]
fn documents_are_read_within_the_callers_limits() {
    let read = |files: &BTreeMap<String, Vec<u8>>, set: &[(&str, u64)]| -> refkv_core::error::Res<Out> {
        let limits = Limits::new(set.iter().copied()).unwrap();
        let mut r = StoreRun::with_limits(StoreFormat::Zarr2, listing(files), 4, Chunking::default(), &limits)?;
        drive(&mut r, &files.values().collect::<Vec<_>>())?;
        r.finish()?.output("https://data.test/s/", false)
    };
    let files = walk(&fixtures().join("zarr2_hierarchy"));
    let mut deep = files.clone();
    deep.insert("a/c/.zattrs".into(), br#"{"a": {"b": [1]}}"#.to_vec());
    let at_defaults = read(&files, &[]).unwrap();
    let reason = |out: &Out| String::from_utf8(out.entries.iter().find(|e| e.0 == "zarr.json").unwrap().1.clone()).unwrap();
    let raised = read(&files, &[("json_bytes", 1 << 62), ("json_depth", 1 << 62)]).unwrap();
    assert_eq!((&raised.entries, &raised.refs), (&at_defaults.entries, &at_defaults.refs));
    // an array's document past the defaults: refused naming the limit, and raised, presented
    let mut deeper = files.clone();
    deeper.insert("a/c/.zattrs".into(), format!(r#"{{"a": {}1{}}}"#, "[".repeat(300), "]".repeat(300)).into_bytes());
    assert_eq!(read(&deeper, &[]).err(), Some(Error::over("json_depth", "a/c/.zattrs: JSON nests more than 256 deep")));
    let raised = read(&deeper, &[("json_depth", 512)]).unwrap();
    assert_eq!(raised.summary["notPresented"], at_defaults.summary["notPresented"]);
    assert!(!reason(&raised).contains("a/c/.zattrs"), "{}", reason(&raised));
    let cases: [(&BTreeMap<String, Vec<u8>>, &[(&str, u64)], &str, &str); 3] = [
        (&files, &[("json_bytes", 21)], "json_bytes", ".zgroup: JSON document of 22 bytes exceeds 21"),
        (&files, &[("json_depth", 1)], "json_depth", "a/b/zero_d/.zarray: JSON nests more than 1 deep"),
        (&deep, &[("json_depth", 2)], "json_depth", "a/c/.zattrs: JSON nests more than 2 deep"),
    ];
    for (files, set, limit, what) in cases {
        assert_eq!(read(files, set).err(), Some(Error::over(limit, what)), "{set:?}");
    }
}

#[test]
fn other_objects_are_escaped_and_chunk_keys_follow_the_grid() {
    for (key, at) in [("a/README", "a/README"), ("zarr.json", "zarr.json~"), ("a/.zarray", "a/.zarray~"),
                      ("x/.zgroup~~", "x/.zgroup~~~"), ("x/zarr.jsonx", "x/zarr.jsonx"), ("~", "~")] {
        assert_eq!(object_key(key), format!("refkv_source/objects/{at}"), "{key}");
    }
    for (rest, grid, sep, chunk) in [
        ("0", &[][..], ".", true), ("1", &[][..], ".", false), ("0.1", &[2, 2][..], ".", true),
        ("0/1", &[2, 2][..], "/", true), ("0/1", &[2, 2][..], ".", false), ("0.1", &[2, 2][..], "/", false),
        ("01.0", &[20, 2][..], ".", false), ("2.0", &[2, 2][..], ".", false), ("0", &[2, 2][..], ".", false),
        ("0.0.0", &[2, 2][..], ".", false), ("+1.0", &[2, 2][..], ".", false), ("0.0", &[0, 2][..], ".", false),
    ] {
        assert_eq!(v2_chunk(rest, grid, sep), chunk, "{rest} {grid:?} {sep}");
    }
}

#[test]
fn the_ignored_keys_are_refkv_source_s_member_ignored_in_byte_order() {
    let files = walk(&fixtures().join("zarr2_hierarchy"));
    for (root_array, ignored) in [(false, vec![]), (false, vec!["b//c".to_string(), "./x".into(), "\u{e9}/..".into()]),
                                  (true, vec!["./y".to_string()])] {
        let files: BTreeMap<String, Vec<u8>> = if root_array { walk(&fixtures().join("zarr2_root_array_objects")) } else { files.clone() };
        let keys = listing(&files);
        let bytes: Vec<&Vec<u8>> = files.values().collect();
        let mut r = StoreRun::new(StoreFormat::Zarr2, keys, 4).unwrap();
        r.ignore(ignored.clone(), Vec::new()).unwrap();
        drive(&mut r, &bytes).unwrap();
        let out = r.into_output("https://data.test/h/", false).unwrap();
        // refkv_source's source metadata, which is there when it has a member to hold
        let own = out.entries.iter().find(|e| e.0 == "refkv_source/zarr.json")
            .map(|e| serde_json::from_slice::<serde_json::Value>(&e.1).unwrap()["attributes"]["refkv_zarrified"]["zarr2"].clone())
            .unwrap_or_default();
        let mut sorted = ignored.clone();
        sorted.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        let want = if ignored.is_empty() { serde_json::Value::Null } else { serde_json::json!(sorted) };
        assert_eq!(own["ignored"], want, "{ignored:?}");
        assert!(!out.entries.iter().any(|e| e.0 == "refkv_source/ignored.json"));
    }
}

#[test]
fn members_named_gaps_or_json_keep_the_ir_valid_and_rebuild() {
    for n in [3usize, 4097] {
        let mut files = walk(&fixtures().join("zarr2_hierarchy"));
        let mut members = vec!["\"gaps\": [1, 2]".to_string(), "\"json\": {\"a\": 1}".to_string(), "\"gaps/\": 3".to_string()];
        members.extend((members.len()..n).map(|i| format!("\"k{i}\": {i}")));
        let doc = format!("{{ {} }}", members.join(", "));
        files.insert(".zattrs".into(), doc.clone().into_bytes());
        let keys = listing(&files);
        let bytes: Vec<&Vec<u8>> = files.values().collect();
        let (ir, _, _, _) = run_store(StoreFormat::Zarr2, keys, &|k| bytes[k].clone()).unwrap_or_else(|e| panic!("{n}: {e}"));
        refkv_core::ir::check::check(&ir).unwrap_or_else(|e| panic!("{n}: {e}"));
        // the members `gaps` and `json` are escaped and indexed, as repeated keys are
        let o = (0..ir.len() as u32).find(|&i| ir.kind[i as usize] == refkv_core::ir::OBJECT && ir.key(i) == ".zattrs").unwrap();
        let names: Vec<(String, u64)> = ir.children(o).iter().filter(|&&c| ir.kind[c as usize] == refkv_core::ir::VALUE)
            .map(|&c| (ir.names.get(ir.name[c as usize]).to_string(), ir.nidx[c as usize])).collect();
        let want: Vec<(String, u64)> = [("gaps~".into(), 0), ("json~".into(), 0), ("gaps%2F~".into(), 0)].into_iter()
            .chain((3..n).map(|i| (format!("k{i}"), refkv_core::ir::NO_INDEX))).collect();
        assert_eq!(names, want, "{n}");
        assert!(assert_store_rebuilt(&ir, &files).iter().any(|k| k == ".zattrs"), "{n}");
    }
}

macro_rules! reject {
    ($name:ident, $dir:expr, $why:expr) => {
        #[test]
        fn $name() {
            let e = run($dir).err().unwrap_or_else(|| panic!("{} accepted", $dir));
            assert!(e.to_string().contains($why), "{}: {e}", $dir);
        }
    };
}

/// A node where refkv's hierarchy keeps the source metadata rejects refkv's output alone: the store
/// is parsed, its documents held.
#[test]
fn a_node_at_refkv_source_rejects_the_output_alone() {
    let files = walk(&fixtures().join("zarr2_reject_objects_collision"));
    let bytes: Vec<&Vec<u8>> = files.values().collect();
    let parsed = run_store_parsed(StoreFormat::Zarr2, listing(&files), &|k| bytes[k].clone()).unwrap();
    let description: &refkv_core::formats::zarr2::description::Description = parsed.description.get().unwrap();
    assert_eq!(description.documents, [".zgroup", "refkv_source/.zgroup"]);
    refkv_core::ir::check::check(&parsed.ir).unwrap();
    let message = "the node refkv_source is where the store's source metadata goes (refkv_source/)";
    assert_eq!(parsed.output("https://data.test/s/", false).err().map(String::from).as_deref(), Some(message));
}

// one test per case of formats/zarr2/conformance/rejects.json (build.rs)
include!(concat!(env!("OUT_DIR"), "/rejects_zarr2.rs"));

/// A filter that refkv's codecs do not name keeps its configuration as deep as it nests within the
/// caller's `json_depth`: in the stored arrays' description, the manifest and the output, on a
/// thread whose stack is small.
#[test]
fn a_filters_configuration_is_kept_as_deep_as_it_nests() {
    common::on_small_stack(|| {
        for n in [140, 20_000] {
            let deep = format!("{}1{}", "[".repeat(n), "]".repeat(n));
            let array = format!(r#"{{"zarr_format": 2, "shape": [2], "chunks": [2], "dtype": "<u1", "compressor": null, "fill_value": 0, "order": "C", "filters": [{{"id": "refkv_test_filter", "deep": {deep}}}]}}"#);
            let files: BTreeMap<String, Vec<u8>> = [(".zgroup".to_string(), br#"{"zarr_format": 2}"#.to_vec()), ("x/.zarray".to_string(), array.into_bytes()),
                                                    ("x/0".to_string(), vec![0, 0])].into_iter().collect();
            let limits = Limits::new([("json_depth", 1u64 << 62)]).unwrap();
            let mut r = StoreRun::with_limits(StoreFormat::Zarr2, listing(&files), 4, Chunking::default(), &limits).unwrap();
            drive(&mut r, &files.values().collect::<Vec<_>>()).unwrap();
            let p = r.finish().unwrap();
            let doc = p.ir.stored.document(&p.ir);
            let text = refkv_core::infra::deep::to_text(&doc);
            refkv_core::infra::deep::drop_json(doc);
            assert!(text.contains(&format!(r#""parameters":{{"value":{{"deep":{deep}}}}}"#)), "{n}");
            let manifest = refkv_core::manifest::manifest(&p.ir).unwrap();
            assert!(manifest.texts.values.iter().any(|t| t.contains(&format!(r#""deep":{deep}"#))), "{n}");
            drop(manifest);
            let copy = p.ir.stored.chains.clone();
            assert_eq!(copy, p.ir.stored.chains);
            drop(copy);
            p.output("https://data.test/s/", false).unwrap();
        }
    });
}
