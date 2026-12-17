//! The safetensors parser (src/safetensors.rs; formats/safetensors/spec.md): every accepted fixture's IR rebuilds it and
//! presents its tensors, and one test per rejected fixture.

mod common;

use refkv_core::formats::safetensors::description::{Description, StoreDescription};
use refkv_core::project::safetensors::plan::{plan, plan_store};
use refkv_core::formats::safetensors::Safetensors;

#[test]
fn every_accepted_fixture_rebuilds_and_presents_its_arrays() {
    let dir = common::fixtures_dir("safetensors");
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    names.sort();
    let mut seen = 0;
    for path in names.iter().filter(|p| p.is_file() && !p.file_name().unwrap().to_str().unwrap().contains("reject")) {
        let data = std::fs::read(path).unwrap();
        let parsed = refkv_core::parse_typed::<Safetensors>(&data).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(common::rebuilt(&parsed.ir, &data), data, "{}", path.display());
        plan(&parsed.description).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        seen += 1;
    }
    assert!(seen > 10);
}

/// The descriptions keyed by element `key`, in the IR's order, their indexes checked: 0 to n − 1.
fn keyed(ir: &refkv_core::ir::Ir, key: u32, at: &str) -> Vec<usize> {
    let s = &ir.stored;
    let described: Vec<usize> = (0..s.arrays.len()).filter(|&k| s.arrays[k].element == key).collect();
    let indexes: Vec<Option<u64>> = described.iter().map(|&k| s.arrays[k].index).collect();
    assert_eq!(indexes, (0..described.len() as u64).map(Some).collect::<Vec<_>>(), "{at}");
    described
}

/// A header's description (a file's, or a shard's in a store) against the stored arrays its
/// `elements.header` keys: one for each tensor, at its position, of its shape, its one row its
/// data's element where it has bytes; and each tensor refkv's plan presents gives its index and its
/// element's bits. The tensors and the presented ones counted. `typed` is `header` as its type.
fn check_header(ir: &refkv_core::ir::Ir, typed: &Description, at: &str) -> (usize, usize) {
    let header = &serde_json::to_value(typed).unwrap();
    let s = &ir.stored;
    let key = header["elements"]["header"].as_u64().unwrap_or_else(|| panic!("{at}: no header element")) as u32;
    assert_eq!(ir.path(key).rsplit('/').next(), Some("header"), "{at}");
    let described = keyed(ir, key, at);
    let tensors = header["tensors"].as_array().unwrap();
    assert_eq!(described.len(), tensors.len(), "{at}");
    let shape = |v: &serde_json::Value| v.as_array().unwrap().iter().map(|n| n.as_u64().unwrap()).collect::<Vec<_>>();
    for (i, (t, &k)) in tensors.iter().zip(&described).enumerate() {
        assert_eq!(s.arrays[k].shape, Some(shape(&t["shape"])), "{at} {}", t["name"]);
        let rows: Vec<Option<u32>> = (0..s.map.len()).filter(|&r| s.map.array[r] == k as u32).map(|r| s.map.element[r]).collect();
        let data: Vec<Option<u32>> = header["elements"]["tensors"][i].as_u64().map(|d| Some(d as u32)).into_iter().collect();
        assert_eq!(rows, data, "{at} {}", t["name"]);
    }
    let arrays = plan(typed).unwrap().arrays.clone();
    for a in &arrays {
        let k = described[a.index];
        assert_eq!(s.arrays[k].item_bits, Some(a.bits), "{at} {}", a.path);
    }
    (tensors.len(), arrays.len())
}

/// Each accepted fixture's description names its tensors' stored arrays by their key, the element
/// of its header (spec/stored-array.md §7
/// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>), and no
/// description has another key.
#[test]
fn every_accepted_fixtures_description_names_its_stored_arrays() {
    let (mut tensors, mut presented) = (0, 0);
    for e in std::fs::read_dir(common::fixtures_dir("safetensors")).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if !p.is_file() || name.contains("reject") {
            continue;
        }
        let parsed = refkv_core::parse_typed::<Safetensors>(&std::fs::read(&p).unwrap()).unwrap();
        let ir = parsed.ir;
        assert_eq!(ir.path(parsed.description.elements.header), "header", "{name}");
        let (t, a) = check_header(&ir, &parsed.description, &name);
        assert_eq!(ir.stored.arrays.len(), t, "{name}");
        tensors += t;
        presented += a;
    }
    assert!(tensors >= 40 && presented >= 35 && presented < tensors, "{tensors} tensors, {presented} presented");
}

/// In the store form, every shard whose header passes the checks is described in place, presented
/// or not, its tensors keyed by its own `header`; a shard whose header fails a check has none.
#[test]
fn a_stores_description_names_each_shards_stored_arrays() {
    use refkv_core::run::store::{run_store_parsed, StoreFormat};
    let (mut presented, mut unpresented, mut none) = (0, 0, 0);
    for store in ["st_store_model", "st_store_mixed"] {
        let files = common::walk(&common::fixtures_dir("safetensors").join(store));
        let data: Vec<&Vec<u8>> = files.values().collect();
        let listing = common::listing(&files);
        let parsed = run_store_parsed(StoreFormat::Safetensors, listing.clone(), &|k| data[k].clone()).unwrap();
        let ir = parsed.ir;
        let typed: &StoreDescription = parsed.description.get().unwrap();
        let description = serde_json::to_value(typed).unwrap();
        let planned = plan_store(typed, &listing).unwrap();
        let mut described = 0;
        for ((shard, file), typed) in description["shards"].as_array().unwrap().iter().zip(planned.own["files"].as_array().unwrap()).zip(&typed.shards) {
            let name = shard["key"].as_str().unwrap();
            let at = format!("{store} {name}");
            assert_eq!(file["key"], shard["key"], "{at}");
            if shard.get("error").is_some() {
                assert_eq!(file["reason"], shard["error"], "{at}");
                none += 1;
                continue;
            }
            assert_eq!(ir.path(shard["header"]["elements"]["header"].as_u64().unwrap() as u32), format!("{name}/header"), "{at}");
            described += check_header(&ir, typed.header.as_ref().unwrap(), &at).0;
            if file["path"].is_string() { presented += 1 } else { unpresented += 1 }
        }
        assert_eq!(ir.stored.arrays.len(), described, "{store}");
    }
    assert_eq!((presented, unpresented, none), (5, 1, 1));
}

/// `st_store_model` with its `config.json` as `config`.
fn with_config(config: &[u8]) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut files = common::walk(&common::fixtures_dir("safetensors").join("st_store_model"));
    files.insert("config.json".into(), config.to_vec());
    files
}

/// A store's configuration is read within the caller's limits: one nested past the default
/// `json_depth` reads with the limit raised, as written in the description and the output (on a
/// thread whose stack is small), and an empty one is described as empty.
#[test]
fn a_configuration_is_read_within_the_callers_limits() {
    use refkv_core::run::store::StoreFormat;
    common::on_small_stack(|| {
        for n in [300, 20_000] {
            let deep = format!(r#"{{"a": {}1{}}}"#, "[".repeat(n), "]".repeat(n));
            let (out, description) = common::store_read(StoreFormat::Safetensors, &with_config(deep.as_bytes()), &[("json_depth", 1 << 62)]).unwrap();
            let text = format!(r#"{{"a":{}1{}}}"#, "[".repeat(n), "]".repeat(n));
            assert!(description.contains(&serde_json::to_string(&text).unwrap()), "{}", &description[..200]);
            assert!(common::entry_text(&out, "zarr.json").contains(&format!(r#""config":{text}"#)), "{n}");
        }
    });
    let (_, description) = common::store_read(StoreFormat::Safetensors, &with_config(b""), &[]).unwrap();
    assert!(description.contains(r#""error":"invalid JSON: an empty document""#), "{description}");
}

#[test]
fn a_configuration_past_json_depth_refuses_the_store() {
    use refkv_core::run::store::StoreFormat;
    let deep = format!(r#"{{"a": {}1{}}}"#, "[".repeat(300), "]".repeat(300));
    assert_eq!(common::store_read(StoreFormat::Safetensors, &with_config(deep.as_bytes()), &[]).err(),
               Some(refkv_core::error::Error::over("json_depth", "config.json: JSON nests more than 256 deep")));
}

/// A safetensors file of one empty tensor whose other member `x` nests `n` arrays deep.
fn with_deep_member(n: usize) -> Vec<u8> {
    let header = format!(r#"{{"t":{{"dtype":"U8","shape":[0],"data_offsets":[0,0],"x":{}1{}}}}}"#, "[".repeat(n), "]".repeat(n));
    let mut data = (header.len() as u64).to_le_bytes().to_vec();
    data.extend_from_slice(header.as_bytes());
    data
}

/// A header is read within the caller's `json_depth`: one nested past its default reads with the
/// limit raised, its tensor's other member written as it nests in the description and the output
/// (on a thread whose stack is small).
#[test]
fn a_header_is_read_within_the_callers_json_depth() {
    use refkv_core::run::Format;
    common::on_small_stack(|| {
        for n in [300, 20_000] {
            let (out, description) = common::file_read(Format::Safetensors, &with_deep_member(n), &[("json_depth", 1 << 62)]).unwrap();
            let x = format!(r#""x":{}1{}"#, "[".repeat(n), "]".repeat(n));
            assert!(description.contains(&x), "{n}");
            assert!(common::entry_text(&out, "zarr.json").contains(&x), "{n}");
        }
    });
}

#[test]
fn a_header_past_json_depth_is_refused_naming_it() {
    use refkv_core::run::Format;
    assert_eq!(common::file_read(Format::Safetensors, &with_deep_member(300), &[]).err(),
               Some(refkv_core::error::Error::over("json_depth", "JSON nests more than 256 deep")));
}

#[test]
fn a_shard_whose_header_is_past_json_depth_refuses_the_store() {
    use refkv_core::run::store::StoreFormat;
    let mut files = common::walk(&common::fixtures_dir("safetensors").join("st_store_model"));
    files.insert("deep.safetensors".into(), with_deep_member(300));
    assert_eq!(common::store_read(StoreFormat::Safetensors, &files, &[]).err(),
               Some(refkv_core::error::Error::over("json_depth", "deep.safetensors: JSON nests more than 256 deep")));
}

#[test]
fn a_configuration_past_json_bytes_refuses_the_store() {
    use refkv_core::run::store::StoreFormat;
    let config = br#"{"a": [1, 2, 3]}"#;
    assert_eq!(common::store_read(StoreFormat::Safetensors, &with_config(config), &[("json_bytes", 10)]).err(),
               Some(refkv_core::error::Error::over("json_bytes", "config.json: JSON document of 16 bytes exceeds 10")));
}

// one test per case of formats/safetensors/conformance/rejects.json (build.rs), each the message its check gives
macro_rules! reject {
    ($name:ident, $input:literal, $msg:literal) => {
        common::reject!($name, Safetensors, concat!("safetensors/", $input), $msg);
    };
}
include!(concat!(env!("OUT_DIR"), "/rejects_safetensors.rs"));
