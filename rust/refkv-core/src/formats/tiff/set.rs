//! A TIFF image across files (formats/tiff/spec.md §7.4
//! <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#74-several-files>): the store run
//! of the `tiff` format, which a file run starts over as when its file names siblings
//! (spec/zarrify.md §1.9
//! <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>). Each
//! file has a parser of its own, of the file run's kind, and its own file IR, which joins the store
//! IR under the file's object once it is done (`Ir::graft`). The named file's parser decides
//! which files there are and which plane each holds.

use crate::error::Error;

use crate::run::beside::Tree;
use crate::ir::{Ir, Res};
use crate::run::step::Step;
use crate::run::store::{StoreParser, StoreStep};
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
    /// the bytes the `omero` windows sample
    Samples,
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
    /// the virtual offset of each range the windows sample, by its (object, offset)
    sampling: Vec<(usize, u64, u64)>,
    sampled: Vec<(u64, Vec<u8>)>,
}

impl TiffSet {
    /// The listing's IR, its objects' elements and keys: one key, the named file.
    pub fn new(ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> Res<TiffSet> {
        let [(key, size)] = keys else {
            return Err(Error::rejected(format!("a TIFF store run starts from the named file alone, not {} objects", keys.len())));
        };
        Ok(TiffSet {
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
            sampling: Vec::new(),
            sampled: Vec::new(),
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
    /// those of the store IR. Then asks for the bytes the windows of refkv's plan sample.
    fn join(&mut self) -> Res<Option<StoreStep>> {
        let mut ir = self.ir.take().ok_or_else(|| Error::internal("no IR"))?;
        let mut named = None;
        let mut files = Vec::new();
        for (k, (mut file, mut d)) in std::mem::take(&mut self.parsed).into_iter().enumerate() {
            file.sort_values();
            let e = self.elems[k];
            ir.describe_in_place(e)?;
            let at = ir.graft(&file, e)?;
            remap(&mut d, &at);
            if k == 0 {
                named = Some(d);
            } else {
                files.push(SetFile { key: self.keys[k].clone(), description: d });
            }
        }
        let named = named.ok_or_else(|| Error::internal("no named file"))?;
        let facts = FileSet { named, named_key: self.named_key.clone(), files, ignored: std::mem::take(&mut self.ignored) };
        let crate::parsed::Parsed { ir, description: facts, .. } = crate::run::sans::finish(true, ir, facts, Default::default())?;
        let sources = ir.sources();
        let mut asked = Vec::new();
        let mut ranges = crate::project::tiff::set_reads(&ir, &super::plan::plan_set(&facts)?)?;
        ranges.sort_unstable();
        ranges.dedup();
        for (at, n) in ranges {
            let (o, base) = sources.at(&ir, at).ok_or_else(|| Error::internal("a sampled range in no object"))?;
            let index = self.elems.iter().position(|&e| e == o).ok_or_else(|| Error::internal("a sampled range in an unknown object"))?;
            asked.push((index, at - base, n));
            self.sampling.push((index, at - base, at));
        }
        self.finished = Some((ir, facts));
        Ok((!asked.is_empty()).then_some(StoreStep::Read(asked)))
    }
}

impl StoreParser for TiffSet {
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
                    self.phase = Phase::Samples;
                    if let Some(s) = self.join()? {
                        return Ok(s);
                    }
                }
                Phase::Samples => {
                    self.phase = Phase::Done;
                    return Ok(StoreStep::Done);
                }
                Phase::Done => return Ok(StoreStep::Done),
            }
        }
    }

    fn feed(&mut self, object: usize, offset: u64, data: &[u8]) {
        if self.phase == Phase::Samples {
            if let Some(&(_, _, at)) = self.sampling.iter().find(|s| s.0 == object && s.1 == offset) {
                self.sampled.push((at, data.to_vec()));
            }
            return;
        }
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
        self.siblings.push(File { index, parser: Tiff::sibling(size), waiting: false });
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

    /// The bytes the image's windows sample (formats/tiff/spec.md §7.4
    /// <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#74-several-files>), each by
    /// its (virtual offset, length).
    fn copied(&mut self) -> crate::project::Copied {
        std::mem::take(&mut self.sampled).into_iter().map(|(at, b)| ((at, b.len() as u64), b)).collect()
    }
}

/// A file's description with each IR element it names (`element`, `tiles`, `strips`, an ImageJ
/// plane's) the store IR's, `at` mapping the file IR's to it. An NDPI's IFDs, which have no
/// `strips`, are given a null one.
fn remap(d: &mut Description, at: &[u32]) {
    let map = |e: &mut u32| *e = at.get(*e as usize).copied().unwrap_or(*e);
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
        Description::Ndpi(n) => {
            for f in &mut n.ifds {
                map(&mut f.element);
                f.tiles.iter_mut().for_each(map);
                f.set_strips = Some(());
            }
        }
    }
}
