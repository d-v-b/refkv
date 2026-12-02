# Trial log: adding PNM by following the guide

Started 2026-12-02 23:30 CET, branch `trial/pnm` at d0cd95769, by an agent (Claude Code, Opus 5.5).
The trial asks whether someone new can add a format by following
[docs/contributing/adding-a-format.md](docs/contributing/adding-a-format.md). This branch is never merged.

The format's three homes are `formats/pnm/`, `rust/refkv-core/src/formats/pnm/` and
`python/src/refkv/formats/pnm/` (PNM needs nothing in the third: it was not created).

## Files edited by hand outside the three homes

| file | why | does the guide ask for it |
|---|---|---|
| `TRIAL_LOG.md` | this log, the trial's own | no (the trial's) |
| `rust/refkv-core/tests/pnm.rs` | the Rust tests: the reject tests `build.rs` makes of `rejects.json`, and one over the accepted fixtures. Cargo finds integration tests there only | yes, [§5.2](docs/contributing/adding-a-format.md#52-the-rust-core) and [ARCHITECTURE §7](design/ARCHITECTURE.md#7-repository-layout) |
| `pyproject.toml` (the `dev` group) | `netpbmfile`, the independent reader: one line. `just profiles` also writes a line of this file (below) | yes, [§6](docs/contributing/adding-a-format.md#6-fixtures-tests-and-verification) |
| `docs/zarrify/README.md` | the format's bullet on source metadata | yes, [§7](docs/contributing/adding-a-format.md#7-docs-and-the-demo), against [§8](docs/contributing/adding-a-format.md#8-before-opening-the-pull-request) and `CLAUDE.md` (problem 3) |
| `design/TECHNIQUES.md` | the format's row of the source metadata table | yes, [§7](docs/contributing/adding-a-format.md#7-docs-and-the-demo), against [§8](docs/contributing/adding-a-format.md#8-before-opening-the-pull-request) and `CLAUDE.md` (problem 3) |

Files that the guide's own words might have had me edit, and I did not:

- `docs/contributing/adding-a-format.md`'s table "The readers so far" ([§6](docs/contributing/adding-a-format.md#6-fixtures-tests-and-verification)). It is a hand-kept list of
  formats; no step says to add a row, and [§8](docs/contributing/adding-a-format.md#8-before-opening-the-pull-request) says to add to no shared list. It will fall behind.

## Files a tool wrote

| file | tool | does the guide name it |
|---|---|---|
| the empty directories of the format's homes | `just new-format pnm` | yes, [§2](docs/contributing/adding-a-format.md#2-research-the-format-and-its-files) |
| `uv.lock` | `uv lock` | yes, [§6](docs/contributing/adding-a-format.md#6-fixtures-tests-and-verification) |
| `python/src/refkv/pipeline/profile_classes.py` | `just profiles` | yes, [§5.1](docs/contributing/adding-a-format.md#51-the-registry) |
| `pyproject.toml`, pyrefly's `search-path` | `just profiles` | yes, but in [§6](docs/contributing/adding-a-format.md#6-fixtures-tests-and-verification) ("Tests"), not in [§5.1](docs/contributing/adding-a-format.md#51-the-registry), whose list of what `just profiles` writes leaves it out |
| `tools/paths.json`, the list of formats | `just profiles` | **no** |
| `formats/pnm/spec.md`, the CMO type's table | `just profiles` (`tools/tables.py`) | yes, [§4](docs/contributing/adding-a-format.md#4-write-the-document) |
| `formats/pnm/schema.json` | `uv run python tools/generate_schemas.py` | yes, [§4](docs/contributing/adding-a-format.md#4-write-the-document) and [§8](docs/contributing/adding-a-format.md#8-before-opening-the-pull-request) |
| `formats/pnm/fixtures/` (47 files) | `just fixtures-of pnm` | yes, [§8](docs/contributing/adding-a-format.md#8-before-opening-the-pull-request) |
| `formats/pnm/conformance/corpus.txt`, its fingerprints | `tools/corpus_hash.py record`'s own code, run for PNM's corpus alone (problem 5) | yes, [§6](docs/contributing/adding-a-format.md#6-fixtures-tests-and-verification), but only for every format's corpus |
| `formats/pnm/conformance/manifest.jsonl` | `tools/digest.py`'s own code, run for PNM's inputs alone (problem 4) | yes, [§8](docs/contributing/adding-a-format.md#8-before-opening-the-pull-request), but only for every format's outputs |

## Where the guide was wrong, out of date or silent

1. **`CLAUDE.md` names two things that don't exist at this base**: preflight's `just independence`
   (`spec/tools/independence.py`), neither the recipe nor the script (the guide's [§8](docs/contributing/adding-a-format.md#8-before-opening-the-pull-request) uses
   `git diff --stat origin/main...` instead); and `conformance/outputs/manifests/<dir>.jsonl`, where
   the manifests are `formats/<p>/conformance/manifest.jsonl`, as the guide says.
2. **`formats/<p>/description.json`**, the JSON Schema of the description, is never mentioned by the
   guide's text. `just new-format` prints its path among the format's files, MRC and NRRD have one, and
   `python/tests/test_description_documented.py` checks it where it is there; but NPY has none, so a
   reader can't tell whether it is required. [§4](docs/contributing/adding-a-format.md#4-write-the-document)'s list of Part 2's sections leaves out "The
   description", which that test requires; [§5.3](docs/contributing/adding-a-format.md#53-the-hosts) names the section in passing.
3. **Two shared rows.** [§7](docs/contributing/adding-a-format.md#7-docs-and-the-demo) asks for hand-written rows in `docs/zarrify/README.md` and
   `design/TECHNIQUES.md`; [§8](docs/contributing/adding-a-format.md#8-before-opening-the-pull-request), the skill and `CLAUDE.md` say to add the format to no list of
   formats in a shared file. A contributor can't obey both. Both lists could be rendered from a file
   of each format's, as the profile tables already are.
4. **`just outputs-update` can't do one format.** It makes every format's outputs (and its `--update`
   deletes the manifest of a format whose inputs it was not given). The trial's limits let
   it run only if it can be restricted: a 20-line scratch script, not committed, called
   `digest.py`'s `inputs`, `laid_out`, `records(…, 1)` and `texts` for PNM's inputs (41 then, 47 now) and wrote PNM's
   manifest alone. Whether every other format's outputs are unchanged was **not checked here**: CI's
   `outputs` job checks it.
5. **`tools/corpus_hash.py record` can't do one format**: it fingerprints every public input of every
   corpus over the network, and would rewrite any that changed. A scratch wrapper ran its `main` over
   PNM's corpus alone. A `--format` option on both tools, as `fixtures-of` is to `fixtures`, would do.
6. **The parser's skeleton is nowhere.** [§5.2](docs/contributing/adding-a-format.md#52-the-rust-core) names the parts of a module, but not `crate::parser!`,
   `sans::finish`, `Asked`, `Fed` and its `Overlap` modes, nor how `schema.json` states roles, tables
   and limits, nor `Form::whole`. Another format's code had to be read for each (below).
7. **The layout of `changes/` for a new format.** [§4](docs/contributing/adding-a-format.md#4-write-the-document)'s header line links `changes/`, and says each
   *later* change is a file there. A new format has no file, and git keeps no empty directory, so the
   link is dead on GitHub until the first one. `tools/changelog.py check` and the documentation site
   accept it on purpose (`docs-site/conf.py`, `pending_changes`); the guide doesn't say so.
8. **The scope, and "record, don't reject".** The brief's scope takes the maxvals 255 and 65535. [§1](docs/contributing/adding-a-format.md#1-check-that-the-format-fits)'s
   check, whether the format fits, doesn't object. But [§3](docs/contributing/adding-a-format.md#3-decide-the-layout) and mistake 3 of [§9](docs/contributing/adding-a-format.md#9-the-mistakes-that-recurred) say to record what can't
   be presented rather than reject, and real files with other maxvals are common (jburkardt's
   `pgmb_io_prb_02.pgm` has 79; a GitHub code search for `P5` with 1023 finds hundreds of files).
   The layout would hold them unchanged but for the display window: `uint8` up to 255, else `uint16`.
   The brief's scope was kept, the reject is stated with its reason, and the spec's [§7](formats/pnm/spec.md#7-what-the-layout-does-not-express) says what
   extending it takes. A real contribution should accept every maxval from 1 to 65535.
9. [§8](docs/contributing/adding-a-format.md#8-before-opening-the-pull-request)'s commands have no form for one format but `just fixtures-of`. The justfile has some the
   guide doesn't name: `just test formats/pnm/tests` passes its arguments to pytest, and
   `just cli-identical --only pnm`. `just fixtures-check` and `just ir-rust-test` have none.
   A developer with a small machine has to find these, and Cargo's `--test <m>`, themselves.
10. The independent reader `netpbmfile` is new to the repository, so it needs a dependency in the
    root's `dev` group: the one shared file a new format nearly always has to change by hand.

## Other formats' code read to find out what to do

- `rust/refkv-core/src/formats/mrc/{mod,project,stored}.rs` and `schema.json`: the guide names
  `stored.rs` as a model. The rest was read for the parser's skeleton, the schema's roles, and the
  contiguous cut (`grid_chunks`).
- `rust/refkv-core/src/formats/nrrd/{mod,project,stored}.rs`: a text header, and contiguous data.
- `rust/refkv-core/src/formats/npy/{mod,description}.rs`: the guide names `description.rs` as a model.
- `formats/mrc/` whole, as [§4](docs/contributing/adding-a-format.md#4-write-the-document) and [§7](docs/contributing/adding-a-format.md#7-docs-and-the-demo) say: `spec.md` (Part 3 copied and cut to what PNM's output needs,
  as [§4](docs/contributing/adding-a-format.md#4-write-the-document) says), `stored-arrays.md`, `source-model.md`, `description.json`, `source-metadata.py`,
  `docs/`, `demo.html`, `conformance/`, `tests/` (its four files; the guide names only
  `test_mrc_stored.py`). `formats/nrrd/` beside it.
- Shared code the guide does not name, read to find rules: `tools/paths.py`,
  `python/tests/ir/{ir_helpers,described}.py`, `python/tests/test_description_documented.py`,
  `conformance/corpus.py`, `tools/digest.py`, `tools/corpus_hash.py`.

## Verification

- 69 Python tests (`formats/pnm/tests`), one process: values against netpbmfile, and Pillow where it is
  exact (it reduces 16-bit color to 8 bits; netpbmfile reads no header longer than 4096 bytes).
- 28 Rust tests (`cargo test -j 4 --test pnm`, and the header's unit test): 25 rejects, one over the
  accepted fixtures, one of a host that reads more than was asked, and one of the header's grammar.
- Ten public files (six of Pillow's, four of opencv_extra's, which states no license, so it is not in the
  corpus), zarrified by URL: every value equals netpbmfile's.
- The fixtures regenerate byte for byte.
- The example script runs and its figure looks right.
- One shared test module at a time, with `-k pnm`: `python/tests/ir/test_rejects.py`,
  `python/tests/test_module_names.py`.

**Not run here**, by the trial's limits, and left to CI: `just test`, `just ir-rust-test` (beyond
`--test pnm`), `just ir-wasm`, `just js::wasm`, `just js::test`, `just cli-test`, `just cli-identical`,
`just outputs-check` for the other formats, `just fixtures-check` (PNM's generator alone was run twice),
`compare.py`. The demo's headless Chromium check (`demo/e2e_examples.mjs`) was not run at all.

## Preflight

1. First run, 23:43, alone: `tools`' 217 tests passed, then `tools/sections.py` failed on bare section
   references in this log, the only problem, and the rest did not run. Afterwards each light check
   ran by itself (`sections`, `profiles`, `blocks`, `tables`, `proposals`, `stored_formats`,
   `versions`, `changelog`, `just lint`, `just typecheck`): type errors in PNM's example and test were
   fixed, and all then passed. The documentation site's build had not run.
2. Second run, 00:02 to 00:03 on 2026-12-03, at b7bef65fe, alone: passed whole, the documentation site
   included. The largest process of the session was rustc, at 1.9 GB (a guard watched for 4 GB).

## Review

### Round 1: two fresh reviewers, and roborev, of c91e6dd20 and 29cd287ad

Fixed in the next commit, each confirmed first in the code, the fixtures, or the Netpbm documents and
source, fetched again (the files one reviewer said it left behind were not there):

- **Serious:** the spec said that the Netpbm documents include a comment's line end in the comment, and
  so rejected a comment that touches the magic or a number as ambiguous. Since June 2024 the documents
  say the opposite, as libnetpbm always did. Such files are now read (`pnm_comments_touching.pgm`). The
  first design rested on an old version of the document that was not checked again.
- **Serious:** a second image after whitespace, which Netpbm's `pm_nextimage` skips, was dropped in
  silence. Now the first 64 bytes after the raster are tested, past whitespace
  (`pnm_reject_two_images_apart.pgm`).
- **Serious (tests):** no fixture had bytes after the raster beyond the first read, so that read was
  never made. `pnm_trailing_far.pgm` and `pnm_reject_two_images_far.pgm` make it, and the test now
  compares the batches and the bytes the parser asks for exactly.
- Minor: a raster ending past 2^53 - 1 passed the check, by binary64 rounding; the saturations of the numbers and
  of `B` were misdescribed (roborev's finding too); "libnetpbm's programs stop with an error" was
  wrong; XV thumbnails had PAM's reason; `not a Netpbm file` was missing from the spec and the
  fixtures; no fixture had a header of exactly 2^20 bytes or one more, a 20-digit cut of a token, a
  maxval above 2^64 - 1, or a trailer like `P5x`; the IR's form was not tested; five statements of
  this log were wrong.

Rejected:

- Comments of up to 1 MiB on the root. The header's limit bounds them, they don't grow with the data,
  and NRRD's comments are on its root too. The spec now says so.
- A PGM whose bytes 208 to 210 are `MAP` is taken for MRC, which is tested before it. The registry's
  precedence says so (1 in 2^24 on random bytes), and moving PNM before the older formats would
  change what they claim.
- `nrrd_detached_byte_skip_end.dat`, a data file, now has PNM's signature. No test reads it alone.

### Round 2: a fresh reviewer of the whole change, and roborev, of 6f234b0ac

No serious finding. Fixed in the next commit:

- Mutations of the parser that no fixture caught: the 64 bytes after the raster, a following image of
  another format, the checks' order, the saturation of `B`, and the cut of what a host reads past a
  request. Fixtures and a Rust test now pin each.
- The documents said that a file of several images is always rejected.

Rejected, and stated in the spec and the README instead: an image after 62 or more bytes of whitespace
is not found (roborev's one finding too). The Netpbm documents allow no whitespace there, any bound
has such an edge, and its bytes stay in the referenced file.

### Round 3: a fresh reviewer of round 2's fixes alone

No serious finding, so the review stops (two rounds in a row). Four minor ones, fixed in the next commit:
no fixture pinned the height's check before the maxval's, a sentence of the spec and one of the
generator were inexact, and one line of this log was stale.

## CI

(to fill in)

## Time

(to fill in)
