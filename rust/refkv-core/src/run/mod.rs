//! A run: a format's parser and the read planner together, sans-IO. The host
//! loops `poll()` (the requests to make now, concurrently), `complete()` (each
//! one's bytes and time), until `poll()` gives None; then `finish()`.

pub mod choose;
pub mod plan;
pub mod reader;
pub mod seal;
pub mod store;

use crate::error::{Error, Res};
use crate::ir::Ir;
use crate::parse::step::Step;
use crate::parse::AnyParser;
use crate::out::Chunking;
use crate::run::plan::{Planner, Request};
use crate::layouts::Origin;
use crate::parsed::{AnyDescription, ParseStats, Parsed};
use serde_json::Value as J;
use std::sync::Arc;

// The formats of files, and their signatures' lengths, are the input side's (`crate::formats`);
// hosts name them here.
pub use crate::formats::{Format, SNIFF, SNIFF_LATE};

/// A run's description, shared with the hosts that hold it while the run is used elsewhere.
pub type Shared = Arc<dyn AnyDescription>;

pub struct Run {
    pub format: Format,
    parser: Option<AnyParser>,
    /// the parser's IR and description, and its counts, once it is done. The IR is shared once
    /// the run is done (`parsed`), and not changed after
    parsed: Option<(Arc<Ir>, Shared, ParseStats)>,
    /// the source's ranges the layouts copy or sample (`layouts::reads`), read after the
    /// parser, and their bytes
    copies: Vec<(u64, u64)>,
    copied: crate::project::Copied,
    /// the host asks for the projection's reads itself (`defer_projection`), and has asked
    /// (`begin_projection`)
    deferred: bool,
    projecting: bool,
    pub planner: Planner,
    /// Whether the parser takes whole responses (`formats::File::whole`).
    whole: bool,
    in_batch: bool,
    done: bool,
    /// The parser found the file names siblings (`Step::Beside`).
    beside: bool,
    /// How the projection cuts the source, from the run's start: its reads depend on it
    chunking: Chunking,
    /// The parser's refusal of the caller's limits (a limit below what it spends at its start),
    /// given at the first poll
    refused: Option<Error>,
    /// what the chooser that chose the run's profile read (`Run::chosen`), each (offset, bytes,
    /// seconds), held for the planner at the first poll, after the bytes the host seeds before it
    chooser_read: Vec<(u64, Vec<u8>, f64)>,
}

impl Run {
    /// A run with the convention's chunking (`Chunking::default`).
    pub fn new(format: Format, size: u64, remote: bool, concurrency: usize) -> Self {
        Self::with_chunking(format, size, remote, concurrency, Chunking::default())
    }

    /// A run whose projection cuts the source as `chunking` says: it reads the ranges that
    /// projection copies, and every output made of it is cut so.
    pub fn with_chunking(format: Format, size: u64, remote: bool, concurrency: usize, chunking: Chunking) -> Self {
        Self::with_limits(format, size, remote, concurrency, chunking, &crate::limits::Limits::default())
    }

    /// `with_chunking`, for a caller that sets limits of the budget (`crate::limits`): each IR the
    /// parser builds has them, and a file that passes one is refused naming it.
    pub fn with_limits(format: Format, size: u64, remote: bool, concurrency: usize, chunking: Chunking, limits: &crate::limits::Limits) -> Self {
        Self::reading(format, size, remote, concurrency, chunking, crate::run::reader::Reader::file(size, limits))
    }

    /// The run of the profile `chooser` chose (`crate::run::choose::Chooser`), within its limits:
    /// it reads through the chooser's reader, so what the chooser read counts once toward the
    /// limits `requests` and `bytes_read` and in the run's counts, and is served to the parser
    /// without a request, as bytes the host seeds are (`Planner::seed`), each observed for the
    /// cost model. The run is the host's as `with_chunking`'s is; an error when the chooser has
    /// chosen no profile.
    pub fn chosen(chooser: crate::run::choose::Chooser, remote: bool, concurrency: usize, chunking: Chunking) -> Res<Self> {
        let (format, size, reader, read) =
            chooser.into_chosen().ok_or_else(|| Error::internal("a run of a chooser that chose no profile"))?;
        let mut run = Self::reading(format, size, remote, concurrency, chunking, reader);
        run.chooser_read = read;
        Ok(run)
    }

    fn reading(format: Format, size: u64, remote: bool, concurrency: usize, chunking: Chunking, reader: crate::run::reader::Reader) -> Self {
        let mut parser = format.file().parser(size);
        let refused = parser.limits(reader.limits()).err();
        Run {
            format,
            parser: Some(parser),
            parsed: None,
            copies: Vec::new(),
            copied: Default::default(),
            deferred: false,
            projecting: false,
            planner: Planner::reading(size, remote, concurrency, reader),
            whole: format.file().whole(),
            in_batch: false,
            done: false,
            beside: false,
            chunking,
            refused,
            chooser_read: Vec::new(),
        }
    }

    /// How the run's projection cuts the source.
    pub fn chunking(&self) -> Chunking {
        self.chunking
    }

    /// The requests to make now, concurrently; None when the parser is done.
    pub fn poll(&mut self) -> Res<Option<Vec<Request>>> {
        if let Some(e) = self.refused.take() {
            self.done = true;
            return Err(e);
        }
        for (offset, data, seconds) in std::mem::take(&mut self.chooser_read) {
            self.planner.observe(data.len() as u64, seconds);
            self.planner.seed(offset, data);
        }
        loop {
            if self.done {
                return Ok(None);
            }
            if self.in_batch {
                let r = self.planner.requests();
                if !r.is_empty() {
                    return Ok(Some(r));
                }
                let got = self.planner.take()?;
                self.in_batch = false;
                if !self.copies.is_empty() {
                    // the ranges the projection copies, read last
                    let at: std::collections::HashMap<(u64, u64), Vec<u8>> =
                        got.into_iter().map(|(o, b)| ((o, b.len() as u64), b)).collect();
                    for r in std::mem::take(&mut self.copies) {
                        let b = at.get(&r).ok_or_else(|| Error::internal("a range the projection copies was not read"))?;
                        self.copied.insert(r, b.clone());
                    }
                    self.done = true;
                    return Ok(None);
                }
                let p = self.parser.as_mut().ok_or_else(|| Error::internal("no parser"))?;
                for (o, b) in got {
                    p.feed(o, b);
                }
            }
            let p = self.parser.as_mut().ok_or_else(|| Error::internal("no parser"))?;
            match p.step()? {
                Step::Read(r) => {
                    self.planner.begin(r, self.whole);
                    self.in_batch = true;
                }
                Step::Beside => {
                    self.beside = true;
                    self.done = true;
                    return Ok(None);
                }
                Step::Done => {
                    let p = self.parser.take().unwrap();
                    // a run becomes a run of the profile of its format's family its parser chose (an
                    // HDF5's run an IMS's, say): the registry's `chosen_by` makes the family
                    if let Some(c) = p.chosen() {
                        let family = |f: &'static str| crate::formats::refinements::chosen_by(f).unwrap_or(f);
                        self.format = Format::from_name(c)
                            .filter(|_| family(c) == family(self.format.name()))
                            .ok_or_else(|| Error::internal(format!("{c} is no profile of {}'s family", self.format.name())))?;
                    }
                    let Parsed { ir, description, stats } = p.finish()?;
                    self.parsed = Some((Arc::new(ir), Arc::from(description), stats));
                    return self.read_copies();
                }
            }
        }
    }

    /// After the parser: the batch of the ranges the projection copies, if any; else done. A run
    /// whose host asks for them itself (`defer_projection`) is done here: the IR is whole.
    fn read_copies(&mut self) -> Res<Option<Vec<Request>>> {
        if (self.deferred && !self.projecting) || !self.begin_copies()? {
            self.done = true;
            return Ok(None);
        }
        self.poll()
    }

    /// Begins the batch of the ranges the layouts copy (`layouts::reads`); false when they copy
    /// none. A source refkv's convention refuses is refused here.
    fn begin_copies(&mut self) -> Res<bool> {
        let (ir, description, _) = self.parsed.as_ref().ok_or_else(|| Error::internal("no IR"))?;
        let input = crate::layouts::Input { origin: Origin::File(self.format), ir, description: &**description };
        let mut ranges = crate::layouts::reads(&input, &self.chunking)?;
        ranges.sort_unstable();
        ranges.dedup();
        if ranges.is_empty() {
            return Ok(false);
        }
        self.planner.begin(ranges.clone(), false);
        self.copies = ranges;
        self.in_batch = true;
        Ok(true)
    }

    /// The caller wants the file's stored arrays described in full, before the run is done
    /// (`Parser::describe_in_full`): the parser may read what only that description needs, from
    /// the step it is told at; a host tells it before the first poll.
    pub fn describe(&mut self) -> Res<()> {
        self.parser.as_mut().ok_or_else(|| Error::internal("the stored arrays asked for after the parse"))?.describe_in_full();
        Ok(())
    }

    /// The caller named the run's profile, before the first poll (`Parser::named`; spec/zarrify.md
    /// §1.7 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>):
    /// a container's run then reads the file as the container's, and becomes no run of a
    /// specialization of it.
    pub fn named(&mut self) -> Res<()> {
        if self.planner.stats.batches > 0 || self.in_batch || self.done {
            return Err(Error::internal("the profile named after the first poll"));
        }
        self.parser.as_mut().ok_or_else(|| Error::internal("no parser"))?.named();
        Ok(())
    }

    /// Leaves the built-in projection's reads out of the run, before its first poll: `poll` then
    /// gives None once the IR is whole (parsed, and the view's values read), and reads nothing
    /// for an output. A host that wants the built-in output asks for its reads later
    /// (`begin_projection`); one that builds another output never pays for them.
    pub fn defer_projection(&mut self) {
        self.deferred = true;
    }

    /// Asks for the built-in projection's reads, of a run that left them out
    /// (`defer_projection`) and is done: the host polls again until None, and may then project
    /// (`project`). Asking again once they are read, or of a run that read them itself, asks for
    /// nothing. Asking again before they are all read (a read failed, or the host stopped
    /// polling) asks for the whole batch again, so one host at a time asks.
    pub fn begin_projection(&mut self) -> Res<()> {
        if self.beside || self.parsed.is_none() || (!self.done && !self.projecting) {
            return Err(Error::Internal("the run has no IR to project".into()));
        }
        if !self.deferred || (self.projecting && self.done) {
            return Ok(());
        }
        // an interrupted batch is dropped, and begun again
        self.in_batch = false;
        self.copies.clear();
        let more = self.begin_copies()?;
        self.projecting = true;
        self.done = !more;
        Ok(())
    }

    /// The IR and the description of a run that is done, shared: the IR is not changed after.
    pub fn parsed(&self) -> Res<(&Arc<Ir>, &dyn AnyDescription)> {
        if !self.done && !self.projecting {
            return Err(Error::Internal("the run is not done".into()));
        }
        if self.beside {
            return Err(Error::internal("a file that names siblings has no file run's IR"));
        }
        self.parsed.as_ref().map(|(ir, description, _)| (ir, &**description)).ok_or_else(|| Error::internal("no IR"))
    }

    /// The profile's description of the source as JSON, without the parser's counts: a host's.
    pub fn description(&self) -> Res<serde_json::Value> {
        self.parsed()?.1.to_json()
    }

    /// The planner's counts: the summary's `planner`.
    pub fn stats(&self) -> serde_json::Value {
        self.planner.stats_json()
    }

    /// The output (`output`) of a run that is done and has read the projection's ranges, the run
    /// kept: a host may project it again, with other options. `layouts` names the layouts the
    /// projection writes beside the image (None: every one), and `checksums` and `written` are
    /// `output`'s.
    pub fn project(&self, url: &str, layouts: Option<&[String]>, checksums: bool, written: bool)
                   -> Res<crate::out::Out> {
        if !self.done || (self.deferred && !self.projecting) {
            return Err(Error::Internal("the run has not read what its projection copies".into()));
        }
        let (ir, description) = self.parsed()?;
        let counts = self.parsed.as_ref().map(|p| &p.2).ok_or_else(|| Error::internal("no IR"))?;
        let options = Options { layouts, checksums, written, chunking: self.chunking };
        output(self.format, ir, description, counts, self.stats(), url, &self.copied, &options)
    }

    /// Whether the parser found that the file names siblings, once `poll` gave None: it has no
    /// output, and the host starts over with a store run of `format` over the file alone
    /// (spec/zarrify.md §1.9
    /// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>,
    /// **When an input is read as a store**).
    pub fn beside(&self) -> bool {
        self.beside
    }

    /// Request `k` of the last poll: each span's bytes (None: a multi-range request
    /// the server did not answer with its ranges), and the seconds it took.
    pub fn complete(&mut self, k: usize, data: Option<Vec<Vec<u8>>>, seconds: f64) -> Res<()> {
        self.planner.complete(k, data, seconds)
    }

    /// The IR, the description as JSON and the planner's counts, with the parser's (`parser`):
    /// a host's.
    pub fn finish(self) -> Res<(Ir, serde_json::Value, serde_json::Value)> {
        let f = self.finished()?;
        let mut stats = f.stats;
        stats["parser"] = f.counts.to_json();
        Ok((f.ir, f.description.to_json()?, stats))
    }

    /// `finish`, with the parser's counts and the bytes of the ranges the projection copies.
    pub fn finish_copied(self) -> Res<Finished> {
        if self.deferred && !self.projecting {
            return Err(Error::Internal("the run has not read what its projection copies".into()));
        }
        self.finished()
    }

    fn finished(self) -> Res<Finished> {
        if !self.done {
            return Err(Error::Internal("the run is not done".into()));
        }
        if self.beside {
            return Err(Error::internal("a file that names siblings has no file run's output"));
        }
        let stats = self.stats();
        let (ir, description, counts) = self.parsed.ok_or_else(|| Error::internal("no IR"))?;
        let ir = Arc::try_unwrap(ir).unwrap_or_else(|shared| (*shared).clone());
        Ok(Finished { format: self.format, ir, description, counts, stats, copied: self.copied })
    }
}

/// A finished file run of `format`: the IR, the parser's description and its counts, the
/// planner's counts, and the bytes of the ranges the projection copies.
pub struct Finished {
    pub format: Format,
    pub ir: Ir,
    pub description: Shared,
    pub counts: ParseStats,
    pub stats: serde_json::Value,
    pub copied: crate::project::Copied,
}

impl Finished {
    /// The output (`output`), made with `options`.
    pub fn output(&self, url: &str, options: &Options) -> Res<crate::out::Out> {
        output(self.format, &self.ir, &*self.description, &self.counts, self.stats.clone(), url, &self.copied, options)
    }
}

/// What an output is made with besides the parse: the layouts written beside the image (None:
/// every one), whether the host records the ranges' checksums, whether it writes this output as
/// it is, and how its projection cuts the source, as the run that read its copies did
/// (`output`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Options<'a> {
    pub layouts: Option<&'a [String]>,
    pub checksums: bool,
    pub written: bool,
    pub chunking: Chunking,
}

/// The output of a parse: the hierarchy of refkv's convention of `format`, with the layouts beside
/// it that `options.layouts` names (`layouts::write`), from the IR and the description, its
/// arrays sharded as it asked (`shard::apply_all`; ranges adjacent across inner chunks joined
/// unless `options.checksums`: the host records checksums), the references to the source's bytes
/// under `refkv_source` (`source::write`), and a summary with the parser's counts the convention
/// names (`layouts::Convention::summary_counts`), the planner's counts and the IR's element
/// count. `copied` holds the bytes of the ranges the layouts copy (`layouts::reads`). Last,
/// the output is sealed (`seal::out`), the file its source 0: with its checksums when the host
/// records them and `written`, the host writing this output as it is; an output a host only builds
/// another from (`refkv.build.read`, a plugin's base) is not held to the payload limit with
/// checksums, which the output it writes is.
#[allow(clippy::too_many_arguments)]
pub fn output(format: Format, ir: &Ir, description: &dyn AnyDescription, counts: &ParseStats, stats: serde_json::Value,
              url: &str, copied: &crate::project::Copied, options: &Options) -> Res<crate::out::Out> {
    let Options { layouts, checksums, written, chunking } = *options;
    let input = crate::layouts::Input { origin: Origin::File(format), ir, description };
    let mut out = crate::layouts::write(&input, &crate::layouts::Options { url, copied, chunking }, layouts)?;
    crate::project::shard::apply_all(&mut out, !checksums)?;
    if let Some(m) = out.summary.as_object_mut() {
        for &k in format.convention().summary_counts() {
            m.insert(k.name().into(), counts.get(k).map_or(J::Null, J::from));
        }
        m.insert("format".into(), format.name().into());
        m.insert("planner".into(), stats);
        m.insert("elements".into(), ir.len().into());
    }
    crate::project::source::write(&mut out, ir, &description.unlisted(), format.name())?;
    crate::run::seal::out(&mut out, Some(ir.size), &Default::default(), checksums && written)?;
    Ok(out)
}

impl Run {
    /// The IR and the description of a run that is done, shared with the run, for a host that
    /// uses them while the run is used elsewhere.
    pub fn shared(&self) -> Res<(Arc<Ir>, Shared)> {
        self.parsed()?;
        self.parsed.as_ref().map(|(ir, description, _)| (Arc::clone(ir), Arc::clone(description))).ok_or_else(|| Error::internal("no IR"))
    }

    /// Finishes and projects: the output (`output`), for a host that records the
    /// ranges' checksums when `checksums`.
    pub fn into_output(self, url: &str, checksums: bool) -> Res<crate::out::Out> {
        let options = Options { layouts: None, checksums, written: true, chunking: self.chunking };
        self.finish_copied()?.output(url, &options)
    }
}

/// Runs a format's parser over bytes in memory through the planner (tests, tools): the IR, the
/// description as JSON and the planner's counts, with the parser's (`Run::finish`).
pub fn run_bytes(format: Format, data: &[u8]) -> Res<(Ir, serde_json::Value, serde_json::Value)> {
    run_in_memory(format, data)?.finish()
}

/// `run_bytes`, finished with the bytes the projection copies, for an output (`Finished::output`).
pub fn run_finished(format: Format, data: &[u8]) -> Res<Finished> {
    run_in_memory(format, data)?.finish_copied()
}

/// A run of `format` over bytes in memory, done.
fn run_in_memory(format: Format, data: &[u8]) -> Res<Run> {
    let mut r = Run::new(format, data.len() as u64, false, 4);
    while let Some(reqs) = r.poll()? {
        for (k, q) in reqs.iter().enumerate() {
            let parts = q.spans.iter().map(|&(a, b)| data[a as usize..b as usize].to_vec()).collect();
            r.complete(k, Some(parts), 0.0)?;
        }
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::FileParser;
    use crate::Parser;

    /// A parser that finds, at its first step, that the file names siblings.
    struct NamesSiblings;

    impl Parser for NamesSiblings {
        type Description = crate::formats::czi::description::Description;
        fn new(_size: u64) -> Self {
            NamesSiblings
        }
        fn step(&mut self) -> crate::error::Res<Step> {
            Ok(Step::Beside)
        }
        fn feed(&mut self, _offset: u64, _data: Vec<u8>) {}
        fn limits(&mut self, _: &crate::limits::Limits) -> crate::error::Res<()> { Ok(()) }
        fn finish(self) -> crate::error::Res<Parsed<Self::Description>> {
            Err(Error::rejected("not reached"))
        }
    }

    #[test]
    fn a_file_that_names_siblings_ends_its_run_without_an_output() {
        let mut run = Run::new(Format::ALL[0], 8, false, 1);
        run.parser = Some(FileParser::of::<NamesSiblings>(8).erase());
        assert!(!run.beside());
        assert!(run.poll().unwrap().is_none());
        assert!(run.beside());
        assert_eq!(run.finish().err(), Some(Error::internal("a file that names siblings has no file run's output")));
    }

    /// A parser that is done at its first step, with an empty IR, and the empty description of
    /// the format the tests run (`Format::ALL[0]`, CZI's).
    struct Empty;

    impl Parser for Empty {
        type Description = crate::formats::czi::description::Description;
        fn new(_size: u64) -> Self {
            Empty
        }
        fn step(&mut self) -> crate::error::Res<Step> {
            Ok(Step::Done)
        }
        fn feed(&mut self, _offset: u64, _data: Vec<u8>) {}
        fn limits(&mut self, _: &crate::limits::Limits) -> crate::error::Res<()> { Ok(()) }
        fn finish(self) -> crate::error::Res<Parsed<Self::Description>> {
            Ok(Parsed { ir: Ir::default(), description: Default::default(), stats: ParseStats::default() })
        }
    }

    /// A parser done at once, with an empty IR and the empty CZI description, that chooses the
    /// profile `ims`, or `hdf5` (`Parser::chosen`).
    struct Chooses<const IMS: bool>;

    impl<const IMS: bool> Parser for Chooses<IMS> {
        type Description = crate::formats::czi::description::Description;
        fn new(_size: u64) -> Self {
            Chooses
        }
        fn step(&mut self) -> crate::error::Res<Step> {
            Ok(Step::Done)
        }
        fn feed(&mut self, _offset: u64, _data: Vec<u8>) {}
        fn limits(&mut self, _: &crate::limits::Limits) -> crate::error::Res<()> { Ok(()) }
        fn finish(self) -> crate::error::Res<Parsed<Self::Description>> {
            Ok(Parsed { ir: Ir::default(), description: Default::default(), stats: ParseStats::default() })
        }
        fn chosen(&self) -> Option<&'static str> {
            Some(if IMS { "ims" } else { "hdf5" })
        }
    }

    #[test]
    fn a_run_becomes_a_run_of_the_profile_of_its_family_its_parser_chose() {
        for (start, want) in [("hdf5", "ims"), ("h5j", "ims"), ("ims", "ims")] {
            let mut run = Run::new(Format::from_name(start).unwrap(), 8, false, 1);
            run.parser = Some(FileParser::of::<Chooses<true>>(8).erase());
            run.defer_projection();
            assert!(run.poll().unwrap().is_none());
            assert_eq!(run.format.name(), want);
        }
        // a run of a refinement whose file is the container's own is the container's
        let mut run = Run::new(Format::from_name("h5j").unwrap(), 8, false, 1);
        run.parser = Some(FileParser::of::<Chooses<false>>(8).erase());
        run.defer_projection();
        assert!(run.poll().unwrap().is_none());
        assert_eq!(run.format.name(), "hdf5");
    }

    #[test]
    fn a_parser_that_chooses_a_profile_outside_its_family_is_an_internal_error() {
        let mut run = Run::new(Format::from_name("tiff").unwrap(), 8, false, 1);
        run.parser = Some(FileParser::of::<Chooses<true>>(8).erase());
        assert_eq!(run.poll().err(), Some(Error::internal("ims is no profile of tiff's family")));
    }

    #[test]
    fn a_run_that_defers_its_projection_is_done_with_its_ir_and_projects_once_asked() {
        let mut run = Run::new(Format::ALL[0], 8, false, 1);
        run.parser = Some(FileParser::of::<Empty>(8).erase());
        assert_eq!(run.parsed().err(), Some(Error::Internal("the run is not done".into())));
        assert_eq!(run.begin_projection().err(), Some(Error::Internal("the run has no IR to project".into())));
        run.defer_projection();
        assert!(run.poll().unwrap().is_none());
        // the IR is there, shared, and no output can be made of it yet
        let (ir, _) = run.parsed().unwrap();
        let held = Arc::clone(ir);
        assert_eq!(run.project("u", None, false, true).err(), Some(Error::Internal("the run has not read what its projection copies".into())));
        run.begin_projection().unwrap();
        run.begin_projection().unwrap(); // asking twice asks for nothing more
        assert!(run.poll().unwrap().is_none());
        assert!(Arc::ptr_eq(run.parsed().unwrap().0, &held));
        // the run is kept: it finishes with the IR it shared
        let f = run.finish_copied().unwrap();
        assert_eq!((f.ir.len(), f.copied.len()), (0, 0));
    }

    #[test]
    fn a_run_that_deferred_its_projection_and_never_asked_has_no_copies_to_finish_with() {
        let mut run = Run::new(Format::ALL[0], 8, false, 1);
        run.parser = Some(FileParser::of::<Empty>(8).erase());
        run.defer_projection();
        assert!(run.poll().unwrap().is_none());
        assert_eq!(run.finish_copied().err(), Some(Error::Internal("the run has not read what its projection copies".into())));
    }
}
