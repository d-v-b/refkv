//! The registered layouts (src/layouts/mod.rs): refkv's convention at the hierarchy's root, and the
//! registry's layouts written beside it, of the parses they admit, as an output's `layouts` names
//! them (conventions §9 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>).

mod common;

use refkv_core::error::Error;
use refkv_core::layouts::{self, Layout, Options, Parse, Refkv, Source};
use refkv_core::out::Out;
use refkv_core::run::{run_finished, Finished, Format};
use serde_json::{json, Value as J};

fn finished(format: Format, fixture: &str) -> Finished {
    run_finished(format, &std::fs::read(common::fixture(fixture)).unwrap()).unwrap()
}

fn parse(f: &Finished) -> Parse<'_> {
    Parse { source: Source::File(f.format), ir: &f.ir, description: &*f.description }
}

fn doc(out: &Out, key: &str) -> J {
    serde_json::from_slice(&out.entries.iter().find(|e| e.0 == key).unwrap().1).unwrap()
}

/// The keys under `prefix`, of entries and references, without it, in order.
fn under(out: &Out, prefix: &str) -> Vec<String> {
    let keys = out.entries.iter().map(|e| &e.0).chain(out.refs.iter().map(|r| &r.0));
    keys.filter_map(|k| k.strip_prefix(prefix).map(str::to_string)).collect()
}

/// MRC's dataset is written beside the image when `layouts` names it or is None, its chunks the
/// image's, and the root and the summary declare it; it is left out when `layouts` does not name
/// it, and of a parse it does not admit (another format's) whatever `layouts` names.
#[test]
fn the_layouts_beside_the_image_are_those_named_that_admit_the_parse() {
    let mrc = finished(Format::Mrc, "mrc/mrc_chunk_sections.mrc");
    let npy = finished(Format::Npy, "npy/npy_c_float64.npy");
    let dataset = vec!["dataset".to_string()];
    let none: Vec<String> = Vec::new();
    // (parse, layouts, whether the dataset is written)
    let cases: [(&Finished, Option<&[String]>, bool); 5] =
        [(&mrc, None, true), (&mrc, Some(&dataset), true), (&mrc, Some(&none), false), (&npy, None, false), (&npy, Some(&dataset), false)];
    for (k, &(f, selected, written)) in cases.iter().enumerate() {
        let options = Options { url: "u", copied: &f.copied, chunking: Default::default() };
        let out = layouts::write(&parse(f), &options, selected).unwrap();
        let root = doc(&out, "zarr.json");
        let declared = &root["attributes"]["refkv_zarrified"]["layouts"];
        if written {
            assert_eq!(*declared, json!({"dataset": "dataset"}), "case {k}");
            assert_eq!(out.summary["layouts"], json!(["dataset"]), "case {k}");
            assert_eq!(doc(&out, "dataset/zarr.json")["attributes"]["refkv_zarrified"]["profile"], "mrc-dataset", "case {k}");
            assert!(!under(&out, "0/c/").is_empty(), "case {k}");
            assert_eq!(under(&out, "dataset/data/c/"), under(&out, "0/c/"), "case {k}");
            for (key, parts) in &out.refs {
                if let Some(c) = key.strip_prefix("dataset/data/c/") {
                    assert_eq!(Some(parts.as_slice()), out.reference(&format!("0/c/{c}")), "case {k}: {key}");
                }
            }
        } else {
            assert!(declared.is_null(), "case {k}");
            assert!(under(&out, "dataset/").is_empty(), "case {k}");
            assert!(out.summary.get("layouts").is_none_or(|l| *l == json!([])), "case {k}");
        }
    }
}

#[test]
fn refkv_s_convention_refuses_to_write_into_a_hierarchy() {
    let f = finished(Format::Npy, "npy/npy_c_float64.npy");
    let options = Options { url: "u", copied: &f.copied, chunking: Default::default() };
    assert_eq!(Refkv.write(&parse(&f), &options, Some(Out::new("u"))).err(),
               Some(Error::internal("refkv's convention writes the hierarchy's root")));
}

#[test]
fn the_mrc_dataset_refuses_to_write_without_the_image() {
    let f = finished(Format::Mrc, "mrc/mrc_chunk_sections.mrc");
    let options = Options { url: "u", copied: &f.copied, chunking: Default::default() };
    assert_eq!(refkv_core::formats::mrc_dataset::Layout.write(&parse(&f), &options, None).err(),
               Some(Error::internal("the MRC dataset is written beside the image")));
}

#[test]
fn the_mrc_dataset_does_not_admit_another_formats_parse() {
    let f = finished(Format::Npy, "npy/npy_c_float64.npy");
    assert!(refkv_core::formats::mrc_dataset::Layout.admit(&parse(&f), &Default::default()).is_err());
}

#[test]
fn an_entry_spliced_in_at_a_key_the_output_has_is_refused() {
    let mut out = Out::new("u");
    out.bytes("a", vec![1]);
    out.bytes("b", vec![2]);
    assert_eq!(out.splice_entries(|k, _| if k == "a" { vec![("b".into(), vec![3])] } else { Vec::new() }).err(),
               Some(Error::internal("an entry spliced in at a key the output has")));
}

#[test]
fn a_reference_spliced_in_at_a_key_the_output_has_is_refused() {
    let mut out = Out::new("u");
    out.refs("a", Vec::new());
    out.refs("b", Vec::new());
    assert_eq!(out.splice_refs(|k, _| if k == "a" { vec![("b".into(), Vec::new())] } else { Vec::new() }).err(),
               Some(Error::internal("a reference spliced in at a key the output has")));
}
