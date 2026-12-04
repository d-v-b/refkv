//! The skeleton the sans-IO file parsers share around their own steps: the reads a round asks
//! for, counted, and the end of a parse.

use crate::error::Error;

use crate::ir::check;
use crate::ir::Ir;
use crate::parse::step::Step;
use crate::parsed::{ParseStats, Parsed};

/// What a parser asked for: its requests, their bytes, and its rounds.
#[derive(Default)]
pub struct Asked {
    pub requests: u64,
    pub requested: u64,
    pub rounds: u64,
}

impl Asked {
    /// A round's reads: the nonempty ranges, sorted and each once, counted.
    pub fn ask(&mut self, mut r: Vec<(u64, u64)>) -> Step {
        r.retain(|x| x.1 > 0);
        r.sort_unstable();
        r.dedup();
        self.requests += r.len() as u64;
        self.requested += r.iter().map(|x| x.1).sum::<u64>();
        self.rounds += 1;
        Step::Read(r)
    }

    /// The counts, every one.
    pub fn stats(&self) -> ParseStats {
        ParseStats::all(self.requests, self.requested, self.rounds)
    }
}

/// The parse that is `done`: its IR's values sorted and its invariants checked, with the
/// description and the parser's counts.
pub fn finish<D>(done: bool, mut ir: Ir, description: D, stats: ParseStats) -> crate::error::Res<Parsed<D>> {
    if !done {
        return Err(Error::internal("the parse is not done"));
    }
    ir.sort_values();
    check::finish(&mut ir)?;
    Ok(Parsed { ir, description, stats })
}
