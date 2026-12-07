//! The checker of a source model schema made of roles (`src/formats/tiff/schema.json`,
//! `src/formats/czi/schema.json`). A role is a kind of thing a parser meets (an IFD read, a
//! directory entry, a level of an image): the schema names what the parser gives
//! for it (`given`), the quantities derived from that (`derive`), and the
//! constraints it must meet, each with the message a file that fails is rejected
//! with. The parser's code reads the binary layer and decides which role each
//! thing plays, in the order the format's profile does; the schema decides
//! whether it is valid. The schema's `limits` and `tables` are names every
//! expression can use.

use crate::error::Error;
use crate::limits::Limits;

use crate::expr::{self, E, Env, Layered, Scope, V};

/// What a parser gives for a role, and what the role derives: a few names, looked up
/// in order (cheaper than a map for the handful a role has).
#[derive(Default, Debug, Clone)]
pub struct Vars<'a>(pub Vec<(&'a str, V)>);

impl<'a> Vars<'a> {
    pub fn insert(&mut self, k: &'a str, v: V) {
        match self.0.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1 = v,
            None => self.0.push((k, v)),
        }
    }
}

impl Scope for Vars<'_> {
    fn lookup(&self, name: &str) -> V {
        self.0.iter().find(|x| x.0 == name).map(|x| x.1.clone()).unwrap_or(V::Absent)
    }
}
use serde_json::Value as J;
use std::borrow::BorrowMut;
use std::collections::HashMap;
use std::sync::OnceLock;

pub use crate::error::Res;

// The source models, src/formats/<m>/schema.json, by profile name (build.rs)
include!(concat!(env!("OUT_DIR"), "/schemas.rs"));

/// What a limit of a source model's `fixed` is, a limit no caller sets (spec/zarrify.md §1.10
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>): a bound the format's own
/// specification or its ecosystem sets, or a constant of the format (`spec`); a bound of refkv's
/// output (`output`); or a setting of how refkv reads or lays out its output that changes no
/// description (`design`).
pub const FIXED_KINDS: [&str; 3] = ["spec", "output", "design"];

struct Role {
    derive: Vec<(String, E)>,
    /// each constraint's expression, its message, and the limit it holds the input to, where it is
    /// a budget's (`"kind": "budget"`): its caller's name, `<profile>.<name>`
    constraints: Vec<(E, String, Option<&'static str>)>,
}

/// A profile's source model (src/formats/<m>/schema.json), parsed: its tables, roles and limits.
/// Its limits and its checks are a run's, bound to the caller's limits ([`Rules::bind`],
/// [`Bound`]): a `Rules` alone gives only what no caller sets (its tables and roles).
pub struct Rules {
    /// the source model as JSON, which only these rules read: a limit is read through them, the
    /// caller's value of a budget in place of the model's
    json: J,
    profile: &'static str,
    consts: Env,
    roles: HashMap<String, Role>,
    /// the limits a caller may set (`budgets`): each one's key of `limits`, its caller's name
    /// (`<profile>.<key>`) and what it bounds
    budgets: Vec<(String, &'static str, String)>,
}

/// The rules of the profile `name`'s source model (src/formats/<m>/schema.json), parsed once.
pub fn of(name: &str) -> &'static Rules {
    let i = SCHEMAS.iter().position(|(n, _)| *n == name).unwrap_or_else(|| panic!("the profile {name} has no source model"));
    nth(i)
}

fn nth(i: usize) -> &'static Rules {
    static S: [OnceLock<Rules>; SCHEMAS.len()] = [const { OnceLock::new() }; SCHEMAS.len()];
    let (name, text) = SCHEMAS[i];
    S[i].get_or_init(|| Rules::new(name, text).unwrap_or_else(|e| panic!("the {name} schema is not valid: {e}")))
}

/// The rules of the profile `name`'s source model, bound to the caller's `limits` ([`Rules::bind`]).
pub fn bound(name: &str, limits: &Limits) -> Bound {
    of(name).bind(limits)
}

/// The rules of the profile `name`'s source model at its own limits, for a parser before it is told
/// the caller's (`Parser::limits`), which binds them again ([`bound`]).
pub fn defaults(name: &str) -> Bound {
    of(name).bind(&Limits::default())
}

/// Each profile's source model, in the registry's order.
pub fn profiles() -> impl Iterator<Item = &'static Rules> {
    (0..SCHEMAS.len()).map(nth)
}

/// A value as a message shows it: integers without a fraction (an exact one, `V::Int`, as it is),
/// text as is.
pub fn show(v: &V) -> String {
    match v {
        V::Num(x) if x.fract() == 0.0 && x.abs() < 1e18 => format!("{}", *x as i64),
        V::Num(x) => format!("{x}"),
        V::Int(x) => x.to_string(),
        V::Str(s) => s.clone(),
        V::Bool(b) => b.to_string(),
        V::Absent => "none".into(),
        V::List(v) => crate::infra::deep::grow(|| format!("[{}]", v.iter().map(show).collect::<Vec<_>>().join(", "))),
        other => {
            let j = other.to_json();
            let text = crate::infra::deep::to_text(&j);
            crate::infra::deep::drop_json(j);
            text
        }
    }
}

/// `{name}` in a message, replaced by the value of `name` (a dotted `{a.b}`, by member `b` of
/// `a`): every model's constraint messages, the rules' and those a format checks itself (ND2's).
pub(crate) fn format<S: Scope>(msg: &str, scope: &S) -> String {
    let mut out = String::new();
    let mut rest = msg;
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}') else { break };
        out.push_str(&rest[..a]);
        let name = &rest[a + 1..a + b];
        let path: Vec<&str> = name.split('.').collect();
        let mut v = scope.lookup(path[0]);
        for k in &path[1..] {
            v = v.get(k);
        }
        out.push_str(&show(&v));
        rest = &rest[a + b + 1..];
    }
    out.push_str(rest);
    out
}

impl Rules {
    /// The source model `text` of the profile `profile`, or what is wrong with it. Its `budgets`
    /// name the limits a caller may set, each a key of its `limits` and what it bounds; a
    /// constraint of `"kind": "budget"` names the limit it holds the input to (`"limit"`), one of
    /// them. Its `fixed` names limits no caller sets, each a key of its `limits` that is no budget,
    /// with its kind, one of [`FIXED_KINDS`], and why (spec/zarrify.md §1.10
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>).
    pub fn new(profile: &'static str, text: &str) -> Res<Rules> {
        let json: J = serde_json::from_str(text).map_err(|e| Error::Internal(e.to_string()))?;
        let mut consts = Env::new();
        for section in ["limits", "tables"] {
            if let Some(J::Object(m)) = json.get(section) {
                for (k, v) in m {
                    // a table's `about` describes it and names no entry (`Rules::entry`)
                    let v = match v {
                        J::Object(t) if section == "tables" => J::Object(t.iter().filter(|e| e.0 != "about").map(|(a, b)| (a.clone(), b.clone())).collect()),
                        _ => v.clone(),
                    };
                    consts.insert(k.clone(), V::from_json(&v));
                }
            }
        }
        let mut budgets = Vec::new();
        match json.get("budgets") {
            None => {}
            Some(J::Object(m)) => {
                for (k, what) in m {
                    if !json["limits"].get(k).is_some_and(J::is_u64) {
                        return Err(Error::Internal(format!("the budget {k} is no whole number of the limits")));
                    }
                    let what = what.as_str().filter(|w| !w.is_empty()).ok_or_else(|| Error::Internal(format!("the budget {k} does not say what it bounds")))?;
                    // a name for each run's caller, kept as long as the rules are
                    let name: &'static str = Box::leak(format!("{profile}.{k}").into_boxed_str());
                    budgets.push((k.clone(), name, what.to_string()));
                }
            }
            Some(_) => return Err(Error::Internal("budgets is not an object".into())),
        }
        match json.get("fixed") {
            None => {}
            Some(J::Object(m)) => {
                for (k, f) in m {
                    if json.get("limits").and_then(|l| l.get(k)).is_none() {
                        return Err(Error::Internal(format!("the fixed limit {k} is no limit")));
                    }
                    if budgets.iter().any(|b| &b.0 == k) {
                        return Err(Error::Internal(format!("the limit {k} is both a budget and fixed")));
                    }
                    if !f.get("kind").and_then(J::as_str).is_some_and(|kind| FIXED_KINDS.contains(&kind)) {
                        return Err(Error::Internal(format!("the fixed limit {k}'s kind is not one of {}", FIXED_KINDS.join(", "))));
                    }
                    if !f.get("why").and_then(J::as_str).is_some_and(|w| !w.is_empty()) {
                        return Err(Error::Internal(format!("the fixed limit {k} does not say why it is fixed")));
                    }
                }
            }
            Some(_) => return Err(Error::Internal("fixed is not an object".into())),
        }
        let mut roles = HashMap::new();
        if let Some(J::Object(m)) = json.get("roles") {
            for (name, r) in m {
                let mut derive = Vec::new();
                if let Some(J::Object(d)) = r.get("derive") {
                    for (k, v) in d {
                        if consts.contains_key(k) {
                            return Err(Error::Internal(format!("{name}: the derived {k} shadows a limit or table")));
                        }
                        let s = v.as_str().ok_or_else(|| Error::Internal(format!("{name}: derive {k} is not text")))?;
                        derive.push((k.clone(), expr::parse(s).map_err(|e| Error::Internal(format!("{name}.{k}: {e}")))?));
                    }
                }
                // a given or derived name absent from an env reads the limit or table of its name
                // (`Layered`), so neither may share a name with one
                if let Some(J::Object(g)) = r.get("given") {
                    if let Some(k) = g.keys().find(|k| consts.contains_key(*k)) {
                        return Err(Error::Internal(format!("{name}: the given {k} shadows a limit or table")));
                    }
                }
                let mut constraints = Vec::new();
                for c in r.get("constraints").and_then(|c| c.as_array()).into_iter().flatten() {
                    let req = c["require"].as_str().ok_or_else(|| Error::Internal(format!("{name}: a constraint lacks require")))?;
                    let msg = c["message"].as_str().ok_or_else(|| Error::Internal(format!("{name}: a constraint lacks message")))?;
                    // a limit's constraint declares it (`"kind": "budget"`) and the limit, its
                    // message without the `budget: ` and the ` (limit "...")` its rejection, a
                    // `crate::error::Error::Budget`, puts around it
                    let limit = match (c.get("kind").and_then(J::as_str), c.get("limit")) {
                        (None, None) => None,
                        (Some("budget"), Some(J::String(k))) => match budgets.iter().find(|b| &b.0 == k) {
                            Some(b) => Some(b.1),
                            None => return Err(Error::Internal(format!("{name}: the constraint's limit {k} is no budget"))),
                        },
                        _ => return Err(Error::Internal(format!("{name}: a constraint's kind is not budget with the limit it names"))),
                    };
                    constraints.push((expr::parse(req).map_err(|e| Error::Internal(format!("{name}: {e}")))?, msg.to_string(), limit));
                }
                roles.insert(name.clone(), Role { derive, constraints });
            }
        }
        Ok(Rules { json, profile, consts, roles, budgets })
    }

    /// The profile whose source model these rules are.
    pub fn profile(&self) -> &'static str {
        self.profile
    }

    /// The limits a caller may set (the source model's `budgets`): each one's name,
    /// `<profile>.<name>`, and what it bounds.
    pub fn budgets(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.budgets.iter().map(|(_, name, what)| (*name, what.as_str()))
    }

    /// Whether the limit `key` of the model's `limits` is one of its `budgets`, which a caller sets.
    pub fn is_budget(&self, key: &str) -> bool {
        self.budgets.iter().any(|b| b.0 == key)
    }

    /// These rules, for a run whose caller set `limits`: a limit of theirs the caller set
    /// (`<profile>.<name>`) in place of its value, in what `Bound::limit` gives and in every
    /// expression `Bound::check` evaluates.
    pub fn bind(&'static self, limits: &Limits) -> Bound {
        let over = self.budgets.iter().filter_map(|(k, name, _)| limits.get(name).map(|v| (k.clone(), v))).collect();
        Bound { rules: self, over, limits: limits.clone() }
    }

    /// `Bound::check`, with the caller's values `over` of the model's budgets.
    fn check_over<'a>(&'a self, over: &[(String, u64)], role: &str, mut env: impl BorrowMut<Vars<'a>>) -> Res<()> {
        let env = env.borrow_mut();
        let r = self.roles.get(role).ok_or_else(|| Error::internal(format!("no role {role}")))?;
        let consts = Over(over, &self.consts);
        for (k, e) in &r.derive {
            let v = expr::eval(e, &Layered(&*env, &consts));
            env.insert(k.as_str(), v);
        }
        for (e, msg, limit) in &r.constraints {
            let scope = Layered(&*env, &consts);
            if !expr::eval(e, &scope).truthy() {
                let m = format(msg, &scope);
                return Err(match limit {
                    Some(limit) => Error::over(limit, m),
                    None => Error::Rejected(m),
                });
            }
        }
        Ok(())
    }

    /// These rules for a check that no caller's limit reaches, of a profile whose model names no
    /// budget: there is no limit of theirs a caller could set. A model that names one is a bug of
    /// the caller's, who binds the rules to the caller's limits instead ([`Rules::bind`]).
    pub fn without_budgets(&'static self) -> Bound {
        assert!(self.budgets.is_empty(), "the {} model names budgets: its rules are bound to the caller's limits", self.profile);
        self.bind(&Limits::default())
    }

    pub fn table(&self, name: &str) -> &J {
        &self.json["tables"][name]
    }

    /// The entry `key` of the table `name`: none for `about`, which describes the table and names
    /// no entry (and which the schema's expressions do not see either).
    pub fn entry(&self, name: &str, key: &str) -> Option<&J> {
        self.table(name).get(key).filter(|_| key != "about")
    }

    /// The entries of the table `name`, without its `about` (`Rules::entry`).
    pub fn entries(&self, name: &str) -> impl Iterator<Item = (&String, &J)> {
        self.table(name).as_object().into_iter().flatten().filter(|e| e.0 != "about")
    }

    pub fn has_role(&self, role: &str) -> bool {
        self.roles.contains_key(role)
    }
}

/// A run's rules: a profile's source model ([`Rules`]) and the limits its caller set
/// ([`Rules::bind`]). A parser holds one, bound again when it is told the caller's limits
/// (`Parser::limits`), and so does each plan and projection that reads a limit, bound with the
/// limits the parse kept (`crate::ir::Ir::limits`). It has no `Deref` to its `Rules`, which would
/// read a limit without the caller's value.
#[derive(Clone)]
pub struct Bound {
    rules: &'static Rules,
    /// each limit of the model's `budgets` the caller set: its key and value
    over: Vec<(String, u64)>,
    limits: Limits,
}

/// A source model's limits and tables under the caller's values of its budgets.
struct Over<'a>(&'a [(String, u64)], &'a Env);

impl Scope for Over<'_> {
    fn lookup(&self, name: &str) -> V {
        match self.0.iter().find(|o| o.0 == name) {
            // exactly, past 2^53 too (`expr::int`)
            Some(o) => int(o.1.into()),
            None => self.1.lookup(name),
        }
    }
}

impl Bound {
    /// The profile's limit `name` that no caller sets (not of the model's `budgets`), as binary64:
    /// the source model's (NaN for none). A budget's is read whole, [`Bound::limit_u64`], which a
    /// caller's value past 2^53 does not round: reading one here is a bug of the caller's, which
    /// stops the run in every build rather than read the model's value in place of the caller's.
    pub fn limit(&self, name: &str) -> f64 {
        assert!(!self.rules.is_budget(name), "the {} budget {name} is read by limit_u64", self.rules.profile);
        self.rules.json["limits"][name].as_f64().unwrap_or(f64::NAN)
    }

    /// The profile's limit `name`, a whole number, exactly: the caller's value where it is a budget
    /// the caller set (`<profile>.<name>`), else the source model's. A model with no such whole
    /// number is a bug of the caller's.
    pub fn limit_u64(&self, name: &str) -> u64 {
        match self.over.iter().find(|o| o.0 == name) {
            Some(o) => o.1,
            None => self.rules.json["limits"][name]
                .as_u64()
                .unwrap_or_else(|| panic!("the {} model has no whole-number limit {name}", self.rules.profile)),
        }
    }

    /// The budget error of the profile's budget `name` (`<profile>.<name>`), with the message
    /// `what` (`Error::over`): a parser's refusal of an input past the caller's value. A name of
    /// no budget is a bug of the caller's.
    pub fn over(&self, name: &str, what: impl std::fmt::Display) -> Error {
        match self.rules.budgets.iter().find(|b| b.0 == name) {
            Some(b) => Error::over(b.1, what),
            None => Error::internal(format!("the {} model has no budget {name}", self.rules.profile)),
        }
    }

    /// The profile's limit `name` as an expression reads it ([`Bound::check`]): the caller's value
    /// where it is a budget the caller set, exactly ([`int`]), else the source model's.
    pub fn limit_value(&self, name: &str) -> V {
        Over(&self.over, &self.rules.consts).lookup(name)
    }

    /// The caller's limits the rules are bound to, for a parser to pass to those it runs, and to
    /// read refkv's own limits by (`crate::limits::NAMES`).
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// The profile whose source model the rules are.
    pub fn profile(&self) -> &'static str {
        self.rules.profile
    }

    pub fn table(&self, name: &str) -> &J {
        self.rules.table(name)
    }

    /// `Rules::entry`.
    pub fn entry(&self, name: &str, key: &str) -> Option<&J> {
        self.rules.entry(name, key)
    }

    /// `Rules::entries`.
    pub fn entries(&self, name: &str) -> impl Iterator<Item = (&String, &J)> {
        self.rules.entries(name)
    }

    pub fn has_role(&self, role: &str) -> bool {
        self.rules.has_role(role)
    }

    /// Derives the role's quantities into `env`, then checks its constraints in
    /// order: the first that fails rejects, with its message, and a budget's names its limit
    /// (`Error::over`). Each expression reads a budget the caller set at the caller's value.
    /// The environment is given or lent (a parser's own, or one it reads the derived
    /// quantities of afterwards).
    pub fn check<'a>(&'a self, role: &str, env: impl BorrowMut<Vars<'a>>) -> Res<()> {
        self.rules.check_over(&self.over, role, env)
    }
}

/// What a parser gives for a role, from (name, value) pairs.
pub fn env<const N: usize>(pairs: [(&'static str, V); N]) -> Vars<'static> {
    Vars(pairs.into())
}

pub fn num(x: impl Into<f64>) -> V {
    V::Num(x.into())
}

/// The integer `x`, exactly, past 2^53 too (`expr::int`).
pub fn int(x: i128) -> V {
    expr::int(x)
}

pub fn flag(b: bool) -> V {
    V::Bool(b)
}

pub fn text(s: &str) -> V {
    V::Str(s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = r#"{
      "limits": {"max_n": 99, "max_sum": 10, "fixed": 4},
      "budgets": {"max_n": "the things", "max_sum": "the sum of two things"},
      "roles": {
        "thing": {
          "derive": {"room": "max_sum - n"},
          "constraints": [
            {"require": "n <= max_n", "message": "{n} things, more than {max_n}", "kind": "budget", "limit": "max_n"},
            {"require": "n + m <= max_sum", "message": "{n} and {m}, more than {max_sum} together", "kind": "budget", "limit": "max_sum"},
            {"require": "m <= fixed", "message": "{m} is more than {fixed}"}
          ]
        }
      }
    }"#;

    fn rules(text: &str) -> Res<&'static Rules> {
        Rules::new("p", text).map(|r| &*Box::leak(Box::new(r)))
    }

    /// A schema's budgets, bound to the limits a caller set: `limit` and every expression read
    /// the caller's value of a budget it set, and the model's of the rest; a budget's constraint
    /// refuses naming its limit, `<profile>.<name>`, and any other rejects plainly.
    #[test]
    fn bound_rules_read_the_callers_limits() {
        let r = rules(SCHEMA).unwrap();
        assert_eq!(r.budgets().collect::<Vec<_>>(), [("p.max_n", "the things"), ("p.max_sum", "the sum of two things")]);
        let callers = |set: &[(&'static str, u64)]| Limits(set.iter().copied().collect());
        let over = |limit: &'static str, m: &str| Err(Error::over(limit, m));
        let cases: [(&[(&'static str, u64)], f64, f64, Res<()>, V); 8] = [
            (&[], 5.0, 4.0, Ok(()), num(5.0)),
            (&[], 100.0, 0.0, over("p.max_n", "100 things, more than 99"), num(-90.0)),
            (&[], 6.0, 5.0, over("p.max_sum", "6 and 5, more than 10 together"), num(4.0)),
            (&[], 1.0, 5.0, Err(Error::rejected("5 is more than 4")), num(9.0)),
            (&[("p.max_n", 200), ("p.max_sum", 1000)], 100.0, 0.0, Ok(()), num(900.0)),
            (&[("p.max_n", 3)], 5.0, 0.0, over("p.max_n", "5 things, more than 3"), num(5.0)),
            // a derived quantity reads the caller's value too, exactly
            (&[("p.max_sum", 1 << 62)], 6.0, 4.0, Ok(()), int((1 << 62) - 6)),
            // refkv's own limits and other profiles' leave these rules as they are
            (&[("rows", 1), ("q.max_n", 1)], 5.0, 4.0, Ok(()), num(5.0)),
        ];
        for (set, n, m, want, room) in cases {
            let b = r.bind(&callers(set));
            let mut env = env([("n", num(n)), ("m", num(m))]);
            assert_eq!(b.check("thing", &mut env), want, "{set:?} {n} {m}");
            assert_eq!(env.lookup("room"), room, "{set:?}");
            let max_n = set.iter().find(|s| s.0 == "p.max_n").map_or(99, |s| s.1);
            assert_eq!((b.limit_u64("max_n"), b.limit_u64("fixed"), b.limit("fixed"), b.limit("none").is_nan()), (max_n, 4, 4.0, true));
            assert_eq!(b.limits(), &callers(set));
        }
    }

    /// A caller's value of a budget is kept whole, past 2^53 too, where binary64 would round it: a
    /// check passes at the limit and refuses one past it, its message shows the value as it is, and
    /// `limit_u64` and `limit_value` give it; a derived quantity of it is exact.
    #[test]
    fn a_callers_limit_is_exact_past_2_53() {
        let r = rules(SCHEMA).unwrap();
        for limit in [5, 1 << 53, (1 << 53) + 1, 1 << 62, u64::MAX] {
            let b = r.bind(&Limits([("p.max_n", limit), ("p.max_sum", u64::MAX)].into_iter().collect()));
            assert_eq!((b.limit_u64("max_n"), b.limit_value("max_n")), (limit, int(limit.into())));
            assert_eq!(show(&b.limit_value("max_n")), limit.to_string());
            let check = |n: i128| {
                let mut e = env([("n", int(n)), ("m", num(0))]);
                b.check("thing", &mut e).map(|()| e.lookup("room"))
            };
            assert_eq!(check(limit.into()), Ok(int(i128::from(u64::MAX) - i128::from(limit))), "{limit}");
            let past = i128::from(limit) + 1;
            assert_eq!(check(past), Err(Error::over("p.max_n", format!("{past} things, more than {limit}"))), "{limit}");
        }
        // at the model's values, a limit and a message are as they were
        let b = r.bind(&Limits::default());
        assert_eq!((b.limit_u64("max_n"), b.limit_value("max_n"), show(&b.limit_value("max_n"))), (99, num(99.0), "99".into()));
    }

    /// An integer past ±2^53 (`expr::int`) against other numbers: compared by value both ways, added,
    /// subtracted and multiplied exactly with an integer, binary64's past an i128's range, with a
    /// fraction or in a division; and an integer within 2^53 is the number it was.
    #[test]
    fn an_exact_integer_is_compared_and_computed_by_value() {
        let big = (1i128 << 53) + 1;
        let scope = env([("big", int(big)), ("near", num((1u64 << 53) as f64)), ("max", int(u64::MAX.into())), ("half", num(0.5)), ("m63", num((1u64 << 63) as f64))]);
        let eval = |s: &str| expr::eval(&expr::parse(s).unwrap(), &scope);
        let cases = [
            ("big > near", V::Bool(true)),
            ("near < big", V::Bool(true)),
            ("big == near", V::Bool(false)),
            ("big != near", V::Bool(true)),
            ("big >= big && big <= big", V::Bool(true)),
            ("big - near", num(1.0)),
            ("big + 1", int(big + 1)),
            ("big * 2", int(2 * big)),
            ("-big", int(-big)),
            ("abs(-big)", int(big)),
            ("max - 1", int(i128::from(u64::MAX) - 1)),
            ("max * max * max", num(u64::MAX as f64 * u64::MAX as f64 * u64::MAX as f64)),
            // an integer near i128's end against a number past 10^38
            ("max * m63", int(i128::from(u64::MAX) << 63)),
            ("max * m63 > 1.5e38 && max * m63 < 1.8e38", V::Bool(true)),
            ("big + half", num(big as f64 + 0.5)),
            ("big / 1", num(big as f64)),
            ("in(big, [near, big])", V::Bool(true)),
            ("in(big, [near])", V::Bool(false)),
            ("kind(big)", V::Str("number".into())),
            ("int(big)", V::Bool(false)),
        ];
        for (s, want) in cases {
            assert_eq!(eval(s), want, "{s}");
        }
        assert_eq!((int(5), int(-(1 << 53))), (num(5.0), num(-((1u64 << 53) as f64))));
        assert_eq!((show(&int(big)), show(&int(i128::from(u64::MAX)))), (big.to_string(), u64::MAX.to_string()));
    }

    /// `limit_u64` of a name the model has no whole number of is a bug of its caller's.
    #[test]
    #[should_panic(expected = "the p model has no whole-number limit none")]
    fn a_limit_of_no_whole_number_is_a_bug() {
        rules(SCHEMA).unwrap().bind(&Limits::default()).limit_u64("none");
    }

    /// A budget read as binary64 is a bug of its caller's (in a debug build): `limit_u64` reads it.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "the p budget max_n is read by limit_u64")]
    fn a_budget_read_as_binary64_is_a_bug() {
        rules(SCHEMA).unwrap().bind(&Limits::default()).limit("max_n");
    }

    #[test]
    fn a_budget_of_no_limit_is_an_error() {
        let e = Rules::new("p", r#"{"limits": {"a": 1}, "budgets": {"b": "the bs"}}"#).err().unwrap();
        assert_eq!(e.to_string(), "the budget b is no whole number of the limits");
    }

    #[test]
    fn a_budget_that_says_nothing_is_an_error() {
        let e = Rules::new("p", r#"{"limits": {"a": 1}, "budgets": {"a": ""}}"#).err().unwrap();
        assert_eq!(e.to_string(), "the budget a does not say what it bounds");
    }

    #[test]
    fn budgets_not_an_object_is_an_error() {
        assert_eq!(Rules::new("p", r#"{"budgets": ["a"]}"#).err().unwrap().to_string(), "budgets is not an object");
    }

    /// A model's `fixed` limits: each a limit no caller sets, of a kind, with why.
    #[test]
    fn fixed_limits_are_limits_of_a_kind_that_say_why() {
        for kind in FIXED_KINDS {
            let text = format!(r#"{{"limits": {{"a": 1, "b": 2}}, "budgets": {{"a": "the as"}}, "fixed": {{"b": {{"kind": "{kind}", "why": "w"}}}}}}"#);
            assert!(Rules::new("p", &text).is_ok(), "{kind}");
        }
        assert!(Rules::new("p", r#"{"limits": {"a": 1}}"#).is_ok());
    }

    #[test]
    fn a_fixed_limit_of_no_limit_is_an_error() {
        let e = Rules::new("p", r#"{"limits": {"a": 1}, "fixed": {"b": {"kind": "spec", "why": "w"}}}"#).err().unwrap();
        assert_eq!(e.to_string(), "the fixed limit b is no limit");
    }

    #[test]
    fn a_fixed_budget_is_an_error() {
        let e = Rules::new("p", r#"{"limits": {"a": 1}, "budgets": {"a": "the as"}, "fixed": {"a": {"kind": "spec", "why": "w"}}}"#).err().unwrap();
        assert_eq!(e.to_string(), "the limit a is both a budget and fixed");
    }

    #[test]
    fn a_fixed_limit_of_no_kind_is_an_error() {
        let e = Rules::new("p", r#"{"limits": {"a": 1}, "fixed": {"a": {"kind": "other", "why": "w"}}}"#).err().unwrap();
        assert_eq!(e.to_string(), "the fixed limit a's kind is not one of spec, output, design");
    }

    #[test]
    fn a_fixed_limit_that_says_nothing_is_an_error() {
        let e = Rules::new("p", r#"{"limits": {"a": 1}, "fixed": {"a": {"kind": "spec", "why": ""}}}"#).err().unwrap();
        assert_eq!(e.to_string(), "the fixed limit a does not say why it is fixed");
    }

    #[test]
    fn fixed_not_an_object_is_an_error() {
        assert_eq!(Rules::new("p", r#"{"fixed": ["a"]}"#).err().unwrap().to_string(), "fixed is not an object");
    }

    #[test]
    fn a_budget_constraint_of_no_budget_is_an_error() {
        let text = r#"{"limits": {"a": 1}, "roles": {"r": {"constraints": [{"require": "true", "message": "m", "kind": "budget", "limit": "a"}]}}}"#;
        assert_eq!(Rules::new("p", text).err().unwrap().to_string(), "r: the constraint's limit a is no budget");
    }

    #[test]
    fn a_budget_constraint_naming_no_limit_is_an_error() {
        let text = r#"{"roles": {"r": {"constraints": [{"require": "true", "message": "m", "kind": "budget"}]}}}"#;
        assert_eq!(Rules::new("p", text).err().unwrap().to_string(), "r: a constraint's kind is not budget with the limit it names");
    }

    #[test]
    fn a_limit_without_its_kind_is_an_error() {
        let text = r#"{"limits": {"a": 1}, "budgets": {"a": "the as"}, "roles": {"r": {"constraints": [{"require": "true", "message": "m", "limit": "a"}]}}}"#;
        assert_eq!(Rules::new("p", text).err().unwrap().to_string(), "r: a constraint's kind is not budget with the limit it names");
    }

    /// A limit's message is written without `budget: ` or the limit's name, which its rejection
    /// (`Error::over`) puts around it, and states the limit in force (`{<limit>}`, the caller's
    /// value where it set one), in every source model; every model is valid, and some names a
    /// budget.
    #[test]
    fn a_limit_declares_its_kind_and_not_its_prefix() {
        let mut budgets = 0;
        for (name, text) in super::SCHEMAS {
            let json: serde_json::Value = serde_json::from_str(text).unwrap();
            for (role, r) in json["roles"].as_object().into_iter().flatten() {
                for c in r["constraints"].as_array().into_iter().flatten() {
                    let message = c["message"].as_str().unwrap_or("");
                    assert!(!message.starts_with("budget:") && !message.contains("(limit \""), "{name} {role}: {message}");
                    if let Some(limit) = c.get("limit").and_then(|l| l.as_str()) {
                        assert!(message.contains(&format!("{{{limit}}}")), "{name} {role}: {message} does not state {limit}");
                    }
                    budgets += usize::from(c.get("kind").is_some());
                }
            }
        }
        assert!(profiles().count() == SCHEMAS.len() && budgets > 0);
    }
}
