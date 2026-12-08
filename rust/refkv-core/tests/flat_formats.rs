//! The goal of making every profile its own format (d-v-b/refkv#459): no format is a child of
//! another's parser. A format has its own detector, rules, description, projection and run; it has
//! a parser of its own only where it reads bytes differently from the formats whose routines it
//! shares (OME-Zarr, say, reads a store as Zarr does, so it has none). Code several formats share
//! is a routine (a module named `read` in a format's module, on the parse side, or `write` in its
//! projection's), which enforces no format's rules and names no parser, store run, profile or
//! description, or a shared module (a module of `src/formats`, `src/project` or `src/layouts` that
//! is no format's), which names no format's code but its routines. One input may still be readable
//! by several formats (an Imaris file is an HDF5 file): the chooser picks one by its detectors'
//! precedence, and naming a format reads the input with that format alone.
//!
//! Today three families are not flat: a parent whose parser a child refines (the registry's
//! `chosen_by`, the parent's `Refine` hooks and the generated `refinements` tables), and children
//! that use the parent's parser or projection. `PENDING` lists the families and `PENDING_USES` the
//! uses of one format's code by another's (or by a routine or a shared module); each change that
//! makes a family flat, or ends a use, removes it, and an entry that is no longer true fails the
//! test, so both lists stay true.
//!
//! The scan reads the modules under `src/formats`, `src/project` and `src/layouts`, where a
//! format's code lives, as the compiler mounts them (from build.rs's mounts and each module's `mod`
//! declarations), and resolves each path in them from the crate's root. It sees no use through a
//! renamed or glob-imported module of those (none is made), nor a format's code kept elsewhere.

mod common;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use refkv_core::run::store::{StoreFormat, StoreRun};
use refkv_core::run::{Format, Run};

/// A family of formats that was a parent and its children, by profile.
struct Family {
    parent: &'static str,
    children: &'static [&'static str],
}

const FAMILIES: &[Family] = &[
    Family { parent: "tiff", children: &["ndpi", "qptiff"] },
    Family { parent: "hdf5", children: &["h5j", "ims"] },
    Family { parent: "zarr2", children: &["ome-zarr"] },
];

/// The families that are not flat yet, by their parent's profile.
const PENDING: &[&str] = &["tiff", "hdf5", "zarr2"];

/// The uses of a format's code (its module, or its projection's) other than its routines, by a
/// module that is not that format's: each the user and the used, as `unit_of` names them.
const PENDING_USES: &[(&str, &str)] = &[
    // the families' (d-v-b/refkv#459), each ended by the change that makes its family flat
    ("ndpi", "tiff"),
    ("qptiff", "tiff"),
    ("project::tiled", "tiff"),
    ("h5j", "hdf5"),
    ("ims", "hdf5"),
    ("project::hdf5_nodes", "hdf5"),
    ("ome_zarr", "zarr2"),
    ("project::zarr2_nodes", "zarr2"),
    ("project::zarr3_nodes", "zarr3"),
    // the others, which wait on whether the rule covers them: a format that reads another's
    // container or embeds its stream, a layout of a format, a format's parsing shared with the
    // projection, and the codec routines by name
    ("vsi", "tiff"),
    ("h5j", "mp4"),
    ("mrc_dataset", "mrc"),
    ("formats::zarr_stored", "npy"),
    ("project::data_type", "npy"),
    ("project::zarr2_nodes", "npy"),
    ("project::routines", "czi"),
    ("project::routines", "dicom"),
    ("project::routines", "npy"),
    ("project::routines", "tiff"),
    ("project::routines", "vsi"),
];

/// The top modules that hold formats and the modules they share.
const ROOTS: &[&str] = &["formats", "layouts", "project"];

/// The segment after a format's module that names its routine module: `read` in
/// `formats::<m>` (or `layouts::<m>`), `write` in `project::<m>`.
fn routine(root: &str) -> &'static str {
    if root == "project" { "write" } else { "read" }
}

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn p(s: &str) -> Vec<String> {
    s.split("::").map(str::to_string).collect()
}

/// A registry entry (formats/<name>/profile.json).
struct Entry {
    name: String,
    module: String,
    layout: bool,
    chosen_by: Option<String>,
}

fn registry() -> Vec<Entry> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(common::root().join("formats")).unwrap() {
        let Ok(text) = std::fs::read_to_string(e.unwrap().path().join("profile.json")) else { continue };
        let j: serde_json::Value = serde_json::from_str(&text).unwrap();
        let name = j["name"].as_str().unwrap().to_string();
        v.push(Entry {
            module: name.replace('-', "_"),
            layout: j["kind"] == "layout",
            chosen_by: j["chosen_by"].as_str().map(str::to_string),
            name,
        });
    }
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

#[derive(PartialEq, Debug, Clone)]
enum Token {
    Ident(String),
    Path,
    Open,
    Close,
    Comma,
    Semi,
    Punct(char),
}

/// The tokens of `text` that paths and module declarations are made of: no comments, strings or
/// characters.
fn tokens(text: &str) -> Vec<Token> {
    let c: Vec<char> = text.chars().collect();
    let mut v = Vec::new();
    let mut i = 0;
    let quoted = |i: usize, hashes: usize, raw: bool| -> usize {
        // the index past a string whose opening quote is at i, closed by a quote and `hashes` #s (a
        // raw string has no escapes)
        let mut k = i + 1;
        while k < c.len() {
            if !raw && c[k] == '\\' {
                k += 2;
                continue;
            }
            if c[k] == '"' && (0..hashes).all(|h| c.get(k + 1 + h) == Some(&'#')) {
                return k + 1 + hashes;
            }
            k += 1;
        }
        k
    };
    while i < c.len() {
        let x = c[i];
        if x == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if x == '/' && c.get(i + 1) == Some(&'*') {
            let mut depth = 0;
            while i < c.len() {
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if x == '"' {
            i = quoted(i, 0, false);
        } else if x == '\'' {
            // a character ('x', '\n', '\u{..}'), or a lifetime, whose name is read next
            if c.get(i + 1) == Some(&'\\') {
                i += 3; // past the escaped character, which may be a quote
                while i < c.len() && c[i] != '\'' {
                    i += 1;
                }
                i += 1;
            } else if c.get(i + 2) == Some(&'\'') {
                i += 3;
            } else {
                i += 1;
            }
        } else if x.is_ascii_alphabetic() || x == '_' {
            let start = i;
            while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            let id: String = c[start..i].iter().collect();
            let mut hashes = 0;
            while c.get(i + hashes) == Some(&'#') {
                hashes += 1;
            }
            if (id == "r" || id == "br") && c.get(i + hashes) == Some(&'"') {
                i = quoted(i + hashes, hashes, true);
            } else if id == "b" && c.get(i) == Some(&'"') {
                i = quoted(i, 0, false);
            } else if id == "r" && hashes == 1 {
                i += 1; // a raw identifier, read next
            } else {
                v.push(Token::Ident(id));
            }
        } else if x.is_ascii_digit() {
            while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '_') {
                i += 1;
            }
        } else {
            i += 1;
            v.push(match x {
                ':' if c.get(i) == Some(&':') => {
                    i += 1;
                    Token::Path
                }
                '{' => Token::Open,
                '}' => Token::Close,
                ',' => Token::Comma,
                ';' => Token::Semi,
                _ if x.is_whitespace() => continue,
                _ => Token::Punct(x),
            });
        }
    }
    v
}

/// The path at `t[*at..]` after `prefix`, with each of its groups (`::{a, b::c, self}`) expanded,
/// into `out`; `*at` moves past it.
fn path(t: &[Token], at: &mut usize, prefix: Vec<String>, out: &mut Vec<Vec<String>>) {
    let mut p = prefix;
    loop {
        match t.get(*at) {
            Some(Token::Ident(id)) => {
                if id != "self" {
                    p.push(id.clone());
                }
                *at += 1;
            }
            Some(Token::Open) => {
                *at += 1;
                while !matches!(t.get(*at), Some(Token::Close) | None) {
                    if t[*at] == Token::Comma {
                        *at += 1;
                        continue;
                    }
                    let before = *at;
                    path(t, at, p.clone(), out);
                    while !matches!(t.get(*at), Some(Token::Comma | Token::Close) | None) {
                        *at += 1;
                    }
                    if *at == before {
                        *at += 1;
                    }
                }
                *at += 1;
                return;
            }
            _ => break,
        }
        if t.get(*at) == Some(&Token::Path) {
            *at += 1;
        } else {
            break;
        }
    }
    out.push(p);
}

/// What the source `text` of the module `module` names: the paths, from the crate's root, that
/// start at `crate`, `super`, `self`, a root (in inline `mod` blocks, from the block's module), a
/// module the source declares or one of `bare` (the modules in scope by name, such as the formats
/// a root mounts), the modules it declares from other files (`mod x;`), whether it has a `#[path]`,
/// and whether its braces balance (a source that compiles does, so one that does not is misread).
struct Read {
    paths: Vec<Vec<String>>,
    declared: Vec<String>,
    attributed: bool,
    balanced: bool,
}

fn read(text: &str, module: &[String], bare: &BTreeSet<String>) -> Read {
    let t = tokens(text);
    let mut r = Read { paths: Vec::new(), declared: Vec::new(), attributed: false, balanced: true };
    let mut inline: Vec<(String, usize)> = Vec::new();
    let mut depth = 0;
    let mut at = 0;
    let ident = |k: usize| match t.get(k) {
        Some(Token::Ident(id)) => Some(id.as_str()),
        _ => None,
    };
    let mut bare = bare.clone();
    for k in 0..t.len() {
        if ident(k) == Some("mod") && (k == 0 || t[k - 1] != Token::Path)
            && let Some(name) = ident(k + 1)
            && matches!(t.get(k + 2), Some(Token::Semi | Token::Open))
        {
            bare.insert(name.to_string());
        }
    }
    while at < t.len() {
        let here: Vec<String> = module.iter().cloned().chain(inline.iter().map(|(m, _)| m.clone())).collect();
        if t[at] == Token::Punct('#') && t.get(at + 1) == Some(&Token::Punct('[')) && ident(at + 2) == Some("path") {
            r.attributed = true;
        }
        if ident(at) == Some("mod") && at.checked_sub(1).is_none_or(|k| t[k] != Token::Path)
            && let Some(name) = ident(at + 1)
        {
            match t.get(at + 2) {
                Some(Token::Semi) if inline.is_empty() => r.declared.push(name.to_string()),
                Some(Token::Open) => {
                    depth += 1;
                    inline.push((name.to_string(), depth));
                    at += 3;
                    continue;
                }
                _ => {}
            }
        }
        match &t[at] {
            Token::Open => depth += 1,
            Token::Close => {
                if inline.last().is_some_and(|(_, d)| *d == depth) {
                    inline.pop();
                }
                match depth.checked_sub(1) {
                    Some(d) => depth = d,
                    None => r.balanced = false,
                }
            }
            _ => {}
        }
        let starts = at == 0 || t[at - 1] != Token::Path;
        let base = match ident(at) {
            Some(id) if starts && t.get(at + 1) == Some(&Token::Path) => match id {
                "crate" => Some((Vec::new(), at + 2)),
                "self" => Some((here, at + 2)),
                "super" => {
                    let mut m = here;
                    let mut k = at;
                    while ident(k) == Some("super") && t.get(k + 1) == Some(&Token::Path) {
                        m.pop();
                        k += 2;
                    }
                    Some((m, k))
                }
                _ if ROOTS.contains(&id) => Some((Vec::new(), at)),
                _ if bare.contains(id) => Some((module.to_vec(), at)),
                _ => None,
            },
            _ => None,
        };
        match base {
            Some((prefix, from)) => {
                at = from;
                path(&t, &mut at, prefix, &mut r.paths);
            }
            None => at += 1,
        }
    }
    r.balanced &= depth == 0;
    r
}

/// The sources the scan reads, by path under `src/`, each the module the compiler mounts it as:
/// the roots' `mod.rs`, each profile's `formats/<m>/mod.rs` (`formats::<m>`, or `layouts::<m>` for
/// a layout) and `project.rs` (`project::<m>`), as build.rs mounts them with `#[path]`, and the
/// modules each of those declares, in turn.
fn mounts(registry: &[Entry]) -> BTreeMap<PathBuf, Vec<String>> {
    let mut queue: VecDeque<(PathBuf, Vec<String>, bool)> = VecDeque::new();
    for root in ROOTS {
        queue.push_back((PathBuf::from(root).join("mod.rs"), p(root), true));
    }
    for e in registry {
        let dir = PathBuf::from("formats").join(&e.module);
        let root = if e.layout { "layouts" } else { "formats" };
        queue.push_back((dir.join("mod.rs"), vec![root.into(), e.module.clone()], true));
        if src().join(&dir).join("project.rs").is_file() {
            queue.push_back((dir.join("project.rs"), vec!["project".into(), e.module.clone()], true));
        }
    }
    let mut mounted = BTreeMap::new();
    while let Some((file, module, owns_dir)) = queue.pop_front() {
        let text = std::fs::read_to_string(src().join(&file)).unwrap();
        let r = read(&text, &module, &BTreeSet::new());
        assert!(r.balanced, "{}: the scan misread it (its braces do not balance)", file.display());
        assert!(!r.attributed, "{}: the scan does not follow #[path]", file.display());
        // a mod.rs, or a file mounted with #[path], declares the modules of its own directory
        let dir = if owns_dir { file.parent().unwrap().to_path_buf() } else { file.with_extension("") };
        for name in r.declared {
            let (flat, nested) = (dir.join(format!("{name}.rs")), dir.join(&name).join("mod.rs"));
            let (child, owns) = if src().join(&flat).is_file() { (flat, false) } else { (nested, true) };
            assert!(src().join(&child).is_file(), "{}: mod {name} has no source", file.display());
            queue.push_back((child, module.iter().cloned().chain([name]).collect(), owns));
        }
        // a file a literal `include!` reads is the including module's own text
        for (at, _) in text.match_indices("include!(\"") {
            let name = text[at + 10..].split('"').next().unwrap();
            let included = file.parent().unwrap().join(name);
            assert!(src().join(&included).is_file(), "{}: include! of {name} has no source", file.display());
            queue.push_back((included, module.clone(), false));
        }
        mounted.insert(file, module);
    }
    mounted
}

/// The modules of the registry's profiles.
fn modules(registry: &[Entry]) -> BTreeSet<String> {
    registry.iter().map(|e| e.module.clone()).collect()
}

/// The unit a path (from the crate's root) is in, by the modules `mounted` (each a module path):
/// `<m>` for a format's code (its module or its projection's), `<m>::read` / `<m>::write` for its
/// routines (mounted modules of those names), `<root>::<x>` for a shared module mounted at
/// `<root>::<x>`, `<root>` for the rest of a root (its `mod.rs`'s own items), None outside the roots.
fn unit_of(path: &[String], modules: &BTreeSet<String>, mounted: &BTreeSet<Vec<String>>) -> Option<String> {
    let root = path.first()?.as_str();
    if !ROOTS.contains(&root) {
        return None;
    }
    let Some(m) = path.get(1) else { return Some(root.to_string()) };
    if modules.contains(m) {
        let r = routine(root);
        let routine = path.len() >= 3 && path[2] == r && mounted.contains(&path[..3]);
        return Some(if routine { format!("{m}::{r}") } else { m.clone() });
    }
    Some(if mounted.contains(&path[..2]) { format!("{root}::{m}") } else { root.to_string() })
}

/// Whether `unit` is a shared module (`unit_of`'s `<root>` or `<root>::<x>`).
fn is_shared(unit: &str) -> bool {
    ROOTS.iter().any(|r| unit == *r || unit.strip_prefix(r).is_some_and(|rest| rest.starts_with("::")))
}

/// The scan of the sources: each use of a format's code but its routines, or of a shared module,
/// by a unit that is not it (the user's and the used's units, and where), and each source's unit
/// and paths.
struct Scan {
    uses: BTreeMap<(String, String), Vec<String>>,
    sources: Vec<(PathBuf, String, Vec<Vec<String>>, String)>,
}

fn scan(registry: &[Entry]) -> Scan {
    let modules = modules(registry);
    let mounted = mounts(registry);
    let known: BTreeSet<Vec<String>> = mounted.values().cloned().collect();
    for dir in ROOTS {
        for path in files(&src().join(dir)) {
            let rel = path.strip_prefix(src()).unwrap().to_path_buf();
            assert!(mounted.contains_key(&rel), "{}: a source the scan does not mount", rel.display());
        }
    }
    let mut s = Scan { uses: BTreeMap::new(), sources: Vec::new() };
    for (rel, module) in &mounted {
        let text = std::fs::read_to_string(src().join(rel)).unwrap();
        let user = unit_of(module, &modules, &known).unwrap();
        // a root's mod.rs has the formats it mounts in scope by name
        let bare: BTreeSet<String> = known.iter()
            .filter(|k| module.len() == 1 && k.len() == 2 && k[0] == module[0] && modules.contains(&k[1]))
            .map(|k| k[1].clone())
            .collect();
        let r = read(&text, module, &bare);
        assert!(r.balanced, "{}: the scan misread it (its braces do not balance)", rel.display());
        let paths = r.paths;
        for p in &paths {
            let Some(used) = unit_of(p, &modules, &known) else { continue };
            if (modules.contains(&used) || is_shared(&used)) && used != user {
                let at = format!("{}: {}", rel.display(), p.join("::"));
                s.uses.entry((user.clone(), used)).or_default().push(at);
            }
        }
        s.sources.push((rel.clone(), user, paths, text));
    }
    s
}

/// The Rust sources under `dir`.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            v.extend(files(&p));
        } else if p.extension().is_some_and(|x| x == "rs") {
            v.push(p);
        }
    }
    v
}

/// No format's code is used by another format's, by a routine or by a shared module, but the uses
/// `PENDING_USES` lists, each of which is still made.
#[test]
fn no_format_uses_another_formats_code_but_its_routines() {
    let registry = registry();
    let modules = modules(&registry);
    let mut found = scan(&registry).uses;
    found.retain(|(_, used), _| modules.contains(used));
    let pending: BTreeSet<(String, String)> =
        PENDING_USES.iter().map(|&(a, b)| (a.to_string(), b.to_string())).collect();
    let mut wrong = Vec::new();
    for ((user, used), at) in &found {
        if !pending.contains(&(user.clone(), used.clone())) {
            wrong.push(format!("{user} uses {used}:\n    {}", at.join("\n    ")));
        }
    }
    for (user, used) in &pending {
        if !found.contains_key(&(user.clone(), used.clone())) {
            wrong.push(format!("{user} no longer uses {used}, so it is no longer PENDING_USES"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The way `from` reaches `to` by uses, through shared modules only: each unit on the way.
fn reach(uses: &BTreeMap<(String, String), Vec<String>>, from: &str, to: &str) -> Option<Vec<String>> {
    let mut came: BTreeMap<String, String> = BTreeMap::new();
    let mut queue = VecDeque::from([from.to_string()]);
    while let Some(u) = queue.pop_front() {
        for (_, used) in uses.keys().filter(|(user, _)| *user == u) {
            if came.contains_key(used) || used == from {
                continue;
            }
            came.insert(used.clone(), u.clone());
            if used == to {
                let mut way = vec![to.to_string()];
                while let Some(prev) = came.get(way.last().unwrap()) {
                    way.push(prev.clone());
                    if prev == from {
                        break;
                    }
                }
                way.reverse();
                return Some(way);
            }
            if is_shared(used) {
                queue.push_back(used.clone());
            }
        }
    }
    None
}

/// Whether a source's code holds a parent's hooks for its children: a `Refine` trait, the mount of
/// the generated `refinements` tables (`mod refinements`), or a path into them.
fn hooks(t: &[Token], paths: &[Vec<String>]) -> bool {
    let pair = |a: &str, b: &str| t.windows(2).any(|w| w == [Token::Ident(a.into()), Token::Ident(b.into())]);
    pair("trait", "Refine") || pair("mod", "refinements") || paths.iter().any(|p| p.iter().any(|s| s == "refinements"))
}

/// The sources anywhere under `src/` that hold hooks, by path under `src/`.
fn hooks_anywhere() -> Vec<String> {
    let mut found = Vec::new();
    for path in files(&src()) {
        let text = std::fs::read_to_string(&path).unwrap();
        let r = read(&text, &[], &BTreeSet::new());
        assert!(r.balanced, "{}: the scan misread it (its braces do not balance)", path.display());
        if hooks(&tokens(&text), &r.paths) {
            found.push(path.strip_prefix(src()).unwrap().display().to_string());
        }
    }
    found.sort();
    found
}

/// What keeps `f` from being flat: a child the registry still gives a parent, the parent's hooks
/// for its children, a child and the parent of which one reaches the other (directly or through
/// shared modules), and a child with no format of its own that a detector chooses.
fn not_flat(f: &Family, registry: &[Entry], s: &Scan) -> Vec<String> {
    let mut why = Vec::new();
    let parent = f.parent.replace('-', "_");
    for (rel, user, paths, text) in &s.sources {
        if *user == parent && hooks(&tokens(text), paths) {
            why.push(format!("src/{}: the parent's hooks for its children", rel.display()));
        }
    }
    for child in f.children {
        let e = registry.iter().find(|e| e.name == *child).unwrap();
        if let Some(by) = &e.chosen_by {
            why.push(format!("formats/{child}/profile.json: chosen_by {by}"));
        }
        for (a, b) in [(e.module.as_str(), parent.as_str()), (parent.as_str(), e.module.as_str())] {
            if let Some(way) = reach(&s.uses, a, b) {
                why.push(format!("{a} reaches {b}: {}", way.join(" -> ")));
            }
        }
        let own = match Format::from_name(child) {
            Some(format) => Format::SNIFFED.contains(&format),
            None => StoreFormat::from_name(child).is_some_and(|s| StoreFormat::CHOSEN.iter().any(|(f, _)| *f == s)),
        };
        if !own {
            why.push(format!("{child}: no format of its own that a detector chooses"));
        }
    }
    why
}

/// Every family is flat but those `PENDING` lists, and each of those is not flat yet; no profile
/// names a parent outside the families; while no family is pending, no hooks remain anywhere.
#[test]
fn every_profile_is_its_own_format() {
    let registry = registry();
    let s = scan(&registry);
    let mut wrong = Vec::new();
    for e in &registry {
        if let Some(by) = &e.chosen_by
            && !FAMILIES.iter().any(|f| f.parent == by.as_str() && f.children.contains(&e.name.as_str()))
        {
            wrong.push(format!("formats/{}/profile.json: chosen_by {by}, a parent no family lists", e.name));
        }
    }
    for f in FAMILIES {
        let why = not_flat(f, &registry, &s);
        match (PENDING.contains(&f.parent), why.is_empty()) {
            (true, true) => wrong.push(format!("{}: flat, so no longer PENDING", f.parent)),
            (false, false) => wrong.push(format!("{}: not flat:\n  {}", f.parent, why.join("\n  "))),
            _ => {}
        }
    }
    // read every source under src/ always, so that a source the scan cannot read fails now
    let anywhere = hooks_anywhere();
    if PENDING.is_empty() {
        for rel in anywhere {
            wrong.push(format!("src/{rel}: hooks remain, though no family is pending"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A run's error as the naming test sees it: a rejection by the format's rules, or a failure (a
/// budget is no rule of the format: the caller raises it).
fn outcome(e: refkv_core::error::Error) -> String {
    match (e.is_rejection(), e.limit()) {
        (true, None) => format!("rejected: {e}"),
        _ => format!("failed: {e}"),
    }
}

/// The fixtures a manifest gives `profile`, each its key and path.
fn fixtures_of(profile: &str) -> Vec<(String, PathBuf)> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(common::root().join("formats")).unwrap() {
        let Ok(text) = std::fs::read_to_string(e.unwrap().path().join("conformance/manifest.jsonl")) else { continue };
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let j: serde_json::Value = serde_json::from_str(line).unwrap();
            let (Some(key), Some(p)) = (j["input"].as_str(), j["plain"]["profile"].as_str()) else { continue };
            let path = common::fixture(key);
            if p == profile && path.exists() {
                v.push((key.to_string(), path));
            }
        }
    }
    v.sort();
    v
}

/// The format a file run of `format`, named, reads the file at `path` as, or its rejection.
fn file_named(format: Format, path: &Path) -> Result<&'static str, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).unwrap();
    let run = |file: &mut std::fs::File| -> refkv_core::error::Res<&'static str> {
        let mut r = Run::new(format, file.metadata().unwrap().len(), false, 4);
        r.named()?;
        while let Some(reqs) = r.poll()? {
            for (k, q) in reqs.iter().enumerate() {
                let parts = q.spans.iter().map(|&(a, e)| {
                    let mut b = vec![0; (e - a) as usize];
                    file.seek(SeekFrom::Start(a)).unwrap();
                    file.read_exact(&mut b).unwrap();
                    b
                }).collect();
                r.complete(k, Some(parts), 0.0)?;
            }
        }
        if r.beside() {
            return beside_named(format, path);
        }
        Ok(r.finish_copied()?.format.name())
    };
    run(&mut file).map_err(outcome)
}

/// The profile a store run of `format`, named, reads the file at `path` as, with the files beside
/// it that it names (spec/zarrify.md §1.9
/// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>): a
/// file that names siblings is read so. A probe is found as a host that lists finds it (the
/// section's **Case**, `beside::found_key`, for a format whose `case` is set; at its key otherwise).
fn beside_named(format: Format, path: &Path) -> refkv_core::error::Res<&'static str> {
    use refkv_core::error::Error;
    let store = StoreFormat::from_name(format.name())
        .ok_or_else(|| Error::internal(format!("{} has no store run", format.name())))?;
    let dir = path.parent().unwrap();
    let list = |d: &str| -> Option<Vec<String>> {
        std::fs::read_dir(dir.join(d)).ok().map(|e| e.map(|e| e.unwrap().file_name().into_string().unwrap()).collect())
    };
    let read = |key: &str| std::fs::read(dir.join(key)).ok();
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    let size = std::fs::metadata(path).unwrap().len();
    let mut r = StoreRun::new(store, vec![(name, size)], 4)?;
    r.named()?;
    while let Some(reqs) = r.poll()? {
        if reqs.is_empty() {
            for k in r.probes() {
                // a host folds case only for a format that asks it to (`case`)
                let found = if store.case() {
                    let found = refkv_core::parse::beside::found_key(&k, list);
                    found.map_err(|(a, b)| Error::Rejected(format!("{a} {b}")))?
                } else {
                    Some(k.clone())
                };
                match found.filter(|f| dir.join(f).is_file()) {
                    Some(f) if f == k => r.found(Some(std::fs::metadata(dir.join(&f)).unwrap().len()))?,
                    Some(f) => r.found_as(std::fs::metadata(dir.join(&f)).unwrap().len(), &f)?,
                    None => r.found(None)?,
                }
            }
            continue;
        }
        for (k, q) in reqs.iter().enumerate() {
            let object = read(&q.key)
                .ok_or_else(|| refkv_core::error::Error::internal(format!("no object {:?}", q.key)))?;
            r.complete(k, q.spans.iter().map(|&(a, e)| object[a as usize..e as usize].to_vec()).collect())?;
        }
    }
    Ok(r.profile())
}

/// The profile a store run of `format`, named, reads the store at `path` as, or its rejection.
fn store_named(format: StoreFormat, path: &Path) -> Result<&'static str, String> {
    let files = common::walk(path);
    let objects: Vec<&Vec<u8>> = files.values().collect();
    let run = || -> refkv_core::error::Res<&'static str> {
        let mut r = StoreRun::new(format, common::listing(&files), 4)?;
        r.named()?;
        common::drive(&mut r, &objects)?;
        Ok(r.profile())
    };
    run().map_err(outcome)
}

/// Naming a family's parent reads each of its children's fixtures with the parent's parser alone:
/// the run is the parent's, or the parent rejects the input by its own rules; it is never a run of
/// the child. (So either format can be asked for, whatever detector would choose.) Each child has
/// fixtures, and the parent reads some of each family's.
#[test]
fn naming_a_parent_reads_its_childrens_inputs_as_its_own() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for f in FAMILIES {
        let mut read = 0;
        for child in f.children {
            let fixtures = fixtures_of(child);
            if fixtures.is_empty() {
                wrong.push(format!("{child}: no fixtures"));
            }
            for (key, path) in fixtures {
                let got = match (Format::from_name(f.parent), StoreFormat::from_name(f.parent)) {
                    (Some(format), _) if path.is_file() => file_named(format, &path),
                    (_, Some(format)) if path.is_dir() => store_named(format, &path),
                    _ => Err(format!("failed: {} reads no input like {key}", f.parent)),
                };
                checked += 1;
                match got {
                    Ok(p) if p == f.parent => read += 1,
                    Err(e) if e.starts_with("rejected") => {}
                    other => wrong.push(format!("{key} named {}: {other:?}", f.parent)),
                }
            }
        }
        if read == 0 {
            wrong.push(format!("{} reads none of its children's fixtures", f.parent));
        }
    }
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
}


/// The scan resolves paths from the crate's root (`super`, `self`, groups, a root, inline `mod`
/// blocks; not comments, strings or characters), mounts sources as the compiler does, and names
/// each path's unit.
#[test]
fn the_scan_resolves_paths_mounts_sources_and_names_units() {
    let text = r####"use super::super::tiff::{self, plan::{A, B}};
        let n = super::frame(b); // crate::formats::mp4
        /* crate::formats::mp4 /* nested */ crate::formats::mp4 */
        let r = crate::formats::zarr2::Refine; let s = "crate::formats::mp4 \" crate::formats::mp4";
        let t = r#"crate::formats::mp4 " crate::formats::mp4"#; let open = '{'; let q = '\'';
        use crate::{formats::{npy, dicom::syntax}, ir::Ir};
        fn f<'a>(x: &'a u8) { use self::x::Y; }
        mod tests { use super::super::hdf5::X; mod deeper { fn g() { super::Z; } } }
        let c = a::b::c; let d = formats::hdf5::read::X;
        let e = ('\'','"'); let f = crate::formats::caught::E; let g = r"raw\"; let h = crate::formats::raw::H;
        mod plan; let k = plan::P; let l = tiff::T;"####;
    let want: Vec<Vec<String>> = [
        "formats::tiff", "formats::tiff::plan::A", "formats::tiff::plan::B", "formats::ndpi::frame",
        "formats::zarr2::Refine", "formats::npy", "formats::dicom::syntax", "ir::Ir",
        "formats::ndpi::describe::x::Y", "formats::ndpi::hdf5::X", "formats::ndpi::describe::tests::Z",
        "formats::hdf5::read::X", "formats::caught::E", "formats::raw::H", "formats::ndpi::describe::plan::P",
        "formats::ndpi::describe::tiff::T",
    ].iter().map(|s| p(s)).collect();
    let r = read(text, &p("formats::ndpi::describe"), &["tiff".to_string()].into());
    assert_eq!(r.paths, want);
    assert!(r.balanced);
    for unbalanced in ["fn f() { } }", "fn f() {", "let s = \"{\"; }"] {
        assert!(!read(unbalanced, &[], &BTreeSet::new()).balanced, "{unbalanced}");
    }

    let registry = registry();
    let mounted = mounts(&registry);
    for (path, module) in [
        ("formats/h5j/project.rs", "project::h5j"),
        ("formats/zarr2/layer.rs", "project::zarr2::layer"),
        ("formats/ndpi/plan/grid.rs", "project::ndpi::plan::grid"),
        ("formats/ndpi/describe.rs", "formats::ndpi::describe"),
        ("formats/h5j/mod.rs", "formats::h5j"),
        ("formats/mrc_dataset/mod.rs", "layouts::mrc_dataset"),
        ("project/tiled.rs", "project::tiled"),
        ("project/mod.rs", "project"),
    ] {
        assert_eq!(mounted.get(Path::new(path)), Some(&p(module)), "{path}");
    }

    let modules = modules(&registry);
    let known: BTreeSet<Vec<String>> =
        ["project::tiled", "formats::zarr_stored", "formats::hdf5::read", "project::hdf5::write"].map(p).into();
    for (path, unit) in [
        ("formats::hdf5::Hdf5", Some("hdf5")),
        ("formats::hdf5::read::X", Some("hdf5::read")),
        ("project::hdf5::write::X", Some("hdf5::write")),
        ("project::hdf5::read::X", Some("hdf5")),
        ("formats::tiff::read::X", Some("tiff")),
        ("project::mrc::image", Some("mrc")),
        ("layouts::mrc_dataset::X", Some("mrc_dataset")),
        ("project::tiled::X", Some("project::tiled")),
        ("formats::zarr_stored::X", Some("formats::zarr_stored")),
        ("project::along", Some("project")),
        ("formats::refinements::HDF5", Some("formats")),
        ("ir::Ir", None),
    ] {
        assert_eq!(unit_of(&p(path), &modules, &known).as_deref(), unit, "{path}");
    }

    let uses: BTreeMap<(String, String), Vec<String>> = [
        ("ndpi", "project::tiled"), ("project::tiled", "project::routines"), ("project::routines", "tiff"),
        ("qptiff", "vsi"), ("vsi", "tiff"),
    ].iter().map(|&(a, b)| ((a.to_string(), b.to_string()), Vec::new())).collect();
    let way = ["ndpi", "project::tiled", "project::routines", "tiff"].map(String::from).to_vec();
    assert_eq!(reach(&uses, "ndpi", "tiff"), Some(way));
    assert_eq!(reach(&uses, "qptiff", "tiff"), None, "a format is no shared module to reach through");
    assert_eq!(reach(&uses, "tiff", "ndpi"), None);

    for (text, want) in [
        ("let f = |x| crate::formats::refinements::chosen_by(x);", true),
        ("use crate::formats::refinements::TIFF as REFINEMENTS;", true),
        ("pub mod refinements { include!(concat!(env!(\"OUT_DIR\"), \"/refinements.rs\")); }", true),
        ("pub trait Refine: Sync {}", true),
        ("fn refine() {} // crate::formats::refinements", false),
    ] {
        let paths = read(text, &p("run"), &BTreeSet::new()).paths;
        assert_eq!(hooks(&tokens(text), &paths), want, "{text}");
    }
}
