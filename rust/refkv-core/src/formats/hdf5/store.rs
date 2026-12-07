//! An HDF5 file that names siblings, read as a store (formats/hdf5/spec.md §8.6
//! <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#86-external-files>): the named
//! file's parser, paused at `Step::Beside` while the run probes the keys it names, then a parser of
//! each file an external link names. The description is each file's, and the mirror each file's IR
//! at its object; the projection presents the named file's hierarchy with what each link names at
//! the link's path, one level deep.

use crate::error::Error;

use super::file::Hdf5;
use super::refine::Refining;
use crate::parse::beside::Tree;
use crate::ir::{Ir, Res};
use crate::parse::step::Step;
use crate::parse::store::{StoreParser, StoreStep};
use super::description::{Description, Store};
use serde_json::{json, Value as J};
use std::collections::HashMap;

#[derive(PartialEq)]
enum Stage {
    Named,
    Probed,
    Following,
    Done,
}

/// A file a link names, by its listing index; no parser once it does not read as HDF5.
struct Follower {
    object: usize,
    parser: Option<Hdf5>,
    done: bool,
}

pub struct Hdf5Store {
    /// the caller's limits (`StoreParser::limits`), on each file parser it runs
    limits: crate::limits::Limits,
    ir: Ir,
    tree: Tree,
    keys: Vec<(String, u64)>,
    elems: Vec<u32>,
    named: Hdf5,
    stage: Stage,
    followers: Vec<Follower>,
}

impl Hdf5Store {
    pub fn new(ir: Ir, objects: Vec<u32>, keys: &[(String, u64)]) -> Res<Hdf5Store> {
        let [(_, size)] = keys else { return Err(Error::internal("an HDF5 input lists its named file alone")) };
        Ok(Hdf5Store {
            limits: Default::default(),
            ir,
            tree: Tree::default(),
            keys: keys.to_vec(),
            elems: objects,
            named: {
                let mut p = Hdf5::new(*size);
                p.refining(Refining::Stored);
                p
            },
            stage: Stage::Named,
            followers: Vec::new(),
        })
    }

    /// A parser of each found file a link names, which follows nothing further.
    fn follow(&mut self) -> crate::error::Res<()> {
        for (object, (key, size)) in self.keys.iter().enumerate().skip(1) {
            if self.named.link_keys().contains(key) {
                let mut parser = Hdf5::new(*size);
                parser.refining(Refining::Stored);
                parser.resolve(HashMap::new());
                crate::Parser::limits(&mut parser, &self.limits)?;
                self.followers.push(Follower { object, parser: Some(parser), done: false });
            }
        }
        Ok(())
    }

    /// The next reads of the files links name; a file that does not read as HDF5 is not followed.
    /// One that passes a limit of the caller's budget refuses the store, naming it: it is not left
    /// out.
    fn following(&mut self) -> crate::error::Res<Vec<(usize, u64, u64)>> {
        let mut reads = Vec::new();
        for f in &mut self.followers {
            let Some(parser) = f.parser.as_mut().filter(|_| !f.done) else { continue };
            match parser.step() {
                Ok(Step::Read(r)) => reads.extend(r.into_iter().map(|(o, n)| (f.object, o, n))),
                Ok(_) => f.done = true,
                Err(e @ Error::Budget(..)) => return Err(e),
                Err(_) => f.parser = None,
            }
        }
        Ok(reads)
    }
}

/// A file's description with its storage elements as `map` numbers them in the store IR, and each
/// dataset's object `object`.
fn placed(description: &mut Description, map: &[u32], object: u32) {
    let Description::Hdf5(file) = description else { return };
    for o in file.objects.iter_mut() {
        let Some(Ok(d)) = o.dataset.as_mut() else { continue };
        if let Some(e) = d.storage.element {
            d.storage.element = Some(map[e as usize]);
        }
        d.storage.object = Some(object);
    }
}

impl StoreParser for Hdf5Store {
    /// A store run of the HDF5 profile its caller named reads the named file as HDF5's
    /// (`Refining::Named`); a file a link names is still left out when a replacing refinement
    /// claims it (formats/hdf5/spec.md §8.6
    /// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#86-external-files>).
    fn named(&mut self) {
        self.named.refining(Refining::Named);
    }
    /// The caller's limits, on each file parser it runs (its own IR is the run's).
    fn limits(&mut self, limits: &crate::limits::Limits) -> crate::error::Res<()> {
        self.limits = limits.clone();
        crate::Parser::limits(&mut self.named, limits)
    }
    fn step(&mut self) -> Res<StoreStep> {
        loop {
            match self.stage {
                Stage::Named => match self.named.step()? {
                    Step::Read(r) => return Ok(StoreStep::Read(r.into_iter().map(|(o, n)| (0, o, n)).collect())),
                    Step::Beside => {
                        self.stage = Stage::Probed;
                        let keys: Vec<String> = self.named.sibling_keys().iter().filter(|k| **k != self.keys[0].0).cloned().collect();
                        if !keys.is_empty() {
                            return Ok(StoreStep::Probe(keys));
                        }
                    }
                    Step::Done => {
                        self.follow()?;
                        self.stage = Stage::Following;
                    }
                },
                Stage::Probed => {
                    self.named.resolve(self.keys.iter().cloned().collect());
                    self.stage = Stage::Named;
                }
                Stage::Following => {
                    let reads = self.following()?;
                    if !reads.is_empty() {
                        return Ok(StoreStep::Read(reads));
                    }
                    if self.followers.iter().all(|f| f.done || f.parser.is_none()) {
                        self.stage = Stage::Done;
                    }
                }
                Stage::Done => return Ok(StoreStep::Done),
            }
        }
    }

    fn feed(&mut self, object: usize, offset: u64, data: &[u8]) {
        if object == 0 {
            self.named.feed(offset, data.to_vec());
        } else if let Some(p) = self.followers.iter_mut().find(|f| f.object == object).and_then(|f| f.parser.as_mut()) {
            p.feed(offset, data.to_vec());
        }
    }

    /// A key the file names that is absent stays recorded: an HDF5 name may dangle.
    fn found(&mut self, key: &str, index: usize, size: Option<u64>) -> Res<Option<u32>> {
        let Some(size) = size else { return Ok(None) };
        if index != self.keys.len() {
            return Err(Error::internal("a found object out of order"));
        }
        let e = self.tree.object(&mut self.ir, key, size)?;
        self.keys.push((key.to_string(), size));
        self.elems.push(e);
        Ok(Some(e))
    }

    fn finish(self: Box<Self>) -> crate::error::Res<(Ir, Box<dyn crate::parsed::AnyDescription>)> {
        if self.stage != Stage::Done {
            return Err(Error::internal("the parse is not done"));
        }
        let Hdf5Store { mut ir, keys, elems, named, followers, .. } = *self;
        let crate::parsed::Parsed { ir: named_ir, description: mut facts, .. } = named.finish()?;
        ir.describe_in_place(elems[0])?;
        let map = ir.graft(&named_ir, elems[0])?;
        placed(&mut facts, &map, elems[0]);
        let mut files: std::collections::BTreeMap<String, Description> = std::collections::BTreeMap::new();
        files.insert(keys[0].0.clone(), facts);
        for f in followers {
            // a file a refinement took from the HDF5 parse (an Imaris file) is not followed
            let Some(parser) = f.parser.filter(|p| !p.replaced()) else { continue };
            // one that does not read as HDF5 is not followed; one past a limit refuses the store
            let crate::parsed::Parsed { ir: file_ir, description: mut file, .. } = match parser.finish() {
                Ok(p) => p,
                Err(e @ Error::Budget(..)) => return Err(e),
                Err(_) => continue,
            };
            ir.describe_in_place(elems[f.object])?;
            let map = ir.graft(&file_ir, elems[f.object])?;
            placed(&mut file, &map, elems[f.object]);
            files.insert(keys[f.object].0.clone(), file);
        }
        // the projection presents the named file's hierarchy with what its links name
        // (`crate::project::hdf5::project_store`); each file's parse's counts are its own (the
        // named file's rounds reach the summary through `StoreParser::counts`)
        let description = Store { named_key: keys[0].0.clone(), siblings: keys[1..].iter().map(|k| k.0.clone()).collect(), files };
        ir.sort_values();
        crate::ir::check::finish(&mut ir)?;
        Ok((ir, Box::new(description)))
    }

    /// The named file's read rounds, which the summary holds (formats/hdf5/spec.md §8.5
    /// <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#85-summary>).
    fn counts(&self) -> J {
        json!({"rounds": self.named.rounds()})
    }
}
