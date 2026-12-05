//! The store run (src/run/store.rs): a store parser's batches of object reads, as requests (one
//! per object, its ranges merged into spans), the bytes fed back, the held objects' bytes
//! kept; one test of a run, and one per error.

use serde_json::{json, Value as J};
use refkv_core::ir::{Ir, Res, NO_INDEX};
use refkv_core::error::Error;
use refkv_core::parse::store::{StoreParser, StoreStep};
use refkv_core::run::store::{ObjectRequest, StoreFormat, StoreRun};

/// A parser that asks for `batches` in turn, then holds the objects `hold` (one value each).
struct Asks {
    ir: Option<Ir>,
    objects: Vec<u32>,
    batches: Vec<Vec<(usize, u64, u64)>>,
    hold: Vec<usize>,
    fed: Vec<(usize, u64, Vec<u8>)>,
    folders: Vec<String>,
}

/// What `Asks` was fed, and the folders it was told, as its description.
#[derive(serde::Serialize)]
struct Fed {
    fed: Vec<serde_json::Value>,
    folders: Vec<String>,
}

impl refkv_core::parsed::Description for Fed {}

impl StoreParser for Asks {
    fn limits(&mut self, _: &refkv_core::limits::Limits) -> refkv_core::error::Res<()> { Ok(()) }
    fn step(&mut self) -> Res<StoreStep> {
        Ok(if self.batches.is_empty() { StoreStep::Done } else { StoreStep::Read(self.batches.remove(0)) })
    }
    fn feed(&mut self, object: usize, offset: u64, data: &[u8]) {
        self.fed.push((object, offset, data.to_vec()));
    }
    fn folders(&mut self, folders: &[String]) {
        self.folders = folders.to_vec();
    }
    fn finish(self: Box<Self>) -> Res<(Ir, Box<dyn refkv_core::parsed::AnyDescription>)> {
        let mut ir = self.ir.unwrap();
        for &k in &self.hold {
            let o = self.objects[k];
            let n = ir.len[o as usize];
            ir.value(o, "v", NO_INDEX, &format!("bytes[{n}]"), 0, (0, n), None)?;
        }
        refkv_core::ir::check::finish(&mut ir)?;
        Ok((ir, Box::new(Fed { fed: self.fed.iter().map(|f| json!([f.0, f.1, f.2])).collect(), folders: self.folders })))
    }
}

fn keys() -> Vec<(String, u64)> {
    vec![("a/.zarray".into(), 10), ("a/0".into(), 100_000), ("b".into(), 3)]
}

fn bytes(k: usize) -> Vec<u8> {
    (0..keys()[k].1).map(|i| (i % 251) as u8 + k as u8).collect()
}

fn run(batches: Vec<Vec<(usize, u64, u64)>>, hold: Vec<usize>) -> refkv_core::error::Res<StoreRun> {
    StoreRun::with(StoreFormat::Zarr2, keys(), 4, &|ir, objects, _| {
        Ok(Box::new(Asks { ir: Some(ir), objects, batches: batches.clone(), hold: hold.clone(), fed: Vec::new(), folders: Vec::new() }))
    })
}

fn drive(r: &mut StoreRun) -> Res<Vec<Vec<ObjectRequest>>> {
    let mut seen = Vec::new();
    while let Some(reqs) = r.poll()? {
        for (k, q) in reqs.iter().enumerate() {
            let b = bytes(q.object);
            r.complete(k, q.spans.iter().map(|&(a, e)| b[a as usize..e as usize].to_vec()).collect())?;
        }
        seen.push(reqs);
    }
    Ok(seen)
}

#[test]
fn a_store_runs_request_holds_at_most_16_spans() {
    // 20 ranges of one object, each 5000 bytes from the next, too far apart to merge: two requests,
    // of 16 spans and 4, whatever the run's concurrency
    let ranges: Vec<(usize, u64, u64)> = (0..20).map(|k| (1, k * 5000, 8)).collect();
    let mut r = run(vec![ranges], vec![]).unwrap();
    let seen = drive(&mut r).unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].iter().map(|q| q.spans.len()).collect::<Vec<_>>(), vec![16, 4]);
}

#[test]
fn a_store_run_reads_each_batch_as_one_request_per_object() {
    // a batch of two whole documents, then ranges of one object: near ones merged, far ones apart
    let mut r = run(vec![vec![(0, 0, 10), (2, 0, 3)], vec![(1, 0, 16), (1, 100, 16), (1, 90_000, 8)]], vec![0, 2]).unwrap();
    let seen = drive(&mut r).unwrap();
    assert_eq!(seen, vec![
        vec![ObjectRequest { object: 0, key: "a/.zarray".into(), spans: vec![(0, 10)] },
             ObjectRequest { object: 2, key: "b".into(), spans: vec![(0, 3)] }],
        vec![ObjectRequest { object: 1, key: "a/0".into(), spans: vec![(0, 116), (90_000, 90_008)] }],
    ]);
    let (ir, facts, stats, _) = r.finish().unwrap().into_json().unwrap();
    assert_eq!(stats, json!({"objects": 3, "batches": 2, "ranges": 5, "asked": 53, "requests": 3, "spans": 4,
                             "bytes": 137, "listed": 3}));
    let fed = facts["fed"].as_array().unwrap();
    assert_eq!(fed.len(), 5);
    assert_eq!(fed[3], json!([1, 100, bytes(1)[100..116]]));
    // the objects read whole and given children hold their bytes
    let objs = ir.sources().objects;
    let held: Vec<(String, Vec<u8>)> = objs.iter().filter_map(|&o| ir.value_bytes(o).map(|b| (ir.key(o), b.to_vec()))).collect();
    assert_eq!(held, vec![("a/.zarray".to_string(), bytes(0)), ("b".to_string(), bytes(2))]);
}

#[test]
fn a_batch_of_empty_ranges_alone_is_fed_without_a_request() {
    let mut r = run(vec![vec![(2, 0, 0), (0, 3, 0)], vec![(2, 0, 3)]], vec![]).unwrap();
    let seen = drive(&mut r).unwrap();
    assert_eq!(seen.iter().map(|b| b.len()).collect::<Vec<_>>(), vec![0, 1]);
    let (_, facts, _, _) = r.finish().unwrap().into_json().unwrap();
    assert_eq!(facts["fed"], json!([[2, 0, []], [0, 3, []], [2, 0, bytes(2)]]));
}

#[test]
fn a_batch_of_no_reads_is_refused() {
    let mut r = run(vec![vec![]], vec![]).unwrap();
    assert_eq!(r.poll().unwrap_err(), Error::internal("a batch of no reads"));
}

#[test]
fn a_read_outside_its_object_is_refused() {
    let mut r = run(vec![vec![(2, 1, 3)]], vec![]).unwrap();
    assert_eq!(r.poll().unwrap_err(), Error::rejected("b: a read of [1, 4) outside its 3 bytes"));
}

#[test]
fn a_read_of_no_listed_object_is_refused() {
    let mut r = run(vec![vec![(3, 0, 1)]], vec![]).unwrap();
    assert_eq!(r.poll().unwrap_err(), Error::internal("a read of object 3, which the listing has not"));
}

#[test]
fn bytes_other_than_the_spans_asked_are_refused() {
    let mut r = run(vec![vec![(0, 0, 10)]], vec![]).unwrap();
    r.poll().unwrap();
    assert_eq!(r.complete(0, vec![vec![0; 9]]).unwrap_err(), Error::Failed("a/.zarray: the bytes given are not those of the spans asked".into()));
}

#[test]
fn the_ignored_keys_reach_the_parser_and_the_facts() {
    // the folders, before the parser's first step; the recorded keys, in the order of their
    // UTF-8 bytes, in the facts the projection records them from
    let mut r = run(vec![vec![(2, 0, 3)]], vec![]).unwrap();
    r.ignore(vec!["z//".into(), "\u{e9}/.".into(), "a/../b".into()], vec!["d/".into()]).unwrap();
    drive(&mut r).unwrap();
    let (_, facts, _, _) = r.finish().unwrap().into_json().unwrap();
    assert_eq!(facts["folders"], json!(["d/"]));
    assert_eq!(facts["ignored"], json!(["a/../b", "z//", "\u{e9}/."]));
}

#[test]
fn ignored_keys_after_the_first_poll_are_refused() {
    let mut r = run(vec![vec![(2, 0, 3)]], vec![]).unwrap();
    r.poll().unwrap();
    assert!(r.ignore(vec!["a//b".into()], vec![]).unwrap_err().to_string().contains("after the first poll"));
}

#[test]
fn a_poll_before_the_batch_completed_is_refused() {
    let mut r = run(vec![vec![(0, 0, 10)]], vec![]).unwrap();
    r.poll().unwrap();
    assert_eq!(r.poll().unwrap_err(), Error::Internal("poll before every request of the batch completed".into()));
}

#[test]
fn a_held_object_not_read_whole_is_refused() {
    let mut r = run(vec![vec![(0, 0, 5)]], vec![0]).unwrap();
    drive(&mut r).unwrap();
    assert_eq!(r.finish().err().unwrap(), Error::internal("the held object \"a/.zarray\" was not read whole"));
}

#[test]
fn a_listing_the_ir_cannot_hold_is_refused() {
    let e = StoreRun::new(StoreFormat::Zarr2, vec![("a/./b".into(), 1)], 4).err().unwrap();
    assert_eq!(e, Error::rejected("key \"a/./b\" has an empty, . or .. segment"));
}

/// A store IR of the objects `a` (4 bytes) and `e` (empty).
fn two_objects() -> Ir {
    let mut ir = Ir::new_store();
    ir.listing(&[("a".to_string(), 4), ("e".to_string(), 0)]).unwrap();
    refkv_core::ir::check::finish(&mut ir).unwrap();
    ir
}

/// `refkv_source`'s source metadata, under `profile`, of `out`.
fn recorded(out: &refkv_core::out::Out, profile: &str) -> J {
    let e = out.entries.iter().find(|e| e.0 == "refkv_source/zarr.json").expect("no refkv_source/zarr.json");
    serde_json::from_slice::<J>(&e.1).unwrap()["attributes"]["refkv_zarrified"][profile].clone()
}

/// The source's bytes of a store IR (`source::write`): each object that is not empty, which no
/// other entry references whole, under `refkv_source/objects/`; and on `refkv_source`, whatever
/// the profile, the description's empty directories, the empty objects' keys and the description's
/// ignored keys, in byte order. Nothing is recorded when there is nothing to record.
#[test]
fn the_source_s_objects_and_unreferenced_keys_are_recorded_under_any_profile() {
    let ir = two_objects();
    for profile in ["zarr2", "n5", "tiff"] {
        let mut out = refkv_core::out::Out::new("https://example.org/s/");
        refkv_core::project::source::write(&mut out, &ir, &refkv_core::parsed::Unlisted { empty_dirs: vec!["d/".into()], ignored: vec!["z".into(), "b".into()] }, profile).unwrap();
        assert_eq!(out.refs, vec![("refkv_source/objects/a".to_string(), vec![refkv_core::out::Part::Obj("a".into(), 0, 4)])]);
        let own = recorded(&out, profile);
        assert_eq!((&own["empty_dirs"], &own["empty"], &own["ignored"]), (&json!(["d/"]), &json!(["e"]), &json!(["b", "z"])), "{profile}");
    }
    // an object another entry references whole has no reference of its own
    let mut out = refkv_core::out::Out::new("https://example.org/s/");
    out.refs("a", vec![refkv_core::out::Part::Obj("a".into(), 0, 4)]);
    refkv_core::project::source::write(&mut out, &ir, &Default::default(), "zarr2").unwrap();
    assert_eq!(out.refs.len(), 1);
    assert_eq!(recorded(&out, "zarr2"), json!({"empty": ["e"]}));
    // a store of no empty object, and a description of no keys: no refkv_source/zarr.json
    let mut ir = Ir::new_store();
    ir.listing(&[("a".to_string(), 4)]).unwrap();
    refkv_core::ir::check::finish(&mut ir).unwrap();
    let mut out = refkv_core::out::Out::new("https://example.org/s/");
    refkv_core::project::source::write(&mut out, &ir, &Default::default(), "zarr2").unwrap();
    assert!(out.entries.is_empty());
}

/// An object whose key under `refkv_source/objects/` another entry holds with other bytes is a
/// clash, which sealing refuses: two references at one key.
#[test]
fn an_object_whose_key_is_taken_is_a_clash() {
    let mut out = refkv_core::out::Out::new("https://example.org/s/");
    out.refs("refkv_source/objects/a", vec![refkv_core::out::Part::Obj("a".into(), 0, 2)]);
    refkv_core::project::source::write(&mut out, &two_objects(), &Default::default(), "zarr2").unwrap();
    assert_eq!(out.clash(), Some(("refkv_source/objects/a", "written twice")));
}

/// A member `refkv_source`'s source metadata already has, from the projection, is refused rather
/// than overwritten.
#[test]
fn a_member_refkv_source_already_has_is_refused() {
    let mut out = refkv_core::out::Out::new("https://example.org/s/");
    let doc = json!({"zarr_format": 3, "node_type": "group", "attributes": {"refkv_zarrified": {"zarr2": {"empty": ["x"]}}}});
    out.json("refkv_source/zarr.json", &doc);
    let e = refkv_core::project::source::write(&mut out, &two_objects(), &Default::default(), "zarr2").unwrap_err();
    assert_eq!(e, Error::internal("refkv_source/zarr.json already has the member empty"));
}
