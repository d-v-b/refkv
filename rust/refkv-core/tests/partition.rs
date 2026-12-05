//! The IR of every file fixture is valid and partitions its source: it passes `check`, its root
//! is a struct named "" spanning the source, and its leaves rebuild the file byte for byte; its
//! output references the file. And one test per way `check` rejects an IR whose runs or derived
//! spaces break the rules.

mod common;

use refkv_core::ir::check::check;
use refkv_core::error::Error;
use refkv_core::ir::transform::Transform;
use refkv_core::ir::{Form, Ir, NO_INDEX, STRUCT};
use refkv_core::run::{Format, Run};

/// Every file profile's fixtures (the registry's, formats/<name>/profile.json: its fixture directory,
/// the files of its suffixes), with its format.
fn fixtures() -> Vec<(Format, std::path::PathBuf)> {
    let mut v = Vec::new();
    for e in refkv_core::out::registry().iter().filter(|e| e["kind"] == "file") {
        let name = e["name"].as_str().unwrap();
        let f = Format::from_name(name).unwrap_or_else(|| panic!("{name}: no parser"));
        if f.store_run() {
            continue; // a file input read as a store run (VSI): tests/vsi.rs checks its IR
        }
        let suffixes: Vec<&str> = e["suffixes"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
        let mut ps: Vec<_> = std::fs::read_dir(common::fixtures_dir(name)).unwrap().map(|e| e.unwrap().path())
            .filter(|p| p.is_file() && suffixes.iter().any(|s| p.to_string_lossy().ends_with(s))).collect();
        ps.sort();
        v.extend(ps.into_iter().map(|p| (f, p)));
    }
    v
}

/// Every fixture a parser accepts has a valid IR whose root is a struct named "", with no name
/// index, in space 0, spanning the source (design/IR.md §1
/// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#1-elements>), and whose leaves
/// rebuild the source byte for byte; the output projected from it references the whole file.
#[test]
fn every_fixture_s_ir_is_valid_and_its_leaves_rebuild_the_source() {
    let mut parsed = 0;
    for (f, p) in fixtures() {
        let data = std::fs::read(&p).unwrap();
        // a fixture the parser rejects, or one that names siblings, has no file run's IR
        let Ok(run) = ran(f, &data) else { continue };
        let Ok((ir, _)) = run.parsed() else { continue };
        let ir = ir.as_ref();
        parsed += 1;
        check(ir).unwrap_or_else(|e| panic!("{p:?}: {e}"));
        assert_eq!((ir.kind[0], ir.name_of(0), ir.nidx[0], ir.space[0]), (STRUCT, String::new(), NO_INDEX, 0), "{p:?}");
        assert_eq!((ir.start[0], ir.len[0]), (0, data.len() as u64), "{p:?}");
        assert!(common::rebuilt(ir, &data) == data, "{p:?}");
        let out = run.project("https://example.org/f", None, false, true).unwrap_or_else(|e| panic!("{p:?}: {e}"));
        common::assert_source_referenced(&out, ir, f.name());
    }
    assert!(parsed > 0, "no fixture was parsed");
}

/// The run of `format` over `data`, done, or the rejection.
fn ran(format: Format, data: &[u8]) -> refkv_core::error::Res<Run> {
    let mut r = Run::new(format, data.len() as u64, false, 4);
    while let Some(reqs) = r.poll()? {
        for (k, q) in reqs.iter().enumerate() {
            let parts = q.spans.iter().map(|&(a, b)| data[a as usize..b as usize].to_vec()).collect();
            r.complete(k, Some(parts), 0.0)?;
        }
    }
    Ok(r)
}

/// An IR a parser built has every descendant of a derived element: one that has none leaves the
/// derived bytes claimed by no element.
#[test]
fn an_ir_whose_derived_element_has_no_descendants_is_invalid() {
    let mut ir = Ir::new(10);
    ir.derived(0, "z", 0, (0, 10), &Form::Derived { transform: Transform::Gzip, skip: None, prefix: None, size: Some(8) }).unwrap();
    assert!(check(&ir).unwrap_err().to_string().starts_with("derived bytes [0, 8) of element 1"));
}

/// A 20-byte source whose struct `s/0`, at `[0, 10)`, is a run of two members 10 bytes apart,
/// with what `fill` adds.
fn run_of(fill: impl Fn(&mut Ir, u32)) -> Ir {
    let mut ir = Ir::new(20);
    ir.budget = None;
    let s = ir.struct_(0, "s/", 0, 0, Some((0, 10))).unwrap();
    ir.runs.push((s, 2, 10));
    fill(&mut ir, s);
    ir.build_children();
    ir
}

/// A run's members are copies of member 0 (design/IR.md §1
/// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#1-elements>), so it holds no
/// derived element.
#[test]
fn an_ir_whose_run_holds_a_derived_element_is_invalid() {
    let ir = run_of(|ir, s| {
        ir.derived(s, "z", 0, (0, 10), &Form::derived(Transform::Gzip)).unwrap();
    });
    assert_eq!(check(&ir).unwrap_err(), Error::rejected("the run at row 1 holds a derived element (row 2)"));
}

/// A run holds no alias.
#[test]
fn an_ir_whose_run_holds_an_alias_is_invalid() {
    let ir = run_of(|ir, s| {
        ir.alias(s, "a", NO_INDEX, 0).unwrap();
    });
    assert_eq!(check(&ir).unwrap_err(), Error::rejected("the run at row 1 holds an alias (row 2)"));
}

/// A run holds no element in a derived space.
#[test]
fn an_ir_whose_run_holds_an_element_in_a_derived_space_is_invalid() {
    let mut ir = Ir::new(20);
    ir.budget = None;
    let z = ir.derived(0, "z", 0, (0, 20), &Form::Derived { transform: Transform::Gzip, skip: None, prefix: None, size: Some(8) }).unwrap();
    let v = ir.value(z, "v/", 0, "u4", z, (0, 4), None).unwrap();
    ir.runs.push((v, 2, 4));
    ir.build_children();
    assert_eq!(check(&ir).unwrap_err(), Error::rejected("the run at row 2 holds an element in a derived space (row 2)"));
}

/// The limit on rows counts those outside derived spaces, every run expanded: an IR of
/// `2^20 + 1` structs in a derived space and a run that brings the rows outside it to
/// `N = 2^22` passes `check`, and one more member of the run is past the limit.
#[test]
fn an_ir_past_the_budget_only_by_its_derived_rows_is_valid() {
    let mut ir = Ir::new(0);
    ir.budget = None;
    let z = ir.add(refkv_core::ir::DERIVED, 0, "z", NO_INDEX, "", 0, None).unwrap();
    for k in 0..(1u64 << 20) + 1 {
        ir.struct_(z, "d/", k, z, None).unwrap();
    }
    let s = ir.struct_(0, "s/", 0, 0, None).unwrap();
    ir.runs.push((s, (1 << 22) - 2, 0));
    ir.build_children();
    check(&ir).unwrap();
    ir.runs[0].1 += 1;
    assert_eq!(check(&ir).unwrap_err(), Error::over("records", "more than 4194304 IR records, every run expanded"));
}
