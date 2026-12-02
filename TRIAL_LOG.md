# Trial log: adding PNM by following the guide

Started 2026-12-02 23:30 CET, branch `trial/pnm` at d0cd95769, by an agent (Claude Code, Opus 5.5).

## Files edited by hand outside the three homes

(none yet, but this log)

## Files a tool wrote

(none yet)

## Where the guide was wrong, out of date or silent

1. `CLAUDE.md` says preflight's `just independence` lists files outside the format's paths, by
   `spec/tools/independence.py`. Neither the recipe nor the script exists at this base, in `tools/`
   or `spec/tools/`. The guide's own §8 uses `git diff --stat` instead, so the two disagree.

## Other formats' code read to find out what to do

- MRC's `mod.rs`, `project.rs`, `stored.rs`, `schema.json`: the guide names `stored.rs` as a model;
  the rest was read for the schema's form and the parser's skeleton, which the guide does not show.
- NRRD's `mod.rs` (start), `project.rs`, `stored.rs`: a text header, and contiguous data.

## Time

- Reading the guide, the skill, CLAUDE.md, ARCHITECTURE §7: see the end.
(interim notes, sorted at the end)

- `rust/refkv-core/tests/pnm.rs` written by hand, outside the three homes: Cargo finds integration
  tests there. The guide (§5.2) and ARCHITECTURE §7 both say so.
