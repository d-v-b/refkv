//! The expression language and the role checker of the TIFF and CZI schemas: one
//! test over valid combinations, and one test per error.

use std::collections::HashMap;
use refkv_core::expr::{self, Env, V};
use refkv_core::rules::{self, Bound, Rules};

/// The rules of `text`, a source model of the profile `t`, at its own limits.
fn bound(text: &str) -> Result<Bound, refkv_core::error::Error> {
    let r: &'static Rules = Box::leak(Box::new(Rules::new("t", text)?));
    Ok(r.bind(&refkv_core::limits::Limits::default()))
}

fn ev(s: &str, env: &Env) -> V {
    expr::eval(&expr::parse(s).unwrap(), env)
}

#[test]
fn expressions_evaluate() {
    let mut env: Env = HashMap::new();
    env.insert("bits".into(), V::List(vec![V::Num(8.0), V::Num(8.0), V::Num(8.0)]));
    env.insert("mixed".into(), V::List(vec![V::Num(8.0), V::Num(16.0)]));
    env.insert("name".into(), V::Str("II".into()));
    env.insert("table".into(), V::from_json(&serde_json::json!({"7": {"kind": "a"}, "x": [1, 2]})));
    let cases: [(&str, V); 18] = [
        ("in(3, [1, 3, 4])", V::Bool(true)),
        ("in(2, [1, 3, 4])", V::Bool(false)),
        ("in(name, ['II', 'MM'])", V::Bool(true)),
        ("name == 'II'", V::Bool(true)),
        ("name != 'MM'", V::Bool(true)),
        ("missing == 'II'", V::Bool(false)),
        ("missing != 'II'", V::Bool(false)),
        ("distinct(bits)", V::Num(1.0)),
        ("distinct(mixed)", V::Num(2.0)),
        ("first(mixed)", V::Num(8.0)),
        ("first(missing)", V::Absent),
        ("at(table, 7).kind", V::Absent), // a path after a call is not part of the grammar's primaries
        ("min(mixed) + max(3, 9)", V::Num(17.0)),
        ("present(missing) || present(name)", V::Bool(true)),
        ("[1, 1] == [1, 1]", V::Bool(true)),
        ("true && !false", V::Bool(true)),
        ("len(at(table, 'x'))", V::Num(2.0)),
        ("missing ?? 4", V::Num(4.0)),
    ];
    for (s, want) in cases {
        if s.starts_with("at(table, 7).") {
            assert!(expr::parse(s).is_err(), "{s}");
            continue;
        }
        assert_eq!(ev(s, &env), want, "{s}");
    }
}

#[test]
fn an_unterminated_string_is_an_error() {
    assert!(expr::parse("name == 'II").is_err());
}

#[test]
fn an_unclosed_list_is_an_error() {
    assert!(expr::parse("in(1, [1, 2)").is_err());
}

#[test]
fn trailing_tokens_are_an_error() {
    assert!(expr::parse("1 2").is_err());
}

const SCHEMA: &str = r#"{
  "limits": {"max": 10, "max_n": 99},
  "budgets": {"max_n": "the things"},
  "tables": {"kinds": {"a": [1, 2]}},
  "roles": {
    "thing": {
      "derive": {"allowed": "at(kinds, kind)", "twice": "n * 2"},
      "constraints": [
        {"require": "n <= max_n", "message": "{n} things, more than {max_n}", "kind": "budget", "limit": "max_n"},
        {"require": "in(type, allowed)", "message": "type {type} is not {kind}"},
        {"require": "twice <= max", "message": "{n} is more than half of {max}"}
      ]
    }
  }
}"#;

#[test]
fn roles_derive_then_check_in_order() {
    let r = bound(SCHEMA).unwrap();
    let cases = [
        (1.0, 5.0, Ok(())),
        (3.0, 5.0, Err(refkv_core::error::Error::rejected("type 3 is not a"))),
        (2.0, 6.0, Err(refkv_core::error::Error::rejected("6 is more than half of 10"))),
        (3.0, 6.0, Err(refkv_core::error::Error::rejected("type 3 is not a"))), // the first constraint that fails
        // a limit's constraint (`"kind": "budget"`) rejects with a budget naming its limit
        (1.0, -100.0, Ok(())),
        (1.0, 100.0, Err(refkv_core::error::Error::over("t.max_n", "100 things, more than 99"))),
    ];
    for (t, n, want) in cases {
        let mut env = rules::env([("type", rules::num(t)), ("n", rules::num(n)), ("kind", rules::text("a"))]);
        assert_eq!(r.check("thing", &mut env), want);
    }
    assert_eq!(r.limit("max"), 10.0);
}

#[test]
fn an_unknown_role_is_an_error() {
    let r = bound(SCHEMA).unwrap();
    assert!(r.check("other", &mut rules::Vars::default()).is_err());
}

#[test]
fn a_constraint_without_a_message_is_an_error() {
    assert!(bound(r#"{"roles": {"x": {"constraints": [{"require": "true"}]}}}"#).is_err());
}

#[test]
fn a_bad_expression_is_an_error() {
    assert!(bound(r#"{"roles": {"x": {"constraints": [{"require": "1 +", "message": "m"}]}}}"#).is_err());
}

#[test]
fn a_given_named_as_a_limit_is_an_error() {
    // an absent given would read the limit, and pass a constraint it should fail
    let e = bound(r#"{"limits": {"n": 3}, "roles": {"x": {"given": {"n": ""}, "constraints": [{"require": "n == 3", "message": "m"}]}}}"#).err().unwrap();
    assert!(e.to_string().contains("shadows"), "{e}");
}

#[test]
fn a_derived_name_of_a_limit_is_an_error() {
    let e = bound(r#"{"limits": {"n": 3}, "roles": {"x": {"derive": {"n": "1"}, "constraints": [{"require": "n == 3", "message": "m"}]}}}"#).err().unwrap();
    assert!(e.to_string().contains("derived n shadows"), "{e}");
}

#[test]
fn the_tiff_czi_and_ims_schemas_are_valid() {
    let (t, c, i) = (rules::of("tiff"), rules::of("czi"), rules::defaults("ims"));
    assert!(t.has_role("field") && t.has_role("tile") && c.has_role("entry") && c.has_role("extent"));
    assert!(i.has_role("imaris") && i.has_role("image") && i.has_role("datatype") && i.limit_u64("max_levels") == 64);
}

#[test]
fn kind_and_int_read_json_values() {
    let mut env: Env = HashMap::new();
    env.insert("mixed".into(), V::List(vec![V::Num(8.0), V::Num(16.0)]));
    env.insert("flag".into(), V::Bool(true));
    env.insert("none".into(), V::List(vec![]));
    env.insert("table".into(), V::from_json(&serde_json::json!({"x": 1})));
    env.insert("name".into(), V::Str("II".into()));
    let cases: [(&str, V); 17] = [
        ("kind(mixed)", V::Str("list".into())),
        ("kind(name)", V::Str("string".into())),
        ("kind(table)", V::Str("object".into())),
        ("kind(flag)", V::Str("bool".into())),
        ("kind(3)", V::Str("number".into())),
        ("kind(missing)", V::Str("absent".into())),
        ("int(8, 8, 16)", V::Bool(true)),
        ("int(mixed, 8, 16)", V::Bool(false)), // a list is not a number, whatever its items
        ("int(2.5, 0, 9)", V::Bool(false)),
        ("int(flag, 0, 9)", V::Bool(false)), // a boolean is not a number
        ("int(missing, 0, 9)", V::Bool(false)),
        ("int(9007199254740992)", V::Bool(false)),
        ("ints(mixed, 8, 16)", V::Bool(true)),
        ("ints(mixed, 9, 16)", V::Bool(false)),
        ("ints(none, 0, 9)", V::Bool(true)), // no item to fail: a list's kind and length are checked apart
        ("ints(8, 8, 16)", V::Bool(false)),  // a number is not a list
        ("ints(missing, 0, 9)", V::Bool(false)),
    ];
    for (s, want) in cases {
        assert_eq!(ev(s, &env), want, "{s}");
    }
}

#[test]
fn the_n5_schema_is_valid() {
    let n = refkv_core::formats::n5::schema();
    assert!(n.has_role("candidate") && n.has_role("document") && n.has_role("dataset"));
}

/// A table's `about` describes it and names no entry, in every schema (`Rules::new` reads them
/// all): `Rules::entry` and `Rules::entries` leave it out, and so do the tables the schema's
/// expressions see, so that a FITS `ZQUANTIZ = 'about'` or a NRRD type `about` is no entry.
#[test]
fn a_tables_about_is_no_entry() {
    let r = bound(r#"{"tables": {"t": {"about": "the table", "a": 1}},
        "roles": {"r": {"given": {"k": ""}, "derive": {"v": "at(t, k)"},
                        "constraints": [{"require": "present(v)", "message": "no entry {k}"}]}}}"#).unwrap();
    assert_eq!(r.entry("t", "a"), Some(&serde_json::json!(1)));
    assert_eq!(r.entry("t", "about"), None);
    assert_eq!(r.entries("t").map(|e| e.0.as_str()).collect::<Vec<_>>(), ["a"]);
    assert_eq!(r.check("r", rules::env([("k", rules::text("a"))])), Ok(()));
    assert_eq!(r.check("r", rules::env([("k", rules::text("about"))])), Err(refkv_core::error::Error::rejected("no entry about")));
}
