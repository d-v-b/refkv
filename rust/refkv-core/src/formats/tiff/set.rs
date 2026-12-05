//! A TIFF image across files (formats/tiff/spec.md §7.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#74-several-files>): the store run
//! of the `tiff` format, which a file run starts over as when its file names siblings
//! (spec/zarrify.md §1.9
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>). Each
//! file has a parser of its own, of the file run's kind, and its own file IR, which joins the store
//! IR under the file's object once it is done (`Ir::graft`). The named file's parser decides
//! which files there are and which plane each holds.

use crate::error::Error;

use crate::parse::beside::Tree;
use crate::ir::{Ir, Res};
use crate::parse::step::Step;
use crate::parse::store::{StoreParser, StoreStep};
use crate::formats::tiff::description::{Description, FileSet, SetFile};
use crate::formats::tiff::Tiff;

#[derive(PartialEq, Clone, Copy)]
enum Phase {
    /// the named file, to where it names its siblings
    Named,
    /// the siblings, to where they wait for their planes
    Siblings,
    /// the named file, which now knows the planes
    Layout,
    /// the siblings, which describe themselves
    Planes,
    /// every file parsed: their IRs are joined
    Join,
    Done,
}

struct File {
    /// the object's index in the listing
    index: usize,
    parser: Tiff,
    /// the parser has nothing more to read until it is told more
    waiting: bool,
}

pub struct TiffSet {
    /// the caller's limits (`StoreParser::limits`), on each file parser it runs
    limits: crate::limits::Limits,
    ir: Option<Ir>,
    tree: Tree,
    named_key: String,
    named: Option<File>,
    siblings: Vec<File>,
    keys: Vec<String>,
    elems: Vec<u32>,
    phase: Phase,
    /// the parsed files, in the listing's order: each one's IR and description
    parsed: Vec<(Ir, Description)>,
    /// the store IR and the facts, once the files' IRs have joined it
    finished: Option<(Ir, FileSet)>,
    /// the keys the listing ignored (`StoreParser::ignored`)
    ignored: Vec<String>,
}

impl TiffSet {
    /// The listing's IR, its objects' elements and keys: one key, the named file.
    pub fn new(ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> Res<TiffSet> {
        let [(key, size)] = keys else {
            return Err(Error::rejected(format!("a TIFF store run starts from the named file alone, not {} objects", keys.len())));
        };
        Ok(TiffSet {
            limits: Default::default(),
            ir: Some(ir),
            tree: Tree::default(),
            named_key: key.clone(),
            named: Some(File { index: 0, parser: Tiff::named(*size, key), waiting: false }),
            siblings: Vec::new(),
            keys: vec![key.clone()],
            elems: objects,
            phase: Phase::Named,
            parsed: Vec::new(),
            finished: None,
            ignored: Vec::new(),
        })
    }

    /// A step of every file that has reads to make, all in one batch: None when none has. Each
    /// file ends a run of steps by waiting (`Step::Beside`) or done.
    fn sibling_reads(&mut self) -> Res<Option<StoreStep>> {
        let mut asked = Vec::new();
        for f in &mut self.siblings {
            while !f.waiting && !f.parser.is_done() {
                match f.parser.step()? {
                    Step::Read(r) => {
                        asked.extend(r.into_iter().map(|(o, n)| (f.index, o, n)));
                        break;
                    }
                    Step::Beside => f.waiting = true,
                    Step::Done => f.waiting = true,
                }
            }
        }
        Ok((!asked.is_empty()).then_some(StoreStep::Read(asked)))
    }

    /// The parsers' IRs and facts.
    fn finish_parsers(&mut self) -> Res<()> {
        let mut files = Vec::with_capacity(1 + self.siblings.len());
        files.push(self.named.take().ok_or_else(|| Error::internal("no named file"))?);
        files.append(&mut self.siblings);
        for f in files {
            let parsed = f.parser.finish()?;
            self.parsed.push((parsed.ir, parsed.description));
        }
        Ok(())
    }
}

impl TiffSet {
    /// Joins the files' IRs into the store IR, and their descriptions into the store's: the named
    /// file's, with the named file's key and each other file's key and description, their elements
    /// those of the store IR.
    fn join(&mut self) -> Res<()> {
        let mut ir = self.ir.take().ok_or_else(|| Error::internal("no IR"))?;
        let mut named = None;
        let mut files = Vec::new();
        for (k, (mut file, mut d)) in std::mem::take(&mut self.parsed).into_iter().enumerate() {
            file.sort_values();
            let e = self.elems[k];
            ir.describe_in_place(e)?;
            let at = ir.graft(&file, e)?;
            remap(&mut d, &at)?;
            if k == 0 {
                named = Some(d);
            } else {
                files.push(SetFile { key: self.keys[k].clone(), description: d });
            }
        }
        let named = named.ok_or_else(|| Error::internal("no named file"))?;
        let facts = FileSet { named, named_key: self.named_key.clone(), files, ignored: std::mem::take(&mut self.ignored) };
        let parsed = crate::parse::sans::finish(true, ir, facts, Default::default())?;
        self.finished = Some((parsed.ir, parsed.description));
        Ok(())
    }
}

impl StoreParser for TiffSet {
    /// The caller's limits, on each file parser it runs (its own IR is the run's).
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.limits = limits.clone();
        if let Some(named) = self.named.as_mut() {
            crate::Parser::limits(&mut named.parser, limits)?;
        }
        Ok(())
    }
    fn step(&mut self) -> Res<StoreStep> {
        loop {
            match self.phase {
                Phase::Named | Phase::Layout => {
                    let f = self.named.as_mut().ok_or_else(|| Error::internal("no named file"))?;
                    match f.parser.step()? {
                        Step::Read(r) => return Ok(StoreStep::Read(r.into_iter().map(|(o, n)| (0, o, n)).collect())),
                        Step::Beside => {
                            let wanted = f.parser.wanted();
                            self.phase = Phase::Siblings;
                            if !wanted.is_empty() {
                                return Ok(StoreStep::Probe(wanted));
                            }
                        }
                        Step::Done => {
                            for s in &mut self.siblings {
                                s.parser.resume();
                                s.waiting = false;
                            }
                            self.phase = Phase::Planes;
                        }
                    }
                }
                Phase::Siblings => {
                    if let Some(s) = self.sibling_reads()? {
                        return Ok(s);
                    }
                    let named = self.named.as_mut().ok_or_else(|| Error::internal("no named file"))?;
                    for (k, s) in self.siblings.iter().enumerate() {
                        named.parser.check_sibling(&self.keys[k + 1], &s.parser)?;
                    }
                    let parsers: Vec<&Tiff> = self.siblings.iter().map(|s| &s.parser).collect();
                    let more = named.parser.next_of_family(&parsers);
                    if let Some(key) = more {
                        return Ok(StoreStep::Probe(vec![key]));
                    }
                    named.parser.give_siblings(&parsers);
                    self.phase = Phase::Layout;
                }
                Phase::Planes => {
                    if let Some(s) = self.sibling_reads()? {
                        return Ok(s);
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
        if object == 0 {
            if let Some(f) = self.named.as_mut() {
                f.parser.feed(offset, data.to_vec());
            }
        } else if let Some(f) = self.siblings.get_mut(object - 1) {
            f.parser.feed(offset, data.to_vec());
        }
    }

    fn found(&mut self, key: &str, index: usize, size: Option<u64>) -> Res<Option<u32>> {
        let named = self.named.as_mut().ok_or_else(|| Error::internal("no named file"))?;
        let Some(size) = size else {
            named.parser.sibling_absent(key)?;
            return Ok(None);
        };
        if index != self.keys.len() {
            return Err(Error::internal("a found object out of order"));
        }
        let ir = self.ir.as_mut().ok_or_else(|| Error::internal("no IR"))?;
        let e = self.tree.object(ir, key, size)?;
        self.keys.push(key.to_string());
        self.elems.push(e);
        let mut parser = Tiff::sibling(size);
        crate::Parser::limits(&mut parser, &self.limits)?;
        self.siblings.push(File { index, parser, waiting: false });
        Ok(Some(e))
    }

    fn ignored(&mut self, keys: &[String]) {
        self.ignored = keys.to_vec();
    }

    fn finish(mut self: Box<Self>) -> crate::error::Res<(Ir, Box<dyn crate::parsed::AnyDescription>)> {
        if self.phase != Phase::Done {
            return Err(Error::internal("the parse is not done"));
        }
        let (ir, description) = self.finished.take().ok_or_else(|| Error::internal("the files were not joined"))?;
        Ok((ir, Box::new(description)))
    }
}

/// A file's description with each IR element it names (`element`, `tiles`, `strips`, an ImageJ
/// plane's) the store IR's, `at` mapping the file IR's to it; a refinement's own description, as
/// its refinement remaps it (`refine::Refine::remap_description`).
fn remap(d: &mut Description, at: &[u32]) -> Res<()> {
    let of = |e: u32| at.get(e as usize).copied().unwrap_or(e);
    let map = |e: &mut u32| *e = of(*e);
    match d {
        Description::Tiff(t) => {
            for f in &mut t.ifds {
                map(&mut f.element);
                f.tiles.iter_mut().chain(f.strips.iter_mut()).for_each(map);
            }
            let planes = t.structures.as_mut().and_then(|s| s.imagej.as_mut()).and_then(|ij| ij.planes.as_mut());
            for p in planes.into_iter().flatten() {
                map(&mut p.element);
                map(&mut p.strips);
                p.data.iter_mut().for_each(map);
            }
        }
        Description::Refined(r) => r.description = r.refinement.remap_description(&r.description, &of)?,
    }
    Ok(())
}
