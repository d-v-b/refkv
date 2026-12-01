# Proposal: every format describes its stored arrays

Status (2026-11-20): landed. NumPy's deflated `.npz` members, the last, are described as
[§Gzipped files](#gzipped-files) planned: the `deflate` form's `prefix`, and their `header` and
`data` in the member's derived space. NIfTI and MRC did not take that section's derived element for
their gzipped files, so `gunzip` has no prefix. The describe-only PRs are
d-v-b/refkv#296 (HDF5 and IMS), #297 (TIFF and QPTIFF), #300 (NDPI), #303 (MP4), #305
(safetensors), #306 (NRRD), #307 (NIfTI), #308 (MRC), #309 (ND2), #311 (FITS), #312 (SAFE), #313
(CZI), #314 (VSI), #315 (LIF), #316 (DICOM) and #317 (GRIB), with the fallback at the
descriptions' limit in #295. MP4 was not in this plan, which left coded streams to a proposal of
their own. The rest of this document is the plan as it was proposed. It follows
[ir-array-model.md](ir-array-model.md), whose step 1 (the type, and NumPy's descriptions) had
landed.

This document is a plan, not a specification. What it says of a format's bytes is a starting
point for that format's PR, which is checked against the format's reference reader; where the two
differ, the PR's paragraph of [§7](../../spec/stored-array.md#7-the-formats) is right and this
document is not revised to match ([§Order of work](#order-of-work)).

## The change

Every format whose parser reaches arrays describes them on the stored-array type
([spec/stored-array.md](../../spec/stored-array.md)), in one describe-only PR per format, tested
against the format's reference reader. [profile-plugins.md](profile-plugins.md#order-of-work)
gives each format two PRs in its steps 3 and 4: the first lists the format's known structures and
specifies its description, the second moves its decisions into a plan. The stored-array part of
that first PR comes out as the describe-only PR, which may land before the plan's machine; the
known structures and the rest stay in the first PR, and the machine does not wait for any of them.
A format so has three PRs: the describe-only PR here, then profile-plugins' two.

The describe-only PRs do not need the machine: NumPy's description landed without it, and an HDF5
spike described every HDF5 dataset without it
([ir-array-model.md](ir-array-model.md#order-of-work)). Landing them first tests every format's
description against its reference reader before any plan reads it, and settles the codec list once.

A describe-only PR changes no output but the IR mirror changes it names: the mirror (its rows, forms
and view), which every built-in profile's output carries (a layout plugin may leave it out), changes
only where a declaration or unit needs a place the IR does not have (a gzipped header, [§Gzipped
files](#gzipped-files)), and names each such change.

### In scope

TIFF with QPTIFF, NDPI, VSI, HDF5 with NWB and IMS, FITS, GRIB, NIfTI, MRC with MRC datasets,
NRRD, safetensors, DICOM, CZI, ND2, LIF with XLEF, SAFE, and NumPy's deflated `.npz` members.

### Not in scope

- **Coded streams** (MP4, MP3, FLAC), which need a description of their own kind
  ([ir-array-model.md](ir-array-model.md#not-in-this-proposal)).
- **The store profiles** (Zarr v2 with OME-Zarr, Zarr v3, N5, precomputed), whose array documents
  already describe their arrays.
- **DICOM series**, whose store form is composed in Python and has no IR of its own; it gets its
  description when profile-plugins' step 4 gives it a store IR that grafts the files' IRs.
- **Each format's plan PR**: moving FITS's `tile_cut` to the projection, replacing TIFF's JPEG
  prefix, moving ND2's `rows` recipe (which joins a padded frame's rows) to its projection, and
  deleting facts the descriptions duplicate. Until then a fact and a description say
  the same thing twice; each describe-only PR lists the facts its description duplicates.
- **Lifting a parser's refusals.** What a parser refuses today stays refused, and its arrays and
  codecs wait for the PR that lifts the refusal; among them FITS's HCOMPRESS, PLIO,
  NULL_PIXEL_MASK and UNCOMPRESSED_DATA, DICOM's Float and Double Float Pixel Data, sparse tilings
  and whole-slide images of several optical paths or focal planes, CZI's camera raw, NRRD's bzip2
  and text encodings, and ND2's compressed frames with padded rows.

## Rules every format PR follows

1. **Every array the parser reaches is described**, presented or not: a TIFF thumbnail, an
   unpresented HDF5 dataset, an HDF5 attribute, a CZI subblock the plan leaves out, a DICOM icon. An
   array whose storage the IR does not model has no grid
   ([§2.3](../../spec/stored-array.md#23-the-grid)).
2. **The facts give each description's key**, the declaring element's id, as NumPy's `declared_by`
   does. A format whose IRs are grafted renumbers it in its store code. Where the facts do not
   record the declaring element (HDF5's `objects/<i>`, GRIB's `messages/<i>`), the PR adds it. A key
   is never in a run's subtree. An item here is an element a parser may fold into a run (DICOM's
   sequence items, CZI's walked segments, ND2's frames); an array declared in or beneath an item
   (DICOM's icons, CZI's walked subblocks) is keyed by its nearest ancestor that is neither an item
   nor inside one, which no fold can put in a run, its index the array's position among the arrays
   that element keys (those its sequences' items declare), in the source's order; arrays keyed
   elsewhere beneath it (CZI's directory subblocks) do not count. That ancestor is fixed by the
   source's structure, so the key is the same whether or not any items fold.
3. **Descriptions are built on the finished IR.** `check::finish` may make an element an alias or
   unfold a run, so a parser that cached element ids while parsing finds them again after finish. A
   row names the unit's bytes as finish leaves them: a run member's element with `member`; and where
   the unit's element became an alias, the unit's own bytes (the whole element, or its range) found
   in the alias's target: the target, named as the unit itself would be (alone where its recipe is
   the identity and the bytes are all of it, else with a `range`, its offset moved by the alias's
   offset in the target), where they lie inside it; where they do not, the nearest element whose
   extent encloses them, with a `range` (and `member` where needed), which works in a derived space
   too; `ranges` of the object that holds them where no element does, or where the bytes lie in more
   than one span (a DICOM frame of several fragments), even inside an element. In a derived space,
   which `ranges` cannot address, a unit whose bytes no single element encloses in one span cannot
   be named, and its array has no grid. No unit is named
   through a recipe that joins bytes the source does not hold together
   ([§1](../../spec/stored-array.md#1-stored-arrays): no byte the source does not hold).
4. **No typing.** `item_bits` is the element's size as the source stores it, or as the chain's first
   codec (decoded last) makes it ([§Step 0](#step-0-the-shared-rules)). Data type names, scaling
   (BSCALE, `scl_slope`), an axis the source does not declare (HDF5's string axis), a fill of zero,
   a crop to a reader's size, a color conversion and a transposition the output makes stay in the
   facts, for the profile. An array's axes are those the source declares: a declared frame count
   adds its axis even at 1 (DICOM's Number of Frames), and none where no count is given; a samples
   axis comes only above one sample. A samples axis is there where the format stores or codes
   samples as an axis of their own: TIFF's SamplesPerPixel, which its planar layout and tiles cut,
   and a pixel type some of whose encodings a codec decodes into samples (CZI's Bgr24, raw in one
   subblock and JPEG in another), which then has the axis in every encoding, so that a file's arrays
   of one pixel type share a shape. It sits where its layout puts it in storage order (rule 9), of
   `item_bits` per sample. A pixel type stored only as one element (NIfTI's RGB24, a NumPy subarray,
   an HDF5 array type) stays one element of its size.
5. **Declarations are listed** in the format's document, place by place, so that a profile knows
   what each is. A declaration the parser keeps only in facts today gets a place in the same PR.
6. **Codecs come from the list** ([§Codecs](#codecs)), each entry landing with its first user
   ([§The codec list](#the-codec-list)). A format PR that finds an entry already landed, or any of
   step 0's shared code (the checks in `array.rs`, the function that names a unit's
   bytes, the record of unfolded runs, the `gz.rs` helper, the JPEG segment scanner, the JPEG 2000
   SIZ reader, `jpegxr_header`, the frame-fit function, the test helper's shared decoders), wrong
   fixes it in a small PR of its own, which the format PR follows.
7. **Tests.** One test runs every fixture of the format (and the PR's crafted ones) against the
   reference reader: shapes, `item_bits`, grids, each row's bytes against the reader's offsets and
   lengths, and each unit decoded through its chain (by step 0's helper) against the reader's
   decoded unit, with no color conversion on either side beyond what a codec's entry says its
   decoding does. One test per refusal and per fallback. Fixtures the corpus lacks are crafted in
   the fixture generators, where the reference library or the generator can write them.
8. **No output change.** `just cli-identical` and the fixture comparison show no change but the
   mirror's rows, forms and view the PR names, which only the change above allows; the PR names
   those, and any fixture whose array falls back at the map's or the descriptions' limit (none in
   the corpus). Rule 8 covers outputs: a PR may add reads of stream bytes it never read (a JPEG
   array's first unit, a TIFF's last strip, a JPEG 2000 tile's SIZ, VSI's first tile) through the
   read planner, batched per IFD chain where it can, so read counts may grow; the PR names the tests
   of read counts it changes.
9. **The spec's [§7](../../spec/stored-array.md#7-the-formats)** gets the format's paragraph, in
   NumPy's form: its arrays and keys, shape and axes, `item_bits`, grid and units, chains, fill,
   declarations, and fallbacks. The source's list of axes, against which
   [§2](../../spec/stored-array.md#2-the-description) defines `axes`, is the order in which the
   declaring structure gives the extents: a declared sequence (NumPy's shape, NIfTI's `dim`, NRRD's
   `sizes`, FITS's NAXISn, LIF's dimensions) in its order, and separate fields in the order the
   header gives them (TIFF's ImageWidth before ImageLength, SIZ's Xsiz before Ysiz, MRC's nx, ny,
   nz, GRIB's Ni before Nj, DICOM's Rows before Columns). A count field (SamplesPerPixel, Samples
   per Pixel, Number of Frames, Csiz, VSI's `channels`, a frame count) is never in the list: the
   axes such counts add take the positions after the listed extents, frames first, then samples or
   channels, and sit in `shape` where their layout puts them in storage order (a frame axis first; a
   samples axis last when interleaved, before the rows when planar, between others as LIF's channel
   offsets put it). So DICOM's `[N, Rows, Cols, S]` has `axes` `[2, 0, 1, 3]`. `axes` reversed, here
   as in NumPy's, means for two or more axes, and covers the axes the source lists. Step 0 writes
   this definition into [§2](../../spec/stored-array.md#2-the-description)'s `axes` row, so that
   every format and every profile reads `axes` one way.

## Step 0: the shared rules

The rules the formats share, each landing with the first format PR that needs it ([§Order of
work](#order-of-work)). Their code:
- the IR's codec list and its checks ([§The codec list](#the-codec-list));
- the function that names a unit's bytes, with `check::finish`'s record of unfolded runs ([§Naming a
  unit's bytes](#naming-a-units-bytes));
- the `gz.rs` helper that gives a gzip or deflate stream one derived element ([§Gzipped
  files](#gzipped-files)), with the `Transform` revisions it needs;
- a JPEG segment scanner that finds a stream's JFIF and Adobe segments and its SOF, and gives the
  SOF's marker and size, each component's id and sampling, and whether the first SOS lists every
  component, for the parsers that declare them and for the frame-fit function;
- a frame-fit function in `array.rs` that applies [§Codec-made elements](#codec-made-elements)'
  table: given each axis's extent and declared unit length, the format's edge, which axes a frame's
  rows and columns are, the unit's length on the samples axis, and the frames the parser read with
  each one's unit index, it returns each axis's `Each(n)` and any grown extent, and the grid's edge,
  or no grid; TIFF's IFD describer, NDPI's wrapper, VSI's ETS levels and DICOM call it, so that no
  format writes the rule;
- `coding::jpegxr_header` returning, with their values, the ranges (from the stream's start) of the
  PixelFormat GUID and of the size entries' value fields, which NDPI and CZI both name as
  declarations;
- a JPEG 2000 SIZ reader in `coding.rs` that gives a codestream's SIZ range, its component count,
  each component's sampling, precision and sign, and its tile size (for the no-grid rules below,
  the sign declaration, and SAFE's and DICOM's grids, replacing their own readers in
  `safe/jp2.rs` and `dicom/mod.rs` as their PRs land);
- the descriptions' limit fallback ([§The descriptions' limit falls back
  too](#the-descriptions-limit-falls-back-too)): its two passes in `Ir::describe`, which today
  refuses the run, and in `plan_graft` and `Ir::graft`, which today weigh and fail, with the store's
  `undescribed` list; a way for a store parser that describes its own objects' arrays itself, not by
  graft, to name every object whose arrays it describes before it drops them; and the checks of
  `undescribed`'s invariants in `array::check`; each with its tests, so that GRIB, HDF5 and
  `czi_set`, which rely on it, edit none of it;
- `undescribed` in `Stored`: its JSON form; `Stored::is_empty` counting the mark, so that
  `Ir::graft`, which skips an empty file's stored arrays, still carries a marked file's key (one
  test); and `Stored::digest` hashing it, since a marked IR and an unmarked empty one differ;
- the Python reader `refkv.ir.stored`, its `Stored` type taught `undescribed`;
- the docs the edits contradict: `CODECS`' (`source`), `fall_back`'s (which now serves the
  descriptions' limit too), `sort_arrays`' ("A store is not sorted"), the JSON form's in `array.rs`,
  `_core.pyi` and `stored.py`'s module and `read` docstrings (`undescribed`), and `transform.rs`'s
  `Deflate` and `Gunzip` docs with `may_hold_shown`; `Ir.stored_arrays`' docstring in
  `ir/__init__.py`, `stored_arrays`' doc in `refkv-python/src/lib.rs`, `stored-array.json`'s
  top-level description and the `Stored` class docstring (`undescribed` again); and the four tests
  in `array.rs` that expect a refusal at the descriptions' limit
  (`refuses_descriptions_past_the_budget`, `refuses_listed_runs_past_the_budget`,
  `a_fallback_leaves_no_column_or_key_of_its_own`, and the second half of
  `a_failed_graft_leaves_the_store_unchanged`), which become tests of the fallback and the mark, the
  failed-graft test keeping its plan failure and gaining a room failure, which stays a refusal;
- the test helpers ([§The test helper](#the-test-helper)), among them `unit_bytes(ir, row)` and
  `place_bytes(ir, place)`, which give a row's or a place's bytes from the IR (a run member through
  its run's stride, a `range`, `ranges`, an element in a derived space by re-deriving it) through a
  `read(object_key | None, offset, length)` the test supplies, since the IR holds no source,
  re-deriving a gzipped space inflating the whole stream whatever its prefix length, so that no
  format's test writes them.

Their spec edits, each to a sentence the plan would otherwise contradict:
- **The opening paragraph and [§1](../../spec/stored-array.md#1-stored-arrays).** "where the source
  declares what its elements are" widens as the `declarations` row does (below). "Today only the
  NumPy profile describes its arrays" points at [§7](../../spec/stored-array.md#7-the-formats)'s
  headings, which no format PR then edits. "Every array a parser reaches has a description" is
  scoped to the formats whose paragraph in [§7](../../spec/stored-array.md#7-the-formats) is filled,
  naming the exceptions: the store profiles, whose array documents stand in; coded streams, which
  wait for a description of their own; DICOM series, whose description comes with profile-plugins'
  step 4; NumPy's deflated `.npz` members, until their PR lands; and a source marked `undescribed`
  ([§The descriptions' limit falls back too](#the-descriptions-limit-falls-back-too)).
- **[§2](../../spec/stored-array.md#2-the-description) and
  [§2.1](../../spec/stored-array.md#21-keys).** The `element` row ("the IR element that declares the
  array"), the `index` row ("among those `element` declares") and the keys section ("A description
  is keyed by the IR element that declares the array"; "The declaring element is in no run's
  subtree") name the key element: the declaring element or, where that is an item or lies in one,
  its nearest ancestor that is neither, as rule 2 says and the format's document gives it; so do
  "For a kind of element that may declare several arrays, the key always adds the array's index
  among them" (the arrays that element keys) and "the key of each array's description: the declaring
  element's id" (the key element's id), with the `element` and `index` field docs of `StoredArray`
  in `array.rs`, and new ones in `stored.py`, which has none. The `declarations` row widens from
  "what the array's elements are" to "what the array's elements are, or how they are placed,
  arranged or presented" (GRIB's grid, DICOM's total matrix, ND2's loops, a JPEG's markers), with
  `StoredArray.declarations`' doc in `array.rs`. The `axes` row takes rule 9's definition. The
  `grid` row's "absent where the IR does not model the array's storage", with `grid`'s doc in
  `array.rs` and the closing paragraph of [§2.3](../../spec/stored-array.md#23-the-grid), gains "or
  cannot state a grid its chains decode" (a frame that does not fit, a parameter place in several
  spans, a precision above 32 bits, components that differ, either limit's fallback).
  [§1](../../spec/stored-array.md#1-stored-arrays)'s "an array whose storage it does not model (a
  description with no grid" widens likewise. The closing sentence on what the profile reads cites,
  for elements a codec makes, the codec's entry in [§3.2](../../spec/stored-array.md#32-the-list)
  and the new 3.3.
- **[§2.3](../../spec/stored-array.md#23-the-grid).** The canonical form's "under `full`, `n` is the
  declared length" and "under `short`, `n` is the declared length clamped to the axis's length" each
  gain "or, where the format's paragraph in [§7](../../spec/stored-array.md#7-the-formats) fits
  frames ([§Codec-made elements](#codec-made-elements)), the frame's size or the axis's extent",
  with `Edge`'s docs in `array.rs`; `short`'s example ("a TIFF last strip") gains "unless its JPEG
  frame is full size", and "as the source declares its layout" gains "or as its frames show it".
- **[§2.2](../../spec/stored-array.md#22-places-and-parameters).** The place bullet's "where no
  element holds them" becomes "where no element holds them in one span", with `Place`'s doc in
  `array.rs`. "a place whose bytes the codec makes it from" becomes, for a codec's parameter, "a
  place whose bytes the format's document says how to read", the format being the one whose document
  defines the IR's elements: TIFF's for QPTIFF, which defers to TIFF's elements; NDPI's, VSI's (its
  IFDs and ETS files) and IMS's own, which define theirs; MRC's for MRC datasets, a second layout
  over MRC's elements; in a store, a grafted file's format, or the store's own for the arrays it
  describes itself, not by graft. A given fill's place holds the element's bytes themselves
  ([§2.4](../../spec/stored-array.md#24-sparse-grids-and-the-fill-value)), which no format reads. `Param`'s and
  `CodecEntry`'s docs in `array.rs` and `Source`'s in `stored.py` change with it.
- **[§2.5](../../spec/stored-array.md#25-the-json-form) and `stored-array.json`.** They add
  `undescribed`, which marks a source that kept no descriptions at all (an array that falls back
  alone does not set it), present in every IR as that section's members are: in a file IR `true` or
  `false`; in a store IR a list of object keys, empty where nothing is marked, holding the key of
  each grafted file marked `true`, or whose descriptions the graft's fallback dropped whole (a file
  of a format not described yet is not listed), and, where a store parser describes its own objects'
  arrays itself, not by graft (every one that does: VSI, NRRD, NIfTI pairs, safetensors' shards,
  SAFE's directory, GRIB) and keeps none, the key of every object whose arrays it describes.
- **[§3.1](../../spec/stored-array.md#31-chains).** "Configuration the source defines once … is a
  parameter given as a place" gains the cases where a value stands instead and the rule that an
  omitted card or tag whose default the format gives is an absent parameter ([§Parameters the source
  gives once](#parameters-the-source-gives-once)); "a block size" leaves its example of parameters
  only an encoder needs, since `fits_rice` and `h5_bitshuffle` decode by theirs; the sentence on
  what a codec sees changes as [§A codec sees the unit's shape](#a-codec-sees-the-units-shape) says;
  and "as a codec makes them … states in its entry the bytes it makes" cites the new 3.3.
- **[§1](../../spec/stored-array.md#1-stored-arrays) and
  [§3.2](../../spec/stored-array.md#32-the-list) on `source`.** "`source` is the general fallback: a
  source encoding refkv has no name for" widens to "or a named one whose output its entry cannot
  state for this array" (a paletted PNG or BMP tile, a RICE_1 image whose BYTEPIX disagrees), and
  the first section's mention of it likewise.
- **[§3.2](../../spec/stored-array.md#32-the-list).** "A name never covers two framings, unless a
  parameter of its entry chooses between them" gains the case of framings their standard tells apart
  by their first bytes ([§Codecs](#codecs)). Its last bullet moves to the format's document and its
  closing sentence gives way to step 0's list ([§Parameters the source gives
  once](#parameters-the-source-gives-once)). Its table, the `source` row included, is recast in
  [§Codecs](#codecs)' `name: kinds` notation with no Columns column, `source`'s `format` being the
  format the places section now names (`ndpi` for an NDPI IFD's, `vsi` for a `.vsi` IFD's or an ETS
  file's, `ims` for an IMS dataset's). The parameters bullet ("its parameters, which of them a unit
  may give as a column and the column's Arrow type") becomes each parameter's kinds (a value's type,
  `place`, a column's Arrow type), whether it is required, and its default where optional. A new
  subsection of [§3](../../spec/stored-array.md#3-codecs), 3.3 Codecs that make elements, holds the
  rules the codec tables defer to ("as step 0 says"): the codec contract's first paragraph ([§A
  codec sees the unit's shape](#a-codec-sees-the-units-shape): an image codec's frame, and a stream
  that does not match its entry or the unit's shape being an error), [§Codec-made
  elements](#codec-made-elements) (containers, interleaving, upsampling, the decoders' orders,
  paletted streams, what a decoding leaves out, stated values, the first unit's markers as
  declarations, the frame rules) and [§`lsb_first`](#lsb_first), so that every entry's decoding is
  in the spec.
- **[§4.1](../../spec/stored-array.md#41-the-arrow-schema).** The `ranges` row reads "where no
  element holds the unit's bytes in one span" and drops its bracketed "(a unit in part of an element
  is `element` and `range`)", which rule 3's fragments contradict.
- **[§5](../../spec/stored-array.md#5-checks).**
  [§5.1](../../spec/stored-array.md#51-each-description)'s Chains bullet gains the refusals of [§The
  codec list](#the-codec-list) (a value of the wrong type, a required parameter missing, a place
  where the entry lists no `place` kind). `undescribed` gains its invariants: a file IR marked
  `true` has no arrays, chains or rows; a store's list names its objects; no description's key and
  no row's `element` lies in a listed object's subtree, and no row's `ranges` names a listed object.
- **[§6](../../spec/stored-array.md#6-in-the-ir).** The graft bullet ("a graft that fails on it, or
  on the IR's room, adds nothing to the store") changes for the descriptions' limit only, the room
  failure staying a refusal; it, the Limits sentence ("The descriptions' limit, checked after the
  fit, still rejects the run") and the "Built at finish" order (which checks the descriptions' limit
  after the chain table is pruned) give way to the fallback below, which prunes the table again
  after it. "the list allows few columns (none yet)" names `fits_quantize`'s. `Ir::arrays`, which
  does not exist, becomes `Stored.arrays`, in the order `Stored::sort_arrays` gives a file IR and a
  store's own describe (a graft's arrays keep graft order), with `fit_map`'s doc in `array.rs`. The
  canonical-form sentence leaves `undescribed` out of the mirror too.
- **[§7](../../spec/stored-array.md#7-the-formats).** One heading per format, in the order of [§The
  formats](#the-formats), each holding a line that the format is not described yet, so that each
  format PR fills its own heading and none appends to the end of the file.
- **Conventions.** [§8.5](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#85-forms-and-recipes)'s derived-form members
  gain the prefix length, and [§8.8](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#88-canonical-form) changes as
  [§Gzipped files](#gzipped-files) says.

### A codec sees the unit's shape

A codec's decoding is given the unit's decoded shape (its grid unit, cut at the array's end under
`short`, whole under `full`) and the array's `item_bits` and `pad_from`, as Zarr gives a codec its
chunk's specification. These describe what the chain ends in. A codec other than the chain's first,
whose decoding makes bytes of another width (FITS's Rice), has that width as a parameter of its own.
A codec still never sees the unit's coordinates. An image codec's frame is the unit shape's last two
axes, or the two before the last where the last is a samples axis, which it is exactly where the
stream codes more than one component (or, for `webp`, where the samples axis has four, the fourth an
alpha the stream may leave out); leading axes of 1 (a frame's, a level's) are not the frame's.
Decoding a unit whose stream does not match its codec's entry or the unit's shape (a paletted PNG
under `png`, a frame whose blocks do not cover the unit's shape, another number of components than
the unit's length on the samples axis (1 where there is none, or where the grid cuts it at 1, as
under a planar layout), samples of another size than `item_bits`, a frame that declares more rows or
columns than the unit (under `jpeg2k`'s `main_header`, the frame being the tile `Isot` names, sized
from SIZ's tile grid and cut at the image's edge), under `jpeg`'s `components` a JFIF or Adobe
segment or component ids other than its `jfif`, `adobe` and `components` name, or one where they
name none, and a JPEG 2000 or JPEG XL stream whose components differ from one another in sampling,
precision or signedness) is an error, never a different result, so that a file the parser sampled
only in part cannot be decoded silently into other bytes.

[§3.1](../../spec/stored-array.md#31-chains)'s sentence "a codec sees only a unit's bytes and
parameters, never its coordinates, so a parameter that depends on the unit's position is a column
its parser computes" becomes: a codec sees a unit's bytes, its parameters, and its decoded shape
with the array's `item_bits` and `pad_from`, never its coordinates, so a parameter that depends on
the unit's position other than through its shape is a column. TIFF's LZW and CCITT, EER, the image
codecs' frame sizes and DICOM's RLE need the decoded size, and a short last strip's differs from the
others'; without this rule each would be a column, and a TIFF row would pass the map limit's
guarantee of three entries.

### Parameters the source gives once

A parameter is a value or a place, as [§2.2](../../spec/stored-array.md#22-places-and-parameters)
allows, and configuration the source gives once is a place
([§3.1](../../spec/stored-array.md#31-chains)). A codec's entry gives the parameter's meaning and
type; how a place's bytes make it is the format's, since one codec's configuration is spelled
differently in each source (HDF5's filter client data, a FITS card, an NRRD line, a TIFF tag). So
[§3.2](../../spec/stored-array.md#32-the-list)'s last bullet ("for a parameter given as a place, how
the parameter is made from those bytes") moves from the codec's entry to the format's document, and
its closing sentence ("Each format adds its codecs to the list as it describes its arrays") gives
way to step 0's list. The format's document says it for every place it gives as a parameter. A value
stands where the format fixes it rather than the file (CZI's hi-lo split is a shuffle of two bytes,
always), or where it follows from the array's `item_bits` and the file has no field of its own for
it (`lsb_first`'s `bits`; FITS's unquantized GZIP_2 `shuffle`, whose `element_size` is |ZBITPIX| /
8); a parameter the file gives in a field of its own (BYTEPIX, HDF5's client data) is a place.
`source`'s `format`, `id` and `name`, which identify the encoding as a codec's name does, are
values. Where the file omits a card or tag whose default the format gives (FITS's BLOCKSIZE 32 and
BYTEPIX 4, EER's bit counts), the parameter is absent and the codec's entry gives the default, since
the IR holds no default the source does not write
([§1](../../spec/stored-array.md#1-stored-arrays)).

### Codec-made elements

A codec that makes elements rather than restoring stored bytes (the image codecs, GRIB's unpacking,
DICOM's RLE) states them in its entry. The image codecs make the samples their stream declares,
little-endian: an integer stream's in the smallest of 8, 16 or 32 bits that holds its precision (a
precision above 32 bits, which JPEG 2000 allows, gives the array no grid; a signed stream's samples
two's complement, sign-extended into the container), a float stream's at its
own width; interleaved, the components on the last axis, in their coded order, whatever the stream's
or the format's planar setting; with every component at full resolution. A transform that is part of
the codec's coding is undone (JPEG 2000's multiple component transform, JPEG-LS's color transform,
JPEG XR's internal color formats, WebP's YUV, JPEG XL's XYB, each to the components its stream
declares); a colorspace a 10918-1 stream only signals stays (its YCbCr, under JFIF or an Adobe
marker). Upsampling and the decoders' own orders are fixed as the decoders the checkers use
(imagecodecs, and Pillow for pydicom's JPEG) make them, since other decoders differ and the checks
compare bytes:
- a 10918-1 stream's subsampled components are upsampled by libjpeg's "fancy" filters (h2v1,
  h2v2 and h1v2) after the integer IDCT (JDCT_ISLOW), as libjpeg-turbo 2.0 and later do by default,
  which the checkers need;
- BMP and JPEG XR make their samples in the order the stream stores or declares them (BMP's B, G, R;
  a JPEG XR BGR pixel format's B, G, R), the helper reversing imagecodecs' R, G, B; BMP's rows top
  first, since a BMP's raster is defined top row first, its bottom-up storage being part of its
  coding, as a JPEG's raster order is apart from its MCUs; a 32-bit BMP keeps its fourth sample
  where its alpha mask is set and drops the unused byte where it is not.

A `source` array keeps its shape and `item_bits` as the source codes its elements; where no single
`item_bits` or samples axis can be stated, it has no grid instead, as a TIFF of mixed
BitsPerSample has none ([§2](../../spec/stored-array.md#2-the-description) allows `item_bits` to be
absent only without a grid).

A paletted PNG or BMP tile carries its palette (PNG's PLTE, BMP's color table) in its own bytes,
where no place names it and tiles may differ, so its array's chain is `source` (the general
fallback), its elements the indices, one sample, unlike a TIFF's ColorMap, one place its
description names.

A codec's decoding may leave information its stream codes unexpressed only where the unit's bytes
keep it, and its entry names what is left out: EER's sub-pixel positions, LERC's validity mask,
JPEG's chroma at its coded resolution. A profile that wants it decodes the unit with its own
decoder.

A JPEG 2000 codestream whose components are sampled differently is the exception: OpenJPEG takes it
for sYCC and converts it to RGB, a color conversion with no option to leave it, and its components
at their coded sizes make no one array, so its array has no grid. So does an image codestream whose
components differ in precision or signedness, since one array has one `item_bits`: JPEG 2000's,
which the parser reads in its SIZ; JPEG XL's extra channels, which TIFF's BitsPerSample then shows
as mixed. A stream whose header the parser does not read takes `item_bits` from the format's tags:
JPEG XL the container of 8, 16 or 32 bits that holds BitsPerSample (a float's own width), the
precision a declaration, as for `jpeg`; LERC BitsPerSample and SampleFormat, the blob's own type.
One that differs is a decoding error, which the checker catches.

A codec may give a stated value at a point its stream codes no value for (LERC's zero at a masked
pixel, WebP's opaque alpha where the stream has none) only where the stream's own mask, flag or code
for that point stays in the unit's bytes, so that nothing is lost and a profile can tell the point
apart. Values the stream codes elsewhere (GRIB's bitmap, in section 6) are not filled in.

A decoder that does otherwise makes other bytes. The array's `item_bits` is the samples' size, and
the precision the source declares (BitsPerSample 12) is a declaration. A profile converts colors
from the declarations when it presents them. For every array in `jpeg`, the parser names the array's
first unit's (for VSI's levels, which share one chain per ETS file, level 0's first tile's in the
tile directory's order, or, where level 0 stores none, the first stored tile's) JFIF and Adobe
segments (one, both, or none) and its frame header (SOF), whose component ids say RGB or YCbCr where
no marker does, as declarations, ranges of the stream the first unit decodes from (the unit itself,
or its `header` or `tables` place where the segment sits there), by step 0's segment scanner, beside
the format's own color space where it declares one (TIFF's Photometric, DICOM's Photometric
Interpretation), so that a profile sees where they disagree; where the format declares none refkv
can read (CZI's JPEG tiles; VSI's, whose ETS `colorspace` field is a declaration of unknown
meaning), they are what the profile reads. An array of more than one unit whose format declares no
color space (VSI's) also gives its `jpeg` those places as `jfif` and `adobe` (each absent where the
first unit has none) and its SOF's component ids as `components`, so that a later unit whose
segments or component ids differ fails to decode rather than showing other colors; a CZI subblock,
one unit, needs no such check, and its chain stays shared by every subblock of its encoding. In the
same way, where an image codec's stream itself says its samples' sign (JPEG 2000's SIZ), the parser
names the first unit's such header as a declaration, beside the format's own (TIFF's SampleFormat,
DICOM's Pixel Representation), so that a profile sees where they disagree.

An image codec decodes its frame at the unit's shape. A frame matches the unit where its header
declares exactly the unit's shape; a baseline frame whose every scan is interleaved, or which has
one component at 1×1 sampling (whose MCU is then one 8×8 block), may also declare fewer rows or
columns within the same MCU rows and columns (NDPI's frame a row short), decoding at the unit's
shape reading the rows its data holds. These rules are for a stream's own SOF; under `jpeg`'s
`header`, whose SOF declares the whole strip and not the restart interval that is the unit, the
unit's shape takes the place of the header's size, once the header is checked to be baseline with
one interleaved scan whose MCU and restart interval give the unit's shape. Any other frame (one that
declares more, which would be cropped, or a progressive or non-interleaved one of another size,
whose scans' block counts follow the declared size) is a decoding error.

The format sets its grid so that each unit's shape is its frame's. A frame is a coded image size a
parser reads, with its component count: a JPEG SOF, a JPEG 2000 SIZ (under `main_header`, the tile
`Isot` names, as above), a JPEG XR header, a PNG or BMP header. A parser reads the frame of every
`jpeg`, `jpeg2k`, `jpegxr`, `png` and `bmp` array's first unit (for the declarations above; the
first stored unit in unit order, its index the k below, none where no unit is stored, the array then
having no rows) and of a strip image's last strip where it is stored; `jpeg`'s `header` SOF, which
declares the whole strip, is not one, and `jpegls`, `jpegxl`, `webp`, `lerc` and `eer` frames are
not read and follow the tags (DICOM's refusal of a JPEG-LS frame whose size is not Rows by Columns
stays; its lossless JPEG frames, whose SOFs it already reads (today without comparing their size),
all pass through the frame-fit function: a larger frame grows Rows or Columns to its size, and a
smaller one, or frames that differ from each other, give no grid). Step 0's frame-fit function takes
them with, on each axis, the extent E (computed first, from the format), the unit's declared length
D (RowsPerStrip, an absent one being its default 2^32 − 1, as a JPEG NDPI level's is; TileLength and
TileWidth; the image width for a strip; Rows and Columns for a DICOM frame; VSI's tile size), the
format's edge, and each frame's unit index k, whose cut length is c = min(D, E − k·D). The
smaller-frame allowance above is JPEG's alone, and also needs the unit's shape to fit a SOF (at most
65535, as NDPI's `Frame::covers` checks today); the scanner gives what it needs. On each axis:
- of one unit (E ≤ D): a frame equal to D gives `Each(D)`, asking for `full` where D does not
  divide E (a single strip under a RowsPerStrip above ImageLength, its frame holding all of it); any
  other frame at least c makes the extent and the unit the frame's size, so that `Each(n)` equals
  the extent under either edge, the format's size a declaration, and rule 7's shape check expects
  the reference reader's shape grown to it (a tiled TIFF of ImageLength 100 and TileLength 256 is,
  with a 128-row frame, 128 rows of one tile, and with a 100-row frame `Each(100)`); a frame below c
  that fits c by the allowance gives `Each(E)`; any other, no grid;
- of several units: a frame of a unit before the last, or of the last where D divides E, must equal
  D or fit it by the allowance; the last unit's frame otherwise asks for `full` where it equals D (a
  TIFF whose last JPEG strip holds a frame of the full RowsPerStrip) and for `short` where it equals
  c or fits c by the allowance (a 6-row last strip under RowsPerStrip 64 over 70 rows); any other
  frame, no grid, the format's size and the frame declarations. A frame whose component count is not
  the unit's length on the samples axis (1 where there is none, or where the grid cuts it at 1, as
  under a planar layout: a planar JPEG 2000 TIFF's one-component codestreams keep their grid,
  `rgb_planar_jpeg2000_bigtiff_be.ome.tif` among TIFF's tests) gives no grid, as does a pair of
  frames on an axis of one unit that give different sizes. Across axes and frames, no grid wins, and
  the grid's edge is what the frames ask for, the format's where none asks, and no grid where they
  ask for both. A unit read for its frame that has no SOI, or no SOF before its first SOS, and an
  extent of 0 (a `.vsi` macro IFD's ImageWidth 0) also give no grid. Units whose frame the parser
  does not read follow the tags, and one whose frame differs is caught by the checker, not the
  parser. CZI, whose subblock is one unit, takes the frame's size whether larger or smaller, as its
  document says. Where a smaller frame decodes at the unit's shape, its last declared rows or
  columns decode as the larger frame's do, which under subsampling can differ from a decode at the
  frame's own size (fancy upsampling reads the padded chroma row or column), so the checks compare
  against the decode with the SOF set.

### `lsb_first`

`lsb_first` (parameter `bits`, 1 to 7) takes items of `bits` bits packed least significant bit
first: bit k of the unit is bit k mod 8, counted from the least significant, of byte ⌊k/8⌋, and an
item's first bit is its least significant. Decoding packs them most significant bit first, as
[§3.1](../../spec/stored-array.md#31-chains) packs elements, and a given fill packs as decoded.
Under `pad_from`, a row's padding follows its last item to the next byte, and the codec, given
`pad_from`, keeps it there. `lsb_first(1)` is a plain reversal of each byte's bits, which needs
neither the shape nor `pad_from`, so it is valid anywhere in a chain and would also be TIFF's
FillOrder 2, decoded first on the compressed bytes, which TIFF refuses today for the compressions
libtiff reverses; the note's `bit_reverse` is not added. DICOM's 1-bit data, MRC's mode 101 and
safetensors' F4 and F6 use it.

### Naming a unit's bytes

Step 0 adds to `array.rs` one function that names a unit's bytes, or any place a parser cached (a
declaration, a codec parameter, a fill), in the finished IR as rule 3 says (a run member's element
with `member`; an alias's target, alone or with a moved `range`; the nearest enclosing element with
a `range`; `ranges` where no element encloses the bytes or they lie in more than one span; or none
inside a derived space where no element encloses them in one span, the array then having no grid),
with its tests, so that no format writes it. A place has one span, so a cached place whose bytes lie
in several spans, or in a derived space no single element covers in one span, cannot be named as
one: as a declaration, its spans are listed in order as several places; as a codec parameter, its
array has no grid; as a given fill, the fill is `undefined` and its spans are declarations.
`Ir::fold` frees a folded member's ids during parsing, so a parser records a unit in a run as (run
root, j, member 0's element) when its fold succeeds, never the id its emitter returned.
`check::finish` records each run it unfolds (the run's root, the first id of its copies, and the
member's size), which the IR does not keep today, so that the function finds member j's copy of an
element a parser cached as (root, j, element); a test has finish unfold a run that a description
names. An alias the parser made itself (`Ir::alias`, which has no extent of its own) is named by its
target's elements. Where it stands for part of an array's storage (a TIFF IFD's strips shared with
another IFD's), the array it belongs to is still an array, whose rows name the target's units. Where
it stands for a whole declaring structure (a pointer IFD that repeats another, a CZI subblock a
second directory entry names), there is one array, the target's, and the bytes only the duplicate
has are a declaration of it: for TIFF, the pointer-tag entry in the parent IFD that led to it again
(SubIFDs, Exif, GPS, Interoperability, GlobalParameters or a private tag of IFD type), since both
names lead to one IFD; for CZI, the second `directory/entries/<i>`.

### The test helper

`python/tests/ir/chains.py` decodes a unit through a chain, codec by codec, given the unit's bytes,
its parameters, and the unit's shape with the array's `item_bits` and `pad_from`, as the codec
contract gives them. HDF5's one-chunk file also takes the array's declarations, as a test-only input
to rebuild the container, never one the codec has; the helper then asserts that what it built agrees
with the parameters, so that a decoder using only the parameters makes the same bytes. A place's
bytes become the parameter's value through a reader each format registers by (format, codec,
parameter), so that the shared decoders take values only and no format edits them. Step 0 writes its
frame, a registry that finds a codec's decoder by its name in a module of its own, every compressor
of [§Codecs](#codecs) (`tiff_lzw` among them), `shuffle`, `lsb_first`, and the image codecs several
formats use (`jpeg` with every parameter of its entry, `tables`, `header`, `jfif`, `adobe`,
`components` with the comparison they ask for; `jpeg2k` with `main_header`; `jpegxr`), so that no
format PR writes a shared codec's decoding; each format PR adds, in its own module, the codecs only
it uses, and edits no shared file. How the helper decodes where imagecodecs lacks a codec, in step
0's modules or a format's:
- `png` of gray under 8 bits: imagecodecs' samples, which come scaled to 8 bits, divided back by
  255 / (2^b − 1);
- `bmp` otherwise: imagecodecs, its first three samples reversed to the stored B, G, R, alpha kept
  last;
- `jpegxr`: imagecodecs, which gives R, G, B (and A) for an RGB and a BGR pixel format alike, its
  first three samples reversed, alpha kept last, for a BGR or BGRA pixel format and kept for the
  others;
- `skip`, `fits_quantize`, `lsb_first` and `h5_fletcher32` (HDF5's Fletcher-32 checked over the
  bytes before the checksum, which is then dropped): in Python;
- `ccitt_t6`: imagecodecs' `ccittfax4_decode`, which makes a byte per pixel, packed into rows of
  bits by the helper;
- `h5_nbit` and `h5_scaleoffset`: the unit written as the one chunk of an HDF5 file with the
  source dataset's layout, datatype and fill value, the filter set from the place's client data, by
  `write_direct_chunk`, and read back by h5py; since HDF5 rebuilds N-bit's client data, and
  scale-offset's type fields, from the dataset's datatype, the helper reads the stored client data
  back (`get_filter`) and asserts it equals the place's;
- `h5_bitshuffle` under LZ4 or zstd: its 12-byte header parsed, each block decompressed and
  unshuffled by imagecodecs;
- `h5_szip`: imagecodecs' `szip_decode` alone, since the installed HDF5 has no szip filter, on a
  crafted fixture written by `szip_encode` through `write_direct_chunk`, the filter marked optional
  and its client data written as HDF5 would;
- `grib_unpack`: a message reassembled from section 5 and the unit, with sections 0, 1, 3 (a grid of
  the unit's points, template 3.0, which unpacking does not read), 4, 6 (indicator 255, since a
  bitmapped field's array is its coded values) and 8 made up for the reassembly, decoded by eccodes,
  with its `missingValue` set to section 5's primary substitute under missing-value management 1;
  management 2, whose two substitutes eccodes merges, decoded in Python, as PNG packing is; PNG
  packing, on which eccodes aborts for 1, 2 and 4 bits, decoded in Python (`png_decode` of section
  7, whose samples of b bits come scaled to 8 and are divided back by 255 / (2^b − 1), then the
  arithmetic of [grib §3.4](../../formats/grib/spec.md#34-the-codec-refkvgrib));
- `jpeg`: the stream's SOF read first and compared with the unit, raising where the frame does not
  match it as step 0 says; the SOF set to the unit's shape only in the case that allows a smaller
  frame (a baseline frame, interleaved or of one component at 1×1 sampling, fewer rows or columns
  within the same MCU rows and columns), so that it decodes at the unit; with `header`, the header
  checked as step 0 says and its SOF's size set to the unit's, the interval and an EOI spliced into
  one stream;
- `jpeg2k` with `main_header`: the main header, the tile-parts and an EOC spliced, decoded by
  OpenJPEG through imagecodecs, and the tile cropped from the image.

### The codec list

Each entry of [§Codecs](#codecs) joins [§3.2](../../spec/stored-array.md#32-the-list) and the
IR's list in `array.rs` in the first format PR that uses it. Where two format PRs open at once
need the same new entry, a small PR of its own adds it, and both follow that PR. `array.rs`'s `ParamEntry` gains each parameter's kinds (a value of a JSON
type, a place, a column of an Arrow type) and whether it is required. The chain check tests each
`Param::Value` against its type; `StoredArray::check` tests that each required parameter of a
chain's codec is given in the codec or listed among the description's unit parameters for that
chain. A place is refused where its parameter's entry lists no `place` kind, and otherwise checked
as a place, its bytes being the format's to read.

### The descriptions' limit falls back too

An array whose description would pass the descriptions' limit falls back as one does at the map's
limit: it loses its chains, unit parameters and grid, keeping the rest (its key, shape, `axes`,
`item_bits`, `pad_from`, fill and declarations), and later arrays are still tried; where every
fallen-back description together still passes it, the source keeps none. It takes two passes, after
the map's fit. First every array is charged its fallen-back cost; where that total passes the limit,
the source keeps no descriptions at all, rather than being refused, and is marked `undescribed`, a
member of the IR and of its JSON form beside `arrays` and `chains`, carried for each file through a
graft. A graft runs the same two passes, after its map fit, against the store's remaining room
(`plan_graft` today only weighs and fails): the grafted file's arrays fall back as they would at
describe, and where even their fallen-back costs do not fit, the file joins the store with no
descriptions and its key is recorded in the store's `undescribed` list. Every plan PR falls back to
the source's bytes, and never refuses, where it sees the mark, so that such a source is never read
as one with no arrays and is never refused for its size. Then, in `Stored.arrays` order
(`Stored::sort_arrays`), each array keeps its full description (its chains, unit parameters and
grid, and the chains it is the first remaining description to name) while the remainder allows, and
falls back otherwise; an array that fell back at the map's limit stays fallen back; a fallen-back
array's rows, columns and chains are dropped and the chain table pruned again, so a later array that
names a chain it shared pays for it. So a source such as a GRIB file of many small fields over a
shared section 3 is not refused for its descriptions, nor is one whose fallen-back descriptions
still pass the limit (HDF5 headers sharing rank-32 dataspaces), which keeps none; rule 8's PRs name
the arrays that fall back and any source that keeps no descriptions.

## Codecs

A name follows [§3.2](../../spec/stored-array.md#32-the-list): it states the byte format its
decoding takes, its framing included, and covers two framings only where a parameter chooses. This
list supersedes the sketch in [ir-array-model.md](ir-array-model.md#codecs). Each parameter is given
as `name: kinds`, where a kind is a value's JSON type (`int`, `str`, `bool`, `float`, `int[]`, or
`any`), `place`, or `column` with its Arrow type; a parameter is required unless marked optional.
Configuration the source gives once may be a value only where step 0 allows one, so a parameter that
every user reads from a field of the file has the kind `place` alone, and the chain check enforces
the rule. A name also covers two framings where their standard tells them apart by their first bytes
(JPEG XL's codestream and container); step 0 adds that to
[§3.2](../../spec/stored-array.md#32-the-list)'s rule.

`source`, already in the list, takes `format`: `str`; `id`: `int`, `str`; `name` (optional): `str`;
`parameters` (optional): `any`, `place`.

**Compression and framing**

| Codec | Takes | Parameters | Used by |
| --- | --- | --- | --- |
| `zlib` | RFC 1950, with its header and Adler-32 | | TIFF (compressions 8 and 32946), HDF5 (deflate), ND2, LERC's deflate |
| `gzip` | RFC 1952, one or more members | | FITS (GZIP_1), NRRD |
| `zstd` | Zstandard frames (RFC 8878), one or more | | TIFF, HDF5 (32015), CZI, LERC's zstd |
| `xz` | the .xz container | | TIFF |
| `bzip2` | the .bz2 stream | | HDF5 (307) |
| `lzf` | LZF with no header | | HDF5 (32000) |
| `blosc` | Blosc's own frame | | HDF5 (32001) |
| `h5_lz4` | HDF5's LZ4 block layout | | HDF5 (32004) |
| `h5_szip` | a 4-byte length, then the AEC stream | `options`, `pixels_per_block`, `bits_per_pixel`, `pixels_per_scanline`: each `place` | HDF5 (4) |
| `h5_bitshuffle` | HDF5's bitshuffle blocks: bare, or under LZ4 or zstd each chunk starting with a 12-byte big-endian header of its decoded length (8 bytes) and its block size in bytes (4 bytes), which then governs | `element_size`: `place`; `block_size` (optional, 0; bare chunks only, in elements; 0 or absent meaning bitshuffle's default for `element_size`): `place`; `compression` (optional, `none`; `none`, `lz4` or `zstd`): `place` | HDF5 (32008) |
| `tiff_lzw` | TIFF's LZW, codes most significant bit first | | TIFF, CZI |
| `packbits` | PackBits runs | | TIFF |
| `ccitt_t6` | ITU-T T.6 data; decoding makes 1-bit rows, most significant bit first, each padded to a byte (`item_bits` 1, `pad_from` at the row), a black run 1 and a white run 0 whatever Photometric says, which stays a declaration | | TIFF (4) |
| `fits_rice` | FITS's Rice blocks; decoding makes big-endian integers of `byte_pix` bytes | `block_size` (optional, 32): `place`; `byte_pix` (optional, 4): `place` | FITS (RICE_1) |
| `skip` | the elements after `length` bytes | `length`: `place` | NRRD's `byte skip` |

**Transforms**

| Codec | Decoding | Parameters | Used by |
| --- | --- | --- | --- |
| `shuffle` | ungroups bytes by their position in elements of `element_size` | `element_size`: `int`, `place` | HDF5 (2), FITS's GZIP_2, CZI's hi-lo |
| `h5_fletcher32` | checks and drops HDF5's appended checksum | | HDF5 (3) |
| `h5_nbit` | HDF5's N-bit unpacking | `parameters` (the filter's client data, which describes the element's packed fields): `place` | HDF5 (5) |
| `h5_scaleoffset` | HDF5's scale-offset decoding | `parameters` (the filter's client data): `place` | HDF5 (6) |
| `tiff_predictor` | undoes horizontal (2) or floating-point (3) differencing along each row | `predictor`: `place`; `planar_configuration` (optional, 1): `place`; `byte_order` (little or big, read from its place): `place` | TIFF |
| `fits_quantize` | makes big-endian floats of `item_bits` from big-endian 4-byte integers | `method` (optional, NO_DITHER; ZQUANTIZ's name): `place`; `scale`, `zero`: `place`, `column` Float64; `seed` (optional, given only under a subtractive dither; the tile's 0-based index plus ZDITHER0, the codec entering the random table at (`seed` − 1) mod 10000): `column` Int64; `zblank` (optional): `place`, `column` Int64 | FITS |
| `lsb_first` | as step 0 | `bits`: `int` | DICOM, MRC, safetensors |

**Codecs that make elements**, as step 0 says unless the entry says otherwise

| Codec | Takes | Parameters | Used by |
| --- | --- | --- | --- |
| `jpeg` | an ISO 10918-1 stream, any process | `tables` (optional; an abbreviated table stream, TIFF's tag 347): `place`; `jfif`, `adobe` (optional; the first unit's JFIF and Adobe segments, where it has them; VSI): `place`; `components` (optional; the first unit's SOF component ids; VSI; where given, every unit's JFIF and Adobe segments and component ids must equal `jfif`, `adobe` and `components`, or be absent where they are): `place`; `header` (optional; the stream up to its first scan, the unit being one restart interval's entropy-coded segment, its RSTn marker excluded, decoded as after a restart, the unit's shape taking the place of the header SOF's size; NDPI): `place` | TIFF, NDPI, VSI, DICOM, CZI |
| `jpegls` | an ISO 14495-1 stream | | DICOM |
| `jpeg2k` | an ISO 15444-1 codestream (15444-15's high throughput included), not a JP2 file | `main_header` (optional; the unit is then one tile's tile-parts, with their SOT): `place` | TIFF, VSI, DICOM, SAFE |
| `jpegxr` | a JPEG XR file in its T.832 container (starting `II BC 01`); decoding makes the samples in its pixel format's order | | NDPI, CZI |
| `jpegxl` | an ISO 18181-1 codestream or its 18181-2 container, which their first bytes tell apart | | TIFF |
| `webp` | a WebP file; decoding makes an alpha sample, opaque where the stream leaves it out, where the unit's samples axis has four | | TIFF |
| `png` | a PNG file; gray of 1, 2 or 4 bits decodes to its stored values, not scaled to 8 (a paletted one is `source`) | | VSI |
| `bmp` | a BMP file; decoding makes B, G, R as stored, top row first, and a 32-bit one its fourth sample only where its alpha mask is set (a paletted one is `source`) | | VSI |
| `lerc` | a LERC2 blob | | TIFF, in `[lerc, zlib]` or `[lerc, zstd]` as LercParameters say |
| `eer` | EER's run-length bits; decoding makes one byte per pixel at the declared resolution, 1 where an event lands, else 0, the sub-pixel position bits staying in the unit's bytes for a profile that wants super-resolution | `skip_bits` (optional, 7), `horizontal_bits` (optional, 2), `vertical_bits` (optional, 2): `int`, `place`; values where the compression fixes them (65000's and 65001's) | TIFF (65000 to 65002) |
| `dicom_rle` | DICOM's RLE segments, byte planes most significant first | | DICOM |
| `grib_unpack` | a GRIB field's section 7 | `packing` (section 5): `place` | GRIB |

- `jpeg2k` with `main_header` decodes the main header as stored with the unit's tile-parts and
  makes the tile their SOT's `Isot` names, alone, at the place the file puts it; the tile's
  partition, precincts and code-blocks stay the file's.
- `lerc` makes the blob's own data type, little-endian. A blob's validity mask is not made: a
  masked pixel's bytes are zero, and the mask stays in the unit's bytes for a profile to read;
  TIFF's document names it there.
- `dicom_rle` rebuilds each sample from its byte planes, so it makes planar samples of Bits
  Allocated / 8 bytes, little-endian.
- `grib_unpack` makes 64-bit floats, little-endian, by step 2's unpacking of [grib
  §3.4](../../formats/grib/spec.md#34-the-codec-refkvgrib) (its float operations included), the values
  section 7 codes, in their stored order, with no reordering: alternate rows reversed under bit 0x10
  stay reversed, and the scanning mode is a declaration for the plan. For a field with no bitmap,
  those are every point, the array's storage order: columns first (bit 0x20) is shape `[Ni, Nj]`
  with no `axes`, and `axes` `[1, 0]` mark the rows-first case, since section 3 lists Ni first. A
  field with a bitmap codes only the points it does not mask, so its array is those values
  ([§GRIB](#grib)); placing them on the grid, and the value a masked point shows, is the plan's.
  Complex packing's missing values (templates 5.2 and 5.3, octet 23 not 0) come out as section 5's
  own primary and secondary substitutes, converted exactly to float64; the NaN that
  [grib §3.4](../../formats/grib/spec.md#34-the-codec-refkvgrib) gives them, like a masked point's,
  is the plan's output.

`source` stays the fallback: old-style JPEG, a compression or filter refkv has no name for, and a
named one whose output its entry cannot state for the array (a paletted PNG or BMP tile, a RICE_1
image whose BYTEPIX disagrees, a TIFF JPEG 2000 tile without SOC and SIZ), the whole chain then
`[source]`, with the source's number for it (a GRIB packing refkv does not unpack has no grid
instead, its elements' size unknown).

## The formats

Each section settles what is not obvious; the format's PR specifies the rest in its
[§7](../../spec/stored-array.md#7-the-formats) paragraph and its document, by rule 9, and its own
review checks them. Where a section is silent, an array is one unit, its data element, in an empty
chain, under `short`; `item_bits` is the size its header declares for an element; its fill is
`undefined`; and its declarations are the header's fields that give its shape and element. Sizes are
rough lines of Rust, spec and tests together.

### TIFF and QPTIFF

Large (about 1,500 lines).
- **Arrays.** One per IFD with an image (`ifds/<i>`, SubIFDs, pointer IFDs), thumbnails and
  labels included, keyed by the IFD's struct. OME planes and levels are assembly: the facts keep
  them. Each file of an OME-TIFF set describes its own IFDs, and `tiff_set` renumbers them on
  graft.
- **Shape**, as [ir-array-model.md](ir-array-model.md#what-an-array-is) says: `[H, W, S]` chunky,
  `[S, H, W]` planar, `[H, W]` for one sample, with `axes` by rule 9, since the tags give W before
  H. `item_bits` is BitsPerSample, or what a codec makes (for `jpegxl` and `lerc`, whose headers the
  parser does not read, from BitsPerSample and SampleFormat as step 0 says);
  a size not a multiple of 8 takes `pad_from` at the row (1 for `[H, W]` and chunky, 2 for
  planar).
- **Grid.** Tiles `[Each(TL), Each(TW)]` for one sample, chunky `[Each(TL), Each(TW), Each(S)]`,
  planar `[Each(1), Each(TL), Each(TW)]`, under `full`; strips the same with `Each(min(RPS, H))` and
  W whole, under `short`, but `Each(RPS)` under `full` where the last JPEG strip's frame is full
  size (step 0). Units are the `tiles/<j>` and `strips/<j>` elements; one of count 0 has no
  row, and one outside the file leaves the array no grid, so that a truncated file does not read as
  sparse.
- **JPEG rows.** A JPEG tile whose recipe splices tables or a marker in names the raw stream as the
  element with a `range` of its whole extent; one whose recipe is the identity names the element
  alone. TIFF's plan PR replaces the prefix.
- **Chains.** `[compression]`, with `tiff_predictor` before it for the compressions that take a
  predictor (not the image codecs: JPEG 2000 is accepted with a Predictor its streams do not use).
  FillOrder 2 stays refused for the compressions libtiff reverses; the PR that lifts that adds
  `lsb_first(1)`. A JPEG 2000 tile that does not begin with a codestream's SOC and SIZ (`FF 4F FF
  51`) makes its array's chain `source`.
- **Fallbacks.** No grid for mixed BitsPerSample, YCbCr subsampling outside JPEG, and a tile count
  that does not match the image.
- **Declarations.** Tags 256, 257, 258, 259, 262, 266, 277, 278, 284, 317, 320, 322, 323, 338, 339,
  347, 529, 530 and 532, LercParameters, and `header/byte_order`.
- **Checker.** tifffile per page for `shaped`, `chunks`, `dataoffsets` and `databytecounts`, and
  imagecodecs with no color conversion for each unit's decoding.
- **IFD describer.** Written over its inputs rather than `tiff.rs`'s IFD type, so that VSI's PR
  calls it for the `.vsi`'s IFDs and NDPI's wraps it in `ndpi.rs`, neither editing it: each tag's
  value and its places (a list, for NDPI's `high` words), the format's name for `source`, the byte
  order's place (TIFF's `header/byte_order`, VSI's `header` with a range), each unit's element as
  rule 3 names it, and a struct of what the caller read for it (the last strip's frame, its SOF or
  SIZ; the first unit's JFIF, Adobe and SOF places; the first unit's SOC and SIZ, a tile's or a
  strip's), the reads left to the caller. The NDPI variant of `tiff.rs` has no descriptions (and is
  not marked `undescribed`) until NDPI's PR, so that this PR changes no NDPI fixture's reads.
- **QPTIFF** is parsed as TIFF and comes with this PR, tested on its accepted fixtures.

### NDPI

Medium, after TIFF, whose IFD describer it wraps in `ndpi.rs` for McuStarts units and JPEG XR
IFDs, describing the NDPI variant TIFF's PR leaves without descriptions.
- **Units.** With McuStarts, each restart interval is a unit, a range of the strip element, on
  `[Each(mh), Each(R·mw), Each(3)]`, `full`, as tifffile reads NDPI, in `[jpeg(header)]`. Without
  them, an IFD of one strip is that strip, in `[jpeg]`: a frame no larger than the IFD's size where
  it covers the IFD's MCU rows and columns within 65535 (the parser's `Frame::covers`) and the strip
  is one interleaved scan or of one component at 1×1 sampling, else no grid; a larger frame as step
  0 says, the extent growing to it (`edge_ndpi_frames.ndpi`'s IFD 2, 20 columns over 18). An IFD of
  several strips without McuStarts follows TIFF's strip rules and step 0's frame table, so
  `ndpi_pointers.ndpi`'s macro has no grid on two counts: its first strip's frame declares the
  whole 16-row image over RowsPerStrip 8, and its last strip, the second half of that one stream,
  has no SOI (one fallback test). A level's McuStarts whose count does not match the grid are
  refused, as today; a non-level IFD's description never refuses, so values the parser does not
  read today that are out of range or inconsistent (a McuStarts above 2^53, outside its strip, or
  miscounted) give that IFD's array no grid (`ndpi_unused_values.ndpi`, one fallback test).
- **JPEG XR IFDs** take `item_bits` and samples from the first stream's PixelFormat, whose range is
  a declaration. NDPI reads each JPEG XR IFD's first stream through `coding::jpegxr_header`, macro
  and map IFDs included, as it reads a level's today; one whose header is not found within
  `MAX_STREAM_READ` has no grid (one fallback test).
- **Checker.** tifffile, comparing McuStarts by hand: tifffile reads them only with tag 271, which
  the fixtures lack, and adding it would change their outputs; strips whose frame is not the IFD's
  size, on which tifffile raises, are checked by hand too, against the decode with the SOF set.

### VSI

Medium, after TIFF.
- **Arrays.** Each ETS file's levels, keyed by its `ets` element with the level as index, and the
  `.vsi`'s IFDs as TIFF's are, through the IFD describer TIFF's PR exposes (its inputs as TIFF's
  section gives them), `vsi/tiff.rs`, which reads IFDs with its own type, doing the reads it needs.
- **Shape.** `[d_k … d_2, h, w, S]` over the tile directory's coordinates (column, row, then the
  stack's others in coordinate order) less the level, which is the last under `use_pyramid` and is
  the index; a coordinate `c ≥ 2` has size `dimension_sizes[c]` below the ETS header's `dimensions`,
  else 1 (a header that lists none gives every such coordinate 1); S only above 1, the collapse to
  t, c and z being the profile's. The source's list (rule 9) is those coordinates in order, so
  `axes` puts `w` first, then `h`, then `d_2 … d_k`, then S. Level 0's `h` and `w` are the larger of
  its declared size, the stack's `width` and `height` from its tree's image boundary (as `ets_facts`
  reads them today; their place a declaration), and its stored tiles' extent (the largest tile
  coordinate plus one, times the tile size); a later level, which declares no size, has its tiles'
  extent. So every tile has a row. The frame the parser reads (level 0's first tile's, or the first
  stored tile's) goes through step 0's frame-fit function as unit 0 of every level, against each
  level's extent (level 0's the larger of the two above), since the file's encoder writes one tile
  size; a later tile whose frame differs is caught by the checker. Bio-Formats' halving
  rule, which crops the levels after 0, is the profile's, as IMS's crop to `ImageSize` is; the
  declared sizes are declarations.
- **Grid and chains.** `Each(1)` on each leading axis, then the tile and S, under `full`; one unit a
  tile, its `tiles/<k>` element; the chain the ETS header's compression names, one codec;
  `item_bits` the pixel type's sample size, or what the codec makes; S the header's `channels`.
  For PNG and BMP the parser reads the first tile's header (PNG's color type and bit depth, BMP's
  bit count and alpha mask), as TIFF reads its last JPEG strip's SOF, and gives the array `source`
  where that tile is paletted (a gray BMP among them, which always carries a color table; its
  elements then the indices, one sample, and no grid where
  `channels` is not 1) or cannot make `channels` samples (a 32-bit BMP with no alpha mask under
  four channels, no grid); the other tiles follow it, and one that differs is
  caught by the checker. For JPEG, one chain per ETS file serves every level, its `jfif`, `adobe`
  and `components` places and the `jpeg` declarations level 0's first tile's, so that the parser
  reads one tile per file; a later tile whose markers differ fails to decode, as step 0 says.
- **Fill.** Given, as a place in the `ets` header, when the background's samples are equal and the
  tiles are raw; otherwise `undefined`, with the header among the declarations.
- **Checker.** Bio-Formats for tile sizes, decoded tiles (minding BGR and the resolution level) and
  sizes: each level's extent is its tiles' extent (level 0's the larger of that and the declared
  size, or, at any level, the frame's where step 0 grows it), and Bio-Formats' size is at most it
  and, at level 0, the declared size, its tiles compared after cropping to that size. For JPEG
  tiles, which Bio-Formats converts to RGB, and JPEG 2000 tiles, which it rounds otherwise, the
  decoding is checked by imagecodecs with no color conversion instead. tifffile for the `.vsi`'s
  IFDs.

### HDF5, NWB and IMS

Large (about 2,500 lines), from the spike's branch, about 70% of which carries over.
- **Arrays.** Every visited object with a layout message, keyed by its `objects/<i>` struct, and
  each attribute, keyed by its own attribute message's element: one unit, its value's element, in an
  empty chain. A chunked dataset's grid is `Each(chunk)` under `full`, one row per index entry, its
  chain the filter pipeline; a chunk's `skips` are the low n bits (n the pipeline's filter count) of
  the mask the parser's `chunks()` returns, which is the chunk's own filter mask, with every
  filter's bit set for a partial edge chunk where the layout message's don't-filter-partial-chunks
  flag is set (`raw_edges`, since HDF5 records that in the layout and not in the chunk's mask);
  tested on `ims_latest_raw_edges.ims`, which IMS's generator already writes under
  `H5Pset_chunk_opts`. A compact or contiguous dataset is one unit.
- **Spike rework.** `shape: None` for the null dataspace; the codec names above; `source` with the
  filter's name; filter configuration as places in the filter message's client data, which HDF5's
  document says how to read; the spike's second filter parser folded into `parse_filters`; an
  implicit index whose chunk is its element's whole extent names the element alone.
- **The note's duties** ([ir-array-model.md](ir-array-model.md#order-of-work)): the fill value's
  states kept in a field only the description reads, `Dataset`'s fill and the output's
  `fill_value` unchanged until HDF5's plan PR; a shared fill message resolved through the
  shared-message heap, likewise for the description alone; a
  wrong-sized fill tested against the library, a longer one whose first bytes the library uses a
  `given` place over those bytes, any other `undefined` with the message among the declarations;
  chunks compared with `get_chunk_info_by_coord`, except an extensible array whose unlimited axis
  is not the first (`ims_latest_indexes.ims:/Indexes/ea_last`), where HDF5 2.0.0's call returns
  wrong offsets and the check compares against HDF5's own reads; listing stopped once an array's
  units alone pass the map's limit.
- **Crafted fixtures** for undefined, shared, old-style (message 0x04) and wrong-sized fills, and
  the bzip2, szip and N-bit filters. N-bit packs reduced-precision types; HDF5 2.0 refuses only
  those with unusually many unused bits, so the fixture uses a usual one (12 of 16 bits) and needs
  no relaxed integrity checks.
- **IMS** reads through HDF5 and comes with this PR: its stored shape is the padded dataspace.
- **Checker.** h5py.

### FITS

Medium-large (about 1,000 lines).
- **Arrays.** Keyed by `hdus/<i>/header`, the index each array's position among those its HDU
  declares, as [ir-array-model.md](ir-array-model.md#what-an-array-is) has it: an image or a
  compressed image's image, its table's rows and its heap (0, 1 and 2; its null pixel mask 3,
  once the parser reads one); a binary table's rows and heap (0 and 1, the heap described even when
  empty), an ASCII table's rows (0), which has no heap. An HDU of NAXIS 0 holds none.
- **Shape.** NAXISn…NAXIS1 (ZNAXIS for a compressed image) with `axes` reversed, as a Fortran-order
  `.npy`'s, of |BITPIX| (|ZBITPIX|) bits; rows `[NAXIS2]` of 8·NAXIS1 bits; heap `[H]` of 8. Fill
  `undefined`; BLANK, BSCALE and BZERO are declarations.
- **Units.** An image (`data`), a table's rows (`rows`; a compressed image's table, the value
  `table`) or a heap (`heap`) is one unit, its element, but a compressed image's heap, which
  `tile_cut` splits into `heap/<j>` elements, is its HDU's `hdus/<i>` element with a `range` (the
  parser refuses a compressed image inside a compressed file, so no derived space is involved). A
  compressed image's are its tiles, `Each(ZTILEj)`, `short`: each a range of today's `heap/<j>`
  element, or the element alone where the tile is all of it. The describe-only PR keeps `tile_cut`.
  An absent tile has no row.
- **Chains.** Chain 0 is `[fits_quantize, compressor]` for a quantized image, else `[compressor]`,
  where the compressor is `fits_rice`, `gzip`, `shuffle` then `gzip` for GZIP_2, or none for
  NOCOMPRESS; chain 1 is `[gzip]` for tiles in GZIP_COMPRESSED_DATA where that differs from chain 0,
  and those tiles use chain 0 where it does not. `fits_rice`'s `byte_pix` is the BYTEPIX ZVAL card,
  a place, absent where the card is absent; GZIP_2's `shuffle` `element_size` is the value 4 under
  quantization, whose compressors the convention fixes at 4-byte integers, and |ZBITPIX| / 8
  otherwise (step 0); and `block_size` is the BLOCKSIZE ZVAL card, each absent where its card is
  absent, the codec's entry giving the default. `fits_quantize`'s `scale` and `zero` are the ZSCALE
  and ZZERO columns. The parser, like astropy, takes a float image as quantized only where they are
  columns; one whose header gives them as keywords, which cfitsio reads and today's output misreads
  as unquantized, has no grid, the cards among its declarations, so that the description does not
  repeat the misread (one fallback test), until a later PR reads it; `seed` is a column (the tile's
  index plus ZDITHER0); `method` a place (ZQUANTIZ), absent where the card is absent; `zblank`
  absent where neither the table nor the header gives ZBLANK. The first real use of columns and of a
  second chain.
- **Fallback.** A RICE_1 image whose BYTEPIX (4 when absent) is not its elements' width when
  unquantized, or not 4 when quantized, gives `[source]`, the whole chain, `fits_quantize`
  included, since `source` takes no columns.
- **Checker.** astropy with `disable_image_compression=True` for each tile's bytes and
  parameters, and its codecs for the decoding.

### GRIB

Medium-large (about 500 lines).
- **Arrays.** Each field, keyed by `messages/<i>`, its index the array's position among the
  message's arrays, bitmaps and fields together, in the source's order: shape `[Nj, Ni]` with `axes`
  `[1, 0]`, since section 3 lists Ni first (or, columns first, `[Ni, Nj]` with no `axes`), or
  `[points]` for reduced grids and template 3.101; a field with a bitmap (its own, or an earlier one
  under indicator 254) `[n]`, section 5's number of coded values, with section 3's grid and the
  bitmap among its declarations; `item_bits` 64; fill `undefined`. Each section 6 that holds a
  bitmap (indicator 0) is an array too: shape `[points]` in stored order, 1-bit items in an empty
  chain, its bitmap bytes as one unit, indexed before the field whose section 7 follows it.
- **Unit.** The field's section 7 element, in `[grib_unpack]`, whose places are its own: each field
  has a chain of its own, about 13 description entries, within the descriptions' limit of one per
  four bytes for any field of 52 bytes or more; a smaller field repeated over a shared section 3
  falls back by step 0's rule rather than refusing the file.
- **Fallbacks.** A field left out for its meaning is described fully. One whose packing
  refkv does not unpack has no grid, its elements' size unknown, its template's number among its
  declarations. One whose grid template refkv does not read, or whose bitmap is predefined
  (indicator 1–253), is still `[n]` in `[grib_unpack]`, which reads neither, the template or
  indicator among its declarations.
- **Checker.** eccodes, whose values keep the stored order (alternate rows still reversed), shaped
  `[Ni, Nj]` with no transpose where columns come first; for a field with a bitmap, the values at
  the points the bitmap leaves, in order. The indicator-254 field of `grib_bitmap_254`, whose bitmap
  eccodes does not apply, is read by eccodes with multi-field support on, its values the coded
  values in order. The three fixtures on which eccodes aborts (the PNG packings of 1, 2 and 4 bits)
  compare against `formats/grib/fixtures/expected` mapped back to coded values in stored order (the points
  the bitmap masks dropped and [grib §3.4](../../formats/grib/spec.md#34-the-codec-refkvgrib)'s
  ordering undone), since those arrays hold the codec's placed output.

### Gzipped files

A gzipped NIfTI or MRC file's header and voxels lie in the stream, which no element holds today.
Their PRs give the file one derived element over its bytes in space 0, by step 0's `gz.rs` helper,
with `header` and the voxels in its derived space, as
[ir-array-model.md](ir-array-model.md#the-description) planned and as a `.fits.gz` already has.
Validating the mirror's view of the header re-derives the stream, while the parser reads only its
start. Validation re-derives a space with `Transform::rederive`, which decodes the whole stream, and
[conventions §8.8](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#88-canonical-form) allows `deflate` no shown values, so
step 0 revises both: the gunzip and `deflate` forms gain an optional prefix length, the whole stream
when absent (as a `.fits.gz`'s stays), and a `deflate` space may hold shown values. The prefix is a
value of the source alone, the inflated offset where the array's data begins (NIfTI's `vox_offset`,
MRC's 1024 plus `nsymbt`, a `.npz` member's header end), which every shown value precedes, never the
parser's read window, so that two builds make one mirror. The format PRs then only call the helper,
and each names the mirror's changed forms. The same helper serves NumPy's deflated `.npz` members,
whose `header` and `data` become children of their derived space in a small PR of their own after
step 0, which NumPy's plan PR then follows.

### NIfTI

Small for plain files and pairs; medium with gzip.
- **Arrays.** Keyed by `header`. Shape `dim[n]…dim[1]` with `axes` reversed; `item_bits` from the
  datatype (RGB24 and RGBA32 one element of 24 and 32 bits, by rule 4; the datatype a
  declaration); one empty chain; fill `undefined`.
- **Checker.** nibabel, reading unscaled (`dataobj.get_unscaled()`), and for the three fixtures it
  refuses (`nifti_edge_inter_inf.nii`, `nifti_reconstruction.nii`,
  `nifti_region_chain_zero_pad.nii`) a header read with the bytes at `vox_offset`.

### MRC and MRC datasets

Small; medium with gzip.
- **Arrays.** Keyed by `header`. Shape `[nz, ny, nx]` with `axes` `[2, 1, 0]`; `item_bits` by mode.
- **Mode 101.** 4-bit items, `pad_from` 2, chain `[lsb_first(4)]`.
- **MRC datasets** have no arrays of their own: they reuse the file's description, and the PR
  checks their outputs are unchanged.
- **Checker.** mrcfile, its data reshaped to `[nz, ny, nx]` (it drops z for an image of nz 1 and
  splits a volume stack into four axes); for mode 101, which it does not read, the test's nibble
  decoder; for mode 3, which it does not read either, the data read as pairs of int16 in the file's
  byte order.

### NRRD

Small-medium.
- **Arrays.** Keyed by the header file's object element (the header has no element of its own):
  shape `sizes` with `axes` reversed, `item_bits` from `type`; its `dimension`, `type`, `sizes`,
  `endian`, `encoding`, `line skip`, `byte skip` and `data file` lines are declarations, the
  `lines/<i>` elements the parser already makes for them. A detached data file is an object of the
  store, so its unit is an element there.
- **Chains.** Raw `[]`; gzip `[gzip]`, or `[skip, gzip]` (encoding order) where `byte skip` is
  above 0, `skip`'s `length` that line, since NRRD counts it in inflated bytes.
- **Checker.** pynrrd, through the NRRD tests' `pynrrd_read`, which pads a gzip file with a byte
  skip, since pynrrd also seeks that far into the compressed stream.

### safetensors

Small-medium.
- **Arrays.** Keyed by `header`, each tensor's index its position in the header. F4 is 4 bits in
  `[lsb_first(4)]`; F6_E2M3 and F6_E3M2 are 6 bits in `[lsb_first(6)]`. The store
  form (`safetensors/store.rs`) describes each shard's tensors in place, keyed by that shard's
  `header`.
- **Checker.** `safetensors.deserialize` for each row's bytes; ml_dtypes' `float4_e2m1fn`,
  `float6_e2m3fn` and `float6_e3m2fn` for the values; the packing order of F4 and F6 rests on
  [safetensors.md](../../formats/safetensors/spec.md).

### DICOM

Medium.
- **Arrays.** Pixel Data, keyed by `dataset/7FE00010`; each Overlay Data (60xx,3000), keyed by its
  own element, 1-bit in `[lsb_first(1)]`, or no grid under Explicit VR Big Endian, whose OW words
  swap its bytes (such Pixel Data is refused today, and stays so); the palette's three LUT data
  elements, each keyed by its own element (a palette with any segmented table,
  (0028,1221)–(0028,1223), whose entries are commands rather than a table, is declarations entirely,
  its plain tables and descriptors beside it included, as `palette_tables` treats it today), and the
  LUT Data (0028,3006) of the Modality and VOI LUT Sequences, keyed as rule 2 says, each described
  by its VR as stored: OW or US gives length / 2 items of 16 bits, OB length items of 8; how its
  entries sit in those items (8-bit entries one or two to a word) is the profile's to read from its
  descriptor, a declaration where present; and an icon's Pixel Data, keyed as rule 2 says (the Icon
  Image Sequence element where it lies in no item, else the nearest ancestor that does not), its
  frame a run member where the items fold.
- **Shape.** `[N, Rows, Cols, S]`, or `[N, S, Rows, Cols]` for planar native and RLE data, N only
  where Number of Frames is given (kept when 1) and S only above 1, one unit a frame; `item_bits`
  Bits Allocated, or what the codec makes; fill `undefined` (Pixel Padding Value is a declaration).
  A whole-slide image's frames are its tiles, and the total matrix, with the dimension organization
  that places them, is a declaration the plan assembles from, as OME's planes and CZI's subblocks
  are.
- **Units.** A native frame is a run member (`member`), or `frames/0` alone where the file holds one
  frame; a frame of one fragment is its `fragments/<j>` element; a frame of several is `ranges` of
  the parsed source. Frames whose bits do not end on a byte make the array one unit. ND2 and DICOM
  give the first real `member` rows.
- **Codecs.** `jpeg`, `jpegls`, `jpeg2k`, `dicom_rle`, and `lsb_first(1)` for 1-bit data.
- **Checker.** pydicom: `generate_frames` for encapsulated rows' bytes and Pixel Data's offsets for
  native ones; `pixel_array` (or `iter_pixels`) with `raw=True` for the decoding; a JPEG 2000 frame
  whose components are sampled differently makes its array have no grid (step 0). The PR adds
  pylibjpeg with its libjpeg and openjpeg plugins and pyjpegls to the dev group, since pydicom has
  no decoder installed for the corpus's lossless JPEG, JPEG-LS and HTJ2K files. pydicom would then
  decode baseline and extended JPEG with pylibjpeg's libjpeg, another codebase with its own
  upsampler, so the test passes its Pillow plugin for those (`decoding_plugin="pillow"`), which
  decodes with libjpeg-turbo as imagecodecs does, except a stream with an Adobe marker of transform
  1 or 2, which that path converts to RGB, and a 3-component stream with no JFIF or Adobe marker
  whose component ids are 'R', 'G', 'B', on which it raises (none in the corpus), both checked by
  the helper alone.

### CZI

Medium-large.
- **Arrays.** One per subblock, keyed by its `subblocks/<i>` struct, one unit each; placement,
  overlap and pyramids are the plan's. Each `ZISRAWSUBBLOCK` segment the walk finds that no
  directory entry names declares an array too, with its own copy of its entry, keyed as rule 2 says;
  only deleted segments stay bytes. Shape is the entry's stored size, confirmed or replaced by the
  stream's frame size for JPEG, lossless JPEG and JPEG XR: `[H, W]` for gray pixel types, `[H, W,
  S]` for the Bgr and Bgra types (Bgr24, Bgr48, Bgr96Float, Bgr192ComplexFloat, Bgra32), samples B,
  G, R (and A) as stored for uncompressed, LZW and Zstd data, and as `jpegxr` makes them for JPEG
  XR; a JpgFile subblock's samples are its stream's coded components (step 0), its color order the
  stream's JFIF or Adobe marker, as [czi.md](../../formats/czi/spec.md) gives it; `item_bits` per
  sample; fill `undefined`. A subblock with no size has no grid.
- **Codecs.** `jpeg`, `jpegxr`, `zstd`, `[shuffle, zstd]` for Zstd1's hi-lo, and `tiff_lzw`, which
  [czi.md](../../formats/czi/spec.md) gives as TIFF's. Zstd1's header is its own element, a
  declaration.
- **Declarations.** The directory entry and dimensions; for a JPEG XR subblock, its stream's
  PixelFormat range, which says whether `jpegxr` makes B, G, R or R, G, B; a part file's master
  entry, which no element of the part's IR holds, as an extent of the master's object.
- **Grafts.** `czi_set` is the first graft of many descriptions (about 10^5 in a large slide).
- **Checker.** czifile's subblock directory and raw segment bytes, and its decoded data for
  uncompressed, LZW and Zstd subblocks: for uncompressed and LZW ones, its swap of BGR to RGB
  undone and alpha left out (it sets alpha to 255); for Zstd, the swap `zstd1_decode` makes undone
  and alpha left out (it also sets alpha to 255). JPEG XR subblocks are decoded from their raw
  segment bytes by imagecodecs' `jpegxr_decode`, since czifile decodes them with WIC on Windows,
  its first three samples reversed where the stream's PixelFormat is a BGR one (24bppBGR,
  32bppBGR, 32bppBGRA, 32bppPBGRA), as the helper's `jpegxr` reverses them, and compared as given
  otherwise (every Bgr48 and Bgr96Float subblock, which JPEG XR codes as RGB), alpha in place.
  JPEG and lossless JPEG, which czifile decodes with colors converted or not at all, by the helper
  alone.

### ND2

Medium.
- **Arrays.** One, keyed by `chunks/ImageAttributesLV!`: shape `[N, H, W, C]`, N the product of the
  loops' counts, which declare the file's frames (no N axis where there are no loops), no C axis for
  one component; the loops are declarations; `item_bits` is `uiBpcInMemory`; fill `undefined`.
  Frames at or past N, which the loops do not place but whose pixels `ImageAttributesLV!` declares,
  are arrays too, as CZI's walked segments are: each `[H, W, C]` and declared by its own
  `frames/<f>` chunk, an item, so keyed by rule 2 by the `frames` element, indexed in frame order,
  its unit a `range` of its `frames/<f>/data` element past the 8-byte timestamp (one a row where
  rows are padded), in the main array's chain; placing them, or leaving them out, is the plan's.
- **Units.** Each frame's `frames/<f>/pixels` element (with `member` where it is in a run), which
  starts after the timestamp: the element alone where its rows are not padded or it is compressed
  (its recipe then the identity), and one unit a row where they are padded, each a `range`
  (r·uiWidthBytes, the row's bytes) of `pixels`' extent, taken before its `rows` recipe, which
  joins rows the source does not hold together, the grid then `Each(1)` on the rows, as LIF's
  padded rows are; chain `[zlib]` where compressed (no compressed frame has padded rows); a missing
  frame has no row.
- **Checker.** nd2's attributes, frame offsets and `read_frame` for the fixtures it reads; for the
  23 it cannot (it finds no `ImageMetadataSeqLV|0!` chunk, or fails decoding), the generator's
  `.npz` arrays, as the ND2 tests use today, with frame offsets from nd2's `_frame_offsets` where it
  works and by a small reader in the test where it does not (`nd2_source_chunks`).

### LIF and XLEF

Medium.
- **Arrays.** One per image, keyed by the IR element that holds the XML text (`header/xml`;
  `description/xml` for LOF), its index the array's position among the arrays that text declares. In
  an XLEF project, every image lives in a LOF whose IR is grafted in, so its array is that LOF's
  description, renumbered on graft; the project's `xml` documents are declarations, not keys. Shape
  the dimensions' NumberOfElements in storage order, slowest first, with `axes` by rule 9 (LIF lists
  X first), with the channels as an axis (absent for one channel) at position n of the source's
  list, as rule 9 says; `item_bits` the channels' Resolution rounded up to 8, 16, 32 or 64, the
  Resolution a declaration; fill `undefined`. An image whose channels differ in size or resolution
  has no grid, as a TIFF of mixed BitsPerSample has none. The declaration is that element; a
  character range inside its UTF-16 text is not given.
- **Units.** One per image where its strides nest; where they do not (padded rows, planar channel
  offsets), rows or planes, each the image's element with a `range`; no grid where they do not tile
  it (zero strides).
- **Checker.** liffile, which the LIF tests already use as the independent reader, for every LIF,
  LOF, LIFEXT and XLEF fixture, minding its swap of BGR to RGB; `lif_xlef_cycle.xlef`, on which it
  recurses forever, through its LOFs.

### SAFE

Medium.
- **Arrays.** One per band file, keyed by its `codestream` struct: shape `[H, W]` from SIZ, or
  `[H, W, 3]` for a true-color image's three components, with `axes` by rule 9, since SIZ gives
  Xsiz before Ysiz; `item_bits` the samples `jpeg2k` makes;
  fill `undefined`; SIZ a declaration. Grid `Each(tile)` on each image axis, `Each(3)` on the
  third, `short`.
- **Units.** Each `tiles/<k>` element, its tile-parts with their SOT, in `[jpeg2k(main_header)]`.
  The SIZ refkv rebuilds and the empty-tile tail are the projection's.
- **Checker.** SIZ and SOT read by a small reader in the test for the grid and the tiles, since
  rasterio's block shapes are GDAL's choice, not the codestream's (B02's and L2A's TCI_10m and
  TCI_20m are their tiles; B01's, B05's and L1C's TCI the whole image); rasterio's window reads for
  the decoding, against the helper's `jpeg2k`.

## Order of work

A statement about a format's bytes cannot be checked by reading it, only by decoding fixtures
through the description and comparing with a reference reader. So the formats are implemented one
at a time, the hard ones first, and the specification is written from what the code does:

1. **HDF5, with NWB and IMS**, against h5py. It has the most kinds of storage (chunk indexes,
   filters, external files, fill values) and so tests the type hardest.
2. **TIFF, with QPTIFF**, against tifffile; then NDPI and VSI, which build on it.
3. **The rest**, each its own PR to main, side by side once the first two have fixed the shape of
   a format PR and of its test.

A format PR is done when every array of every fixture decodes through its description to what the
reference reader reads. It carries one test that does that comparison over the corpus and asserts
which cases the corpus reached, one test for each refusal and each fallback (rule 7), and the
format's paragraph of [§7](../../spec/stored-array.md#7-the-formats). It gets one independent
review. It does not wait for this document to agree with it.

[Step 0](#step-0-the-shared-rules) is not a PR of its own. Each shared rule lands in the first
format PR that needs it, so no rule is written before something uses it. The fallback at the
descriptions' limit has its own PR, the one piece written ahead of a format.

When every format in scope has its description, profile-plugins' steps 3 and 4 are left with
each one's known structures and plan; DICOM series gets its stored-array description in step 4,
the store profiles keep their array documents, and coded streams wait for a proposal of their
own.

## Alternatives considered

- **Describing each format inside its plan PR**, as ir-array-model.md first said. It waits on the
  machine, and settles each format's codecs one plan at a time.
- **A column for a unit's decoded shape.** It would put a TIFF's rows past the map limit's
  guarantee, and repeat what the grid already says.
- **A bit-order flag on the description** in place of `lsb_first`. It changes the type for three
  formats where one codec does.
- **A `color_transform` parameter on `jpeg`** for the Adobe marker refkv splices in. It would be
  refkv's reading of the source's declarations, and converting colors is presentation.
- **Upsampling a JPEG's chroma by replication**, which keeps every coded value. No reader here
  does it (imagecodecs ignores its flag), so neither the helper nor a checker could produce it.
- **Decoding a JPEG 2000 tile at the origin**, with a rewritten SIZ. The code-block partition and
  the wavelet's phase follow the tile's place, so a tile not aligned to them decodes wrong.
- **Each format writing its own codec entries.** Fifteen PRs appending to one table and one list
  conflict, and a later format would find an earlier one's name already taken differently.
- **Moving FITS's `tile_cut` in its describe-only PR.** It changes the mirror for every compressed
  image, which the plan PR changes anyway.

## Open questions

None. VSI's lossless JPEG is an ISO 10918-1 lossless (SOF3) stream, which
[vsi.md](../../formats/vsi/spec.md) decodes as such, so it is `jpeg`, and the open question an
earlier draft had is settled.
