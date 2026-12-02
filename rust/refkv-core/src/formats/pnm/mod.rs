//! A sans-IO parser of binary PGM and PPM files (Netpbm's `P5` and `P6`) into the IR
//! (formats/pnm/spec.md §8 <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#8-pnm-profile>,
//! and the source model of formats/pnm/source-model.md
//! <https://github.com/d-v-b/refkv/blob/main/formats/pnm/source-model.md>).
//!
//! **Rounds.** The file's first 64 KiB, then as many bytes again as are held while the header has
//! not ended, up to 1 MiB; then, where the raster does not end the file, the first bytes after it
//! (64, or to the file's end), which say whether another image follows. The schema (`src/formats/pnm/schema.json`) holds every check
//! but the header's grammar (`header.rs`). The IR is the header (one value), the raster (one `data`
//! element) and a gap for the bytes after it.
//!
//! The parser returns the IR and a description of the file (formats/pnm/spec.md §8.5
//! <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#85-the-description>), and
//! describes the file's array as the file stores it (spec/stored-array.md §7
//! <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>; `pnm/stored.rs`),
//! keyed by its header.

use crate::error::Error;
use crate::infra::fed::{Fed, Overlap};
use crate::infra::text::text_json;
use crate::ir::*;
use crate::rules::{self, flag, num, text, Rules};
use crate::run::sans::{self, Asked};
use crate::run::step::Step;
use serde_json::json;

pub mod description;
pub mod header;
mod stored;

use description::{Description, Elements, Raster};
use header::{is_magic, is_space, Header, Read, NUMBERS};

/// The bytes of the file read first.
const WINDOW: u64 = 1 << 16;
/// The bytes after the raster that tell whether another image follows it: one whose magic
/// (`header::is_magic`) they begin with, after any whitespace, which Netpbm's programs skip between
/// images (`pm_nextimage`).
const NEXT: u64 = 64;

/// Whether a file's first bytes are a Netpbm file's (formats/pnm/spec.md §8.1
/// <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#81-the-header>): those of the
/// formats the profile rejects too, so that each is rejected with its reason.
pub fn detect(head: &[u8]) -> bool {
    is_magic(head)
}

/// What the header declares, checked.
struct Image {
    magic: &'static str,
    header: Header,
    samples: u64,
    item: u64,
    /// the raster's bytes
    bytes: u64,
}

enum Phase {
    Start,
    Head,
    After(Image),
    Done,
}

pub struct Pnm {
    size: u64,
    phase: Phase,
    fed: Fed,
    asked: Asked,
    ir: Ir,
    rules: &'static Rules,
    description: Option<Description>,
    /// what the array's description is built from, at finish (`stored.rs`)
    reached: Option<stored::Reached>,
}

impl Pnm {
    pub fn new(size: u64) -> Self {
        Pnm {
            size,
            phase: Phase::Start,
            fed: Fed::new(Overlap::MergeKeep),
            asked: Asked::default(),
            ir: Ir::new(size),
            rules: rules::of("pnm"),
            description: None,
            reached: None,
        }
    }

    pub fn feed(&mut self, offset: u64, data: Vec<u8>) {
        self.fed.feed(offset, data);
    }

    pub fn step(&mut self) -> Res<Step> {
        match std::mem::replace(&mut self.phase, Phase::Done) {
            Phase::Start => {
                self.phase = Phase::Head;
                Ok(self.asked.ask(vec![(0, self.size.min(WINDOW))]))
            }
            Phase::Head => {
                // no more than the header may be, so that what is read past it, where a host gives
                // more than was asked for, decides nothing
                let held = self.fed.from(0);
                let held = &held[..held.len().min(self.max_header() as usize)];
                if !is_magic(held) {
                    return Err(Error::rejected("not a Netpbm file"));
                }
                let Some(image) = self.head(held)? else {
                    let held = held.len() as u64;
                    self.phase = Phase::Head;
                    return Ok(self.asked.ask(vec![(held, held.min(self.size - held).min(self.max_header() - held))]));
                };
                let end = image.header.length + image.bytes;
                let after = NEXT.min(self.size - end);
                let asked = after > 0 && !self.fed.has(end, after);
                self.phase = Phase::After(image);
                if asked { Ok(self.asked.ask(vec![(end, after)])) } else { self.step() }
            }
            Phase::After(image) => {
                let end = image.header.length + image.bytes;
                let after = NEXT.min(self.size - end);
                let tail = if after > 0 { self.fed.get(end, after).ok_or_else(|| Error::internal("the bytes after the raster were not read"))? } else { &[] };
                let skipped = tail.iter().take_while(|&&c| is_space(c)).count();
                self.rules.check("next", rules::env([("image", flag(is_magic(&tail[skipped..]))), ("offset", num((end + skipped as u64) as f64))]))?;
                self.emit(image)?;
                Ok(Step::Done)
            }
            Phase::Done => Ok(Step::Done),
        }
    }

    fn max_header(&self) -> u64 {
        self.rules.limit("max_header") as u64
    }

    /// The header at the start of the file's first bytes `held`, and the checks of what it declares
    /// (formats/pnm/spec.md §8.2 <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#82-checks>);
    /// None where it does not end in them, and the file has more to read.
    fn head(&self, held: &[u8]) -> Res<Option<Image>> {
        let magic = ["P1", "P2", "P3", "P4", "P5", "P6", "P7"].into_iter().find(|m| held.starts_with(m.as_bytes())).unwrap_or("");
        self.rules.check("magic", rules::env([("magic", text(magic))]))?;
        let samples = self.rules.table("formats")[magic]["samples"].as_u64().ok_or_else(|| Error::internal("a format without samples"))?;
        let header = match header::read(held) {
            Read::Whole(h) => h,
            Read::Problem(p) => return Err(self.grammar(&p)),
            Read::Cut if (held.len() as u64) < self.size.min(self.max_header()) => return Ok(None),
            Read::Cut if held.len() as u64 == self.size => return Err(self.grammar("the file ends before its header does")),
            _ => return Err(self.grammar(&format!("it does not end within the file's first {} bytes", self.max_header()))),
        };
        let [width, height, maxval] = header.numbers.map(|n| n.value);
        for (name, value) in NUMBERS.iter().zip([width, height]) {
            self.rules.check("dimension", rules::env([("name", text(name)), ("value", num(value as f64))]))?;
        }
        self.rules.check("maxval", rules::env([("maxval", num(maxval as f64)), ("shown", text(&maxval.to_string()))]))?;
        let item = self.rules.table("maxvals")[maxval.to_string()]["bytes"].as_u64().ok_or_else(|| Error::internal("a maxval without a size"))?;
        let total = [height, samples, item].iter().fold(width as u128, |a, &n| a.saturating_mul(n as u128));
        self.rules.check(
            "raster",
            rules::env([
                ("total", num(total as f64)),
                ("total_shown", text(&total.to_string())),
                ("offset", num(header.length as f64)),
                ("size", num(self.size as f64)),
            ]),
        )?;
        let magic = if samples == 3 { "P6" } else { "P5" };
        Ok(Some(Image { magic, header, samples, item, bytes: total as u64 }))
    }

    /// The rejection of a header that is not one, for `problem`.
    fn grammar(&self, problem: &str) -> Error {
        match self.rules.check("header", rules::env([("problem", text(problem))])) {
            Err(e) => e,
            Ok(()) => Error::internal("a header's problem that does not reject"),
        }
    }

    /// The elements of the header and the raster, and the description.
    fn emit(&mut self, image: Image) -> Res<()> {
        let Image { magic, header, samples, item, bytes } = image;
        let [width, height, maxval] = header.numbers.map(|n| n.value);
        let n = header.length;
        let raw = self.fed.get(0, n).ok_or_else(|| Error::internal("the header is not held"))?.to_vec();
        let element = self.ir.value(0, "header", NO_INDEX, &format!("ascii[{n}]"), 0, (0, n), Some(&raw))?;
        let codec = (item > 1).then(|| json!({"endian": "big"}));
        let form = Form::whole(Some(json!({"maxval": maxval, "samples": samples})), codec);
        let data = self.ir.data(0, "data", NO_INDEX, 0, (n, bytes), &form)?;
        self.reached = Some(stored::Reached { header: element, data, maxval: header.numbers[2].range, width, height, samples, item });
        self.description = Some(Description {
            magic,
            width,
            height,
            maxval,
            samples,
            item,
            comments: header.comments.iter().map(|&(o, len)| text_json(raw.get(o..o + len).unwrap_or(&[]))).collect(),
            raster: Raster { offset: n, bytes },
            elements: Elements { header: element, data },
        });
        Ok(())
    }

    /// The finished IR, with the file's array described (`stored.rs`), and the description of the file.
    pub fn finish(self) -> Res<crate::parsed::Parsed<Description>> {
        let description = self.description.ok_or_else(|| Error::internal("the parse is not done"))?;
        let mut parsed = sans::finish(matches!(self.phase, Phase::Done), self.ir, description, self.asked.stats())?;
        if let Some(reached) = &self.reached {
            let (arrays, chains, map) = stored::described(reached)?;
            parsed.ir.describe(arrays, chains, map)?;
        }
        Ok(parsed)
    }
}

crate::parser!(Pnm, Description);

/// The PNM profile's file run (formats/pnm/spec.md).
pub struct Profile;

impl crate::formats::File for Profile {
    type Description = Description;
    /// A Netpbm magic and what a header has after it (`detect`).
    fn detect(&self, head: &[u8]) -> bool {
        detect(head)
    }
    fn parser(&self, size: u64) -> crate::run::FileParser<Self::Description> {
        crate::run::FileParser::of::<Pnm>(size)
    }
}

/// refkv's convention of the profile's files (`crate::layouts::Convention`).
pub struct Convention;

impl crate::layouts::Convention for Convention {
    type Description = Description;
    type Plan = crate::project::pnm::Plan;
    fn plan(&self, _: &Ir, description: &Description, chunking: &crate::out::Chunking) -> Res<Self::Plan> {
        crate::project::pnm::plan(description, chunking)
    }
    fn write(&self, ir: &Ir, description: &Description, url: &str, copied: &crate::project::Copied, chunking: &crate::out::Chunking) -> Res<crate::out::Out> {
        let plan = crate::project::pnm::plan(description, chunking)?;
        crate::project::pnm::project(ir, description, plan, url, copied)
    }
    fn reads(&self, _: &Ir, description: &Description, chunking: &crate::out::Chunking) -> Res<Vec<(u64, u64)>> {
        Ok(crate::project::pnm::reads(&crate::project::pnm::plan(description, chunking)?))
    }
}
