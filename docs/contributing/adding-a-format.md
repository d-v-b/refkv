# Adding a file format

This guide is for whoever adds the next format to refkv's zarrifiers, a
person or an agent. It says what to do, in order, and what went wrong the
last twenty times. It is drawn from the profiles refkv has, from TIFF and ND2
to HDF5 and HEVC: their design plans, the pull requests that added and later
fixed them, and the working notes of the agents who wrote most of them.

A format becomes a **profile**: the rules that turn one input into one Zarr v3
hierarchy of references, and the **convention** that hierarchy follows. Both
live in one document, `formats/<p>/spec.md`, where `<p>` is the profile's
name. The work has seven parts:

1. [Check that the format fits](#1-check-that-the-format-fits).
2. [Research the format and its files](#2-research-the-format-and-its-files).
3. [Decide the layout](#3-decide-the-layout).
4. [Write the document](#4-write-the-document).
5. [Implement it](#5-implement-it).
6. [Fixtures, tests and verification](#6-fixtures-tests-and-verification).
7. [Docs and the demo](#7-docs-and-the-demo).

[§8](#8-before-opening-the-pull-request) lists the commands to run before a
pull request, and [§9](#9-the-mistakes-that-recurred) the mistakes that
recurred across formats.

A format's files have three homes: `formats/<p>/`, its Rust module
`rust/refkv-core/src/formats/<m>/`, and, if it has Python code of its own,
`python/src/refkv/formats/<m>/`
([design/ARCHITECTURE.md §7](../../design/ARCHITECTURE.md#7-repository-layout) says what
goes where, and why). Once the format fits, `just new-format <p>` creates the
directories of the first two (`tools/new_format.py`; git keeps none until a file
is in it) and prints where each kind of file goes, which
`uv run --no-project python tools/paths.py <kind> <p>` also tells.

The rules themselves are in [spec/zarrify.md](../../spec/zarrify.md) (what every
profile does) and [spec/conventions.md](../../spec/conventions.md) (what every
hierarchy looks like). [design/TECHNIQUES.md](../../design/TECHNIQUES.md) is the best
single account of the techniques. This guide links to them rather than
restating them. For agents, the project skill
[.claude/skills/add-format](../../.claude/skills/add-format/SKILL.md) gives the
procedure and points into this guide.

A profile works in two stages. A parser reads the input into an **IR**, which
describes the source as found, and a projection builds the hierarchy from it.
The IR is internal: no output holds it.
[design/IR.md](../../design/IR.md) has its rules, and each format's elements, its
source model, are in `formats/<p>/source-model.md`.
[spec/stored-array.md](../../spec/stored-array.md) says how the IR describes each
array the source stores, and
[design/ARCHITECTURE.md §3](../../design/ARCHITECTURE.md#3-proposal-an-intermediate-representation)
says why the IR exists. [build.md](../build.md) covers `refkv.build`, which builds
other outputs from the same IR.

## 1. Check that the format fits

A profile references the file's bytes; it never copies or decodes the data.
That works when:

- **The data is in units that decode on their own**: tiles, strips, frames,
  chunks, planes, or contiguous runs that can be cut anywhere. Each unit
  becomes a chunk ([TECHNIQUES §2](../../design/TECHNIQUES.md#2-chunks-from-the-sources-own-units)).
  "A format whose units can't be made to decode independently … is rejected
  rather than approximated."
- **The layout follows from the structure alone.** The output must not depend
  on the pixel data ([zarrify §1.2](../../spec/zarrify.md#12-input), "Structure
  only").
- **Some existing codec decodes each chunk**, or a new one can be written
  once and reach Python, the browser and the Neuroglancer fork
  ([§5.4](#54-a-new-codec-only-if-none-fits)).
- **An independent reader exists** to check the output against. Without one,
  there is no ground truth. The Arivis SIS investigation stopped at
  feasibility for this reason: the header said 164×498 tiles, each record
  held three quarters of a tile, and nothing open could confirm which was
  right.

## 2. Research the format and its files

Every profile that went smoothly started with research, and most bugs that
reached `main` came from skipping part of it.

**Read the standard and the reference implementations' source.** Read the
virtual-dataset tools too (kerchunk, VirtualiZarr), and the readers people
use. Prefer source code over secondary notes: a FITS research note said the
dither index wraps at 500, and cfitsio's `unquantize.c` says 10000.

**Survey real public files, over range reads, before designing.** Write small
scripts in a scratch directory that read headers only, and mark each claim
you checked against real bytes **[inspected]**, as
[formats/fits/plan.md](../../formats/fits/plan.md) does. The plans did this at
scale:

- FITS: about 15 archives;
- CZI: 30 public files;
- SAFE: 7 processing baselines;
- NWB: 5 DANDI files, with h5py.

Real files found bugs that synthetic fixtures missed, in nearly every format:

- NDPI: offsets past 4 GiB, a frame header a row short, ASCII values stored
  out of line;
- ND2: padded rows;
- QPTIFF: the scanner's buggy LZW encoder;
- MP4: open groups of pictures in camera recordings, and Apple's signed `ctts`
  offsets;
- HDF5: a NaN attribute in DANDI 000728;
- IMS: fixed-array chunk indexes, soft links and LZ4, which only real Imaris
  files have.

**Expect headers and tags to lie.** Derive facts from the coded stream when
the two disagree:

- NDPI's tags say 8-bit YCbCr with 3 samples on fluorescence slides whose
  JPEG XR streams hold 16-bit gray. The profile reads the data type from each
  level's first stream header.
- A VSI level's size had to follow Bio-Formats' rule for the arrays to match
  what users see. The layout itself still comes from the bytes, not from the
  looser reader.

**Expect writers to deviate from the standard.** Decide whether to follow the
de facto readers, and record the decision: in a new document itself, and for a document that
exists, with a dated change note:

- ISO 14496-12 makes a version 0 `ctts` offset unsigned. Apple writes −3003
  there, and QuickTime and ffmpeg read it as signed. Reading it unsigned
  dropped the video of all 88 DANDI `.mov` files
  ([#153](https://github.com/d-v-b/refkv/pull/153)).
- MRC went the other way: it refuses mrcfile's permissive fallback to little
  endian ([#83](https://github.com/d-v-b/refkv/pull/83)). IMOD's signed-byte
  flag, which mrcfile ignores, decides int8 against uint8: in a file with
  IMOD's stamp, bit 0 set or a standard `nversion` is int8, and otherwise uint8.

**Expect reference readers to disagree, and choose the oracle explicitly:**

- CZI's JPEG XR sample order is RGB in imagecodecs and BGR in libCZI.
- libtiff and tifffile disagree on an uncompressed Predictor 2, so that case
  stays rejected.
- nibabel treats a NIfTI `vox_offset` of 0 as 352. The profile rejects it.
- liffile flips BGR to RGB.

**Use third-party readers as oracles, not as the implementation.** When
[#135](https://github.com/d-v-b/refkv/pull/135) compared them with the core:

- tifffile opened 28 of the 40 TIFFs the core rejects, and 6 of those came
  out as wrong references with no error;
- the packages read 1.4 to 250 times more bytes;
- none runs in wasm or the CLI.

Close a gap in the Rust core instead.

**Decide what one input is**: one file, a store, or a file read as a store
(NRRD's detached headers, VSI's tile files). FITS gives four reasons for a
single file, and leaves collections to a later combine step. SAFE takes a
store, because only the product's XML relates its JPEG 2000 files. Either kind of
store takes more work in the hosts ([§5.3](#53-the-hosts),
[§5.6](#56-a-store-input)).

**For a large format, write a plan first**, in `formats/<p>/plan.md`.
FITS's [plan](../../formats/fits/plan.md), CZI's [plan](../../formats/czi/plan.md),
SAFE's [plan](../../formats/safe/plan.md) and the NWB plan,
[design/plans/nwb.md](../../design/plans/nwb.md), share a shape:

- a research summary, ending in "findings that shaped the design";
- the decisions;
- an order of work in which each step already gives a working subset (FITS:
  plain files, then tile compression);
- numbered open questions, each with a recommended answer.

A plan is not normative: "the convention and the profile state the
decisions". Amend it when the code decides otherwise, as FITS did for empty
HDUs and NWB did in its status section.

## 3. Decide the layout

Each decision below is governed by the section linked in its first line.
Settle them in the plan or the document before writing code.

**What is rejected, and what fails.** See
[zarrify §1.2](../../spec/zarrify.md#12-input) and
[§1.4](../../spec/zarrify.md#14-store-inputs).
- An input is rejected, with a message, when it is malformed or unsupported.
  It fails on network errors, a changed ETag, or a stated resource limit.
- Whether an input is rejected must never depend on the order of reads.
- Source metadata never rejects ([TECHNIQUES §6](../../design/TECHNIQUES.md#6-repeatable-translation)).

**Record what you can't present; don't reject it.** A refused track or level
loses science. Several follow-up fixes turned a rejection into an accepted
input:

- open groups ([#110](https://github.com/d-v-b/refkv/pull/110)): a camera
  recording kept only its audio;
- HEVC ([#151](https://github.com/d-v-b/refkv/pull/151)): an iPhone clip, the
  same;
- signed `ctts` ([#153](https://github.com/d-v-b/refkv/pull/153)).

HDF5 lists unpresented objects with a reason instead of rejecting the file.
Before rejecting a variant as out of the plan's scope, look for public files that have it. If the
layout would hold them unchanged, widen the scope.

**The signature.** See [zarrify §1.2](../../spec/zarrify.md#12-input), "Choosing
the profile".
- A test on the first `min(552, size)` bytes, with a precedence (`sniff`)
  among the file profiles. A late signature, on `min(65600, size)` bytes, is
  tested only when no other matches, as for an HDF5 file after a user block.
- Or a detector (`File::probe`), when the test must read past those bytes, as
  NDPI's reads the IFD its header names. A detector is cheap, a few rounds of
  reads, each named by the bytes before it, and never rejects. It runs before
  any parser (`src/run/choose.rs`), and its "yes" is final: a file the profile's
  parser then rejects is not tried as another profile. A profile whose files are
  also another's precedes it, and may name it with `chosen_by` (NDPI and QPTIFF
  name TIFF), whose parser then reads it only in a run that names it.
- Or no signature, with `chosen_by` naming the profile whose reading chooses
  it, as HDF5 chooses IMS and H5J. A store profile that no root keys choose names
  one the same way, as Zarr v2 chooses OME-Zarr ([zarrify §1.4](../../spec/zarrify.md#14-store-inputs)).
  The profile is then a refinement of that profile's container, as a detector's profile
  that names a `chosen_by` is: the container's module
  defines in `refine.rs` the hooks it asks a refinement, by the trait `Refine` (HDF5 asks each
  refinement; TIFF asks only the one a run names), and
  the refinement's module implements it as its `Refinement`. The core's build script lists each
  container's refinements from the registry, so the container's module imports none of
  them, and the build fails for a container without a `refine.rs`. A run that names the
  container reads the input as the container's alone
  ([zarrify §1.7](../../spec/zarrify.md#17-named-inputs-and-layouts)). A container whose parser
  tests its refinements unasked (HDF5, Zarr v2) turns them off in `Parser::named`
  (`StoreParser::named` for a store parser), which the host calls before the first step of a run
  whose profile its caller named; TIFF's asks only the one a run names. Where a refinement adds to
  the container's convention, as OME-Zarr adds its layer to Zarr v2's, those hooks are the
  container's `layer.rs`, declared by its `project.rs`, and the refinement's `project.rs`
  implements them as its `Refinement`: the refinement's `mod.rs` keeps only what its parser
  needs.
- A new parent profile can change a child's outputs: HDF5 had to revise IMS.

**Chunks: the source's own units.** See
[TECHNIQUES §2](../../design/TECHNIQUES.md#2-chunks-from-the-sources-own-units)
and [conventions §3](../../spec/conventions.md#3-arrays).
- Contiguous data is cut with a chunk limit: MRC, FITS and HDF5 use 2^20
  bytes ([conventions §7](../../spec/conventions.md#7-source-values-as-arrays)).
- Small uncompressed units can be joined: TIFF strips of one row become one chunk
  of up to 2^20 bytes and 2^10 strips, because readers fetch a key at a time
  ([#195](https://github.com/d-v-b/refkv/issues/195)). Limit the units too, or a
  chunk whose units are apart can pass a reader's `max_reads`.
- Small compressed units can't be joined, since a codec decodes one stream a chunk. Make them
  inner chunks of a virtual shard (**Virtual shards**, below).
- Size chunks for the domain. Video chunks are cut at keyframes and bounded
  by bytes of luma, not pictures, so 10-bit HEVC holds half as many pictures.

**Edge chunks.** The same fork came up in CZI, QPTIFF, SAFE, NIfTI, MRC, FITS
and NRRD.
- Prefer a regular grid with padding. Rectilinear grids broke
  `dask.array.from_zarr`, zarr-http-server and the Neuroglancer fork. QPTIFF
  moved off them ([#84](https://github.com/d-v-b/refkv/pull/84)).
- Pad with the one shared zero data source, not a literal per chunk
  ([#120](https://github.com/d-v-b/refkv/pull/120): 102 MB to 7.1 MB on an
  fMRI file). An LZW stream can take a literal tail.
- Deflate, zstd, JPEG and JPEG 2000 short strips can't be padded, so those
  inputs are rejected ([#137](https://github.com/d-v-b/refkv/pull/137)). A shard
  doesn't help: an inner chunk must decode to the inner shape too.
- A rectilinear grid is the last resort, as MP4's keyframe chunks are.

**Bytes that no chunk owns.** See [zarrify §1.2](../../spec/zarrify.md#12-input).
- Shared bytes (JPEG tables, the zero source) become data sources, in order
  of first use.
- Every range lies within the file, and a reference payload is at most 65519
  bytes.

**Codecs.** See [conventions §3](../../spec/conventions.md#3-arrays) and
[§10](../../spec/conventions.md#10-coded-streams).
- The step order is transpose, delta, bytes or an image codec, then zlib or
  zstd.
- Audio and video use `refkv.stream`, extending its `format` table.
- A new codec only "where none of the others decodes the chunks"
  ([§5.4](#54-a-new-codec-only-if-none-fits)).

**Data type, byte order and scaling.** See
[conventions §3](../../spec/conventions.md#3-arrays).
- Byte order goes in the `bytes` codec.
- Scaling (FITS `BZERO`/`BSCALE`, NIfTI's scale) is recorded, not applied.

**OME-NGFF, or not.** See [conventions §4](../../spec/conventions.md#4-images)
and [§5](../../spec/conventions.md#5-units).
- An image gets axes, scale and translation, and `omero` channels with
  windows. Without windows images open black, and ome-zarr-py rejected float
  images ([#98](https://github.com/d-v-b/refkv/pull/98)).
- Multi-series files are a bioformats2raw collection (LIF, CZI, ND2).
- FITS, SAFE (GeoZarr), HDF5 (hdmf-zarr) and the audio formats have no
  OME-NGFF.
- Defaults are not data: a unit the file never states is not written
  ([TECHNIQUES §3](../../design/TECHNIQUES.md#3-axes-grids-and-coordinates)).

**Source metadata and the source's bytes.** See
[conventions §6](../../spec/conventions.md#6-source-metadata-as-json),
[§7](../../spec/conventions.md#7-source-values-as-arrays) and
[§8](../../spec/conventions.md#8-the-sources-bytes).
- The hierarchy must let a reader "recover all the information of the
  source": every header field, every key and every comment, as written.
  What the convention does not present, a reader reads from the source's
  bytes, which every output references under `refkv_source`: a file whole at
  `refkv_source/file`, a store's objects that no other entry references whole
  under `refkv_source/objects/`.
- The IR's leaves must partition the source: the core checks every IR it
  finishes (`rust/refkv-core/src/ir/check.rs`), and
  `rust/refkv-core/tests/partition.rs` rebuilds every fixture from its IR's
  leaves, byte for byte. A parser that leaves bytes out (a gap, padding)
  fails them.
- Metadata goes wrong silently. IMS channel colors came out white until the
  lookup table was read ([#46](https://github.com/d-v-b/refkv/pull/46)).
  [#131](https://github.com/d-v-b/refkv/pull/131) found integers past 2^53
  written as JSON numbers, FITS `TNULLn` dropped, and duplicate MP4 track IDs
  overwriting each other.

**Stored arrays.** See [spec/stored-array.md](../../spec/stored-array.md).
- Decide which structures of the format are its stored arrays: the ones the
  source itself declares as arrays. A CZI file's are its subblocks. Its scenes
  and pyramid levels are not, since the profile assembles those
  ([formats/czi/stored-arrays.md](../../formats/czi/stored-arrays.md)).
- For each, find its declarations: the bytes that say what its elements are.
- A description holds the source, not the output: no data types, byte order
  names, output chunking, shards, padding, or bytes the source doesn't hold
  ([stored-array §1](../../spec/stored-array.md#1-stored-arrays)). Those are the
  projection's decisions.
- Where a description can't interpret something, fall back to something more general:
  bytes, or where the source holds them
  ([§2.2](../../spec/stored-array.md#22-places-and-parameters)); the codec `source`,
  with the source's own id and parameters
  ([§3.2](../../spec/stored-array.md#32-the-list)); or a description with no grid
  ([§2.3](../../spec/stored-array.md#23-the-grid)).
- Describe every array the parser reaches, whether or not the profile presents
  it. An output built with `refkv.build` may present one the profile leaves out.

**A dataset layout (`<p>-dataset`), or not.** See
[conventions §9](../../spec/conventions.md#9-dataset-layouts). A dataset layout is an entry of
the registry of kind `layout`, with a module of its own in the Rust core,
`src/formats/<m>/mod.rs`, declaring a `pub struct Layout` that implements `layouts::Beside`: the
group it writes under the root (`node`), the formats it is of (`of`), and `admit`, `reads` and
`write_into`, which writes it into refkv's convention's hierarchy of the parse
(`src/formats/mrc_dataset/mod.rs`). `build.rs` registers it, and mounts the module as
`crate::layouts::<m>`, since it is output code.

**Virtual shards: consider them whenever units are small and many.** See
[zarrify §2.1](../../spec/zarrify.md#21-virtual-shards) and
[TECHNIQUES §2](../../design/TECHNIQUES.md#2-chunks-from-the-sources-own-units). A projection writes its
array unsharded and calls `Out::shard(path, shape)`; the pass in `rust/refkv-core/src/project/shard.rs` does the
rest. It needs no new codec and no decoding, the Neuroglancer fork already reads shards of the codecs it
knows, and a compressed unit stays one stream.

Use it when a file has many small units of one shape on a regular grid: frames, strips, small tiles.
- **It gains:** fewer keys, a smaller archive (about 16 bytes of index a unit against about 100 bytes
  of a key), and partial reads that stay exact.
- **It gains only in zarr-python:** fewer requests. zarrita and Neuroglancer read one inner chunk at
  a time ([zarrify §2.1](../../spec/zarrify.md#21-virtual-shards)). Measure them, and do not promise a
  faster browser. Measure against the unsharded array too, through a store that merges reads
  ([refkv §6.3](../../spec/refkv.md#63-resolving-a-reference)): it already saves most of those requests
  at zarr-python's higher concurrency, so the keys and the archive may be the larger gain.
- **It costs:** a reader that does not know sharding sees only shards. The reference payload limit of
  65,519 bytes caps the units of a shard: count 16 bytes of index and the unit's ranges.
- **Limit a shard by units**, for the payload and `max_reads`
  ([refkv §6.7](../../spec/refkv.md#67-reader-policy), rule 5), and by its bytes, for `max_get_bytes`
  (rule 5) and a reader that reads a shard whole. Don't limit it by what a partial read costs, which a shard already keeps exact.
- **It does not fix edge units.** An inner chunk decodes to the inner shape like any chunk.

Who has decided: FLAC shards its frames, and TIFF its LZW, Deflate and zstd strips
([tiff.md §4.5](../../formats/tiff/spec.md#45-strips)). NWB declined, and Neuroglancer precomputed is past
the payload limit ([precomputed](../../formats/precomputed/spec.md)).

**Determinism.** See
[zarrify §1.1](../../spec/zarrify.md#11-output-and-equivalence) and
[§1.3](../../spec/zarrify.md#13-arithmetic).
- Two conforming zarrifiers make equivalent output.
- Arithmetic is binary64, in the order written.
- Nothing time- or tool-dependent goes in the output.

## 4. Write the document

`formats/<p>/spec.md` has three parts (a dataset layout's, two: [docs/contributing/format-documents.md §1](format-documents.md#1-parts)),
and reads alone: it includes nothing from another file.
[nrrd.md](../../formats/nrrd/spec.md) and [mrc.md](../../formats/mrc/spec.md) are
good models.

- **The header line**: `Convention version: 0 · UUID: … · Schema: …`, then
  `Changes: [changes/<p>/](changes/), one file per change.` and `Added <date>.`
  Each later change to the document is a new file,
  `formats/<p>/changes/<date>-<slug>.md`, holding one paragraph: `Changed <date>: …`, or
  `Changed <date>, with no change to any output: …`. A file per change keeps two PRs on one
  document from editing one paragraph ([zarrify, Profiles](../../spec/zarrify.md#profiles)).
  A new document has no change yet, so leave `changes/` out: git keeps no empty directory, and the
  checks and the documentation site accept the header line's link to it (GitHub has no page for it
  until the first change).
  Version 0 until release. A draft names what it covers and links its plan.
- **Part 1, the convention:**
  - the unnumbered `## Layout` table of entries;
  - `## 1. Declaration`, with the exact convention metadata object, which
    `tools/profiles.py check` compares with the registry, and the table of its type between
    the markers `<!-- generated:cmo-type -->` and `<!-- /generated -->`, which `just profiles`
    writes from the registry (`tools/tables.py`);
  - the source's fields (a table of field, offset, type and meaning);
  - data types;
  - the arrays;
  - source metadata, in a section `## <n>. Source metadata`, which `just sections` requires, since
    the documentation site links to it;
  - an annotated example;
  - "What the layout does not express" (informative). On MRC, writing this
    section surfaced cell angles, symmetry and per-section tilt records, and
    led to a second layout, `mrc-dataset`.
- **Part 2, the profile:**
  - choosing the profile;
  - reading (its rounds and window sizes);
  - the checks, "in this order", each with its message;
  - chunks and the source table;
  - the description, what the parser returns beside the IR, in a numbered section such as
    `### 8.5 The description`, which `python/tests/test_description_documented.py` requires. Its
    JSON Schema, `formats/<p>/description.json`, is optional; the one of a profile with a store run
    admits the member `ignored`;
  - the summary line both implementations print.
- **Part 3, the convention's general rules:** those of the rules every convention may follow
  (attributes, arrays, images, units, source metadata as JSON, source values as arrays, the
  source's bytes, dataset layouts, coded streams) that the format's output follows, numbered after
  Part 2 and written for this format alone, with the shared type tables under their usual anchors.
  Copy them from a model document's Part 3 and adapt each to the format; `spec/conventions.md`
  lists, for each rule, the documents that state it.

Name type tables `<P>…` (`NrrdRoot`, `FitsHdu`), each with an
`<a id="type-…">` anchor. Every section reference is a link, never a bare
"§n" ([docs/contributing/format-documents.md](format-documents.md)); `just
sections` fails CI on one. Cite other standards with their name, as in "ITU-T
H.265 §7.4.2".

Write the schema module, `formats/<p>/source-metadata.py`, alongside the
document. `uv run python tools/generate_schemas.py` writes
`formats/<p>/schema.json` from it.

Write `formats/<p>/stored-arrays.md`
([stored-array §7](../../spec/stored-array.md#7-the-formats)). It names the
structures that are the format's stored arrays, how each is keyed and what its
declarations are, and says what of the format is described and what is not
yet, or that the parser describes nothing yet.
[MRC's](../../formats/mrc/stored-arrays.md) is a short model.

## 5. Implement it

### 5.1 The registry

Copy an existing entry, such as
[formats/nrrd/profile.json](../../formats/nrrd/profile.json), to
`formats/<p>/profile.json`:
- Keep its fourteen members in `FIELDS` order (`tools/profiles.py`, whose docstring says
  what each holds).
- Give it a fresh UUID and version 0.
- Set `reference` to `null`, since there is no frozen twin.

The registry is one file per format in the format's own directory at the repository's root, the
home #459 gives a format's files; every reader (the core's `build.rs`, the spec tools, the browser
code, the documentation site) reads it there, and the Python sdist carries a copy staged at build
time (`python/tools/registry.py`).
Then run `just profiles`. It regenerates `python/src/refkv/pipeline/profile_classes.py` and
`tools/paths.json` (and `python/pyproject.toml`'s entry points for codecs, data types and layouts, [§5.4](#54-a-new-codec-only-if-none-fits)
and [§5.5](#55-a-new-data-type-only-if-zarr-has-none)), and the documents' generated tables
(`tools/tables.py`): a codec added to the core's list, `array::CODECS`, gets its row of
[stored-array §3.2](../../spec/stored-array.md#32-the-list), whose prose cells you then write.
Once the format has tests, it also adds their directory to the root `pyproject.toml`'s pyrefly
search path.

Commit what it wrote. The profile tables of `spec/zarrify.md`, `spec/conventions.md` and
`docs/zarrify/README.md`, the list of each format's source metadata, the stored arrays of every
format and the index of descriptions are not committed: the documentation site renders them from the
registry and your format's own files when it is built (`just docs`,
`tools/blocks.py`).

This registry exists because adding a format used to touch about fifteen
shared files and renumber spec sections. FITS was renumbered twice
through merge conflicts ([#85](https://github.com/d-v-b/refkv/pull/85),
[#102](https://github.com/d-v-b/refkv/pull/102)). A plain file profile now
adds its own files and edits no shared list.

### 5.2 The Rust core

All parsing is in `rust/refkv-core`, which runs natively for Python and the CLI
and as wasm in the browser. `build.rs` finds the new profile through the
registry. Add a directory `src/formats/<m>/` (where `<m>` is the name with `-` as `_`), holding:

- `mod.rs`:
  - a `pub struct Profile`, the format, implementing `formats::File` (`src/formats/mod.rs`), what
    refkv reads: the parser's `Description` of the source, `detect` and `parser`, and optionally
    `whole`;
  - a sans-IO parser with `new(size)`, `step`, `feed` and `finish`, which gives a
    `parsed::Parsed` (the IR, the description and the parser's `ParseStats`);
- `description.rs`, the description: Rust types deriving `Serialize`, which the parser builds and
  the plan and projection read, and whose JSON is what a host or a plugin sees
  (`src/parsed.rs`; `src/formats/npy/description.rs` is a small model). Type what the plan and
  projection read; a value the output only copies as source metadata may stay a
  `serde_json::Value`;
- `project.rs`, the projection to the Zarr layout (which `build.rs` mounts as
  `crate::project::<m>`, beside the projections' shared helpers in `src/project/`), with a
  `pub struct Convention`, refkv's convention of the format, implementing `layouts::Convention`
  (`src/layouts/mod.rs`), what refkv writes: the same `Description`, refkv's `Plan` of the
  source, `plan` and `write` (from the IR, the description and the run's `out::Chunking`), and
  optionally `admit` (a source the convention refuses before the run is done), `reads` and
  `summary_counts`. The parser's modules use none of it;
- `plan.rs`, refkv's plan of a source, where the format has one apart from `project.rs`: its file
  is beside the parser's, but `project.rs` declares it (`pub mod plan;`), so that it is
  `crate::project::<m>::plan`, on the output side, and reaches the parser's items by
  `crate::formats::<m>::`. `mod.rs` does not declare it;
- `stored.rs`, which builds the stored-array descriptions, their codec
  chains and the chunk map from what the parser reached. The parser's `finish`
  passes them to `Ir::describe` once its IR is finished
  ([stored-array §6](../../spec/stored-array.md#6-in-the-ir)). `src/formats/mrc/stored.rs`
  is a small model;
- `schema.json`, the source model's JSON Schema, and its prose in
  `formats/<p>/source-model.md` (the format's document, `formats/<p>/spec.md`, has no
  section on the IR).

One file of the format's own goes outside its homes: `rust/refkv-core/tests/<m>.rs`, which includes
the reject tests that `build.rs` generates from the reject table
([§6](#6-fixtures-tests-and-verification)). Some formats have a second, the module of the Python
bindings that gives their class (what `Run.view()` or `StoreRun.view()` gives),
`rust/refkv-python/src/formats/<m>.rs`, which is optional.

**A model of a whole parser.** MRC's (`src/formats/mrc/`) is small: it reads a file in one round (a
gzipped one takes more). `crate::parser!(Mrc, Description)` implements `crate::Parser` by the type's
own `new`, `step`, `feed` and `finish`. A plain file's `step` returns a `Step::Read` of `(offset,
length)` ranges, or `Step::Done`. `feed` hands their bytes to a `Fed` (`src/infra/fed.rs`), whose
`get` and `from` give them back. `Fed::default()` keeps the ranges apart; `Fed::new` takes an
`Overlap`, what a feed does to the bytes held where it meets them, such as `Overlap::MergeKeep` for
a header read in growing windows. A parser of several rounds can ask through `sans::Asked`
(`src/parse/sans.rs`), as safetensors's does: `ask` drops a round's empty and repeated ranges, sorts
the rest and counts them, and `stats` gives the counts, for which a parser without any passes
`Default::default()`. `Form::whole(geometry, codec)` (`src/ir/form.rs`) is the form of a `data`
element whose bytes are read whole. `sans::finish(done, ir, description, stats)` sorts and checks
the IR and gives the `Parsed` that `finish` returns, once it has described the stored arrays.

**Never panic.** The wasm build must reject malformed input, not abort.
Panics on fixed-offset slices and short records were fixed after review or
after merge in DICOM, NDPI, NIfTI and MP4
([#57](https://github.com/d-v-b/refkv/pull/57),
[#58](https://github.com/d-v-b/refkv/pull/58),
[#59](https://github.com/d-v-b/refkv/pull/59),
[#132](https://github.com/d-v-b/refkv/pull/132),
[#133](https://github.com/d-v-b/refkv/pull/133)).
- Read with `.get()` and checked arithmetic.
- When fixing one panic, audit every other fixed-offset read in the parser.

**Bound every loop and every read**, with stated limits, since a hostile file
can loop forever or ask for a whole file:
- the DICOM batch retry;
- the LIF walk on long block IDs;
- the IMS object walk (`100,000 + 5 × N` objects, depth 64);
- the VSI file (256 MiB);
- the LZW tail.

Each limit of the source model's `limits` is a budget a caller raises, under `budgets`, or under
`fixed` with its kind and why: the format's own specification's (`spec`), an output rule
(`output`), or how refkv reads or lays out its output (`design`). A bound a valid input can pass
refuses the input past it, naming the budget; it never reads around ([spec/zarrify.md
§1.10](../../spec/zarrify.md#110-limits)).

**Plan the reads.** Count requests, bytes and rounds against a model of 20 to
80 ms per request.
- Coalesce nearby ranges. An 877-row ND2 frame once cost 877 requests, and
  Zenodo answered 429 ([#10](https://github.com/d-v-b/refkv/pull/10)).
- Predict header offsets where the format allows it. LIF reads a 3 GB file in
  14 requests and 5.66 MB.
- Read in bounded windows, as FLAC does with 64 KiB and 16 MiB.
- Watch the bytes per chunk in the archive. Varint frame headers halved the
  MP3 archive ([#99](https://github.com/d-v-b/refkv/pull/99)).

### 5.3 The hosts

A plain file profile needs no change in Python, the browser code or the CLI:
each reads the registry. Python needs only the generated classes.

A format's own Python code, where it has any, is its package `python/src/refkv/formats/<m>/`
(`tools/paths.py`'s `python` kind), whose `__init__.py` stays empty. Shared code finds each module
there by its name, never by the format's, so a format adds or changes its Python in its own package
alone:

- `routines.py`: its convention's routines, each listed in its `__all__`, which `refkv.routines`
  and `refkv.build` export (a layout plugin's tools: hierarchies, coding routines such as
  `tiff_codecs`); the routines several formats share are modules of `refkv.routines`;
- `virtualizarr.py`: its writer for the `refkv.experimental-virtualizarr` layout, `write(parsed, token)`;
- `codecs.py`: a codec of its own ([§5.4](#54-a-new-codec-only-if-none-fits));
- `hooks.py`: the functions by which it takes part in a step of shared code
  (`refkv._modules.format_hooks`), each named for the step, such as `store_profile` (a store's
  profile where the core's rule finds none) or `zarr_document` (a `zarr.json` as `refkv.zarr`
  serves it); the step's caller says what it takes.

A format's module imports no other format's, nor `refkv.zarrify` or `refkv.build`
(`python/tests/test_layering.py`), and nothing optional at module level but a codec's zarr, which
only `refkv.zarr` and zarr's entry points load.

A file read as a store run ([zarrify §1.8](../../spec/zarrify.md#18-files-read-as-stores), as NRRD's detached
headers, VSI's tiles and GRIB's index files are) follows
[zarrify §1.9](../../spec/zarrify.md#19-sources-beside-the-input), and its document gives that
section's sibling table. `refkv_core::parse::beside::written_key` turns a written name into a key. A
profile whose file may name no sibling reads it **on demand**: its file parser returns
`Step::Beside` on finding one, each host then starts over with a store run of the format, and a
file that names none keeps its file run's output.

Either form, and a store input ([§5.6](#56-a-store-input)), is a member of the registry entry,
`store_run`, which the hosts read: `{"form": "listed", "root_keys": ...}` for a store a listing finds
([§5.6](#56-a-store-input)), and for a file read as a
store `{"form": "always" or "on_demand", "named": ..., "section": ...}`, where `named` is the named file as a
rejection names it and `section` is the anchor of the section of the profile's document that specifies it.
The documentation site lists it in the table of [zarrify §1.8](../../spec/zarrify.md#18-files-read-as-stores). Then
add to `src/formats/<m>/mod.rs`, which the `StoreFormat` that `build.rs` generates names, a
`pub struct Store`, the format, implementing `formats::Store` (its `Description` and
`parser(ir, objects, keys)`), and to `src/formats/<m>/project.rs` a `pub struct StoreConvention`,
refkv's convention of it, implementing `layouts::Convention` (its `Description` and `Plan`, `plan` and
`write(ir, description, url, copied, chunking)`), as a file profile's `Convention` does.

`chunking` is the run's `out::Chunking`, how refkv's convention cuts the source: a projection
that cuts contiguous values, and so chooses the edge chunks to copy, uses its `copy_threshold`
rather than a constant, as `layouts::Convention::{write, reads}` do with theirs. A parser is not
given it. A store parser is told the keys the listing ignored
(`StoreParser::ignored`), which its description carries for a projection that reads them and for the
hosts; `refkv_source` records them whatever the description carries.

A parser reads only what its IR and description need. The bytes a projection needs beyond them
(edge chunks it copies, windows it samples) are the ranges `layouts::Convention::reads` gives, in a
store by virtual offset: the run reads them in one batch once the parser is done and gives them to
`write` by those offsets and lengths. A parser's own counts are its `StoreParser::counts`, which the
summary holds; they don't go in the description.

A store run's parser returns the profile's description of the input beside the IR (its
document's section "The description"), which the projection reads and the hosts get
(`StoreRun.description()`).

A format whose writers name files in another case than they have (LIF's XLEF documents) adds
`"case": true`, and each host that can list a local directory then answers a probe with
`StoreRun::found_as`.

[#119](https://github.com/d-v-b/refkv/pull/119) added the first of these, and
[#170](https://github.com/d-v-b/refkv/pull/170) is the shortest list, GRIB's. Every read of
the extra files goes through the reader policy
([#41](https://github.com/d-v-b/refkv/pull/41)). Test paths on Windows too:
CI caught a runner that split paths on `/`.

### 5.4 A new codec, only if none fits

Check imagecodecs and numcodecs first, and check their exact semantics.
`imagecodecs_delta` fits TIFF's Predictor 2 for every integer type and byte
order. `numcodecs.delta` does not, because it differences the flattened chunk
([#139](https://github.com/d-v-b/refkv/pull/139)).

A codec of refkv's own is named `refkv.<codec>`. Same-named codecs from refkv
and imagecodecs-zarr made zarr pick one arbitrarily, and hid a difference in
behavior ([#136](https://github.com/d-v-b/refkv/pull/136)). FITS's
`refkv.fits_tiles` ([#88](https://github.com/d-v-b/refkv/pull/88)) and FLAC
([#121](https://github.com/d-v-b/refkv/pull/121)) show every place a codec
reaches:

- `rust/refkv-core/src/formats/<m>/<codec>.rs` and its `pub mod` in the format's `mod.rs`;
- the bindings in `rust/refkv-python/src/lib.rs` and
  `python/src/refkv/_core.pyi`;
- `python/src/refkv/formats/<m>/codecs.py`, which registers it
  (`register_codec("<name>", <Class>)`), or, for a codec several formats' archives name,
  `python/src/refkv/codecs/<codec>.py` ([§5.3](#53-the-hosts) says where the rest of a format's
  Python goes); `just profiles` writes its `zarr.codecs` entry point in `python/pyproject.toml`
  from that call, wherever it is, and `just sections` fails until it is written;
- the wasm export, for the browser;
- a section in the profile's own document, as
  [precomputed §6](../../formats/precomputed/spec.md#6-the-codec-refkvprecomputed) is, or, for a
  codec several profiles share, in each of their documents, as `refkv.stream` is in each
  document's section **Coded streams**.

Every codec an archive of the format may name, refkv's own or another package's, is a row of the
table of codec names in the document's section **Arrays**, sorted by name; a codec the profile
decodes chunks with also gets a row of that section's table of codecs and their JSON forms.
`tools/test_codecs.py` fails when the Rust core writes a codec name no document's table has,
when two documents give a codec different packages, when a document names a codec its own table
lacks, or when refkv's `zarr.codecs` entry points and the tables' codecs of the package refkv
differ.

Make each chunk self-describing. FITS puts every tile's parameters in a
literal prefix, so "the decoder never needs the chunk's position". For a
dependent stream, decode with bounded memory: MP4's streaming decode cut peak
memory from 819 MB to 105 MB ([#107](https://github.com/d-v-b/refkv/pull/107)).

**The Neuroglancer fork needs its own pull request for every new codec.** It
is a separate repository (d-v-b/neuroglancer, branch `vzip`). Give the work a
session of its own, and state the merge order in both PRs. It has lagged on:
- `n5_default`, float16 and bool;
- LZW;
- `imagecodecs_delta`;
- the codec renames;
- HEVC.

Where the browser can't decode exactly, refuse with an error rather than
show wrong pixels. WebKit and Chromium convert HEVC chroma nonlinearly, 57 to
72 levels off, so the fork refuses those pictures.

### 5.5 A new data type, only if Zarr has none

Use Zarr v3's own data types, or zarr-extensions' where one means the same thing.
Check the semantics, as for a codec: zarr-extensions' `float8_e4m3` has infinities,
and PyTorch's `float8_e4m3fn` doesn't, so safetensors defines
[`refkv.float8_e4m3fn`](../../formats/safetensors/spec.md#31-the-refkvfloat8_e4m3fn-data-type).
A data type of refkv's own is named `refkv.<type>`, like a codec.

safetensors ([#186](https://github.com/d-v-b/refkv/pull/186)) shows every place a
data type reaches that zarr-python lacks:

- the profile's document, which names the type, or defines it when it is refkv's own;
- the `types` table of `rust/refkv-core/src/formats/<m>/schema.json`, which the parser checks;
- a `ZDType` in `python/src/refkv/zarr/dtypes.py`, listed in its `DATA_TYPES`;
- its `zarr.data_type` entry point in `python/pyproject.toml`, which `just profiles` writes from
  the class's `_zarr_v3_name`, and any library it needs in the `zarr` extra;
- `python/tests/test_zarr_dtypes.py`, and `python/tests/check_base_install.py`,
  which reads each entry point's type on a clean install.

A type whose elements are smaller than a byte also needs a codec
([§5.4](#54-a-new-codec-only-if-none-fits)), as safetensors' `F4` and `F6_*` have
`packbits`. The demo shows only the arrays Neuroglancer can, so a data type the
fork lacks has no view there until the fork has it.

### 5.6 A store input

A store's source is a listing of objects, not one byte stream
([zarrify §1.4](../../spec/zarrify.md#14-store-inputs),
[design/IR.md §4](../../design/IR.md#4-store-irs)). Its registry entry has `kind`
`store`, or `both` when it has a file form too, and the generated classes follow:
`<Name>Store`, and for `both` `<Name>Source` as well.

In the core, and for kind `store` in place of
[§5.2](#52-the-rust-core)'s `formats::File` and its `Convention`, add:

- a type implementing `StoreParser` (`rust/refkv-core/src/parse/store.rs`: `step`, `feed`,
  `finish`), built from the IR and the listing's objects and keys;
- `{"form": "listed", "root_keys": …}` as the entry's `store_run`, which adds it to the
  `StoreFormat` that `build.rs` generates, and `Store` in `src/formats/<m>/mod.rs`
  ([§5.3](#53-the-hosts)). `root_keys` says which stores are its: its `precedence` among the
  store profiles' (lower first), and `names`, keys at the root any one of which chooses it, or
  `suffix`, which a key at any depth that ends in it chooses it by;
- the projection in `src/formats/<m>/project.rs`, with the `StoreConvention` whose `write` calls it.

Decide what each object is in the IR
([design/IR.md §4](../../design/IR.md#4-store-irs)): **held**, with its bytes in the IR,
as for a document the profile reads; **described in place**, as for a file read in
ranges; or **referenced** whole. Whatever it is in the IR, an object that no other
entry of the output references whole goes under `refkv_source/objects/`
([conventions §8](../../spec/conventions.md#8-the-sources-bytes)).

The hosts choose it by its `root_keys`, through the core's rule (`refkv_core::host::choose_profile`,
which the CLI, Python and the browser call), and run it by name. By hand:

- a row in the table of root keys in
  [zarrify §1.4](../../spec/zarrify.md#14-store-inputs), and the keys in the rejection message
  `NOT_CHOSEN` (`rust/refkv-core/src/formats/mod.rs`), which changes the reject tables' entries of the
  other store profiles;
- the usage text: `STORES` in `python/src/refkv/zarrify/__main__.py`, and
  `rust/refkv-cli/src/main.rs`;
- `conformance/zarrify/reference/ts/store.ts`, which uses the shipped chooser, so must
  refuse a profile the frozen reference never had;
- `STORE_FORMATS` in `tools/mutate.py`, to mutate its stores.

Each directory under `formats/<p>/fixtures/` is one store, and `compare.py` finds them through
the registry. It also lists each store profile's largest fixture store the Hugging
Face Hub's way ([zarrify §1.5](../../spec/zarrify.md#15-listing-a-store)). In a corpus
file, a store's URL ends in `/`. [#189](https://github.com/d-v-b/refkv/pull/189), the
safetensors store form, is the model.

## 6. Fixtures, tests and verification

### Fixtures

`formats/<p>/generators/write_fixtures.py` writes `formats/<p>/fixtures/`, and
`just fixtures-of <p>` runs it.

**Keep fixtures small.** Use one chunk per array, except where a fixture tests
chunking, and make each rejection the smallest input that still triggers its
rule ([#29](https://github.com/d-v-b/refkv/pull/29)). A fixture that must be
large is written only on request, as CZI's over-16-MiB ones are (`--big`).

**Make generators deterministic on every platform.** CI's
`fixtures-reproducible` job reruns them on Linux, and macOS output has failed
it three times:
- The gzip header's OS byte is 19 on macOS and 3 on Linux. Pin it.
- Python's zlib output differs between builds. FITS writes stored deflate
  blocks.
- astropy's quantization depends on floating-point arithmetic. FITS quantizes
  by hand.
- x265 embeds a version string in its stream. Pass `info=0`.

A generator that needs ffmpeg, lame or the network says so in a
`# fixtures: on demand (…)` line, and `just fixtures` skips it. Add edge
fixtures that need no such tool.

**Hand-build what writers can't make.**
- astropy's random-groups writer has a bug.
- pylibCZIrw can't write pyramids, JPEG XR or attachments.
- Bio-Formats needed EXIF dimensions in the VSI fixtures.

A struct-based writer can also make the malformed files that rejections need.

**Name rejected inputs `<p>_reject_<case>`**, or `unsupported_*` or
`edge_reject_*` ([HARNESS.md](../../conformance/zarrify/HARNESS.md)). List each
in `formats/<p>/conformance/rejects.json` with its exact message. The table
lives outside the fixture directory because generators rewrite it whole.
`build.rs` makes a Rust test of each case, and `python/tests/ir/test_rejects.py`
checks each one, including that every rejected fixture is listed. A test
must check why the input was rejected, not only that it was: roborev found a
probe test that passed when both sides rejected
([#58](https://github.com/d-v-b/refkv/pull/58)).

### Tests

A format's Python tests are its own files, in `formats/<p>/tests/`: `test_<m>.py` and
`test_<m>_<part>.py` (`<m>` the format's module name, its name with `-` as `_`), and any
helper only they import. pytest collects them from there with the package's tests, and puts
the directory on `sys.path`, so a test module imports its neighbors by name (`from
test_<m>_stored import ...`); `just profiles` adds the directory to pyrefly's search path. Every
test and helper module's file name must be unique across the test directories
(`python/tests/test_module_names.py` checks it): pytest imports each by its name alone. The
helpers every format shares (`ir_helpers.py`, `described.py`) stay in `python/tests/ir/`.

Follow the house style in `formats/<p>/tests/test_<m>.py`: one test over the
valid inputs, comparing every value, and one test per error case.

- **Test the projected chunk bytes, not only the parser's description.** The NDPI
  fix that read in-line values said this would have caught its first finding.
- **Compare the stored-array descriptions with the reference reader**, in
  `formats/<p>/tests/test_<m>_stored.py`, with the helpers of
  `python/tests/ir/described.py`: each description's shape, element size, grid
  and chain, and its rows' bytes, decoded through the chain, against the
  reader's values. `test_mrc_stored.py` is a model.
- **Check that a new test fails on the old code.** Several fixes say so: "run
  against the unfixed parser, both tests fail."
- **Add a case table for the example layout `bare`**, `formats/<p>/tests/cases.json`:
  a fixture or two of the profile, each with the module its arrays need to decode, if any
  (`python/tests/test_example_bare.py` says the form, and fails for a profile with none).
- **Add a case for each budget**, `formats/<p>/tests/budgets.json`: for each limit the source
  model declares under `budgets`, a fixture of the profile and a value of the limit it passes; and
  the tests of `conformance/rejects.json` whose input passes a resource's limit
  (`python/tests/ir/test_format_budgets.py` says the form, and fails for a budget with no case).
  An input no fixture is comes from a builder of `formats/<p>/tests/<m>_budget_inputs.py`, `<m>`
  the format's module name: pytest imports a test helper by its file name alone, so each format's
  has one of its own (`python/tests/test_module_names.py`).
- **A profile with a frozen reference that changes a fixture's layout or verdict** adds the fixture's name to
  `formats/<p>/conformance/revised.txt`, in sorted order, and says why in the file's top comment. See
  [REVISED.md](../../conformance/zarrify/REVISED.md).

### Verification against an independent reader

Every profile compares its output with an independent reader, the format's own library where it has
one, value for value: a test in `formats/<p>/tests/` zarrifies each accepted fixture, reads the
output back through zarr-python, and compares it with the reader, in `just test` (and so in CI). The
browser code is held to the same output by `compare.py`, which CI's `fixture-compare` job runs on
every fixture. The table gives examples, and is not extended:

| format | independent reader |
|---|---|
| TIFF, QPTIFF, NDPI | tifffile |
| ND2 | nd2 |
| DICOM, NIfTI | pydicom, nibabel |
| IMS, HDF5 | h5py |
| HDF4 | pyhdf (the HDF4 library) |
| netCDF3 | netCDF-C, through netCDF4-python, and scipy |
| MRC | mrcfile |
| VSI | Bio-Formats (needs a JVM) |
| FITS | astropy |
| LIF | liffile |
| NRRD | pynrrd |
| FLAC | libsndfile, and the file's own MD5 |
| MP3, MP4 | ffmpeg through PyAV |
| CZI | czifile, pylibCZIrw |
| GRIB | ecCodes |
| NumPy | NumPy |
| safetensors | safetensors |
| SAFE | rasterio |
| Neuroglancer precomputed | tensorstore |

If such a reader is already in the root `pyproject.toml`'s `dev` group and is exact, use it.
Otherwise add one there, then run `uv lock`.

- **Test with the real consumer too.** Pixel equality was not enough for NWB:
  pynwb's `NWBZarrIO` failed on a NaN attribute that the arrays never showed
  ([#149](https://github.com/d-v-b/refkv/pull/149)). QPTIFF also had to open
  in napari.
- **Choose a decoder that is exact chunk by chunk.** ffmpeg's fixed-point MP3
  decoder carries rounding forward, and miniaudio drops a lead-in frame.
  ffmpeg's float decoder is exact.
- **Where exactness is impossible, state the tolerance in the spec.** JPEG
  2000 decoders round within 1. astropy's arm64 build fuses multiply and add.
  AAC noise substitution is never exact.
- **Compare refkv with itself.**
  - `compare.py` compares Python with the browser code over every fixture.
  - `just cli-identical` checks that the CLI writes the same archive, byte for
    byte, over thousands of conversions.
  - A refactor proves itself by hashing every fixture's archive before and
    after.

### The public corpus

List public inputs in `formats/<p>/conformance/corpus.txt`, one
`url|name|no-ref|ends-sha256=…` line each.
- Record the fingerprints with
  `uv run python tools/corpus_hash.py record --format <p>`. 31 inputs added
  with seven profiles had none, and the nightly's fingerprint check failed on
  every run until [#138](https://github.com/d-v-b/refkv/pull/138).
- Pin URLs to a commit or version.
- Check each host for range support and license. Reference licensed files
  rather than copying them.
- Expect hosts to throttle or disappear:
  - Zenodo answers 429;
  - IRSA stopped serving ranges;
  - an OpenOrganelle store was deleted;
  - Wikimedia returns 403 to a client without a `User-Agent`.

## 7. Docs and the demo

Write `formats/<p>/docs/README.md` on the template the other pages share
([nrrd](../../formats/nrrd/docs/README.md), [mrc](../../formats/mrc/docs/README.md)):
- who it is for;
- what you get;
- source metadata: in short, what the hierarchy keeps of it, under the heading `## Source metadata`;
- try it;
- viewing;
- supported and not supported;
- performance;
- how it's verified.

Add `formats/<p>/docs/example.py`, a self-contained script (PEP 723) that the
nightly runs; `just examples` runs them locally.

A plain file profile needs no row in a list of the documentation; a store input
([§5.6](#56-a-store-input)) and a codec new to the core's list, `array::CODECS`
([§5.1](#51-the-registry)), do. The documentation site renders the formats of
[docs/zarrify/README.md](../zarrify/README.md), and where each one's source metadata is, from the
format's own files. The table of
[TECHNIQUES §7](../../design/TECHNIQUES.md#7-proposal-the-conventions-source-metadata) is not
extended, and the formats its other tables name are examples.

A demo example is `formats/<p>/demo.html`, with a `<!-- credit: … -->`
line. Check these first:
- **The host must send CORS headers.** downloads.openmicroscopy.org and NASA
  don't; DANDI's S3 and raw.githubusercontent.com do. GitHub caps files at
  100 MB.
- **The example should display well in its default view**, and its label
  should match the file's source metadata.
- **Run it in headless Chromium** (`demo/e2e_examples.mjs`) and probe pixel
  values against Python.

## 8. Before opening the pull request

Run these in this order, which is close to CI's:

```bash
just profiles
```

```bash
uv run python tools/generate_schemas.py
```

```bash
just fixtures-of <p>
```

```bash
just fixtures-check
```

```bash
just sections
```

```bash
just lint
```

```bash
just typecheck
```

`just preflight` runs the last three together, with `just sections` against `origin/main`, and builds the documentation site (`just docs`), which fails on any warning; run it before every push.

Your branch should change only your format's own files, and add none to a
list of formats in a shared one. `git diff --stat origin/main...` lists what it
changes: for each file outside your format's own, either move what you wrote
into your format's own files (a file of your own, or a rule that names no
format), or say in the PR why the shared file had to change. A new format
should need neither.

```bash
just test
```

```bash
just ir-rust-test
```

```bash
just ir-wasm
```

```bash
just js::test
```

```bash
just cli-test
```

```bash
just cli-identical
```

```bash
just outputs-check
```

`just outputs-check` compares every output with the committed manifests
(`tools/digest.py`). A new format's inputs have no records yet: `just outputs-update` writes its
manifest, `formats/<p>/conformance/manifest.jsonl`, which the PR commits. For a format that has
one, the PR names each output it changes.

While you work, some of these can run on your format alone:
- `just outputs-check --format <p>` and `just outputs-update --format <p>` read and write only the
  manifests of your format's fixture directories. They leave out another format's fixtures that your
  parser reads, so run `just outputs-check` whole before the PR.
- `uv run python tools/corpus_hash.py record --format <p>` fingerprints only your format's corpus.
- `just test formats/<p>/tests` passes its arguments to pytest.
- `just cli-identical --only <p>` converts only the inputs whose name contains `<p>`.
- `cargo test --release --features zarrs,arrow --manifest-path rust/refkv-core/Cargo.toml --test <m>`
  runs `rust/refkv-core/tests/<m>.rs`; `--lib formats::<m>::` in place of `--test <m>` runs the unit
  tests of the parser's modules in `src/formats/<m>/`, and `--lib project::<m>::` those of
  `project.rs` and the plan.

A PR runs CI's light tier alone, which the header of `.github/workflows/ci.yml` lists.

Stale builds gave agents false results more than once:
- The core embeds the registry at compile time, so rebuild after editing a registry
  entry (`just ir-build`; `uv sync` does it too, since the registry is among the package's cache keys).
- A rebase can leave the wasm stale, and `just test`'s conventions test runs
  it through Node. Run `just js::wasm`.
- A fresh worktree has no wasm build and no `js/node_modules`. Run
  `just js::wasm` and `npm ci` in `js/`, in pixi's environment
  (`pixi shell`), before trusting a failure.
- Leave `CARGO_TARGET_DIR` unset; don't set it to an empty string.

A PR that lands a step of a proposal in
[design/proposals/](../../design/proposals/) updates that proposal's
`Status (YYYY-MM-DD):` line and its date: `just sections` checks that every
proposal has the line, and can't tell whether it is still true.

Stack, merge and revise PRs as the "Pull requests" section of
[CLAUDE.md](../../CLAUDE.md) says: a PR that depends on an unmerged one targets
its branch, and only PRs based on `main` are merged, bottom-up. Put the
Neuroglancer fork's PR and the merge order in the description.

## 9. The mistakes that recurred

1. **Designing from the standard instead of real files.** Survey public files
   first. Headers and tags lie, and writers deviate.
2. **Treating a reference reader as the truth.** They disagree with each
   other. Pick the oracle, and record the cases it gets wrong.
3. **Rejecting what could have been recorded.** A skipped track or level is
   lost science.
4. **Panics and unbounded loops on hostile input.** These are bugs in wasm.
5. **Edge chunks.** Pad with the zero source on a regular grid, and reject
   what can't be padded.
6. **Fixtures that differ between macOS and Linux.**
7. **Testing a stale build.**
8. **Forgetting the browser.** A new codec or grid means work in the
   Neuroglancer fork, and the demo's host needs CORS.
9. **Silent metadata loss**: colors, large integers, null markers, duplicate
   IDs. Compare every metadata value with the reader, not only the pixels.
10. **Output decisions in a stored-array description.** Data types, output
    chunking, shards and padding are the projection's. A description holds what
    the source holds ([stored-array §1](../../spec/stored-array.md#1-stored-arrays)).
