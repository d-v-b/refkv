# refkv architecture: review and design

Status: built, reviewed against the code on 2026-11-03. Every profile of the
registry now runs through the intermediate representation (IR) proposed here, in
the Rust core [rust/refkv-core](../rust/refkv-core/).

**Normative text.** This document adds no rules. The IR mirror is specified by
[design/IR.md](IR.md), each format's
source model by its document, `<p>/spec.md` under [formats/](../formats/), and the rest
by [spec/zarrify.md](../spec/zarrify.md) and [spec/refkv.md](../spec/refkv.md).
Where this document and those differ, they are right.

**Since this review.** These things on main are later than it, and it describes
them only in [§3.1](#31-two-stages-instead-of-one):
- stored arrays, the IR's description of each array a source stores, which
  [spec/stored-array.md](../spec/stored-array.md) specifies;
- format descriptions, a format's known structures in the source's own terms,
  specified in its document, `<p>/spec.md` under [formats/](../formats/) (all but IMS's
  and H5J's, files the HDF5 parser reads);
- every output as a peer projection of the parsed input (d-v-b/refkv#378):
  `refkv.build` and the core's `seal` ([docs/build.md](../docs/build.md)), and
  layout plugins ([spec/layout.md](../spec/layout.md)), which are given the parsed
  inputs and not refkv's output;
- the Zarr v3 profile.

**Which IR document is which.**

| document | what it is |
|---|---|
| [design/IR.md](IR.md) | normative: the IR's elements and the mirror |
| [spec/stored-array.md](../spec/stored-array.md) | normative: the stored-array descriptions and the chunk map, which the mirror does not record |
| this document, [§3](#3-proposal-an-intermediate-representation) | the design as built on 2026-11-03, with no rules of its own |
| [IR_NOTES.md](IR_NOTES.md) | history: a dated log |
| [proposals/ir-array-model.md](proposals/ir-array-model.md), [proposals/ir-format-descriptions.md](proposals/ir-format-descriptions.md), [proposals/profile-plugins.md](proposals/profile-plugins.md) | proposals, each with a status line that says what of it has landed |
| [docs/build.md](../docs/build.md) | the user's guide to building an output from the IR |

**How to read it.** It began as a proposal of 2026-10-08, when the project was
called vzip: an adversarial design review of the whole (five independent reviews:
the data model, the archive format, resource bounds, the two implementations, and
remote I/O), and one structural change that addresses most of what they found.
[§1](#1-verdict), [§2](#2-what-the-reviews-found), [§4](#4-do-now-independent-of-the-ir)
and [§5](#5-how-to-test-the-proposal) are that review as it stood then.
[§3](#3-proposal-an-intermediate-representation) and
[§6](#6-open-questions) describe the design as built, and say where it departs
from the proposal. [IR_NOTES.md](IR_NOTES.md) is the log of how it got there.
[§7](#7-repository-layout), added on 2026-12-01, describes the repository's layout as it is now.

## 1. Verdict

vzip worked: eleven formats zarrified into Zarr v3 (the
[registry](../formats/) now has 26 profiles and one dataset layout),
two implementations agreed on 667 fixtures and the public corpora, and independent
readers confirmed the pixels. Four rounds of per-format review made every format lossless and
bounded on the inputs reviewers could think of.

But the per-format rounds kept finding the same kinds of problem in each
format in turn, and each was fixed locally. The five architectural reviews
agree on why: vzip has no shared model of the source, no shared model of
resources, and no shared model of I/O. Each profile parses, translates,
budgets, spills, escapes and reads in its own way, twice. That is where the
recurring bugs come from, and it is what makes a twelfth format expensive.

## 2. What the reviews found

### 2.1 Two incompatible ideas of what the record is

Six formats (TIFF, NDPI, ND2, DICOM, NIfTI, IMS) treat translated JSON as the
record of the source. Making JSON lossless forced a growing vocabulary of
about twenty tagged forms (`{"latin1"}`, `{"utf16"}`, `{"int"}`,
`{"float"}`, `{"bits"}`, `[name, value]` pairs, `\0`+base64 names, `named`,
`Gathered`/`Structures`, hex fills, base64 data forms, ...), several of which
collide with user keys in copied attributes. Even so, some information is
still lost: ND2's LV record types (so LV chunks cannot be rebuilt, as the ND2
convention [§5.1](../formats/nd2/spec.md#51-decoded-chunks) admits), ND2 XML attributes and text, DICOM number spelling, IMS object
comments, and every colliding name under the shared [conventions §6](../spec/conventions.md#6-source-metadata-as-json) rule.

SAFE and CZI took the other view: the source bytes are the record, kept by
reference, and JSON is a derived convenience. That view is simpler and loses
nothing.

Consequences: reconstruction depends on eleven hand-written inverses that no
one has written down as code and no test exercises (only SAFE and CZI rebuild
files in conformance); "layout" means three different things across
conventions; there are about twelve budget numbers, five spill-to-text forms,
two path roots, four escaping schemes, and one reserved name with two meanings
(`vzip_source/objects`).

### 2.2 No resource model

About 95 per-site constants bound intermediate quantities. Nothing bounds
total output, bytes read, requests, wall time or browser memory. The class
that matters most is reproduced in three formats: references multiply when a
logical index maps onto a shared physical structure (an OME-TIFF whose 3000
planes name one IFD gives 12 M references from 176 KB and exhausts the
browser; HDF5 hard-linked time points; a server that lies about the size).
Each instance was patched separately ("share repeated tables", "scale the IMS
object cap") and the class remains open.

### 2.3 No I/O model

Each profile walks its format one round trip at a time. Measured: an ND2
frame-header prefetch that misses on every real frame (names are padded to
4072 bytes), DICOM fragment walks of 912 serial 64 KiB reads over one 57 MB
run, SAFE tile-part chains of 1849 12-byte reads per band, an IDR plate of
10 k sequential document reads. Python and the browser differ in
concurrency, retry, caching and request counts; the browser has no retry, no
timeout and unbounded fan-out, and downloads a whole object per block when a
server ignores `Range`.

### 2.4 The archive format

- Readers resolve any scheme an archive names, with ambient credentials: a
  remote archive can read `file:///etc/hosts` or private buckets, and one
  chunk can fan out to about 10,000 requests. [SPEC §8](../spec/refkv.md#8-security-considerations) says SHOULD; no reader
  does.
- No staleness detection: the profiles forbid pins, so a changed
  uncompressed source silently yields wrong pixels.
- About 115 bytes of ZIP framing per chunk (40x kerchunk Parquet); a store
  archive repeats a full URL per chunk and decodes it all at open; payloads
  are mirrored into entry bodies (up to 49% of an archive); the 65,519-byte
  payload cap rejects real padded ND2 frames.
- Little interoperability without vzip code: `zlib` and the imagecodecs
  codecs are not registered, rectilinear grids are experimental, and the
  browser path needs the service worker.

### 2.5 Two implementations that no longer prove the spec

The TypeScript code is a function-by-function port of the Python code. Spec-
only implementation rounds stopped at revision 4; nine profiles have never
been built from the spec alone. So agreement between the twins shows a
faithful port, not a complete spec, while every fix costs two edits.
`compare.py` cannot see the spec's own exact-integer rule (it compares
numbers as binary64), changed reference bodies, extra hidden entries, or
duplicate members. There is no CI. The spec has absorbed ECMAScript artifacts:
budgets defined as `JSON.stringify` output length, −0 allowed to become 0,
member order declared insignificant because JavaScript reorders keys.

### 2.6 Versioning is off

Every convention still says version 1 after about thirty breaking changes;
the `virtualize-*` tags do not exist, so every `schema_url` and `spec_url` in
every archive is a 404. An archive from revision 14 and one from revision 18
are indistinguishable.

## 3. Proposal: an intermediate representation

This was built. The text below describes the core as it is, and says where that
differs from what was proposed.

### 3.1 Two stages instead of one

Before the IR, each profile went from bytes to Zarr in one step. The core splits it:

1. A **parser** reads the source into an IR: a typed tree of the format's own
   elements, each with its extent in the source.
2. **Projections** turn an IR into a Zarr hierarchy. A projection does no
   I/O: it names the source ranges it needs (an edge chunk it copies, the
   chunks a display window samples), and the run reads them for it.

Since d-v-b/refkv#378, a run parses without projecting (`refkv.build.read`
gives a `Parsed`), and what a parser gives every projection alike is the IR,
its stored arrays and chunk map, and the format's description. refkv's own
convention is one projection among peers: its decisions (which arrays it
presents, phony dimension names, how TIFF strips join and shard) are its
**plan**, computed from the description in the core, and its projection
builds the hierarchy from the description, the stored arrays, the chunk map
and that plan. A layout plugin (`write(inputs, options)`) reads the same
parsed inputs, with the public routines of `refkv.build`, and neither refkv's
output nor its plan; what it writes is sealed as refkv's own output is. Some
projections in the core still take the facts a parser returns beside the
IR, which d-v-b/refkv#378's Phase D removes.

The same TIFF IR can then feed an OME-NGFF image, a raw per-IFD view, a
GeoZarr layout or a sharded layout. Shared machinery (the mirror, the reference
counts, spill, escaping, output bounds) lives in the core, once.

### 3.2 The IR

A tree of elements, held in memory as columns
([rust/refkv-core/src/ir/mod.rs](../rust/refkv-core/src/ir/mod.rs)): dense columns for every
element (kind, parent, name, name index, type, space, extent), and sparse side
tables for what few elements carry (decoded values, forms, alias targets, runs).
The proposal was a stream of records, so that a million-frame source would never
sit in memory. Runs do that job instead. Names come from the format's own
specification: TIFF tag numbers and IFD paths, DICOM `(gggg,eeee)` and item
indexes, HDF5 object paths, ND2 chunk names, CZI segment ids, JPEG 2000
marker names, ZIP entry names.

| Kind | Meaning | Carries |
|---|---|---|
| `struct` | A container: IFD, group, segment, item, box | Children |
| `value` | A field the layout or a reader needs | Its extent, its declared type, its decoded value (small) |
| `data` | A decodable unit: tile, strip, frame, subblock, codestream tile | Geometry (shape, dtype), codec, and a recipe: source ranges, literals and shared data sources |
| `derived` | Content that exists only after a transform: an inflated LV chunk, a deflated XML entry | The transform, its input extent, and the derived bytes' own sub-tree |
| `alias` | A second name for an element already described: two planes naming one IFD, a hard link | A reference to the first |
| `gap` | Bytes no element claims: padding, dead space, unparsed regions | Its extent |
| `object` | An object of a store, a source of its own (only in a store's IR) | Its extent, `(0, size)` of that object, which its descendants' extents index |

**Runs.** A run is one subtree that stands for `count` identically shaped subtrees:
member `j` is member 0 with every extent shifted by `j × stride`, and its root's name
index increased by `j`. A parser emits subtrees one by one and calls `Ir::fold` after
each, which folds the new one into its previous sibling when the two have the same
shape at a constant stride, so a run costs one subtree whatever its count. Runs do
not nest. A projection reads a run's members as the elements they stand for.

**Spaces.** An element's extent is in the source (space 0) or, under a `derived`
element `d`, in `d`'s derived bytes (space `d`).

**Stores** ([design/IR.md §4](IR.md#4-store-irs)). A store's IR has
many sources, one per `object`, under a tree of directories that is the store's
listing. An object is one of three things:

- **held**: it has children, and the IR holds its bytes, as for a node's document;
- **described in place**: it has children, and its bytes stay at its own URL, as for
  a SAFE band file or a safetensors shard;
- **referenced**: it has no children, and is one leaf, its whole source.

The checks run on **virtual offsets** ([rust/refkv-core/src/ir/check.rs](../rust/refkv-core/src/ir/check.rs)):
the objects end to end, in id order, each byte of object `o` at `x` being at
`base(o) + x`.

The framing repairs refkv already does (JPEG tables and restart segments,
J2K headers and empty packets, padded rows) are recipes of `data` elements:
they belong to the parse, not the projection. (The stored-array design counts
the JPEG tables' prefix and the padded rows' join among the output's
decisions, with FITS's `tile_cut`, and would move them to the projection:
[proposals/ir-array-model.md](proposals/ir-array-model.md). The parsers still
make them.)

### 3.3 Invariants

- **Coverage.** The extents of the leaves (`value`, `data`, `derived` and `gap`
  elements with a length, in space 0) partition `[0, size)` of the source, or of
  each object a store's IR describes. Checked by one shared function on every IR.
- **Injectivity.** No byte is claimed twice. Sharing is explicit, as `alias`.
- **Bounded parse.** The IR's rows and elements are charged as the parser emits
  them, and its requests and bytes as the planner makes them, against separate
  limits; see [§3.5](#35-resources-and-io).

These invariants give, for every format at once:

- **A reconstruction contract.** Concatenate the leaves in extent order: the
  source rebuilds byte for byte with no format knowledge. "Complete
  reconstruction minus layout" stops being a per-format judgment; layout is
  in the IR as `gap` or `value` elements, kept by reference.
- **The end of the amplification class**, as proposed: a projection that emits
  references is checked against the IR, every pixel byte referenced at most once
  unless the IR says `alias`, and the projection decides what an alias becomes (one
  array, or a link), instead of silently multiplying. That check was not built, so
  the class is bounded rather than ended. `Refs`
  ([rust/refkv-core/src/project/refs.rs](../rust/refkv-core/src/project/refs.rs)) counts references, up
  to 2^22 + 4 × size, and exact repeats, up to 2^20: a repeat has the source ranges
  of an earlier reference. It does not consult aliases, and a
  reference that overlaps another without equaling it is not a repeat. The
  projections of ND2, SAFE, GRIB, N5, Zarr v2, Zarr v3, OME-Zarr and Neuroglancer precomputed
  do not use `Refs`: they write their references to the output directly.

### 3.4 Projections

- **Image** (OME-NGFF 0.5): from `data` elements and the `value` elements
  that give geometry, scale and channels. Today's main output.
- **Geo** (GeoZarr): for SAFE.
- **Source mirror** ([design/IR.md](IR.md)): one
  generic projection that writes the IR itself under `refkv_source`, as a table
  (`refkv_source/ir`) and a view (`refkv_source/tree`), with one vocabulary: `value`
  elements as JSON with one tag namespace that cannot collide with user keys
  (`{"$vz": kind, ...}`), a long value left in the source and pointed to, paths
  relative to `refkv_source`, and one escape rule. It replaced the bespoke translators
  under that node. A format's root still has source metadata of its own
  ([conventions §6](../spec/conventions.md#6-source-metadata-as-json)).
- Variants: [dataset layouts](../spec/conventions.md#9-dataset-layouts) and
  [virtual shards](../spec/zarrify.md#21-virtual-shards) exist. Alternate chunkings,
  and a raw view next to a stitched one, have not been built as projections; two
  example layout plugins do each ([docs/layout-plugins.md](../docs/layout-plugins.md)).
- In the core, a format is only what refkv reads (`formats::File`, `formats::Store`), and a
  layout is what refkv writes of a parse (`layouts::Layout`: `admit`, `reads`, `write`).
  refkv's convention is the layout at the hierarchy's root, each format giving its part
  (`layouts::Convention`); the Python host's plugin layouts are its peers. The registry's layouts
  (kind `layout`, such as `mrc-dataset`; `layouts::Beside`) are of the formats they name and are
  written into the convention's hierarchy, beside its image, whose chunks they may repeat.

JSON in the mirror becomes a view of the IR, not the record: it need not be
lossless, because the record is the IR's extents. The tagged-form arms race
ends at "readable".

### 3.5 Resources and I/O

- **Limits.** The proposal was one budget per run, threaded through the reader and
  the output, in one table generated into both languages. As built there is no such
  budget or table: each limit is a constant where its quantity is counted, and passing
  one rejects the input. The core is one implementation, so they need no generating.
  Every limit an input its format allows can pass has a name a caller sets in place of
  its default (`limits=`, `--limit`; [spec/zarrify.md §1.10](../spec/zarrify.md#110-limits)):
  refkv's own plain (`limits::NAMES`, [limits.rs](../rust/refkv-core/src/limits.rs)), a
  format's `<profile>.<name>`, a limit of its source model that the model's `budgets`
  names. `Limits::new` refuses a name neither declares. Passing one is `Error::Budget`,
  which always names its limit (`Error::over`; Python's `BudgetExceeded`, with `limit`); a
  bound no caller may raise is `Error::Rejected`. A parser holds its rules as a
  `rules::Bound`, the model bound to the caller's limits, which its `limits()` rebinds;
  `Bound` has no `Deref` to `Rules`, and the model's JSON is private to `rules`, so a
  check cannot read a budget's default in place of the caller's value by mistake:
  `Bound::limit_u64` reads a budget, and `Bound::limit`, the binary64 value of a limit no
  caller sets, stops the run on a budget's name in every build. Plans and projections bind with `Ir::limits()`, the limits the IR was read
  with, and refkv's own limits read `Limits::or(name, default)` where they are counted.

  | limit | at most | where |
  |---|---|---|
  | IR rows | 2^22 + size / 4 | `Budget.records`, [ir/mod.rs](../rust/refkv-core/src/ir/mod.rs) |
  | IR elements, with runs expanded | 2^30 + size | `Budget.elements`, ir.rs |
  | stored arrays' descriptions | 2^22 + size / 4 | `Budget.descriptions`, ir.rs |
  | the chunk map's entries | 2^22 + 4 × size | `Budget.rows`, ir.rs |
  | a file's requests | 2^20 + size / 64 | [plan.rs](../rust/refkv-core/src/run/plan.rs) |
  | a file's bytes read | 2^24 + 2 × size | plan.rs |
  | a store's requests | 2^20 + 4 × objects | [store.rs](../rust/refkv-core/src/run/store.rs) |
  | a store's bytes read | 2^24 + 2 × the listed sizes' sum | store.rs |
  | a store's objects | 2^24 | `MAX_OBJECTS`, ir.rs |
  | files probed beside the named one | 2^16 | `beside::MAX_FILES`, store.rs |
  | the manifest's and the arrays table's bytes | 2^26 + 16 × size each | [manifest.rs](../rust/refkv-core/src/manifest.rs) |
  | a JSON document's bytes and depth | 2^24, and 256 | [json.rs](../rust/refkv-core/src/infra/json.rs) |
  | references, and exact repeats | 2^22 + 4 × size, and 2^20 | [refs.rs](../rust/refkv-core/src/project/refs.rs), for the projections that use it ([§3.3](#33-invariants)) |
  | the mirror's interned names | 2^24 bytes | `NAME_BYTES`, [mirror.rs](../rust/refkv-core/src/mirror.rs) |
  | the view's documents | 2^24 bytes | `TOTAL`, mirror.rs |
  | a format's own loops and tables | by format | the `limits` of `rust/refkv-core/src/formats/<m>/schema.json`, those a caller sets named in its `budgets` |

  A store IR's size is the sum of its objects' sizes, and its limits are of that sum
  and the count of its objects (`Budget::store`, ir.rs), never a sum over the objects:
  2^22 + size / 4 + 4 × objects rows, the limit of its mirror's table
  ([design/IR.md §4](IR.md#4-store-irs)), and 2^30 + size / 4 +
  4 × objects elements. The planners keep their own counts of requests and bytes read.
  Nothing bounds wall time or a run's output entries as such.
- One **read planner**, sans-IO ([plan.rs](../rust/refkv-core/src/run/plan.rs)): a parser
  gives the ranges of each step, never single reads in loops, and the planner
  coalesces them with a gap cost model calibrated from the first requests, detects
  sequential walks and reads ahead, and counts its requests and bytes. Each host does
  the I/O ([planner.py](../python/src/refkv/host/planner.py),
  [source.ts](../js/src/zarrify/ir/source.ts),
  [transport.rs](../rust/refkv-cli/src/transport.rs)): it limits concurrency (by
  default 8 in Python, 6 in browsers), and retries with backoff and `Retry-After`.
  The proposal's estimate of its effect: ND2 18 k rounds to about 560, DICOM 912 to
  about 15, SAFE L1C 1700 to 1–130, the IDR plate 10 k to about 160.
  [IR_NOTES §37](IR_NOTES.md#37-connections-the-cost-of-bytes-small-files) has
  measurements.

### 3.6 One core, and the spec

The IR made the twin question tractable. Parsers stay format-specific;
projections, limits, the planner and the mirror are shared code. The options
considered for delivering both Python and the browser were:

| Option | Cost | Notes |
|---|---|---|
| Keep two hand-written implementations | Ongoing: every change twice | What we had |
| Pyodide in a browser worker, running the Python core | Low; drops about 14 k lines of TypeScript | Python is stdlib-only and synchronous; worker XHR allows sync reads. Needs a cold-start measurement (6–10 MB runtime) |
| Rust core, WASM and PyO3 | High: a rewrite | Fastest; the round-4 Rust zarrifier (since removed) was a seed. **Chosen** |
| TypeScript core called from Python | Low | Python users then need Node |

The recommendation at the time, to measure Pyodide's cold start and make Python the
single implementation, is superseded. The single implementation is
[rust/refkv-core](../rust/refkv-core/), which has no I/O and builds natively and for
wasm32. Python reaches it through PyO3 ([rust/refkv-python](../rust/refkv-python/),
the module `refkv._core`), the browser through wasm32, and the CLI
([rust/refkv-cli](../rust/refkv-cli/)) directly, each host adding its I/O and its
archive writer ([IR_NOTES §31](IR_NOTES.md#31-what-moved-to-rust)). No Pyodide
measurement was recorded. With one implementation, the check that the spec is
complete rests on the frozen reference and the independent readers
([HARNESS.md](../conformance/zarrify/HARNESS.md)).

The spec reorganized along the same line: per format, a normative **source model**
(the IR's elements, with canonical names, in `formats/<p>/spec.md`); shared, the
**IR invariants** and the mirror
([design/IR.md](IR.md)). The proposal's budget
table and read planner did not become spec.

## 4. Do now, independent of the IR

These were small and right under any architecture. The list is as of 2026-10-08;
its items are not tracked here:

1. **Reader security policy** (SPEC): a source whose scheme differs from the
   archive's is refused unless the application allows it; readers take a URL
   prefix allowlist; caps on sources and requests per value; bounded
   inflation of format entries.
2. **Staleness**: let profiles pin `size` (always known) and `etag` when
   visible; add an optional per-range `crc32c` that readers check after the
   fetch, which works across CORS.
3. **Conformance**: make [spec/zarrify.md §1.1](../spec/zarrify.md#11-output-and-equivalence) compare integer literals exactly (adopt
   `same()`); run SPEC's strict reader on every archive inside `compare.py`;
   fail the TypeScript reader when `JSON.parse` source text is unavailable;
   add CI (pytest, node tests, sharded fixture compare) and a nightly corpus
   and mutant run.
4. **Versioning**: write `version: 0` and the revision until release; at
   release, tag and bump on every breaking change; pin source sizes.
5. **Bugs found on the way**: the ND2 frame-header prefetch misses on every
   real frame (read `min(name_length, 64)` or prefetch 16 + 4096); the
   browser ND2 path reads headers one at a time; Python reads multi-block
   spans one block at a time; the Python LRU is shared across threads
   without a lock.
6. **Fixtures**: pin timestamps (h5py `track_times=False`, gzip `mtime=0`),
   add generators for the two hand-committed fixtures, pin corpus URLs to
   commits and record their hashes.
7. **Rebase** the work onto `origin/main`, which already has concurrent store
   document reads (#37). Done: merged, the reads ahead going through the
   store's per-thread kept-alive connections, which each reading thread
   closes as it ends.
8. **Registry**: register `zlib` and the imagecodecs codecs, or prefer core
   codecs where the source allows.

## 5. How to test the proposal

This was done, and is recorded in [IR_NOTES.md](IR_NOTES.md). Before touching nine
formats, prototype on two:

- **TIFF** (simplest): parser to IR; the image projection and the mirror.
- **CZI or ND2** (hardest: derived content, sparse indexes, shared
  structures).

Success means: the image projection reproduces today's outputs (equivalent by
[spec/zarrify.md §1.1](../spec/zarrify.md#11-output-and-equivalence)); the mirror projection rebuilds every corpus file byte for byte from
the IR's extents with no format code; the amplification probes (shared IFDs,
hard links) are refused or aliased by the shared check, not by format code;
and the IR plus projections are smaller than today's profile.

## 6. Open questions

All four are decided; the first two were reversed on 2026-11-29.

1. Is the IR normative (part of each convention, versioned) or an implementation
   detail with only the projections normative? First decided **normative as stored**: the
   mirror and each format's source model were spec ([conventions §8](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#8-the-ir-mirror) and
   [§11.3](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#113-the-ir-mirror)), and the mirror
   was canonical, so two producers wrote the same one. **Reversed 2026-11-29**
   (d-v-b/refkv#459 step 2d): the IR is an implementation detail. A convention defines an
   output, and the parsers, the IR and the core that produce it must stay free to change while
   the outputs stay the same. Storing the IR in every archive made every IR change (typed forms,
   the codec layers of #459 step 10b) a breaking change to all 31 conventions at once, which is
   what made versioning them look hard: a convention's version could not follow its own output.
   An archive now references the source's bytes instead
   ([conventions §8](../spec/conventions.md#8-the-sources-bytes)), so no metadata is lost: what
   a convention does not present, refkv reads again by parsing those bytes. The IR's model is
   [IR.md](IR.md), and each format's source model is in its `formats/<p>/source-model.md`, both
   internal; the core's checker still proves that every IR's leaves partition its source.
   ([spec/stored-array.md](../spec/stored-array.md) specifies a part of the IR that no output
   stores: the stored-array descriptions.)
2. Should the mirror projection be on by default, or opt-in? First decided **always on**:
   every convention's `refkv_source` was its mirror, and the public `zarrify` had no option to
   leave it out. **Reversed 2026-11-29** with question 1: there is no mirror, in any output. What
   is always on is the reference to the source's bytes, which costs one entry for a file and
   one per object for a store, not a table that grows with the source's structure.
3. Single core: measure Pyodide first, or decide on principle? **Rust**, without that
   measurement; see [§3.6](#36-one-core-and-the-spec).
4. Do the stores (N5, Zarr v2, OME-Zarr) fit the IR, or stay as they are? **They fit**,
   as store IRs of objects ([IR.md §4](IR.md#4-store-irs)),
   since revision 26 ([IR_NOTES §48](IR_NOTES.md#48-revision-26-stores-many-sources)).
   An object need not be referenced whole, as the question assumed: it may be held or
   described in place too ([§3.2](#32-the-ir)).

## 7. Repository layout

Written 2026-12-01, when d-v-b/refkv#459 reorganized the repository by format. Unlike the
rest of this document, this section describes the repository as it is, and is kept current. (A
"layout" elsewhere in refkv is an output's: a layout plugin, or the registry's kind `layout`.)

**What refkv is for.** refkv presents files and chunked stores in many formats as Zarr
hierarchies whose chunks are references to the source's bytes, and saves each as a small
archive. Each format is parsed by one Rust core, which runs natively for Python and the CLI and
as wasm in the browser, into an internal IR ([§3](#3-proposal-an-intermediate-representation)),
from which refkv's own convention and other layouts are projected. Most work on it adds a format,
extends one, or generalizes what several formats share.

**The unit of organization is a format.** A format is a profile of the registry, named by its
`formats/<p>/profile.json` (`<p>` its name, `<m>` the same with `-` as `_`). Its files are in
three homes, each one directory:

| home | what it holds |
|---|---|
| `formats/<p>/` | everything of the format that is not shipped code: its registry entry, document (`spec.md`), stored arrays, description, source metadata and source-model notes, changes, user docs, demo example, fixtures and their generators, conformance data (corpus, rejects, revised fixtures, output manifest), Python tests, JS tests and pixel check, and an optional plan |
| `rust/refkv-core/src/formats/<m>/` | its Rust code (for a dataset layout, such as `mrc-dataset`, only a `mod.rs`, mounted as `crate::layouts::<m>`): `mod.rs` (the `Profile` and the parser), `project.rs` (refkv's convention, with `plan.rs`, refkv's plan of a source, where the format has one), `stored.rs`, its other modules, and `schema.json`, the source model, which the crate embeds |
| `python/src/refkv/formats/<m>/` | its Python code, where it has any: `routines.py`, `codecs.py`, `virtualizarr.py`, `hooks.py`, and its other modules (DICOM's `store_form.py`) |

The table names the main kinds; [tools/paths.py](../tools/paths.py)'s `TEMPLATES` is the one
place that lists every kind of a format's file and where it goes, and the tools, tests and scripts
take their paths from it (JS and the shell from the `tools/paths.json` it writes). A few places
cannot, and name the same places themselves, so that a move of a template edits them too: the two
`build.rs` scripts, which find the registry and the format's modules; the JS tests' globs, which
`node --test` takes on its command line (`js/justfile`, `js/package.json`) and `js/tsconfig.json`'s
`include`; the paths and globs of the `pyproject.toml` files (the root's pytest `testpaths` and
pyrefly sub-config, `python/pyproject.toml`'s maturin `include` and uv `cache-keys`); and the
convention's published URLs of a format's schema and document (`rust/refkv-core/src/out.rs`, and
`js/src/zarrify/common.ts`, which `js/test/conventions.test.ts` checks against `paths.json`).
Two of its kinds sit outside the homes, where their tools find them: the core's integration test,
`rust/refkv-core/tests/<m>.rs` (where Cargo discovers integration tests), and, where it has one,
the format's class in the Python bindings' crate, `rust/refkv-python/src/formats/<m>.rs`. A few
older files of single formats are still in shared places, such as Python tests in `python/tests/`
named for a format and GRIB's tables in `spec/zarrify/grib/`; the moves of #459 left them there, and they belong in their formats' homes. The frozen
reference (`conformance/zarrify/reference/`) keeps its own layout.

There are three homes, not one, because the Python sdist ships the Rust core and the Python
package as source, and each must stay inside its package: maturin and Cargo package a crate's
directory and the Python source directory, not files beside them. Data can live outside them: the
sdist build stages a copy of what it needs, as `python/tools/registry.py` does for the registry.
So the shipped code stays in the packages, and everything else lives with the format.

`just new-format <p>` creates a new format's first two homes, and the directories below them
(`tools/new_format.py`); the [guide to adding a format](../docs/contributing/adding-a-format.md)
says what to write in each, in order.

**Shared code, by role.** Code that serves every format names none, and lives by its role:

- Rust core: `src/ir/` (the IR, its checker and canonical form), `src/infra/` (helpers several
  formats use: the bytes fed to a parser, numbers, text, JSON, XML, records, gzip and ZIP, the
  headers of coded streams, TIFF's LZW, ID3 tags, the replayed reads of HDF5 and HDF4, a CRC-32C,
  the URL of a store's object), `src/parse/` (what a parser is, of a file or a store, and the names
  of sources beside the input), `src/formats/mod.rs` (the generated `Format` and `StoreFormat`,
  which name each format's parser, and sniffing), `src/run/` (a run: the profile's choice, the
  parser driven by the read planner, store runs, seal), `src/project/` (the projections' shared helpers, and the passes and
  routines of refkv's Zarr output: its shards, its `refkv_source` node, the coding routines),
  `src/layouts/` (the layouts, and `Format::convention`, which names each format's convention in its
  projection), and `src/host/` (the hosts' rules that do no I/O: input names, URLs, listings, the
  archive's layout, and `host::routine`, the hosts' one entry point to them and to the coding
  routines); and, as single files of `src/`, `array.rs` (stored arrays and the chunk map),
  `stored_type.rs` (what a stored array's elements are), `parsed.rs` (what a parse gives its
  projection), `manifest.rs` with `src/manifest/` (the chunk map resolved into the sources' terms),
  `out.rs` (a projection's output, and which of its entries are its metadata documents), `rules.rs`
  and `expr.rs` (the source model schema's checker and its expressions), `error.rs` (the core's
  error) and `wasm.rs` (the wasm32 hosts' C-ABI), under `lib.rs`.
- Python package: `pipeline/` (the stages: parse, read, values, project, seal), `host/` (store
  inputs and the planner), `layouts/` (the plugin registry and `apply`), `routines/` (routines
  several formats' conventions share), `codecs/` (codecs several formats' archives name) and `ir/`
  (the core's IR and outputs as Python sees them). `refkv.zarrify` and `refkv.build` are thin
  entry points over them. The other modules of `python/src/refkv/` (the stores, the archive
  bindings, the public API) serve every format too.
- Repository: [spec/](../spec/) holds the cross-format normative documents; [docs/](../docs/) the
  user guides, and [docs/contributing/](../docs/contributing/) the contributor guide;
  [design/](../design/) dated, non-normative notes such as this one; [tools/](../tools/) the
  repository's tooling and its tests.

**Format families.** Some formats refine another's container: NDPI and QPTIFF are TIFFs, IMS and
H5J are HDF5 files, OME-Zarr is a Zarr v2 store (the registry's `chosen_by`). A refinement with a
detector of its own (NDPI, QPTIFF) is chosen apart from parsing, by the chooser
(`src/run/choose.rs`: `Chooser` for a file, `StoreChooser` for a store, whose detectors test the
store's documents once their container's root keys match), and the container's parser reads it
only in a run that names it; the container's parser still chooses the others. A container's module defines in `refine.rs` the
hooks it asks a refinement, the trait `Refine`, and the refinement's
module implements it as its `Refinement`. The core's `build.rs` lists each container's
refinements from the registry (`crate::formats::refinements`), and fails for a container without a
`refine.rs`; so the container's module imports no refinement, and a refinement imports its
container. There is no `families/` directory. The container's projection names no refinement
either: where a refinement adds to the container's convention, the container's `layer.rs`, a
module of its projection, defines those hooks, and the refinement's projection implements them
as its `Refinement`, which `build.rs` lists too (`crate::project::refinements`). So the plan of a
Zarr v2 store asks the projection of the refinement the run names for its layer
(`layer::Refine::layer`), and OME-Zarr's parser holds only its claim. An OME image a host
asks for apart is the format's own convention's (`Convention::gives_ome_image`).

**Shared helpers.** Code several formats use, of one family or of several, is named for its role,
such as `src/formats/zarr_stored.rs` (the stored arrays of Zarr v2 and v3 inputs) and
`src/project/`'s `store`, `tiled`, `window`, `audio` and `contiguous`. `src/project/` also holds
the hierarchies `hdf5_nodes`, `zarr2_nodes` and `zarr3_nodes`, the last for Zarr v3 alone.
`src/infra/` holds most of what parsers share. A format's module takes a helper from the core's
shared modules, not from another format. It imports another for what that format is: a refinement
its container, VSI the TIFF parser (it embeds TIFFs), H5J the MP4 parser (its channels are MP4
files), the MRC dataset layout MRC (it lays out an MRC file). Exceptions remain, such as
`npy::header`, NumPy's type strings, which the Zarr formats' shared code reads, and the formats'
constants and functions the coding routines (`src/project/routines.rs`) use.

**Generated lists.** A list that enumerates formats is derived from the registry, the templates
or the package's modules, not kept by hand. Generated lists include:

- the build scripts' tables, written at build time and never committed: the core's `build.rs` (the
  format modules, projections, `Format` and `StoreFormat` and their conventions, the dataset
  layouts, the containers' refinements, the registry, the source models, the reject tests) and the
  bindings' (each format's class module);
- committed, written by `just profiles` (`tools/profiles.py`): the profile classes
  (`python/src/refkv/pipeline/profile_classes.py`), `python/pyproject.toml`'s entry points,
  the root `pyproject.toml`'s pyrefly search-path for each format's tests, and `tools/paths.json`.
  `just sections` runs `tools/profiles.py check`, which fails while any is stale;
- the documents' cross-format blocks (profile tables, stored arrays, the index of descriptions, the list of source metadata),
  rendered by `tools/blocks.py` when the site is built, and never committed.

`docs/zarrify/README.md`'s table of formats is one of these blocks (`profiles:docs-table`).

Not every list is generated yet. Some are still kept by hand, for example the format examples in the
`where` column of `design/TECHNIQUES.md`, the core's `NOT_CHOSEN`, `project::routines::call` and the
test list of its names in `host`, and the CLIs' usage texts. These are examples, not a complete
list; [#459](https://github.com/d-v-b/refkv/issues/459) tracks the work (steps 4, 10 and 12, and
Leftovers). A layout plugin's `formats` that names profiles, such as that of the example
`refkv.layouts.examples.ome_zarr_06`, is not one of these: it says which conventions its author
wrote the layout for, so a format does not join it by existing.

**Which way code depends.** refkv parses a source into the IR, which says what the source holds in
the source's own terms, and projects each output from the IR; refkv's Zarr convention is one of
those outputs. The Rust core has three sides, and each uses only the sides before it:

1. the parse side, which reads a source into the IR: `src/ir/`, `src/parse/`, `src/infra/`,
   `array.rs`, `stored_type.rs`, `parsed.rs`, `manifest.rs` (with `src/manifest/`), `rules.rs`,
   `expr.rs`, `error.rs`, and `src/formats/` except each format's projection and the registry's
   layouts;
2. the outputs: `out.rs`, `src/project/`, `src/layouts/` (with the registry's layouts, today
   `src/formats/mrc_dataset/`), and each format's projection (its `project.rs` and the modules it
   declares, with theirs, mounted as `crate::project::<m>`);
3. runs and hosts: `src/run/`, `src/host/` and `wasm.rs`; the crates that bind the core
   (`refkv-python`, `refkv-cli`) come after all three.

Review holds the parse side to knowing nothing of any output. A parser may refuse what its format
forbids, or what the IR cannot describe, saying so in the IR's terms; it does not refuse what an
output cannot present, shape what it finds for an output, or name an output's things: Zarr data
types, `zarr.json`, chunk shapes, OME-NGFF or GeoZarr metadata, which belong to a projection. The
IR may be as detailed and as particular to each format as the formats need. Zarr and similar
chunked stores read as inputs (Zarr v2 and v3, N5, OME-Zarr, Neuroglancer precomputed) are those
formats' own knowledge, and belong to their parsers. Code that both sides need, such as a checksum,
an object's URL or the JSON writer, sits on the parse side, most often in `src/infra/`, so that a
parser never reaches into a projection for it. Some parse-side code does not meet this yet: it
refuses for an output, shapes descriptions for one, or keeps tables of Zarr data types;
[#459](https://github.com/d-v-b/refkv/issues/459) tracks it. The Python package is not divided
this way yet; it keeps the zarrifier's output types in its `ir` package.

No CI job checks the direction; review does, as it does the rest of this section: that a change
adds no output's things to the parse side, and no import of a later side to an earlier one. One way
to see that the imports go one way: in `rust/`, delete the lines `pub mod host;` and `pub mod run;`
from `refkv-core/src/lib.rs` (and, to check the parse side, also `pub mod layouts;`,
`pub mod out;` and `pub mod project;`), and run `cargo check -p refkv-core --lib`. That checks the
library at its default features, not its tests or other features.

**What a PR edits.** A format's PR edits its homes. A new format that brings a generalization
which rightly belongs to shared code (or to a container's `refine.rs`) changes that code too,
and its diff shows it; review judges whether the generalization is right. CI checks that each
format's required files are where the templates put them (`tools/test_profiles.py`), that a
registry entry is in its own format's directory (`profiles.load`), and that the generated files are
current; no check stops a format's PR from editing shared code, which review judges.

**When it changes.** The layout follows from what refkv is for, and is revisited when the
package's purpose changes, and only then: not to suit one format, nor because a step of work
would be easier in another shape.
