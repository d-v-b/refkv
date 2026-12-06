//! A LAS X project across files (formats/lif/spec.md §8
//! <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#8-las-x-documents>): the store run
//! of the `lif` format, which a file run starts over as when its bytes are an XLEF, XLCF, XLIF or
//! XLLF document's (spec/zarrify.md §1.9
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>).
//!
//! **Batches.** The documents, level by level: those of a level are read whole in one batch and
//! name those of the next, which one batch of probes finds. Then the LOFs the documents name, each
//! driven by a parser of its own (`crate::formats::lif::Lif`, of the file run's kind), a batch at a time:
//! each one's first 64 KiB, then its XML. Then the values the view shows that the parsers did not
//! keep. Each LOF's file IR joins the store IR under the LOF's object (`Ir::graft`), a document
//! is held, and the run returns a description of the documents and the LOFs. The output's images,
//! found by walking the documents in the order they name one another, are refkv's plan's
//! (`crate::project::lif::plan::plan_set`).

use crate::error::Error;

use crate::parse::beside::{self, Written};
use crate::expr::V;
use crate::ir::{Ir, Res, NO_INDEX};
use crate::formats::lif::{self, Lif, Tree};
use crate::formats::lif::description::{self as described, Description, Entry, Lof, Reference, SetDescription};
use crate::parse::step::Step;
use crate::rules::{self, Bound, flag, num, text};
use crate::parse::store::{StoreParser, StoreStep};
use serde_json::{Map, Value as J};
use std::collections::{HashMap, HashSet};

/// How LAS X writes a name (formats/lif/spec.md §8.2
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#82-the-siblings>).
const LEICA: Written = Written { percent: true, windows: true, parents: true };
/// The UTF-8 byte order mark LAS X starts a document with.
const BOM: &[u8] = b"\xEF\xBB\xBF";
/// The root the signature looks for.
const ROOT: &[u8] = b"LMSDataContainerHeader";

/// Whether a file's first bytes are a LAS X document's (formats/lif/spec.md §7.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#71-detection>): a UTF-8 byte order
/// mark or `<?xml`, and `LMSDataContainerHeader` within them.
pub fn detect(head: &[u8]) -> bool {
    (head.starts_with(BOM) || head.starts_with(b"<?xml")) && head.windows(ROOT.len()).any(|w| w == ROOT)
}

/// What a name in a document names.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    Document,
    Lof,
}

impl Role {
    fn noun(self) -> &'static str {
        match self {
            Role::Document => "document",
            Role::Lof => "LOF",
        }
    }
}

impl Entry {
    /// Whether it is a `Block` of a LOF.
    fn names_lof(&self) -> bool {
        self.tag == "Block" && self.file.to_ascii_lowercase().ends_with(".lof")
    }
}

/// What a document says: its element's attributes, whether it is an image, its `Memory`, and the
/// keys of the documents it names, each with the `UUID` that names it.
struct Document {
    key: String,
    name: Option<String>,
    attributes: Map<String, J>,
    image: bool,
    memory: Option<Map<String, J>>,
    entries: Vec<Entry>,
    /// the written key of the document a `Reference` names, its UUID
    references: Vec<(String, Option<String>)>,
}

/// A LOF a document names.
struct Named {
    /// the object's index in the listing
    index: usize,
    key: String,
    parser: Lif,
    done: bool,
    /// its index in `Xlef::docs`: the document that names it
    by: usize,
}

/// A name a document's reads added: its written key, what it names, its level and its document.
struct Wanted {
    key: String,
    role: Role,
    level: u32,
    by: usize,
}

#[derive(PartialEq, Clone, Copy)]
enum Phase {
    /// reading a level of documents, or their names to probe
    Documents,
    /// the LOFs, to where their parsers are done
    Lofs,
    /// every LOF parsed: the IRs are joined
    Join,
    Done,
}

pub struct Xlef {
    ir: Option<Ir>,
    /// the profile's rules, bound to the caller's limits (`StoreParser::limits`), which it passes on
    /// to each file parser it runs
    rules: Bound,
    /// whether the named document was held to the limits on what is read whole (`Xlef::charge`)
    charged: bool,
    tree: beside::Tree,
    /// each object's key, size and element, by its index in the listing
    keys: Vec<(String, u64)>,
    elems: Vec<u32>,
    object: HashMap<String, usize>,
    /// a written key the host found at another key (the section's **Case**)
    written: HashMap<String, String>,
    phase: Phase,
    /// the documents to read in the next batch, and each one's level
    unread: Vec<(usize, u32)>,
    /// a batch of documents being read, and their bytes
    reading: Vec<(usize, u32)>,
    got: HashMap<usize, Vec<u8>>,
    wanted: Vec<Wanted>,
    probing: bool,
    /// the bytes of the documents so far
    spent: u64,
    roles: HashMap<usize, Role>,
    /// the named document's version
    version: u64,
    docs: Vec<Document>,
    doc_of: HashMap<usize, usize>,
    lofs: Vec<Named>,
    lof_of: HashMap<usize, usize>,
    /// the parsers' (object's index, by, IR, description), in `lofs`' order
    parsed: Vec<(usize, usize, Ir, Description)>,
    /// the keys the store's listing ignored (`StoreParser::ignored`)
    ignored: Vec<String>,
    finished: Option<(Ir, SetDescription)>,
}

fn dir_of(key: &str) -> &str {
    key.rfind('/').map_or("", |k| &key[..k])
}

/// The budget of the levels of documents that name documents, which a caller raises
/// (spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>).
pub(crate) const DEPTH: &str = "lif.max_depth";

/// The levels of documents that name documents the rules allow, the named file being level 1: the
/// budget `lif.max_depth` (`DEPTH`).
pub(crate) fn most_levels(rules: &Bound) -> u64 {
    rules.limit_u64("max_depth")
}

/// The refusal of documents that name documents deeper than `rules` allow (formats/lif/spec.md §8.3
/// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#83-limits>), a budget's.
pub(crate) fn depth(rules: &Bound) -> Error {
    Error::over(DEPTH, format!("documents name documents more than {} levels deep", most_levels(rules)))
}

impl Xlef {
    /// The listing's IR, its objects' elements and keys: one key, the named file.
    pub fn new(ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> Res<Xlef> {
        let [(key, _)] = keys else {
            return Err(Error::rejected(format!("a LAS X run starts from the named file alone, not {} objects", keys.len())));
        };
        let mut x = Xlef {
            ir: Some(ir),
            rules: rules::defaults("lif"),
            charged: false,
            tree: beside::Tree::default(),
            keys: keys.to_vec(),
            elems: objects,
            object: HashMap::from([(key.clone(), 0)]),
            written: HashMap::new(),
            phase: Phase::Documents,
            unread: Vec::new(),
            reading: Vec::new(),
            got: HashMap::new(),
            wanted: Vec::new(),
            probing: false,
            spent: 0,
            roles: HashMap::from([(0, Role::Document)]),
            version: 2,
            docs: Vec::new(),
            doc_of: HashMap::new(),
            lofs: Vec::new(),
            lof_of: HashMap::new(),
            parsed: Vec::new(),
            ignored: Vec::new(),
            finished: None,
        };
        x.unread.push((0, 1));
        Ok(x)
    }

    /// A document's size against the limits on what is read whole (formats/lif/spec.md §8.3
    /// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#83-limits>).
    fn charge(&mut self, index: usize) -> Res<()> {
        let (key, size) = &self.keys[index];
        self.spent = self.spent.saturating_add(*size);
        self.rules.check(
            "document_size",
            rules::env([("key", text(key)), ("size", num(*size as f64)), ("total", num(self.spent as f64))]),
        )
    }

    /// The document `index`, read whole: what it says, and the names it adds to `wanted`.
    fn read_document(&mut self, index: usize, level: u32, bytes: &[u8]) -> Res<()> {
        let key = self.keys[index].0.clone();
        let body = bytes.strip_prefix(BOM).unwrap_or(bytes);
        let xml = std::str::from_utf8(body).ok();
        let tree = xml.map(Tree::build);
        let root = tree.as_ref().and_then(|t| t.root());
        let root_name = tree.as_ref().zip(root).map(|(t, r)| t.name(r).to_string());
        let version = tree.as_ref().zip(root).and_then(|(t, r)| t.attr(r, "Version"));
        let element = tree.as_ref().zip(root).and_then(|(t, r)| t.child(r, "Element"));
        self.rules.check(
            "document",
            rules::env([
                ("key", text(&key)),
                ("utf8", flag(xml.is_some())),
                ("root", root_name.as_deref().map_or(V::Absent, text)),
                ("version", lif::given(&version)),
                ("element", flag(element.is_some())),
            ]),
        )?;
        if index == 0 {
            self.version = lif::integer(version.as_deref()).unwrap_or(2);
        }
        let (tree, element) = (tree.ok_or_else(|| Error::internal("no XML tree"))?, element.ok_or_else(|| Error::internal("no element"))?);
        let memory = tree.child(element, "Memory");
        let entries: Vec<Entry> = memory.map_or(Vec::new(), |m| {
            tree.children(m)
                .filter_map(|c| {
                    tree.attr(c, "File").map(|file| Entry {
                        tag: tree.name(c).to_string(),
                        file,
                        offset: tree.attr(c, "Offset"),
                        size: tree.attr(c, "Size"),
                    })
                })
                .collect()
        });
        let at = self.docs.len();
        let rules = &self.rules;
        let dir = dir_of(&key);
        let written = |file: &str, what: &str| -> Res<String> {
            let k = beside::written_key(file.as_bytes(), dir, LEICA);
            rules.check(
                "name",
                rules::env([("name", text(file)), ("what", text(what)), ("key", text(&key)), ("below", flag(k.is_some()))]),
            )?;
            k.ok_or_else(|| Error::internal("no key"))
        };
        let lof = match entries.as_slice() {
            [e] if e.names_lof() => {
                rules.check(
                    "block",
                    rules::env([("key", text(&key)), ("offset", lif::given(&e.offset)), ("size", lif::given(&e.size))]),
                )?;
                Some(written(&e.file, "Block")?)
            }
            _ => None,
        };
        let mut references = Vec::new();
        if let Some(children) = tree.child(element, "Children") {
            for r in tree.named(children, "Reference") {
                if let Some(file) = tree.attr(r, "File") {
                    references.push((written(&file, "Reference")?, tree.attr(r, "UUID")));
                }
            }
        }
        for (k, _) in &references {
            self.wanted.push(Wanted { key: k.clone(), role: Role::Document, level: level + 1, by: at });
        }
        if let Some(k) = &lof {
            self.wanted.push(Wanted { key: k.clone(), role: Role::Lof, level, by: at });
        }
        self.doc_of.insert(index, at);
        self.docs.push(Document {
            name: tree.attr(element, "Name"),
            attributes: tree.attrs(element),
            image: tree.at(element, &["Data", "Image"]).is_some(),
            memory: memory.map(|m| tree.attrs(m)),
            entries,
            references,
            key,
        });
        Ok(())
    }

    /// The object a written key names now, if any.
    fn known(&self, key: &str) -> Option<usize> {
        self.object.get(self.written.get(key).map_or(key, String::as_str)).copied()
    }

    /// The keys of `wanted` no object answers yet, each once, in order.
    fn to_probe(&self) -> Res<Vec<String>> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for w in &self.wanted {
            if self.known(&w.key).is_none() && seen.insert(w.key.as_str()) {
                if w.role == Role::Document && u64::from(w.level) > most_levels(&self.rules) {
                    return Err(depth(&self.rules));
                }
                out.push(w.key.clone());
            }
        }
        Ok(out)
    }

    /// `wanted`, all known or found: the documents to read next, and the LOFs' parsers.
    fn settle(&mut self) -> Res<()> {
        for w in std::mem::take(&mut self.wanted) {
            let index = self.known(&w.key).ok_or_else(|| Error::internal("a wanted key is no object"))?;
            let key = self.keys[index].0.clone();
            let before = self.roles.insert(index, w.role);
            if before.is_some_and(|r| r != w.role) {
                self.rules.check("role", rules::env([("key", text(&key)), ("one", flag(false))]))?;
            }
            match w.role {
                Role::Document if before.is_none() => {
                    if u64::from(w.level) > most_levels(&self.rules) {
                        return Err(depth(&self.rules));
                    }
                    self.charge(index)?;
                    self.unread.push((index, w.level));
                }
                Role::Document => {}
                Role::Lof => {
                    if before.is_some() {
                        // a LOF has one block, which one element has
                        let a = &self.docs[self.lofs[self.lof_of[&index]].by].key;
                        let b = &self.docs[w.by].key;
                        self.rules.check(
                            "named_twice",
                            rules::env([("key", text(&key)), ("a", text(a)), ("b", text(b)), ("once", flag(false))]),
                        )?;
                    }
                    let entry = &self.docs[w.by].entries[0];
                    let offset = lif::integer(entry.offset.as_deref()).unwrap_or(0);
                    let size = self.keys[index].1;
                    self.lof_of.insert(index, self.lofs.len());
                    self.lofs.push(Named { index, key, parser: Lif::in_set(size, offset).limited(self.rules.limits())?, done: false, by: w.by });
                }
            }
        }
        Ok(())
    }

    /// The next batch of the LOFs' reads: a step of each that has one.
    fn lof_reads(&mut self) -> Res<Vec<(usize, u64, u64)>> {
        let mut asked = Vec::new();
        for f in &mut self.lofs {
            while !f.done {
                match f.parser.step().map_err(|e| e.context(|m| format!("the LOF {:?}: {m}", f.key)))? {
                    Step::Read(r) => {
                        asked.extend(r.into_iter().map(|(o, n)| (f.index, o, n)));
                        break;
                    }
                    // a document's bytes, not a LOF's
                    Step::Beside => self.rules.check("lof_file", rules::env([("key", text(&f.key)), ("lof", flag(false))]))?,
                    Step::Done => f.done = true,
                }
            }
        }
        Ok(asked)
    }

    /// The parsers' IRs and descriptions, each checked against the document that names it.
    fn finish_parsers(&mut self) -> Res<()> {
        for f in std::mem::take(&mut self.lofs) {
            let Named { index, key, parser, by, .. } = f;
            self.rules.check("lof_file", rules::env([("key", text(&key)), ("lof", flag(parser.is_lof()))]))?;
            let crate::parsed::Parsed { ir, description, .. } = parser.finish()?;
            self.check_lof(&self.docs[by], &key, &description)?;
            self.parsed.push((index, by, ir, description));
        }
        Ok(())
    }

    /// A LOF against the `Block` that names it: that it has an image where the document is one,
    /// and its `UniqueID`. Whether the `Block`'s range fits the LOF's block, and the image the
    /// range, is refkv's plan's (`lif::plan::plan_set`), after the image's own checks.
    fn check_lof(&self, doc: &Document, key: &str, description: &Description) -> Res<()> {
        let images = description.images.len();
        self.rules.check(
            "lof_image",
            rules::env([("document", text(&doc.key)), ("key", text(key)), ("has", flag(!doc.image || images > 0))]),
        )?;
        let unique = doc.attributes.get("UniqueID").and_then(J::as_str);
        let theirs = description.unique_id.as_deref();
        self.rules.check(
            "identity",
            rules::env([
                ("noun", text("LOF")),
                ("key", text(key)),
                ("same", flag(unique.is_none() || theirs.is_none() || unique == theirs)),
            ]),
        )
    }

    /// Each `Reference` against the document it names (the section's **Identity**).
    fn check_references(&self) -> Res<()> {
        for d in &self.docs {
            for (k, uuid) in &d.references {
                let index = self.known(k).ok_or_else(|| Error::internal("a reference names no object"))?;
                let target = &self.docs[self.doc_of[&index]];
                let unique = target.attributes.get("UniqueID").and_then(J::as_str);
                self.rules.check(
                    "identity",
                    rules::env([
                        ("noun", text("document")),
                        ("key", text(&target.key)),
                        ("same", flag(unique.is_none() || uuid.is_none() || unique == uuid.as_deref())),
                    ]),
                )?;
            }
        }
        Ok(())
    }

    /// The documents and the LOFs' IRs, joined into the store IR, and the description of the
    /// project (formats/lif/spec.md §9
    /// <https://github.com/d-v-b/refkv/blob/main/formats/lif/spec.md#9-the-description>): its
    /// documents, in the order they were read, and its LOFs, each with its own description. Which
    /// images the output presents, in the order the documents name one another, is refkv's plan's
    /// (`lif::plan::plan_set`).
    fn join(&mut self) -> Res<()> {
        let mut ir = self.ir.take().ok_or_else(|| Error::internal("no IR"))?;
        // a document is held, by the bytes the run keeps; a LOF is described in place
        for d in &self.docs {
            let index = self.object[&d.key];
            ir.value(self.elems[index], "xml", NO_INDEX, "xml", 0, (0, self.keys[index].1), None)?;
        }
        let mut lofs = Vec::with_capacity(self.parsed.len());
        let mut lof_of: HashMap<usize, usize> = HashMap::new();
        for (index, by, mut file, mut description) in std::mem::take(&mut self.parsed) {
            file.sort_values();
            let e = self.elems[index];
            ir.describe_in_place(e)?;
            let at = ir.graft(&file, e)?;
            // `declared_by`: the key of each image's stored array, the LOF's XML, by its id in the
            // store (spec/stored-array.md §2.1
            // <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#21-keys>)
            for (k, _) in description.images.iter_mut().filter_map(|im| im.declared_by.as_mut()) {
                *k = *at.get(*k as usize).ok_or_else(|| Error::internal("a LOF's image names no element of its XML"))?;
            }
            lof_of.insert(by, lofs.len());
            let (key, size) = &self.keys[index];
            lofs.push(Lof { key: key.clone(), size: *size, object: e, document: by, description });
        }
        let mut documents = Vec::with_capacity(self.docs.len());
        for (d, doc) in self.docs.iter().enumerate() {
            let mut references = Vec::with_capacity(doc.references.len());
            for (k, uuid) in &doc.references {
                let index = self.known(k).ok_or_else(|| Error::internal("a reference names no object"))?;
                references.push(Reference { key: self.keys[index].0.clone(), uuid: uuid.clone(), document: self.doc_of[&index] });
            }
            documents.push(described::Document {
                key: doc.key.clone(),
                name: doc.name.clone(),
                attributes: doc.attributes.clone(),
                image: doc.image,
                memory: doc.memory.clone(),
                entries: doc.entries.clone(),
                references,
                lof: lof_of.get(&d).copied(),
            });
        }
        let description = SetDescription {
            version: self.version,
            named_key: self.keys[0].0.clone(),
            files: self.keys[1..].iter().map(|k| k.0.clone()).collect(),
            documents,
            lofs,
            ignored: std::mem::take(&mut self.ignored),
        };
        let parsed = crate::parse::sans::finish(true, ir, description, Default::default())?;
        self.finished = Some((parsed.ir, parsed.description));
        Ok(())
    }
}

impl StoreParser for Xlef {
    /// The caller's limits, on the profile's rules and each file parser it runs (its own IR is the
    /// run's).
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.rules = rules::bound("lif", limits);
        Ok(())
    }
    fn step(&mut self) -> Res<StoreStep> {
        // the named document, before it is read, against the caller's limits
        if !self.charged {
            self.charged = true;
            self.charge(0)?;
        }
        loop {
            match self.phase {
                Phase::Documents => {
                    for (index, level) in std::mem::take(&mut self.reading) {
                        let bytes = self.got.remove(&index).ok_or_else(|| Error::internal("a document was not read"))?;
                        self.read_document(index, level, &bytes)?;
                    }
                    if self.probing {
                        self.probing = false;
                        self.settle()?;
                    } else if !self.wanted.is_empty() {
                        let keys = self.to_probe()?;
                        if !keys.is_empty() {
                            self.probing = true;
                            return Ok(StoreStep::Probe(keys));
                        }
                        self.settle()?;
                    }
                    if !self.unread.is_empty() {
                        self.reading = std::mem::take(&mut self.unread);
                        return Ok(StoreStep::Read(self.reading.iter().map(|&(i, _)| (i, 0, self.keys[i].1)).collect()));
                    }
                    self.check_references()?;
                    self.phase = Phase::Lofs;
                }
                Phase::Lofs => {
                    let asked = self.lof_reads()?;
                    if !asked.is_empty() {
                        return Ok(StoreStep::Read(asked));
                    }
                    self.phase = Phase::Join;
                    self.finish_parsers()?;
                }
                Phase::Join => {
                    self.join()?;
                    self.phase = Phase::Done;
                    return Ok(StoreStep::Done);
                }
                Phase::Done => return Ok(StoreStep::Done),
            }
        }
    }

    fn feed(&mut self, object: usize, offset: u64, data: &[u8]) {
        match self.phase {
            Phase::Documents => {
                self.got.insert(object, data.to_vec());
            }
            Phase::Lofs => {
                if let Some(&k) = self.lof_of.get(&object) {
                    self.lofs[k].parser.feed(offset, data.to_vec());
                }
            }
            Phase::Join | Phase::Done => {}
        }
    }

    fn ignored(&mut self, keys: &[String]) {
        self.ignored = keys.to_vec();
    }

    fn resolved(&mut self, written: &str, key: &str) -> Res<()> {
        self.written.insert(written.to_string(), key.to_string());
        Ok(())
    }

    fn found(&mut self, key: &str, index: usize, size: Option<u64>) -> Res<Option<u32>> {
        let Some(size) = size else {
            let role = self.wanted.iter().find(|w| w.key == key).map_or(Role::Document, |w| w.role);
            self.rules.check("absent", rules::env([("noun", text(role.noun())), ("key", text(key)), ("found", flag(false))]))?;
            return Ok(None);
        };
        if index != self.keys.len() {
            return Err(Error::internal("a found object out of order"));
        }
        let ir = self.ir.as_mut().ok_or_else(|| Error::internal("no IR"))?;
        let e = self.tree.object(ir, key, size)?;
        self.keys.push((key.to_string(), size));
        self.elems.push(e);
        self.object.insert(key.to_string(), index);
        Ok(Some(e))
    }

    fn finish(mut self: Box<Self>) -> crate::error::Res<(Ir, Box<dyn crate::parsed::AnyDescription>)> {
        if self.phase != Phase::Done {
            return Err(Error::internal("the parse is not done"));
        }
        self.finished.take().ok_or_else(|| Error::internal("the documents were not joined")).map(|(ir, d)| (ir, Box::new(d) as Box<dyn crate::parsed::AnyDescription>))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The depth's budget is one the source model names, which a caller sets.
    #[test]
    fn the_depth_budget_is_the_model_s() {
        assert!(crate::limits::Limits::new([(DEPTH, 1)]).is_ok());
    }

    #[test]
    fn the_signature_is_a_document_of_las_x() {
        let cases: &[(&[u8], bool)] = &[
            (b"\xEF\xBB\xBF<?xml version=\"1.0\"?>\r\n<LMSDataContainerHeader Version=\"2\">", true),
            (b"<?xml version=\"1.0\"?><LMSDataContainerHeader Version=\"2\">", true),
            (b"\xEF\xBB\xBF<LMSDataContainerHeader Version=\"2\">", true),
            (b"<LMSDataContainerHeader Version=\"2\">", false),
            (b"<?xml version=\"1.0\"?><OME>", false),
            (b"p\0\0\0\0\0\0\0*\0\0\0\0<LMSDataContainerHeader", false),
        ];
        for (head, want) in cases {
            assert_eq!(detect(head), *want, "{}", String::from_utf8_lossy(head));
        }
    }
}
