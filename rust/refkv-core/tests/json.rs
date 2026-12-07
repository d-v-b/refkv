//! How a store format holds a document in its IR (src/infra/json.rs `hold`, which the N5 and Zarr v2
//! formats share): a value per top-level member, however many it has, named apart from the gaps and
//! from `json`, the name a document of many members once had held whole.

mod common;

use std::collections::BTreeMap;
use refkv_core::ir::{Ir, VALUE, GAP};
use refkv_core::run::store::StoreFormat;
use refkv_core::error::Error;
use refkv_core::infra::json::{hold, keyed, parse, parse_omissible, Within, MAX_DEPTH, MAX_DOCUMENT};
use refkv_core::limits::Limits;

/// The children of the one object of a store IR holding `doc`: (name, name index, kind).
fn held(doc: &str) -> Vec<(String, u64, u8)> {
    let mut ir = Ir::new_store();
    let objects = ir.listing(&[("d".to_string(), doc.len() as u64)]).unwrap();
    hold(&mut ir, objects[0], doc.len() as u64, &parse(doc.as_bytes(), &Within::of(&Limits::default())).unwrap().members).unwrap();
    refkv_core::ir::check::finish(&mut ir).unwrap();
    (0..ir.len() as u32).filter(|&i| ir.parent[i as usize] == objects[0])
        .map(|i| (ir.names.get(ir.name[i as usize]).to_string(), ir.nidx[i as usize], ir.kind[i as usize])).collect()
}

#[test]
fn documents_are_held_a_value_per_member_named_apart() {
    let none = u64::MAX;
    let kids = held(r#"{"gaps": 1, "json": 2, "a": 3, "a": 4}"#);
    let values: Vec<(String, u64)> = kids.iter().filter(|k| k.2 == VALUE).map(|k| (k.0.clone(), k.1)).collect();
    assert_eq!(values, [("gaps~".into(), 0), ("json~".into(), 0), ("a".into(), none), ("a~".into(), 1)]);
    assert!(kids.iter().any(|k| k.2 == GAP && k.0 == "gaps/"));
    assert!(held("{}").iter().all(|k| k.2 == GAP));
    // a document of many members holds each one
    let many = format!("{{{}}}", (0..5000).map(|i| format!("\"k{i}\":{i}")).collect::<Vec<_>>().join(","));
    let values: Vec<String> = held(&many).into_iter().filter(|k| k.2 == VALUE).map(|k| k.0).collect();
    assert_eq!(values, (0..5000).map(|i| format!("k{i}")).collect::<Vec<_>>());
}

/// A store's document is read within the caller's limits of its bytes and its depth (`json_bytes`,
/// `json_depth`; spec/zarrify.md §1.6
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>), past which it is
/// refused naming the limit; a document no caller's limit reaches (`Within::PLAIN`) is rejected past
/// the defaults, naming none; and one read again or refkv wrote of them (`Within::or_defaults`)
/// within levels never below the defaults' and any bytes, naming no limit.
#[test]
fn a_document_is_read_within_the_callers_limits() {
    let limits = |set: &[(&str, u64)]| Within::of(&Limits::new(set.iter().copied()).unwrap());
    let deep = format!("{}{}", "[".repeat(MAX_DEPTH + 1), "]".repeat(MAX_DEPTH + 1));
    // refkv's text of a document may be longer than the document: read again, its bytes unbounded
    let long = format!("[\"{}\"]", "a".repeat(MAX_DOCUMENT as usize));
    let cases: [(&str, Within, Result<(), Error>); 12] = [
        (&long, limits(&[]).or_defaults(), Ok(())),
        ("[[1]]", limits(&[]), Ok(())),
        ("[[1]]", limits(&[("json_depth", 2), ("json_bytes", 5)]), Ok(())),
        ("[[1]]", limits(&[("json_depth", 1)]), Err(Error::over("json_depth", "JSON nests more than 1 deep"))),
        ("[[1]]", limits(&[("json_depth", 1)]).deeper(), Ok(())),
        ("[[1]]", limits(&[("json_bytes", 4)]), Err(Error::over("json_bytes", "JSON document of 5 bytes exceeds 4"))),
        (&deep, limits(&[]), Err(Error::over("json_depth", format!("JSON nests more than {MAX_DEPTH} deep")))),
        (&deep, limits(&[("json_depth", 1 << 62)]), Ok(())),
        (&deep, Within::PLAIN, Err(Error::rejected(format!("JSON nests more than {MAX_DEPTH} deep")))),
        ("[[1]]", limits(&[("json_depth", 1), ("json_bytes", 1)]).or_defaults(), Ok(())),
        (&deep, limits(&[("json_depth", 1)]).or_defaults(), Err(Error::rejected(format!("JSON nests more than {MAX_DEPTH} deep")))),
        (&deep, limits(&[("json_depth", 1 << 62)]).or_defaults(), Ok(())),
    ];
    for (doc, within, want) in cases {
        assert_eq!(parse(doc.as_bytes(), &within).map(|_| ()), want, "{within:?}");
    }
}

/// A store's document that the store leaves out where it cannot be read is read within the
/// defaults whatever the caller's limits, past which it is rejected naming none (and so left out),
/// and within the caller's lower limits, past which it is refused naming the limit; read again, it
/// is read within the bounds as given.
#[test]
fn a_document_left_out_where_it_cannot_be_read_is_read_within_the_defaults() {
    let limits = |set: &[(&str, u64)]| Within::of(&Limits::new(set.iter().copied()).unwrap());
    let deep = format!("{}{}", "[".repeat(MAX_DEPTH + 1), "]".repeat(MAX_DEPTH + 1));
    let past = Err(Error::rejected(format!("JSON nests more than {MAX_DEPTH} deep")));
    let cases: [(&str, Within, Result<(), Error>); 7] = [
        ("[[1]]", limits(&[]), Ok(())),
        ("[[1]]", limits(&[("json_depth", 1 << 62), ("json_bytes", 1 << 62)]), Ok(())),
        // read again (`Within::or_defaults`), within the bounds as given
        (&deep, limits(&[("json_depth", 1 << 62)]).or_defaults(), Ok(())),
        ("[[1]]", limits(&[("json_depth", 1)]), Err(Error::over("json_depth", "JSON nests more than 1 deep"))),
        ("[[1]]", limits(&[("json_bytes", 4)]), Err(Error::over("json_bytes", "JSON document of 5 bytes exceeds 4"))),
        (&deep, limits(&[]), past.clone()),
        (&deep, limits(&[("json_depth", 1 << 62)]), past),
    ];
    for (doc, within, want) in cases {
        assert_eq!(parse_omissible(doc.as_bytes(), &within).map(|_| ()), want, "{within:?}");
    }
}

/// A store's document's error names the document, a budget's inside its words (`budget: <key>:
/// <what> (limit "<name>")`).
#[test]
fn a_documents_error_names_it() {
    let cases = [
        (Error::over("json_depth", "JSON nests more than 1 deep"), r#"budget: k: JSON nests more than 1 deep (limit "json_depth")"#),
        (Error::rejected("invalid JSON: extra data at byte 3"), "k: invalid JSON: extra data at byte 3"),
    ];
    for (e, named) in cases {
        let limit = e.limit();
        let got = keyed(e, "k");
        assert_eq!((got.to_string().as_str(), got.limit()), (named, limit));
    }
}

/// A document nested far deeper than the default limit reads, in each store format that reads
/// documents, once the caller raises `json_depth`: its value is copied into the output as written,
/// and the description is written, on a thread whose stack is small.
#[test]
fn a_deeply_nested_document_reads_with_its_depth_limit_raised() {
    common::on_small_stack(|| {
        let n = 5_000;
        let deep = format!("{}1{}", "[".repeat(n), "]".repeat(n));
        let stores: [(StoreFormat, Vec<(&str, String)>); 3] = [
            (StoreFormat::Zarr2, vec![(".zgroup", r#"{"zarr_format": 2}"#.into()), (".zattrs", format!(r#"{{"a": {deep}}}"#))]),
            (StoreFormat::Zarr3, vec![("zarr.json", format!(r#"{{"zarr_format": 3, "node_type": "group", "attributes": {{"a": {deep}}}}}"#))]),
            (StoreFormat::N5, vec![("attributes.json", format!(r#"{{"n5": "4.0.0", "a": {deep}}}"#))]),
        ];
        for (format, docs) in stores {
            let files: BTreeMap<String, Vec<u8>> = docs.into_iter().map(|(k, v)| (k.to_string(), v.into_bytes())).collect();
            let (out, description) = common::store_read(format, &files, &[("json_depth", 1 << 62)]).unwrap_or_else(|e| panic!("{format:?}: {e}"));
            assert!(common::entry_text(&out, "zarr.json").contains(&format!(r#""a":{deep}"#)), "{format:?}");
            assert!(!description.is_empty());
            let refused = common::store_read(format, &files, &[]).err();
            assert_eq!(refused.and_then(|e| e.limit()), Some("json_depth"), "{format:?}");
        }
    });
}

/// A deeply nested value is copied, compared, written and dropped, on a thread whose stack is small.
#[test]
fn a_deeply_nested_value_drops() {
    common::on_small_stack(|| {
        let n = 5_000;
        let text = format!("{}1{}", "[{\"a\":".repeat(n), "}]".repeat(n));
        let doc = parse(text.as_bytes(), &Within::of(&Limits::new([("json_depth", 1 << 62)]).unwrap())).unwrap();
        let copy = doc.value.clone();
        assert!(copy == doc.value);
        assert_eq!(copy.text(), text);
        drop(copy);
        drop(doc);
    });
}
