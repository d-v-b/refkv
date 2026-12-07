//! The checker of a source model schema (`src/formats/nd2/schema.json`): it reads the LV
//! members the schema lists, with their kinds, defaults and limits; checks every
//! experiment node; flattens the loops; evaluates the derived quantities and the
//! constraints. A file that fails is rejected here, once, with the schema's message.

use crate::error::Error;

use crate::expr::{self, Env, V};
use crate::formats::nd2::description::{Attributes, Picture};
use crate::formats::nd2::lv::{Node, Read, Rec, scalar_flag, scalar_number};
use crate::rules::Bound;
use serde_json::Value as J;
use std::sync::OnceLock;

pub static ND2_SCHEMA: &str = include_str!("schema.json");

pub fn nd2() -> &'static J {
    static S: OnceLock<J> = OnceLock::new();
    S.get_or_init(|| serde_json::from_str(ND2_SCHEMA).expect("the ND2 schema is JSON"))
}

/// The schema's limit `name` at the model's value: for one no caller sets (not of its `budgets`). A
/// budget's is the caller's, of the rules bound to its limits (`crate::rules::Bound::limit_u64`):
/// reading one here is a bug of the caller's, which stops the run in every build.
pub fn limit(name: &str) -> f64 {
    crate::rules::defaults("nd2").limit(name)
}

/// A constraint's message, each `{name}` in it replaced by the value of `name` in `env` as a
/// message shows it (`crate::rules::show`).
fn message(msg: &str, env: &Env) -> String {
    let mut out = String::new();
    let mut rest = msg;
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}') else { break };
        out.push_str(&rest[..a]);
        out.push_str(&crate::rules::show(env.get(&rest[a + 1..a + b]).unwrap_or(&V::Absent)));
        rest = &rest[a + b + 1..];
    }
    out.push_str(rest);
    out
}

/// The refusal of a file that fails the schema's constraint `c` in `env`: a budget's
/// (`"kind": "budget"`) names its limit of the `rules`' budgets (`crate::error::Error::over`).
fn refusal(c: &J, env: &Env, rules: &Bound) -> Error {
    let m = message(c["message"].as_str().unwrap_or(""), env);
    match c.get("limit").and_then(J::as_str) {
        None => Error::Rejected(m),
        Some(key) => {
            let qualified = format!("{}.{key}", rules.profile());
            match crate::rules::of(rules.profile()).budgets().find(|b| b.0 == qualified) {
                Some((name, _)) => Error::over(name, m),
                None => Error::internal(format!("the constraint's limit {key} is no budget")),
            }
        }
    }
}

pub use crate::error::Res;

#[derive(Clone, Copy)]
enum Item<'a> {
    N(Node<'a>),
    Byte(u8),
}

impl<'a> Item<'a> {
    fn read(&self) -> Read<'a> {
        match self {
            Item::N(n) => n.read(),
            Item::Byte(b) => Read::Scalar(3, &BYTES[*b as usize..*b as usize + 1]),
        }
    }
}

const MAX_SAFE: f64 = 9007199254740991.0;

static BYTES: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        t[i] = i as u8;
        i += 1;
    }
    t
};

fn default_of(spec: &J) -> V {
    V::from_json(spec.get("default").unwrap_or(&J::Null))
}

fn missing(spec: &J, what: &str) -> Res<V> {
    match spec.get("required") {
        Some(J::Bool(true)) => Err(Error::rejected(format!("missing {what}"))),
        Some(J::String(m)) => Err(Error::Rejected(m.clone())),
        _ => Ok(default_of(spec)),
    }
}

fn members_of<'a>(item: Item<'a>, what: &str) -> Res<Vec<Item<'a>>> {
    Ok(match item.read() {
        Read::Object(m) => m.into_iter().map(|(_, n)| Item::N(n)).collect(),
        Read::List(v) => v.into_iter().map(Item::N).collect(),
        Read::Bytes(b) => b.iter().map(|&x| Item::Byte(x)).collect(),
        _ => return Err(Error::rejected(format!("{what} is not an object or a list"))),
    })
}

fn object_members<'a>(item: Item<'a>, what: &str) -> Res<Vec<(String, Node<'a>)>> {
    match item.read() {
        Read::Object(m) => Ok(m),
        _ => Err(Error::rejected(format!("{what} is not an object"))),
    }
}

/// A member read by its spec (formats/nd2/spec.md §2.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#22-lite-variant>): `item` None
/// is a missing member.
fn read(
    item: Option<Item<'_>>,
    spec: &J,
    what: &str,
    siblings: &[(String, V)],
    outer: &[(String, V)],
) -> Res<V> {
    // an experiment's nodes nest as deep as the chunk's levels (`crate::infra::deep`)
    crate::infra::deep::grow(|| read_at(item, spec, what, siblings, outer))
}

fn read_at(
    item: Option<Item<'_>>,
    spec: &J,
    what: &str,
    siblings: &[(String, V)],
    outer: &[(String, V)],
) -> Res<V> {
    let Some(item) = item else {
        return missing(spec, what);
    };
    let kind = spec["kind"].as_str().unwrap_or("");
    let v = match kind {
        "number" | "integer" | "color" => {
            let Read::Scalar(t, raw) = item.read() else {
                return Err(Error::rejected(format!("{what} is not a number")));
            };
            let Some(x) = scalar_number(t, raw) else {
                return Err(Error::rejected(format!("{what} is not a number")));
            };
            if !x.is_finite() {
                return Err(Error::rejected(format!("{what} is not finite")));
            }
            match kind {
                "integer" if x != x.trunc() || !(0.0..=MAX_SAFE).contains(&x) => {
                    return Err(Error::rejected(format!("{what} = {x} is not an integer from 0 to 2^53 - 1")));
                }
                "color" => {
                    if x != x.trunc() || !(-2147483648.0..=4294967295.0).contains(&x) {
                        return Err(Error::rejected(format!("{what} = {x} is not a color")));
                    }
                    V::Num((x as i64).rem_euclid(1 << 32) as f64)
                }
                _ => V::Num(x),
            }
        }
        "flag" => {
            let Read::Scalar(t, raw) = item.read() else {
                return Err(Error::rejected(format!("{what} is not a flag")));
            };
            V::Bool(scalar_flag(t, raw).ok_or_else(|| Error::rejected(format!("{what} is not a flag")))?)
        }
        "string" => match item.read() {
            Read::Str(s) => V::Str(s),
            _ => return Err(Error::rejected(format!("{what} is not a string"))),
        },
        "object" => {
            let m = object_members(item, what)?;
            if spec.get("type").and_then(|t| t.as_str()) == Some("node") {
                return read_node(item, what);
            }
            if let Some(ms) = spec.get("members") {
                V::Obj(read_members(&m, ms, outer)?)
            } else if let Some(ix) = spec.get("indexed") {
                let below = siblings
                    .iter()
                    .find(|(n, _)| n == ix["below"].as_str().unwrap())
                    .and_then(|(_, v)| v.num())
                    .unwrap_or(0.0);
                let prefix = ix["prefix"].as_str().unwrap();
                let mut out = Vec::new();
                for (name, n) in &m {
                    let Some(digits) = name.strip_prefix(prefix) else {
                        continue;
                    };
                    let ok = !digits.is_empty()
                        && digits.bytes().all(|c| c.is_ascii_digit())
                        && (digits == "0" || !digits.starts_with('0'));
                    if !ok {
                        continue;
                    }
                    let i: f64 = if digits.len() > 18 {
                        f64::INFINITY
                    } else {
                        digits.parse::<u64>().unwrap() as f64
                    };
                    if i < below {
                        let v = read(Some(Item::N(*n)), ix, name, &[], &[])?;
                        out.push((digits.to_string(), v));
                    }
                }
                V::Obj(out)
            } else {
                V::Obj(Vec::new())
            }
        }
        "list" => {
            let items: Vec<Item> = match item.read() {
                Read::List(v) => v.into_iter().map(Item::N).collect(),
                Read::Bytes(b) => b.iter().map(|&x| Item::Byte(x)).collect(),
                _ => return Err(Error::rejected(format!("{what} is not a list"))),
            };
            match spec.get("items") {
                Some(is) => V::List(
                    items
                        .iter()
                        .map(|x| read(Some(*x), is, &format!("{what} entry"), &[], outer))
                        .collect::<Res<_>>()?,
                ),
                None => V::List(vec![V::Absent; items.len()]),
            }
        }
        "members" => {
            let items = members_of(item, what)?;
            let mut checked = Vec::new();
            if let Some(is) = spec.get("items") {
                for x in &items {
                    checked.push(read(Some(*x), is, &format!("{what} member"), &[], outer)?);
                }
            }
            if let Some(valid) = spec.get("valid") {
                let by = valid["by"].as_str().unwrap();
                let flags = match by.strip_prefix("../") {
                    Some(k) => outer.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()),
                    None => siblings
                        .iter()
                        .find(|(n, _)| n == by)
                        .map(|(_, v)| v.clone()),
                }
                .unwrap_or(V::Absent);
                let keep: Vec<bool> = match &flags {
                    V::List(f) => (0..items.len())
                        .map(|i| f.get(i).is_some_and(|x| x.truthy()))
                        .collect(),
                    _ => vec![true; items.len()],
                };
                let mut out = Vec::new();
                for (x, k) in items.iter().zip(keep) {
                    if !k {
                        continue;
                    }
                    let vspec = if valid.get("kind").is_some() {
                        valid.clone()
                    } else {
                        let mut s = valid.clone();
                        s["kind"] = J::String("object".into());
                        s
                    };
                    out.push(read(
                        Some(*x),
                        &vspec,
                        &format!("{what} member"),
                        &[],
                        outer,
                    )?);
                }
                V::List(out)
            } else {
                V::List(checked)
            }
        }
        _ => return Err(Error::rejected(format!("schema: unknown kind {kind:?}"))),
    };
    if let Some(allowed) = spec.get("in").and_then(|a| a.as_array()) {
        let x = v.num();
        if !allowed.iter().any(|a| a.as_f64() == x) {
            let m = spec
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("a value outside its range");
            return Err(Error::rejected(format!("{m} {}",
                x.map(|x| x.to_string()).unwrap_or_default()
            )));
        }
    }
    Ok(v)
}

/// An object's members by a map of specs: those read through a validity list after the others.
fn read_members(
    m: &[(String, Node<'_>)],
    specs: &J,
    outer: &[(String, V)],
) -> Res<Vec<(String, V)>> {
    let specs = specs.as_object().unwrap();
    let mut out: Vec<(String, V)> = Vec::new();
    for pass in 0..2 {
        for (name, spec) in specs {
            let late = spec.get("valid").is_some();
            if (pass == 1) != late {
                continue;
            }
            if let Some(w) = spec.get("when_absent").and_then(|w| w.as_str()) {
                if out.iter().any(|(n, v)| n == w && *v != V::Absent) {
                    out.push((name.clone(), V::Absent));
                    continue;
                }
            }
            let child = m.iter().find(|(n, _)| n == name).map(|(_, n)| Item::N(*n));
            let v = read(child, spec, name, &out, outer)?;
            out.push((name.clone(), v));
        }
    }
    // in the schema's order
    let order: Vec<&String> = specs.keys().collect();
    out.sort_by_key(|(n, _)| order.iter().position(|k| *k == n));
    Ok(out)
}

fn env_of(members: &[(String, V)]) -> Env {
    let mut env = Env::new();
    for (k, v) in members {
        env.insert(k.clone(), v.clone());
    }
    // the limits no caller sets; a budget's value is the caller's, which `facts` inserts
    let rules = crate::rules::of("nd2");
    for (k, v) in nd2()["limits"].as_object().unwrap() {
        if !rules.is_budget(k) {
            env.insert(k.clone(), V::from_json(v));
        }
    }
    env
}

fn eval_str(s: &str, env: &Env) -> Res<V> {
    Ok(expr::eval(&expr::parse(s)?, env))
}

/// An experiment node: its members, its loop (`loop`, absent when skipped), its children.
fn read_node(item: Item<'_>, what: &str) -> Res<V> {
    let node_spec = &nd2()["types"]["node"];
    let m = object_members(item, what)?;
    let mut members = read_members(&m, &node_spec["members"], &[])?;
    let get = |k: &str| {
        members
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
            .unwrap_or(V::Absent)
    };
    let e_type = get("eType").num().unwrap();
    let pars = m.iter().find(|(n, _)| n == "uLoopPars").map(|(_, n)| *n);
    let mut lp = V::Absent;
    if let Some(pars) = pars {
        let case = &node_spec["loops"][format!("{}", e_type as i64)];
        let pm = object_members(Item::N(pars), "uLoopPars")?;
        let pv = read_members(&pm, &case["members"], &members)?;
        let mut env = env_of(&pv);
        let count = eval_str(case["count"].as_str().unwrap(), &env)?;
        env.insert("count".into(), count.clone());
        let kind = case["kind"].as_str().unwrap().to_string();
        let mut loop_ = vec![
            ("kind".to_string(), V::Str(kind.clone())),
            ("count".to_string(), count.clone()),
        ];
        if let Some(s) = case.get("scale").and_then(|s| s.as_str()) {
            let scale = eval_str(s, &env)?;
            env.insert("scale".into(), scale.clone());
            loop_.push(("scale".into(), scale));
        }
        if let Some(s) = case.get("flip").and_then(|s| s.as_str()) {
            loop_.push(("flip".into(), eval_str(s, &env)?));
        }
        if let Some(s) = case.get("stage").and_then(|s| s.as_str()) {
            let pts = env.get(s).cloned().unwrap_or(V::List(vec![]));
            let stage = match &pts {
                V::List(v) => V::List(
                    v.iter()
                        .map(|q| V::List(vec![q.get("dPosX"), q.get("dPosY")]))
                        .collect(),
                ),
                _ => V::List(vec![]),
            };
            loop_.push(("stage".into(), stage));
        }
        for c in case
            .get("constraints")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
        {
            if !eval_str(c["require"].as_str().unwrap(), &env)?.truthy() {
                return Err(Error::rejected(c["message"].as_str().unwrap()));
            }
        }
        if count.num().unwrap_or(0.0) != 0.0 {
            lp = V::Obj(loop_);
        }
    }
    // the children moved, not copied: they hold the nodes below, as deep as the chunk's levels
    let children = members.iter().position(|(n, _)| n == "ppNextLevelEx").map_or(V::Absent, |i| members.swap_remove(i).1);
    Ok(V::Obj(vec![
        ("eType".into(), V::Num(e_type)),
        ("loop".into(), lp),
        ("children".into(), children),
    ]))
}

#[derive(Clone, Debug)]
pub struct Loop {
    pub kind: String,
    pub count: f64,
    pub scale: f64,
    pub depth: u32,
    pub flip: bool,
    pub stage: Vec<(Option<f64>, Option<f64>)>,
}

/// The flattening of formats/nd2/spec.md §3
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#3-metadata> (rules 1 to 3).
pub fn flatten(root: &V) -> Vec<Loop> {
    let mut loops: Vec<Loop> = Vec::new();
    fn visit(node: &V, depth: u32, loops: &mut Vec<Loop>) {
        let lp = node.get("loop");
        if lp == V::Absent {
            return;
        }
        let kind = match &lp.get("kind") {
            V::Str(s) => s.clone(),
            _ => return,
        };
        let mut child_depth = depth + 1;
        if kind == "spectral" {
            child_depth = depth;
        } else {
            let item = Loop {
                kind: kind.clone(),
                count: lp.get("count").num().unwrap_or(0.0),
                scale: lp.get("scale").num().unwrap_or(0.0),
                depth,
                flip: lp.get("flip").truthy(),
                stage: match &lp.get("stage") {
                    V::List(v) => v
                        .iter()
                        .map(|q| match q {
                            V::List(x) => (x[0].num(), x[1].num()),
                            _ => (None, None),
                        })
                        .collect(),
                    _ => vec![],
                },
            };
            match loops.last() {
                None => loops.push(item),
                Some(l) if l.depth < depth => loops.push(item),
                Some(l) if l.depth == depth && l.kind == item.kind && l.count < item.count => {
                    *loops.last_mut().unwrap() = item;
                }
                _ => {}
            }
        }
        // the children borrowed, a level at a time (`crate::infra::deep`)
        if let V::Obj(m) = node {
            if let Some((_, V::List(children))) = m.iter().find(|(n, _)| n == "children") {
                for c in children {
                    crate::infra::deep::grow(|| visit(c, child_depth, loops));
                }
            }
        }
    }
    if *root != V::Absent {
        visit(root, 0, &mut loops);
    }
    loops
}

/// The picture metadata's members of a file without it: every member at its default
/// (formats/nd2/spec.md §3 <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#3-metadata>).
pub fn picture_defaults() -> Res<Vec<(String, V)>> {
    let empty: Vec<(String, Node)> = Vec::new();
    read_members(&empty, &nd2()["objects"]["picture"]["members"], &[])
}

/// What the loops give the schema's expressions: whether their kinds are distinct, their counts'
/// product, the position loop's count and the time and z loops' period and step, where present.
pub fn loop_env(env: &mut Env, loops: &[Loop]) {
    let mut kinds: Vec<&str> = loops.iter().map(|l| l.kind.as_str()).collect();
    kinds.sort();
    env.insert("loops_distinct".into(), V::Bool(kinds.windows(2).all(|w| w[0] != w[1])));
    env.insert("loops_product".into(), V::Num(loops.iter().map(|l| l.count).product()));
    let find = |k: &str| loops.iter().find(|l| l.kind == k);
    env.insert("p_count".into(), find("p").map(|l| V::Num(l.count)).unwrap_or(V::Absent));
    env.insert("t_scale".into(), find("t").map(|l| V::Num(l.scale)).unwrap_or(V::Absent));
    env.insert("z_scale".into(), find("z").map(|l| V::Num(l.scale)).unwrap_or(V::Absent));
}

/// The schema's derived quantities (its `derive`, in order), each added to `env`.
pub fn derive(env: &mut Env) -> Res<()> {
    for (k, x) in nd2()["derive"].as_object().unwrap() {
        let v = eval_str(x.as_str().unwrap(), env)?;
        env.insert(k.clone(), v);
    }
    Ok(())
}

/// The positions' stage translations (formats/nd2/spec.md §4.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#43-output>), of `env` derived:
/// each position's `{"x", "y"}`, the stage position through the camera matrix's inverse less half
/// the image, or null where the image is not calibrated, the matrix is singular, a stage coordinate
/// is absent or a translation is not finite (None); and whether none computed is not finite.
pub fn translations(env: &Env, loops: &[Loop]) -> (Option<Vec<(f64, f64)>>, bool) {
    let num = |k: &str| env.get(k).and_then(|v| v.num()).unwrap_or(f64::NAN);
    let calibrated = env.get("calibrated").is_some_and(|v| v.truthy());
    let det = num("det");
    let stages: Vec<(Option<f64>, Option<f64>)> = match loops.iter().find(|l| l.kind == "p") {
        Some(l) => l.stage.clone(),
        None => vec![(env.get("dXPos").and_then(|v| v.num()), env.get("dYPos").and_then(|v| v.num()))],
    };
    if !(calibrated && det != 0.0 && stages.iter().all(|(x, y)| x.is_some() && y.is_some())) {
        return (None, true);
    }
    let (m11, m12, m21, m22) = (num("dStgLgCT11"), num("dStgLgCT12"), num("dStgLgCT21"), num("dStgLgCT22"));
    let (width, height) = (num("uiWidth"), num("uiHeight"));
    let (sx_scale, sy_scale) = (num("scale_x"), num("scale_y"));
    let mut out = Vec::new();
    let mut finite = true;
    for (sx, sy) in &stages {
        let (sx, sy) = (sx.unwrap(), sy.unwrap());
        let u = (m22 * sx - m12 * sy) / det;
        let v = (m11 * sy - m21 * sx) / det;
        let x = u - width * sx_scale / 2.0;
        let y = v - height * sy_scale / 2.0;
        finite &= x.is_finite() && y.is_finite();
        out.push((x, y));
    }
    (finite.then_some(out), finite)
}

/// Checks the schema's `convention_constraints` in order (formats/nd2/spec.md §7.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#72-rejection>), of `env` derived
/// from a description, with the convention's quantity `finite_translations` added: refkv's
/// convention refuses what its output cannot hold. Its expressions read each budget at the caller's
/// value (`rules`, bound to the caller's limits), and a budget's refusal names it.
pub fn convention_check(env: &Env, rules: &Bound) -> Res<()> {
    let mut env = env.clone();
    for (k, _) in nd2()["limits"].as_object().into_iter().flatten() {
        env.insert(k.clone(), rules.limit_value(k));
    }
    for c in nd2()["convention_constraints"].as_array().unwrap() {
        if !eval_str(c["require"].as_str().unwrap(), &env)?.truthy() {
            return Err(refusal(c, &env, rules));
        }
    }
    Ok(())
}

/// The environment of the schema's expressions: its limits, then `members`.
pub fn env(members: &[(String, V)]) -> Env {
    env_of(members)
}

/// A placed frame's header as read: (offset, magic, name length, data length), or
/// None when its 16 bytes are not within the file.
#[derive(Clone, Copy, Debug)]
pub struct FrameHead {
    pub f: u64,
    pub offset: u64,
    pub head: Option<(u32, u32, u64)>,
}

/// What the check gives the parser: the description of the file's attributes and picture
/// metadata (null where the file has none), its loops, and what the frames' reading takes of them.
pub struct Facts {
    pub attributes: Attributes,
    pub picture: Option<Picture>,
    pub loops: Vec<Loop>,
    pub frames: f64,
    pub compressed: bool,
    pub height: u64,
    pub width: u64,
    pub width_bytes: u64,
    pub row: u64,
    pub comp: u64,
    pub bpc: u64,
    pub name_length: Option<u32>,
}

fn chunk_member<'a>(chunk: Option<(&'a [Rec], &'a [u8])>, member: &str) -> Option<Item<'a>> {
    let (recs, bytes) = chunk?;
    match Node::top(recs, bytes).read() {
        Read::Object(m) => m
            .into_iter()
            .find(|(n, _)| n == member)
            .map(|(_, n)| Item::N(n)),
        _ => None,
    }
}

/// Checks the schema on the three chunks the convention reads and on the placed
/// frames' headers (`frames` lists every frame chunk ImageDataSeq|<f>! of the map;
/// the placed ones are those below N), its expressions reading each budget at the caller's value
/// (`rules`, bound to the caller's limits).
pub fn check_nd2(
    rules: &Bound,
    attributes: Option<(&[Rec], &[u8])>,
    experiment: Option<(&[Rec], &[u8])>,
    picture: Option<(&[Rec], &[u8])>,
    frames: &[FrameHead],
    size: u64,
) -> Res<Facts> {
    let s = nd2();
    let objs = &s["objects"];
    let mut env = env_of(&[]);
    for (k, _) in s["limits"].as_object().into_iter().flatten() {
        env.insert(k.clone(), rules.limit_value(k));
    }
    env.insert("size".into(), V::Num(size as f64));
    // attributes
    let a = &objs["attributes"];
    if attributes.is_none() {
        return Err(Error::rejected(a["required"].as_str().unwrap()));
    }
    let item = chunk_member(attributes, a["member"].as_str().unwrap());
    let attrs = read(
        item,
        &serde_json::json!({"kind": "object", "required": true, "members": a["members"]}),
        a["member"].as_str().unwrap(),
        &[],
        &[],
    )?;
    let V::Obj(am) = &attrs else { unreachable!() };
    for (k, v) in am {
        env.insert(k.clone(), v.clone());
    }
    // experiment
    let e = &objs["experiment"];
    let root = match chunk_member(experiment, e["member"].as_str().unwrap()) {
        Some(item) => {
            object_members(item, e["member"].as_str().unwrap())?;
            read_node(item, e["member"].as_str().unwrap())?
        }
        None => V::Absent,
    };
    let loops = flatten(&root);
    loop_env(&mut env, &loops);
    // picture metadata
    let p = &objs["picture"];
    let picture_member = chunk_member(picture, p["member"].as_str().unwrap());
    let pic = match picture_member {
        Some(item) => read(
            Some(item),
            &serde_json::json!({"kind": "object", "members": p["members"]}),
            p["member"].as_str().unwrap(),
            &[],
            &[],
        )?,
        None => V::Obj(picture_defaults()?),
    };
    let V::Obj(pm) = &pic else { unreachable!() };
    for (k, v) in pm {
        env.insert(k.clone(), v.clone());
    }
    derive(&mut env)?;
    let num = |env: &Env, k: &str| env.get(k).and_then(|v| v.num()).unwrap_or(f64::NAN);
    let n_frames = num(&env, "N");
    // placed frames: their headers
    let compressed = env.get("compressed").is_some_and(|v| v.truthy());
    let (height, wb, r) = (
        num(&env, "uiHeight"),
        num(&env, "uiWidthBytes"),
        num(&env, "R"),
    );
    let mut placed = (0u64, 0u64, u32::MAX, 0u32, u64::MAX, 0u128);
    for fr in frames {
        if (fr.f as f64) >= n_frames {
            continue;
        }
        placed.0 += 1;
        match fr.head {
            Some((magic, n, d))
                if magic == limit("chunk_magic") as u32
                    && (fr.offset as f64) <= MAX_SAFE
                    && (d as f64) <= MAX_SAFE
                    && fr.offset + 16 + n as u64 <= size =>
            {
                placed.2 = placed.2.min(n);
                placed.3 = placed.3.max(n);
                placed.4 = placed.4.min(d);
                let start = fr.offset as u128 + 16 + n as u128 + 8;
                let end = if compressed {
                    start + d as u128 - 8
                } else {
                    start + (height as u128).saturating_sub(1) * wb as u128 + r as u128
                };
                placed.5 = placed.5.max(end);
            }
            _ => placed.1 += 1,
        }
    }
    let pl = V::Obj(vec![
        ("count".into(), V::Num(placed.0 as f64)),
        ("unreadable".into(), V::Num(placed.1 as f64)),
        ("min_name".into(), V::Num(placed.2 as f64)),
        ("max_name".into(), V::Num(placed.3 as f64)),
        ("min_data".into(), V::Num(placed.4 as f64)),
        ("max_pixels_end".into(), V::Num(placed.5 as f64)),
    ]);
    env.insert("placed".into(), pl);
    for c in s["constraints"].as_array().unwrap() {
        if !eval_str(c["require"].as_str().unwrap(), &env)?.truthy() {
            return Err(refusal(c, &env, rules));
        }
    }
    // the description (formats/nd2/spec.md §7.5
    // <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#75-the-description>): the
    // members as read, the loops as flattened, and no derived quantity
    Ok(Facts {
        attributes: Attributes::of(&attrs)?,
        picture: if picture_member.is_some() { Some(Picture::of(&pic)?) } else { None },
        frames: n_frames,
        compressed,
        height: height as u64,
        width: num(&env, "uiWidth") as u64,
        width_bytes: wb as u64,
        row: r as u64,
        comp: num(&env, "uiComp") as u64,
        bpc: num(&env, "uiBpcInMemory") as u64,
        name_length: if placed.0 > 0 && placed.2 != u32::MAX {
            Some(placed.2)
        } else {
            None
        },
        loops,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A constraint of the schema's that holds the input to a limit (`"kind": "budget"`) names one
    /// of the model's budgets, its message written without the `budget: ` its refusal adds; its
    /// refusal names it, with the message shown at the caller's value.
    #[test]
    fn a_budget_constraint_names_a_budget_and_shows_the_callers_value() {
        let names: Vec<&str> = crate::rules::of("nd2").budgets().map(|b| b.0).collect();
        let constraints = || ["constraints", "convention_constraints"].into_iter().flat_map(|k| nd2()[k].as_array().unwrap());
        let budgets: Vec<&J> = constraints().filter(|c| c.get("kind").is_some()).collect();
        assert!(!budgets.is_empty());
        for c in budgets {
            assert_eq!(c["kind"], "budget");
            let key = c["limit"].as_str().unwrap();
            assert!(names.contains(&format!("nd2.{key}").as_str()), "{key}");
            assert!(!c["message"].as_str().unwrap().starts_with("budget:"));
            // the limit in force, the caller's value where it set one
            assert!(c["message"].as_str().unwrap().contains(&format!("{{{key}}}")), "{key}");
        }
        let components = constraints().find(|c| c["limit"] == "components").unwrap();
        let limits = crate::limits::Limits::new([("nd2.components", 2048)]).unwrap();
        let rules = crate::rules::bound("nd2", &limits);
        let env: Env = [("components".to_string(), rules.limit_value("components"))].into();
        assert_eq!(
            refusal(components, &env, &rules),
            Error::over("nd2.components", "more than 2048 components"),
        );
    }

    /// A constraint naming a limit that is no budget of the model is a bug of the schema's.
    #[test]
    fn a_constraint_naming_no_budget_is_an_internal_error() {
        let c = serde_json::json!({"require": "false", "message": "m", "kind": "budget", "limit": "chunk_magic"});
        let e = refusal(&c, &Env::new(), &crate::rules::defaults("nd2"));
        assert_eq!(e, Error::internal("the constraint's limit chunk_magic is no budget"));
    }
}
