//! The intermediate representation (design/ARCHITECTURE.md §3
//! <https://github.com/d-v-b/refkv/blob/main/design/ARCHITECTURE.md#3-proposal-an-intermediate-representation>),
//! held as columns.
//!
//! An element is one row of dense columns (kind, parent, name, name index, type,
//! space, extent) plus sparse side tables, sorted by element id, for what few
//! elements carry: decoded value bytes, a form (the geometry, codec, recipe or
//! transform of a `data` or `derived` element), an alias target, and runs.
//!
//! **Runs.** A run is one subtree that stands for `count` identically shaped
//! subtrees, member `j` being member 0 with every extent shifted by `j × stride`
//! and its root's name index increased by `j`. Only the run's root carries the
//! run; its descendants belong to it. A parser does not build runs: it emits
//! subtrees one by one and calls [`Ir::fold`] after each, which folds the new
//! subtree into its previous sibling when the two have the same shape (kinds,
//! names, types, lengths, values and forms) at a constant stride, so a run costs
//! one subtree whatever its count. Runs do not nest, and hold no derived content.
//!
//! **Spaces.** An element's extent is in the source (space 0) or, under a
//! `derived` element `d`, in `d`'s derived bytes (space `d`).

pub mod canon;
pub mod check;
pub mod form;
pub mod transform;
pub mod types;

use crate::error::Error;

pub use form::{Form, Forms, RecipePart};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub const STRUCT: u8 = 0;
pub const VALUE: u8 = 1;
pub const DATA: u8 = 2;
pub const DERIVED: u8 = 3;
pub const ALIAS: u8 = 4;
pub const GAP: u8 = 5;
/// An object of a store (design/IR.md §4
/// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>): a source of its own,
/// whose extent `(0, size)` its descendants' extents index.
pub const OBJECT: u8 = 6;
pub const KINDS: [&str; 7] = ["struct", "value", "data", "derived", "alias", "gap", "object"];
/// The most objects a store IR describes (design/IR.md §4
/// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>).
pub const MAX_OBJECTS: u64 = 1 << 24;
pub const NONE: u32 = u32::MAX;
pub const NO_INDEX: u64 = u64::MAX;

pub fn is_leaf(kind: u8) -> bool {
    matches!(kind, VALUE | DATA | DERIVED | GAP)
}

/// `%`, `/` and `~` of a source text, percent-encoded (`%25`, `%2F`, `%7E`).
fn escape_name(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '%' => s.push_str("%25"),
            '/' => s.push_str("%2F"),
            '~' => s.push_str("%7E"),
            c => s.push(c),
        }
    }
    s
}

/// The (name, name index) of siblings named by texts the source gives (an ND2
/// chunk's, LV record's or XML element's name; formats/nd2/source-model.md
/// <https://github.com/d-v-b/refkv/blob/main/formats/nd2/source-model.md#elements>), in order:
/// a text that is not empty, holds no `/` or `~`, is none of the parent's `fixed`
/// names and is the first of its siblings' with that text is the name itself, with
/// no index; any other is the text with `%`, `/` and `~` percent-encoded, then `~`,
/// with the number of earlier siblings of that text as its index. So no full name
/// is empty, none repeats, and none holds `/`.
pub fn source_names<S: AsRef<str>>(texts: &[S], fixed: &[&str]) -> Vec<(String, u64)> {
    let mut seen: HashMap<&str, u64> = HashMap::new();
    texts
        .iter()
        .map(|t| {
            let t = t.as_ref();
            let k = seen.entry(t).or_insert(0);
            let earlier = *k;
            *k += 1;
            let plain = !t.is_empty() && !t.contains(['/', '~']) && !fixed.contains(&t);
            if plain && earlier == 0 {
                (t.to_string(), NO_INDEX)
            } else {
                (format!("{}~", escape_name(t)), earlier)
            }
        })
        .collect()
}

/// The source text of a name [`source_names`] gave: the inverse of its rule.
pub fn source_text(name: &str, nidx: u64) -> String {
    let Some(e) = name.strip_suffix('~').filter(|_| nidx != NO_INDEX) else {
        return name.to_string();
    };
    let mut out = Vec::with_capacity(e.len());
    let b = e.as_bytes();
    let mut k = 0;
    while k < b.len() {
        let code = if b[k] == b'%' { b.get(k + 1..k + 3) } else { None };
        match code {
            Some(b"25") => out.push(b'%'),
            Some(b"2F") => out.push(b'/'),
            Some(b"7E") => out.push(b'~'),
            _ => {
                out.push(b[k]);
                k += 1;
                continue;
            }
        }
        k += 3;
    }
    String::from_utf8(out).unwrap_or_else(|_| e.to_string())
}

/// The (name, name index) of a store key's segment (design/IR.md §4
/// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>), so that its full
/// name is the segment and chunk keys fold: a segment without `~` whose last characters are
/// digits is the text before them (with their leading zeros, but for the last digit) and
/// their value as the index (`0` is `("", 0)`, `a.12` is `("a.", 12)`, `007` is `("00",
/// 7)`), when the value is below 2^64 − 1; any other segment without `~` is the name, with no
/// index. A segment with `~`, and the segment of an object whose key is also a directory
/// (`shadowed`), is the segment with `%`, `/` and `~` percent-encoded, then `~`, with the
/// index 0 (1 when shadowed). So two segments, or a directory and an object of one key, never
/// have one full name.
pub fn key_name(seg: &str, shadowed: bool) -> (String, u64) {
    if shadowed || seg.contains('~') {
        return (format!("{}~", escape_name(seg)), shadowed as u64);
    }
    let d = seg.bytes().rev().take_while(|c| c.is_ascii_digit()).count();
    if d == 0 {
        return (seg.to_string(), NO_INDEX);
    }
    let digits = &seg[seg.len() - d..];
    let z = digits.bytes().take_while(|&c| c == b'0').count().min(d - 1);
    let r = &digits[z..];
    match r.parse::<u64>() {
        Ok(v) if v != NO_INDEX => (seg[..seg.len() - r.len()].to_string(), v),
        _ => (seg.to_string(), NO_INDEX),
    }
}

/// The key segment a (name, name index) of [`key_name`] gives back.
pub fn key_segment(name: &str, nidx: u64) -> String {
    match name.strip_suffix('~') {
        Some(e) if nidx == 0 || nidx == 1 => source_text(&format!("{e}~"), 0),
        _ if nidx == NO_INDEX => name.to_string(),
        _ => format!("{name}{nidx}"),
    }
}

/// The sources of a store IR's elements: `of[i]`, the object element `i` is in (itself for
/// an object; NONE for the root and the directories); `base[o]`, for an object `o`, the sum
/// of the sizes of the objects before it, in id order (the **virtual offset** of a byte of
/// `o` at `x` is `base[o] + x`: the store's objects end to end); `objects`, the objects in id
/// order. Empty for a file IR, where every extent is of source 0.
#[derive(Default, Clone)]
pub struct Sources {
    pub of: Vec<u32>,
    pub base: Vec<u64>,
    pub objects: Vec<u32>,
}

impl Sources {
    /// The virtual offset of element `i`'s start.
    pub fn vstart(&self, ir: &Ir, i: usize) -> u64 {
        match self.of.get(i) {
            Some(&o) if o != NONE => self.base[o as usize].wrapping_add(ir.start[i]),
            _ => ir.start[i],
        }
    }

    /// The object holding the virtual offset `v` (the last object of a length that starts at
    /// or before it), with its base: None for a file IR.
    pub fn at(&self, ir: &Ir, v: u64) -> Option<(u32, u64)> {
        let k = self.objects.partition_point(|&o| self.base[o as usize] <= v);
        self.objects[..k].iter().rev().find(|&&o| ir.len[o as usize] > 0)
            .map(|&o| (o, self.base[o as usize]))
    }
}

/// Strings stored once: names, types.
#[derive(Default, Clone)]
pub struct Interner {
    pub map: HashMap<String, u32>,
    pub list: Vec<String>,
}

impl Interner {
    pub fn id(&mut self, s: &str) -> u32 {
        if let Some(&i) = self.map.get(s) {
            return i;
        }
        let i = self.list.len() as u32;
        self.list.push(s.to_string());
        self.map.insert(s.to_string(), i);
        i
    }
    pub fn get(&self, i: u32) -> &str {
        &self.list[i as usize]
    }
    pub fn bytes(&self) -> usize {
        self.list.iter().map(|s| s.len() + 48).sum::<usize>()
    }
}

/// The resource limits of one run (design/ARCHITECTURE.md §3.5
/// <https://github.com/d-v-b/refkv/blob/main/design/ARCHITECTURE.md#35-resources-and-io>): exceeding
/// one rejects, naming it where the caller may set it (`fixed`, [`crate::limits`]).
#[derive(Clone, Debug)]
pub struct Budget {
    /// the limits the caller set, which keep their values as the store's objects are listed
    pub fixed: crate::limits::Limits,
    pub records: u64,
    pub elements: u64,
    pub read: u64,
    pub reads: u64,
    pub spent_records: u64,
    pub spent_elements: u64,
    pub spent_read: u64,
    pub spent_reads: u64,
    /// the entries of stored arrays' descriptions, and of the chunk map (each row, coordinate,
    /// `ranges` item and set unit-parameter value; a row's `range` is none), apart from the IR's
    /// room (`array::Stored::weights`; spec/stored-array.md §6
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir>)
    pub descriptions: u64,
    pub rows: u64,
    pub spent_descriptions: u64,
    pub spent_rows: u64,
}

/// The records an IR of a source of `size` bytes may hold, its runs counted as their roots:
/// `2^22 + floor(size / 4)`.
pub fn record_limit(size: u64) -> u64 {
    (1 << 22) + size / 4
}

/// A store IR's, of `objects` objects of `size` bytes in all: `2^22 + floor(size / 4) + 4 ×
/// objects`.
pub fn store_record_limit(size: u64, objects: u64) -> u64 {
    record_limit(size).saturating_add(objects.saturating_mul(4))
}

/// The most bytes of a value that a parser holds whatever its type, once it reads it (a number, a
/// record, a short text): it reads a longer value only when its description needs it.
pub const SMALL_VALUE: u64 = 1 << 10;

impl Budget {
    pub fn new(size: u64) -> Self {
        Budget {
            fixed: crate::limits::Limits::default(),
            // physical rows: one per 4 bytes of the source, at most, past 2^22
            records: record_limit(size),
            // rows with every run expanded: the elements a source describes
            elements: (1u64 << 30).saturating_add(size),
            read: (1u64 << 24).saturating_add(size.saturating_mul(2)),
            reads: (1 << 20) + size / 64,
            spent_records: 0,
            spent_elements: 0,
            spent_read: 0,
            spent_reads: 0,
            // descriptions: one per 4 bytes of the source, at most, past 2^22, as records; chunk
            // map entries: four per byte, so that, where no two units share bytes, an element's
            // unit of rank 3 or less, or a range's of rank 2 or less, fits (spec/stored-array.md §6
            // <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir>)
            descriptions: record_limit(size),
            rows: (1u64 << 22).saturating_add(size.saturating_mul(4)),
            spent_descriptions: 0,
            spent_rows: 0,
        }
    }

    /// The limits of a store IR of `objects` objects of `size` bytes in all, each of the totals
    /// and not a sum over the objects, so that the sizes that sum to `size` do not change them.
    /// The records' is `store_record_limit`, `2^22 + floor(size / 4) + 4 × objects`, and the
    /// descriptions' the same (spec/stored-array.md §6
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir>); the elements'
    /// is `2^30 + floor(size / 4) + 4 × objects`; the chunk map's a file's of `size` bytes and 4
    /// for each object; the bytes read a file's; and the reads a file's and one for each object.
    pub fn store(size: u64, objects: u64) -> Self {
        let file = Budget::new(size);
        let each = objects.saturating_mul(4);
        let rows = store_record_limit(size, objects);
        Budget {
            records: rows,
            elements: (1u64 << 30).saturating_add(size / 4).saturating_add(each),
            reads: file.reads.saturating_add(objects),
            descriptions: rows,
            rows: file.rows.saturating_add(each),
            ..file
        }
    }

    /// The caller's limits `l` in place of these (spent as they are), kept as the store's objects
    /// are listed.
    pub fn limit(&mut self, l: &crate::limits::Limits) {
        for (name, value) in l.iter() {
            *self.named(name) = value;
        }
        self.fixed = l.clone();
    }

    /// The limit of the caller's name `name` (`crate::limits::NAMES`).
    fn named(&mut self, name: &str) -> &mut u64 {
        match name {
            "records" => &mut self.records,
            "elements" => &mut self.elements,
            "descriptions" => &mut self.descriptions,
            _ => &mut self.rows,
        }
    }

    /// The limit `name` raised by `by`, unless the caller set it.
    pub fn grow(&mut self, name: &str, by: u64) {
        if self.fixed.get(name).is_none() {
            let limit = self.named(name);
            *limit = limit.saturating_add(by);
        }
    }

    /// `d` entries of descriptions and `r` of the chunk map more, or the limit they would pass
    /// (and none spent).
    pub fn describe(&mut self, d: u64, r: u64) -> Res<()> {
        let (sd, sr) = (self.spent_descriptions.saturating_add(d), self.spent_rows.saturating_add(r));
        if sd > self.descriptions {
            return Err(Error::over("descriptions", format!("more than {} entries of stored arrays", self.descriptions)));
        }
        if sr > self.rows {
            return Err(Error::over("rows", format!("more than {} chunk map entries", self.rows)));
        }
        (self.spent_descriptions, self.spent_rows) = (sd, sr);
        Ok(())
    }
}

#[derive(Default, Clone)]
pub struct Ir {
    pub size: u64,
    pub kind: Vec<u8>,
    pub parent: Vec<u32>,
    pub name: Vec<u32>,
    pub nidx: Vec<u64>,
    pub ty: Vec<u32>,
    pub space: Vec<u32>,
    pub start: Vec<u64>,
    pub len: Vec<u64>,
    /// (element, offset in `vbytes`, length): decoded value bytes
    pub values: Vec<(u32, u64, u32)>,
    pub vbytes: Vec<u8>,
    /// (element, form id)
    pub form_of: Vec<(u32, u32)>,
    /// (element, target): aliases
    pub targets: Vec<(u32, u32)>,
    /// (element, kind it had): the aliases finish() made
    pub was: Vec<(u32, u8)>,
    /// (run root, count, stride)
    pub runs: Vec<(u32, u64, u64)>,
    pub names: Interner,
    pub types: Interner,
    pub forms: Forms,
    /// shared data sources a recipe names (`["shared", k]`), stored once each
    pub shared: Vec<Vec<u8>>,
    pub shared_index: HashMap<Vec<u8>, u32>,
    pub finished: bool,
    /// A store IR (design/IR.md §4
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>): many sources, its
    /// objects; `size` is the sum of their sizes. Otherwise a file IR: one source, source 0.
    pub store: bool,
    /// the objects of a store IR
    pub objects: u64,
    pub budget: Option<Budget>,
    /// the arrays the source stores, the codec chains they share and the chunk map
    /// ([`crate::array`]): built when the IR is finished ([`Ir::describe`]), kept current by
    /// [`Ir::graft`] and [`Ir::unfold`]; shared, so that a clone of the IR does not copy them
    pub stored: Arc<crate::array::Stored>,
    /// children, built by finish(): CSR over parents
    pub kid_index: Vec<u32>,
    pub kids: Vec<u32>,
}

fn find<T: Copy>(table: &[(u32, T)], i: u32) -> Option<T> {
    table
        .binary_search_by_key(&i, |e| e.0)
        .ok()
        .map(|k| table[k].1)
}

pub use crate::error::Res;

impl Ir {
    pub fn new(size: u64) -> Self {
        let mut ir = Ir {
            size,
            budget: Some(Budget::new(size)),
            ..Default::default()
        };
        ir.types.id(""); // type 0: none
        // the root (design/IR.md §1
        // <https://github.com/d-v-b/refkv/blob/main/design/IR.md#1-elements>): a struct
        // named "", no index, spanning the source
        ir.add(STRUCT, NONE, "", NO_INDEX, "", 0, Some((0, size)))
            .unwrap();
        ir
    }

    /// This IR with the caller's limits `l` ([`Ir::limit`]).
    pub fn limited(mut self, l: &crate::limits::Limits) -> Ir {
        self.limit(l);
        self
    }

    /// The caller's limits `l` in place of the budget's defaults ([`Budget::limit`]): a parser sets
    /// them on each IR it builds, before it adds to it what a limit counts.
    pub fn limit(&mut self, l: &crate::limits::Limits) {
        if let Some(b) = self.budget.as_mut() {
            b.limit(l);
        }
    }

    /// A store IR (design/IR.md §4
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>): the root, a struct
    /// named `""` with no extent, the store's root directory. [`Ir::listing`] adds the
    /// directories and objects; the profile adds each held object's elements under it.
    pub fn new_store() -> Self {
        let mut ir = Ir {
            size: 0,
            store: true,
            budget: Some(Budget::store(0, 0)),
            ..Default::default()
        };
        ir.types.id("");
        ir.add(STRUCT, NONE, "", NO_INDEX, "", 0, None).unwrap();
        ir
    }

    /// An object of `size` bytes under `parent` (the root or a directory) of a store IR: its
    /// extent is `(0, size)` of its own source. The limits grow with it, each by what the limit
    /// of the store's totals ([`Budget::store`]) grows by: the records, elements, stored-array
    /// descriptions, chunk map, bytes read and reads.
    pub fn object(&mut self, parent: u32, name: &str, nidx: u64, size: u64) -> Res<u32> {
        if !self.store {
            return Err(Error::rejected("an object in a file IR"));
        }
        let was = Budget::store(self.size, self.objects);
        self.objects += 1;
        if self.objects > MAX_OBJECTS {
            return Err(Error::budget(format!("more than {MAX_OBJECTS} objects")));
        }
        self.size = self.size.checked_add(size).ok_or_else(|| Error::rejected("the store's objects total more than 2^64 bytes"))?;
        if let Some(b) = self.budget.as_mut() {
            // by the difference, not to the new limit: a limit that was set apart from the totals
            // (a profile's own allowance, a test's) keeps what was added to it or taken from it
            // a limit the caller set keeps its value
            let now = Budget::store(self.size, self.objects);
            for (limit, was, now) in [
                (&mut b.read, was.read, now.read),
                (&mut b.reads, was.reads, now.reads),
            ] {
                *limit = limit.saturating_add(now.saturating_sub(was));
            }
            b.grow("records", now.records.saturating_sub(was.records));
            b.grow("elements", now.elements.saturating_sub(was.elements));
            b.grow("descriptions", now.descriptions.saturating_sub(was.descriptions));
            b.grow("rows", now.rows.saturating_sub(was.rows));
        }
        self.add(OBJECT, parent, name, nidx, "", 0, Some((0, size)))
    }

    /// The directories and objects of a store's listing (keys relative to the store, with
    /// their sizes, in any order): each object's element, in the listing's order. A
    /// directory is a struct with no extent; names are [`key_name`]'s. A key listed twice,
    /// or with an empty, `.` or `..` segment, is an error (the store reader ignores such keys).
    pub fn listing(&mut self, keys: &[(String, u64)]) -> Res<Vec<u32>> {
        let mut dirs: HashSet<&str> = HashSet::new();
        let mut seen: HashSet<&str> = HashSet::with_capacity(keys.len());
        for (k, _) in keys {
            if !seen.insert(k.as_str()) {
                return Err(Error::rejected(format!("key {k:?} is listed twice")));
            }
            if k.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
                return Err(Error::rejected(format!("key {k:?} has an empty, . or .. segment")));
            }
            for (at, _) in k.match_indices('/') {
                dirs.insert(&k[..at]);
            }
        }
        let mut order: Vec<usize> = (0..keys.len()).collect();
        order.sort_by(|&a, &b| keys[a].0.as_bytes().cmp(keys[b].0.as_bytes()));
        let mut made: HashMap<&str, u32> = HashMap::new();
        let mut out = vec![NONE; keys.len()];
        for k in order {
            let key = keys[k].0.as_str();
            let mut parent = 0;
            let mut from = 0;
            for (at, _) in key.match_indices('/') {
                let dir = &key[..at];
                parent = match made.get(dir) {
                    Some(&p) => p,
                    None => {
                        let (n, x) = key_name(&key[from..at], false);
                        let p = self.struct_(parent, &n, x, 0, None)?;
                        made.insert(dir, p);
                        p
                    }
                };
                from = at + 1;
            }
            let (n, x) = key_name(&key[from..], dirs.contains(key));
            out[k] = self.object(parent, &n, x, keys[k].1)?;
        }
        Ok(out)
    }

    /// The key of element `i` of a store IR (an object's, or a directory's): its path with
    /// each full name read back as the key segment it names ([`key_segment`]).
    pub fn key(&self, mut i: u32) -> String {
        let mut parts = Vec::new();
        while i != 0 && i != NONE && (i as usize) < self.len() && parts.len() < self.len() {
            parts.push(key_segment(self.names.get(self.name[i as usize]), self.nidx[i as usize]));
            i = self.parent[i as usize];
        }
        parts.reverse();
        parts.join("/")
    }

    /// Each element's source (design/IR.md §4
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>), as [`Sources`].
    pub fn sources(&self) -> Sources {
        let n = self.len();
        if !self.store {
            return Sources { of: Vec::new(), base: Vec::new(), objects: Vec::new() };
        }
        let mut of = vec![NONE; n];
        let mut base = vec![0u64; n];
        let mut objects = Vec::new();
        let mut acc = 0u64;
        for i in 0..n {
            if self.kind[i] == OBJECT {
                of[i] = i as u32;
                base[i] = acc;
                acc = acc.saturating_add(self.len[i]);
                objects.push(i as u32);
            } else {
                let p = self.parent[i];
                if p != NONE && (p as usize) < i {
                    of[i] = of[p as usize];
                }
            }
        }
        Sources { of, base, objects }
    }

    /// Object `o` (an element of kind object) is described in place: its form is [`Form::InPlace`].
    pub fn describe_in_place(&mut self, o: u32) -> Res<()> {
        if self.kind.get(o as usize) != Some(&OBJECT) {
            return Err(Error::internal(format!("element {o} described in place is not an object")));
        }
        let f = self.forms.id(&Form::InPlace);
        match self.form_of.binary_search_by_key(&o, |e| e.0) {
            Ok(k) => self.form_of[k].1 = f,
            Err(k) => self.form_of.insert(k, (o, f)),
        }
        Ok(())
    }

    /// Whether element `i` is an object described in place ([`Form::InPlace`]).
    pub fn in_place(&self, i: u32) -> bool {
        self.kind.get(i as usize) == Some(&OBJECT) && self.form(i) == Some(&Form::InPlace)
    }

    /// Whether element `i` is a held object (design/IR.md §4
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>): an object with
    /// children (`kids`, [`Ir::has_children`]) and a length, not described in place.
    pub fn held(&self, kids: &[bool], i: usize) -> bool {
        self.kind[i] == OBJECT && kids[i] && self.len[i] > 0 && !self.in_place(i as u32)
    }

    /// Whether object `i` (of kind object) has children: a held object, whose bytes the
    /// mirror holds (or one described in place); one without, of a length, is referenced (a
    /// leaf, its whole source).
    pub fn has_children(&self) -> Vec<bool> {
        let mut v = vec![false; self.len()];
        for i in 1..self.len() {
            let p = self.parent[i];
            if p != NONE && (p as usize) < self.len() {
                v[p as usize] = true;
            }
        }
        v
    }

    pub fn len(&self) -> usize {
        self.kind.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kind.is_empty()
    }

    // ---- emission

    pub fn add(
        &mut self,
        kind: u8,
        parent: u32,
        name: &str,
        nidx: u64,
        ty: &str,
        space: u32,
        ext: Option<(u64, u64)>,
    ) -> Res<u32> {
        if self.finished {
            return Err(Error::rejected("the IR is finished"));
        }
        if let Some(b) = self.budget.as_mut() {
            b.spent_records += 1;
            b.spent_elements += 1;
            if b.spent_records > b.records {
                return Err(Error::over("records", format!("more than {} IR records", b.records)));
            }
            if b.spent_elements > b.elements {
                return Err(Error::over("elements", format!("more than {} IR elements", b.elements)));
            }
        }
        let i = self.kind.len() as u32;
        let name = self.names.id(name);
        let ty = self.types.id(ty);
        self.kind.push(kind);
        self.parent.push(parent);
        self.name.push(name);
        self.nidx.push(nidx);
        self.ty.push(ty);
        self.space.push(space);
        let (o, n) = ext.unwrap_or((0, 0));
        self.start.push(o);
        self.len.push(n);
        Ok(i)
    }

    pub fn struct_(
        &mut self,
        parent: u32,
        name: &str,
        nidx: u64,
        space: u32,
        env: Option<(u64, u64)>,
    ) -> Res<u32> {
        self.add(STRUCT, parent, name, nidx, "", space, env)
    }

    pub fn value(
        &mut self,
        parent: u32,
        name: &str,
        nidx: u64,
        ty: &str,
        space: u32,
        ext: (u64, u64),
        raw: Option<&[u8]>,
    ) -> Res<u32> {
        let i = self.add(VALUE, parent, name, nidx, ty, space, Some(ext))?;
        if let Some(r) = raw {
            self.put_value(i, r);
        }
        Ok(i)
    }

    /// A shared data source for recipes: its index (the same bytes, the same index).
    pub fn share(&mut self, b: &[u8]) -> u32 {
        if let Some(&k) = self.shared_index.get(b) {
            return k;
        }
        let k = self.shared.len() as u32;
        self.shared.push(b.to_vec());
        self.shared_index.insert(b.to_vec(), k);
        k
    }

    /// Element `i` decodes the bytes element `from` holds (one copy for both).
    pub fn put_value_of(&mut self, i: u32, from: u32) -> bool {
        let Ok(k) = self.values.binary_search_by_key(&from, |e| e.0) else {
            return false;
        };
        let (_, o, n) = self.values[k];
        self.values.push((i, o, n));
        true
    }

    /// The value table sorted by element again, after values put out of order.
    pub fn sort_values(&mut self) {
        if !self.values.windows(2).all(|w| w[0].0 < w[1].0) {
            self.values.sort_by_key(|e| e.0);
            self.values.dedup_by_key(|e| e.0);
        }
    }

    /// A 64-bit FNV-1a digest of the IR's rows (kinds, parents, names, indexes,
    /// types, spaces, extents, runs, aliases, values, forms and shared sources):
    /// two builds that agree on it built the same IR.
    pub fn digest(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut eat = |b: &[u8]| {
            for &x in b {
                h ^= x as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        };
        for i in 0..self.len() {
            eat(&[self.kind[i]]);
            eat(&self.parent[i].to_le_bytes());
            eat(self.names.get(self.name[i]).as_bytes());
            eat(&self.nidx[i].to_le_bytes());
            eat(self.types.get(self.ty[i]).as_bytes());
            eat(&self.space[i].to_le_bytes());
            eat(&self.start[i].to_le_bytes());
            eat(&self.len[i].to_le_bytes());
        }
        for &(r, c, s) in &self.runs {
            eat(&r.to_le_bytes());
            eat(&c.to_le_bytes());
            eat(&s.to_le_bytes());
        }
        for &(a, t) in &self.targets {
            eat(&a.to_le_bytes());
            eat(&t.to_le_bytes());
        }
        for &(i, o, n) in &self.values {
            eat(&i.to_le_bytes());
            eat(&self.vbytes[o as usize..o as usize + n as usize]);
        }
        let forms: Vec<String> = self.forms.list.iter().map(Form::text).collect();
        for &(i, f) in &self.form_of {
            eat(&i.to_le_bytes());
            eat(forms[f as usize].as_bytes());
        }
        for b in &self.shared {
            eat(b);
        }
        self.stored.digest(&mut eat);
        h
    }

    /// The arrays the source stores, with the chain table and the chunk map (rows in any order:
    /// they are sorted here), described once from the finished IR (spec/stored-array.md §6
    /// <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir>): counted
    /// against the budget, and checked ([`crate::array::check`]); the IR keeps none it refuses.
    /// Of `described`, a parser's, the arrays, chains and map are read, and its chain index is
    /// dropped; its marks of arrays left undescribed must be unset, since the budget here sets them.
    pub fn describe(&mut self, described: crate::array::Stored) -> Res<()> {
        if !self.finished {
            return Err(Error::internal("arrays described before the IR is finished"));
        }
        if !self.stored.is_empty() {
            return Err(Error::internal("the IR's arrays described twice"));
        }
        if described.undescribed || !described.undescribed_keys.is_empty() {
            return Err(Error::internal("a parser's stored arrays marked undescribed"));
        }
        let crate::array::Stored { arrays, chains, map, .. } = described;
        let mut stored = crate::array::Stored { arrays, chains, map, ..Default::default() };
        // the arrays in (element, index) order, so that which fall back follows from the source
        // alone; then the map's limit, which never rejects: an array whose rows would pass it
        // falls back
        stored.sort_arrays();
        let room = self.budget.as_ref().map_or(u64::MAX, |b| b.rows.saturating_sub(b.spent_rows));
        stored.fit_map(room);
        stored.drop_unnamed_chains();
        stored.add_columns(crate::array::CODECS, 0);
        // then the descriptions' limit, which falls back the same way: where even every array's
        // fallen-back description passes it, the source keeps none and is marked (a store parser's
        // own describe marks each object whose arrays it described)
        let room = self.budget.as_ref().map_or(u64::MAX, |b| b.descriptions.saturating_sub(b.spent_descriptions));
        let objects: Vec<String> = if self.store {
            // a store parser's own arrays lie in its objects, which are what its mark lists
            let of = self.sources().of;
            let none = |e: u32| of.get(e as usize).is_none_or(|&o| o == NONE);
            if let Some(a) = stored.arrays.iter().find(|a| none(a.element)) {
                let at = if (a.element as usize) < self.len() { format!(" ({:?})", self.path(a.element)) } else { String::new() };
                return Err(Error::internal(format!("a store's own stored array of element {}{at} lies in no object", a.element)));
            }
            let mut o: Vec<u32> = stored.arrays.iter().map(|a| of[a.element as usize]).collect();
            o.sort_unstable();
            o.dedup();
            o.into_iter().map(|o| self.key(o)).collect()
        } else {
            Vec::new()
        };
        if !stored.fit_descriptions(room) {
            if self.store {
                stored.undescribed_keys = objects;
            } else {
                stored.undescribed = true;
            }
        }
        let (d, r) = stored.weights();
        if let Some(b) = self.budget.as_mut() {
            b.describe(d, r)?;
        }
        stored.map.sort();
        self.stored = Arc::new(stored);
        crate::array::check(self).inspect_err(|_| {
            self.stored = Default::default();
            if let Some(b) = self.budget.as_mut() {
                b.spent_descriptions -= d;
                b.spent_rows -= r;
            }
        })
    }

    /// The bytes of held objects of a store IR (design/IR.md §4
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>), which the mirror
    /// holds: for each (object, bytes), as many as its size; an object that has bytes already
    /// keeps them; bytes other than those an object holds or is given elsewhere in `held` are
    /// refused (two reads of one object that disagree). The value table is sorted
    /// once, after all.
    pub fn hold_all<'a>(&mut self, held: impl IntoIterator<Item = (u32, &'a [u8])>) -> Res<()> {
        self.sort_values();
        let mut put = Vec::new();
        for (o, raw) in held {
            let ou = o as usize;
            if ou >= self.len() || self.kind[ou] != OBJECT || self.len[ou] != raw.len() as u64 {
                return Err(Error::internal(format!("{} bytes held for element {o}, which is no object of that size", raw.len())));
            }
            if raw.len() > u32::MAX as usize {
                return Err(Error::budget(format!("a held object of more than {} bytes", u32::MAX)));
            }
            match self.value_bytes(o) {
                None => put.push((o, raw)),
                Some(b) if b != raw => return Err(Error::internal(format!("element {o} held twice, with other bytes"))),
                Some(_) => {}
            }
        }
        put.sort_by_key(|p| p.0);
        if let Some(w) = put.windows(2).find(|w| w[0].0 == w[1].0 && w[0].1 != w[1].1) {
            return Err(Error::internal(format!("element {} held twice, with other bytes", w[0].0)));
        }
        put.dedup_by_key(|p| p.0);
        for (o, raw) in put {
            self.put_value(o, raw);
        }
        self.sort_values();
        Ok(())
    }

    pub fn put_value(&mut self, i: u32, raw: &[u8]) {
        self.values
            .push((i, self.vbytes.len() as u64, raw.len() as u32));
        self.vbytes.extend_from_slice(raw);
    }

    pub fn data(
        &mut self,
        parent: u32,
        name: &str,
        nidx: u64,
        space: u32,
        ext: (u64, u64),
        form: &Form,
    ) -> Res<u32> {
        let i = self.add(DATA, parent, name, nidx, "", space, Some(ext))?;
        let f = self.forms.id(form);
        self.form_of.push((i, f));
        Ok(i)
    }

    pub fn derived(
        &mut self,
        parent: u32,
        name: &str,
        space: u32,
        ext: (u64, u64),
        form: &Form,
    ) -> Res<u32> {
        let i = self.add(DERIVED, parent, name, NO_INDEX, "", space, Some(ext))?;
        let f = self.forms.id(form);
        self.form_of.push((i, f));
        Ok(i)
    }

    /// The file IR `from` joined to this store IR under its object `under`, the object taking the
    /// place of its root, as a file of a set is described in place: the ids `from`'s elements have
    /// here, by their ids there. `from` may be finished (design/IR.md §4
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>: the extents in
    /// space 0 of an object's descendants are ranges of its bytes, as they were of the file's).
    pub fn graft(&mut self, from: &Ir, under: u32) -> Res<Vec<u32>> {
        if !self.store || from.store {
            return Err(Error::internal("a graft takes a file IR into a store IR"));
        }
        if from.space.iter().any(|&s| s != 0) {
            return Err(Error::internal("a graft of an IR with derived spaces"));
        }
        let base = self.len() as u32;
        let at = |i: u32| if i == 0 { under } else { base + i - 1 };
        // the stored arrays planned, and every budget checked, before anything is added: a graft
        // that fails leaves the store as it was. The file's arrays are fitted to the store's chunk
        // map limit as it stands, which every object the store has listed grew (Ir::object); a
        // graft does not grow it
        let key = self.key(under);
        let room = self.budget.as_ref().map_or(u64::MAX, |b| b.rows.saturating_sub(b.spent_rows));
        let descriptions = self.budget.as_ref().map_or(u64::MAX, |b| b.descriptions.saturating_sub(b.spent_descriptions));
        let plan = if from.stored.is_empty() {
            None
        } else {
            Arc::make_mut(&mut self.stored).index_chains();
            Some(self.stored.plan_graft(&from.stored, &at, &key, room, descriptions)?)
        };
        let added = from.len().saturating_sub(1) as u64;
        if let Some(b) = self.budget.as_mut() {
            if b.spent_records.saturating_add(added) > b.records {
                return Err(Error::over("records", format!("more than {} IR records", b.records)));
            }
            if b.spent_elements.saturating_add(added) > b.elements {
                return Err(Error::over("elements", format!("more than {} IR elements", b.elements)));
            }
            if let Some(p) = &plan {
                b.describe(p.weights.0, p.weights.1)?;
            }
            b.spent_records += added;
            b.spent_elements += added;
        }
        let map = self.copy_elements(from, &at, 0);
        if let Some(plan) = plan {
            let s = Arc::make_mut(&mut self.stored);
            let first = s.arrays.len();
            s.graft(plan, &from.stored, &at, &key);
            s.add_columns(crate::array::CODECS, first);
        }
        Ok(map)
    }

    /// The file IR `from` joined to this file IR, which is not finished, under its struct `under`,
    /// the struct taking the place of its root: as a file held in a range of this one's bytes is
    /// described in place, `from`'s byte 0 being this one's byte `shift` (an H5J channel's MP4 file,
    /// formats/h5j/spec.md <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md>). `from`
    /// may be finished; its stored arrays are not joined (the caller joins them with the ids this
    /// gives, [`crate::array::join_grafted`]). The ids `from`'s elements have here, by their ids there.
    pub fn graft_file(&mut self, from: &Ir, under: u32, shift: u64) -> Res<Vec<u32>> {
        if self.store || from.store || self.finished {
            return Err(Error::internal("a file graft takes a file IR into an unfinished file IR"));
        }
        if from.space.iter().any(|&s| s != 0) {
            return Err(Error::internal("a graft of an IR with derived spaces"));
        }
        if (under as usize) >= self.len() || self.kind[under as usize] != STRUCT {
            return Err(Error::internal("a file graft goes under a struct"));
        }
        if shift.checked_add(from.size).is_none_or(|e| e > self.size) {
            return Err(Error::internal("a grafted file lies outside the file"));
        }
        let added = from.len().saturating_sub(1) as u64;
        if let Some(b) = self.budget.as_mut() {
            if b.spent_records.saturating_add(added) > b.records {
                return Err(Error::over("records", format!("more than {} IR records", b.records)));
            }
            if b.spent_elements.saturating_add(added) > b.elements {
                return Err(Error::over("elements", format!("more than {} IR elements", b.elements)));
            }
            b.spent_records += added;
            b.spent_elements += added;
        }
        let base = self.len() as u32;
        let at = |i: u32| if i == 0 { under } else { base + i - 1 };
        let map = self.copy_elements(from, &at, shift);
        // the tables are kept sorted by element, as `find` reads them
        self.values.sort_by_key(|v| v.0);
        self.form_of.sort_by_key(|f| f.0);
        self.targets.sort_by_key(|t| t.0);
        self.was.sort_by_key(|w| w.0);
        self.runs.sort_by_key(|r| r.0);
        Ok(map)
    }

    /// `from`'s elements but its root appended, each element `i` at `at(i)`, their extents moved
    /// `shift` bytes on, with their values, forms, targets and runs: the ids by `from`'s.
    fn copy_elements(&mut self, from: &Ir, at: &dyn Fn(u32) -> u32, shift: u64) -> Vec<u32> {
        let map: Vec<u32> = (0..from.len() as u32).map(at).collect();
        let shared: Vec<u32> = from.shared.iter().map(|b| self.share(b)).collect();
        for i in 1..from.len() {
            let name = self.names.id(from.names.get(from.name[i]));
            let ty = self.types.id(from.types.get(from.ty[i]));
            self.kind.push(from.kind[i]);
            self.parent.push(at(from.parent[i]));
            self.name.push(name);
            self.nidx.push(from.nidx[i]);
            self.ty.push(ty);
            self.space.push(0);
            // an element of no extent (a struct of none) stays at 0
            self.start.push(if from.len[i] == 0 && from.start[i] == 0 { 0 } else { from.start[i] + shift });
            self.len.push(from.len[i]);
        }
        for &(i, o, n) in &from.values {
            let start = self.vbytes.len() as u64;
            self.vbytes.extend_from_slice(&from.vbytes[o as usize..(o + n as u64) as usize]);
            self.values.push((at(i), start, n));
        }
        for &(i, f) in &from.form_of {
            let form = from.forms.get(f).renumbered(&shared);
            self.form_of.push((at(i), self.forms.id(&form)));
        }
        self.targets.extend(from.targets.iter().map(|&(i, t)| (at(i), at(t))));
        self.was.extend(from.was.iter().map(|&(i, k)| (at(i), k)));
        self.runs.extend(from.runs.iter().map(|&(r, c, s)| (at(r), c, s)));
        map
    }

    /// A second name for element `target` (an earlier one): it claims nothing.
    pub fn alias(&mut self, parent: u32, name: &str, nidx: u64, target: u32) -> Res<u32> {
        let i = self.add(ALIAS, parent, name, nidx, "", 0, None)?;
        let at = self.targets.partition_point(|x| x.0 < i);
        self.targets.insert(at, (i, target));
        Ok(i)
    }

    /// The data members of `p`: its `data` children (and the aliases `finish`
    /// made of data), runs expanded, as (name index, start, length, form).
    pub fn members(&self, p: u32) -> Vec<(u64, u64, u64, u32)> {
        let mut out = Vec::new();
        for &c in self.children(p) {
            let k = self.kind[c as usize];
            if !(k == DATA || (k == ALIAS && self.was_kind(c) == Some(DATA))) {
                continue;
            }
            let (count, stride) = self.run(c).unwrap_or((1, 0));
            let f = self.form_id(c).unwrap_or(u32::MAX);
            let (o, n, x) = (self.start[c as usize], self.len[c as usize], self.nidx[c as usize]);
            for j in 0..count {
                out.push((x.wrapping_add(j), o + j * stride, n, f));
            }
        }
        out
    }

    pub fn gap(&mut self, parent: u32, name: &str, ext: (u64, u64)) -> Res<u32> {
        self.add(GAP, parent, name, NO_INDEX, "", 0, Some(ext))
    }

    /// A mark to roll back to (an attempt that failed, such as a decode that does not keep).
    pub fn mark(&self) -> usize {
        self.kind.len()
    }

    pub fn rollback(&mut self, mark: usize) {
        let m = mark as u32;
        let removed = (self.kind.len() - mark) as u64;
        self.kind.truncate(mark);
        self.parent.truncate(mark);
        self.name.truncate(mark);
        self.nidx.truncate(mark);
        self.ty.truncate(mark);
        self.space.truncate(mark);
        self.start.truncate(mark);
        self.len.truncate(mark);
        while self.values.last().is_some_and(|v| v.0 >= m) {
            let (_, off, _) = self.values.pop().unwrap();
            self.vbytes.truncate(off as usize);
        }
        while self.form_of.last().is_some_and(|v| v.0 >= m) {
            self.form_of.pop();
        }
        while self.targets.last().is_some_and(|v| v.0 >= m) {
            self.targets.pop();
        }
        while self.runs.last().is_some_and(|v| v.0 >= m) {
            self.runs.pop();
        }
        if let Some(b) = self.budget.as_mut() {
            b.spent_records -= removed;
            b.spent_elements -= removed;
        }
    }

    pub fn run(&self, i: u32) -> Option<(u64, u64)> {
        self.runs
            .binary_search_by_key(&i, |e| e.0)
            .ok()
            .map(|k| (self.runs[k].1, self.runs[k].2))
    }

    pub fn value_bytes(&self, i: u32) -> Option<&[u8]> {
        self.values.binary_search_by_key(&i, |e| e.0).ok().map(|k| {
            let (_, o, n) = self.values[k];
            &self.vbytes[o as usize..o as usize + n as usize]
        })
    }

    pub fn form(&self, i: u32) -> Option<&Form> {
        find(&self.form_of, i).map(|f| self.forms.get(f))
    }

    pub fn form_id(&self, i: u32) -> Option<u32> {
        find(&self.form_of, i)
    }

    pub fn target(&self, i: u32) -> u32 {
        find(&self.targets, i).unwrap_or(NONE)
    }

    pub fn was_kind(&self, i: u32) -> Option<u8> {
        find(&self.was, i)
    }

    /// The rows the runs add when they are expanded: each run's members past member 0, each as
    /// many rows as the run's subtree.
    pub fn run_rows(&self) -> u64 {
        self.runs
            .iter()
            .map(|&(r, c, _)| c.saturating_sub(1).saturating_mul((self.subtree_end(r) - r) as u64))
            .fold(0u64, |a, b| a.saturating_add(b))
    }

    /// The end (exclusive) of the subtree rooted at `r`, whose ids are contiguous.
    pub fn subtree_end(&self, r: u32) -> u32 {
        let n = self.len() as u32;
        let mut k = r + 1;
        while k < n
            && self.parent[k as usize] != NONE
            && self.parent[k as usize] >= r
            && self.parent[k as usize] < k
        {
            k += 1;
        }
        k
    }

    /// Folds the subtree just emitted at `new` into its previous sibling `prev`
    /// (whose subtree ends where `new` starts) when the two have the same shape at
    /// a constant stride: `new` is then removed and `prev`'s run grows by one.
    pub fn fold(&mut self, prev: u32, new: u32) -> bool {
        let n = self.len() as u32;
        if prev >= new || new >= n || self.parent[prev as usize] != self.parent[new as usize] {
            return false;
        }
        let size = new - prev;
        if n - new != size || self.subtree_end(prev) != new || self.subtree_end(new) != n {
            return false;
        }
        let (count, stride) = self.run(prev).unwrap_or((1, 0));
        let (p, q) = (prev as usize, new as usize);
        if self.name[p] != self.name[q]
            || self.nidx[p] == NO_INDEX
            || self.nidx[q] != self.nidx[p].wrapping_add(count)
        {
            return false;
        }
        let mut delta: Option<u64> = None;
        let (mut lo, mut hi) = (u64::MAX, 0u64);
        // the sparse rows of the two subtrees, in order
        let vs = |t: &[(u32, u64, u32)], a: u32, b: u32| -> Vec<(u32, u64, u32)> {
            let s = t.partition_point(|e| e.0 < a);
            t[s..].iter().take_while(|e| e.0 < b).copied().collect()
        };
        let va = vs(&self.values, prev, new);
        let vb = vs(&self.values, new, n);
        if va.len() != vb.len() {
            return false;
        }
        for (x, y) in va.iter().zip(&vb) {
            if x.0 - prev != y.0 - new || x.2 != y.2 {
                return false;
            }
            let ra = &self.vbytes[x.1 as usize..x.1 as usize + x.2 as usize];
            let rb = &self.vbytes[y.1 as usize..y.1 as usize + y.2 as usize];
            if ra != rb {
                return false;
            }
        }
        let fs = |a: u32, b: u32| -> Vec<(u32, u32)> {
            let s = self.form_of.partition_point(|e| e.0 < a);
            self.form_of[s..]
                .iter()
                .take_while(|e| e.0 < b)
                .copied()
                .collect()
        };
        let fa = fs(prev, new);
        let fb = fs(new, n);
        if fa.len() != fb.len()
            || fa
                .iter()
                .zip(&fb)
                .any(|(x, y)| x.0 - prev != y.0 - new || x.1 != y.1)
        {
            return false;
        }
        for k in 0..size as usize {
            let (a, b) = (p + k, q + k);
            if self.kind[a] != self.kind[b]
                || self.ty[a] != self.ty[b]
                || self.len[a] != self.len[b]
                || self.space[a] != 0
                || self.space[b] != 0
                || self.kind[a] == DERIVED
                || self.kind[a] == ALIAS
            {
                return false;
            }
            if k > 0 {
                if self.name[a] != self.name[b]
                    || self.nidx[a] != self.nidx[b]
                    || self.parent[a] - prev != self.parent[b] - new
                    || self.run(a as u32).is_some()
                    || self.run(b as u32).is_some()
                {
                    return false;
                }
            }
            if self.len[a] > 0 {
                if self.start[b] < self.start[a] {
                    return false;
                }
                let d = self.start[b] - self.start[a];
                if delta.is_some_and(|x| x != d) {
                    return false;
                }
                delta = Some(d);
                lo = lo.min(self.start[a]);
                hi = hi.max(self.start[a] + self.len[a]);
            }
        }
        let Some(d) = delta else { return false };
        if d == 0 {
            return false;
        }
        if count == 1 {
            if hi > lo && d < hi - lo {
                return false; // members would overlap one another
            }
        } else if d != count * stride {
            return false;
        }
        let new_stride = if count == 1 { d } else { stride };
        self.rollback(new as usize);
        match self.runs.binary_search_by_key(&prev, |e| e.0) {
            Ok(k) => self.runs[k].1 = count + 1,
            Err(k) => self.runs.insert(k, (prev, 2, new_stride)),
        }
        if let Some(b) = self.budget.as_mut() {
            b.spent_elements += size as u64;
            if b.spent_elements > b.elements {
                // the caller sees the overrun at its next emission
                b.spent_records = b.records;
            }
        }
        true
    }

    // ---- reading

    /// The element's full name (design/IR.md §1
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#1-elements>): its name
    /// followed by its name index in decimal, if it has one.
    pub fn name_of(&self, i: u32) -> String {
        let s = self.names.get(self.name[i as usize]);
        match self.nidx[i as usize] {
            NO_INDEX => s.to_string(),
            k => format!("{s}{k}"),
        }
    }

    /// The element's path (design/IR.md §1
    /// <https://github.com/d-v-b/refkv/blob/main/design/IR.md#1-elements>): the full names
    /// of its ancestors below
    /// the root and its own, joined by `/`; the root's is `""`. (At most one part per
    /// element, so that parents that loop, in a table not yet checked, still give one.)
    pub fn path(&self, mut i: u32) -> String {
        let mut parts = Vec::new();
        while i != 0 && i != NONE && (i as usize) < self.len() && parts.len() < self.len() {
            parts.push(self.name_of(i));
            i = self.parent[i as usize];
        }
        parts.reverse();
        parts.join("/")
    }

    pub fn build_children(&mut self) {
        let n = self.len();
        let mut counts = vec![0u32; n + 1];
        for i in 1..n {
            let p = self.parent[i];
            if p != NONE {
                counts[p as usize + 1] += 1;
            }
        }
        for i in 0..n {
            counts[i + 1] += counts[i];
        }
        let mut kids = vec![0u32; counts[n] as usize];
        let mut fill = counts.clone();
        for i in 1..n {
            let p = self.parent[i];
            if p != NONE {
                kids[fill[p as usize] as usize] = i as u32;
                fill[p as usize] += 1;
            }
        }
        self.kid_index = counts;
        self.kids = kids;
    }

    pub fn children(&self, i: u32) -> &[u32] {
        if self.kid_index.len() != self.len() + 1 {
            return &[];
        }
        let (a, b) = (
            self.kid_index[i as usize] as usize,
            self.kid_index[i as usize + 1] as usize,
        );
        &self.kids[a..b]
    }

    /// The first child of `parent` that is named `name` and has no name index.
    pub fn child(&self, parent: u32, name: &str) -> Option<u32> {
        self.children(parent).iter().copied().find(|&c| self.nidx[c as usize] == NO_INDEX && self.names.get(self.name[c as usize]) == name)
    }

    /// The run root each element belongs to (itself, an ancestor, or NONE).
    pub fn run_roots(&self) -> Vec<u32> {
        let n = self.len();
        let mut rr = vec![NONE; n];
        let mut runs = self.runs.iter().peekable();
        for i in 0..n {
            while runs.peek().is_some_and(|r| (r.0 as usize) < i) {
                runs.next();
            }
            if runs.peek().is_some_and(|r| r.0 as usize == i) {
                rr[i] = i as u32;
            } else if i > 0 && self.parent[i] != NONE && (self.parent[i] as usize) < i {
                rr[i] = rr[self.parent[i] as usize];
            }
        }
        rr
    }

    /// Bytes the columns and tables hold (an estimate of the IR's memory).
    pub fn memory(&self) -> usize {
        let n = self.len();
        n * (1 + 4 + 4 + 8 + 4 + 4 + 8 + 8)
            + self.values.len() * 16
            + self.vbytes.len()
            + self.form_of.len() * 8
            + self.targets.len() * 8
            + self.runs.len() * 24
            + self.kids.len() * 4
            + self.kid_index.len() * 4
            + self.shared.iter().map(|b| b.len() + 48).sum::<usize>()
            + self.names.bytes()
            + self.types.bytes()
            + self.forms.bytes()
            + self.stored.memory()
    }

    /// Makes run `r` plain again: member 0 stays where it is and members 1.. are
    /// appended as subtrees of their own under the same parent.
    pub fn unfold(&mut self, r: u32) -> Res<()> {
        let Some((count, stride)) = self.run(r) else {
            return Ok(());
        };
        let end = self.subtree_end(r);
        let k = self.runs.binary_search_by_key(&r, |e| e.0).unwrap();
        self.runs.remove(k);
        let was_finished = self.finished;
        self.finished = false;
        // member j's copy is appended at `first + (j - 1) * size`, which `unfolded` takes the ids from
        let (first, size) = (self.len() as u32, end - r);
        for j in 1..count {
            let base = self.len() as u32;
            if base as u64 != first as u64 + (j - 1) * size as u64 {
                return Err(Error::internal(format!("member {j} of run {r} unfolds at element {base}, not {}", first as u64 + (j - 1) * size as u64)));
            }
            for i in r..end {
                let iu = i as usize;
                let parent = if i == r {
                    self.parent[iu]
                } else {
                    self.parent[iu] - r + base
                };
                let nidx = if i == r {
                    self.nidx[iu] + j
                } else {
                    self.nidx[iu]
                };
                let (o, n) = (self.start[iu], self.len[iu]);
                let ext = if n > 0 { (o + j * stride, n) } else { (o, 0) };
                let name = self.names.get(self.name[iu]).to_string();
                let ty = self.types.get(self.ty[iu]).to_string();
                let new = self.add(self.kind[iu], parent, &name, nidx, &ty, 0, Some(ext))?;
                if let Some(v) = self
                    .values
                    .binary_search_by_key(&i, |e| e.0)
                    .ok()
                    .map(|x| self.values[x])
                {
                    self.values.push((new, v.1, v.2));
                }
                if let Some(f) = find(&self.form_of, i) {
                    self.form_of.push((new, f));
                }
            }
        }
        self.finished = was_finished;
        if !self.stored.is_empty() {
            Arc::make_mut(&mut self.stored).unfolded(r, end, first, count);
        }
        Ok(())
    }
}
