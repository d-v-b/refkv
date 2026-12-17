# ND2

The Zarr layout of a Nikon ND2 file (format version 3 and later), and the
translation of its metadata chunks into JSON. The rules every refkv convention may follow that
this one follows are stated for it in [Part 3](#part-3-the-conventions-general-rules). How refkv
produces this layout as a reference store is the ND2 profile, [Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `59612f14-e314-4207-ba00-8f422ba71490` ·
Schema: [schema.json](schema.json)

Changes: [changes/nd2/](changes/), one file per change.

Changes before 2026-10-22 are recorded in
[the revision log of VIRTUALIZE.md](https://github.com/d-v-b/refkv/blob/history/zarrify-revisions/spec/history/virtualize/REVISIONS.md), this document's earlier
name, up to
[revision 29](https://github.com/d-v-b/refkv/blob/history/zarrify-revisions/spec/history/virtualize/REVISIONS.md#revision-29-no-recorded-revision-the-profile-registry).

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§13](#13-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is on the source metadata node ([§8](#8-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

This convention gives a layout only to the files that meet its
requirements. Where it says that "the input is rejected", or that
something MUST hold, a file that fails has no layout under this
convention, and the profile rejects it.

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)), a
bioformats2raw collection ([§10](#table-collection)) of one image
per position ([§4.3](#43-output)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`CollectionRoot`](#type-collectionroot) | the root, which declares the convention ([§1](#1-declaration)) |
| `zarr.json#/attributes/ome` | attribute | object | `{"version": "0.5", "bioformats2raw.layout": 3}`: there is always at least one position |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"nd2"`, `version` the convention's version, `source.url` the file's URL, `source.size` its size |
| `zarr.json#/attributes/refkv_zarrified/nd2` | attribute | [`Nd2Root`](#type-nd2root) | the root's source metadata ([§5](#5-source-metadata)) |
| `OME/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`SeriesGroup`](#type-seriesgroup) | one series per position (one if there is no position loop) |
| `<p>/zarr.json` | group | [`ImageGroup`](#type-imagegroup) | position `p`'s image; it does not declare the convention |
| `<p>/zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | `M`: the name `"position <p>"`, one level, the array `0`, with the scales, units and translation of [§4.3](#43-output), and `omero` |
| `<p>/0/zarr.json` | array | [`Nd2Array`](#type-nd2array) | the frames at position `p` ([§4.3](#43-output)) |
| `<p>/0/c/<coords>` | chunk | [`Nd2FrameChunk`](#type-nd2framechunk) | a frame, or one row block of it ([§4.3](#43-output), [§7.4](#74-chunk-references)); absent for a missing frame |
| `refkv_source/file` | object | [the reference `(0, 0, Z)`](#table-source) | the file's bytes, whole, `Z` its size; present when `Z` is not 0 ([§13](#13-the-sources-bytes)); the convention has no arrays of its own under `refkv_source` |

| placeholder | value |
|---|---|
| `<p>` | a position's index in decimal, from 0 to `P − 1`, `P` the position loop's count (1 without one) |
| `<coords>` | the chunk's coordinates, one key segment per axis present: `<t>/<c>/<z>/<y>/<x>`, its `t` index, 0 for `c`, its `z` index (flipped for a negative `dZStep`), the row block `j` (0 without row blocks), and 0 for `x` (two to five segments) |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with the source
metadata of [§5](#5-source-metadata) as the member `"nd2"`; `refkv_source` has no source metadata. Its CMO is:

```json
{
  "uuid": "59612f14-e314-4207-ba00-8f422ba71490",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/nd2/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/nd2/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a ND2 source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO, with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"59612f14-e314-4207-ba00-8f422ba71490"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/nd2/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-nd2-v<N>/formats/nd2/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/nd2/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-nd2-v<N>/formats/nd2/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a ND2 source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, and what the URLs of each name, are those of
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**.

## 2. The source

### 2.1 Chunks

An ND2 file is a sequence of **chunks**, each a 16-byte header (`u32` magic
`0x0ABECEDA`, `u32` name length `n`, `u64` data length `d`, little-endian),
`n` bytes of name, and `d` bytes of data. The file's **chunk map**, at its
end, gives each named chunk's offset; of duplicate names, the last is used.
The profile says how the signature and the map are read
([§7.1](#71-chunks)). Image frames are
the chunks named `ImageDataSeq|<f>!`; the others hold metadata.

### 2.2 Lite variant

Metadata chunks hold a **lite variant** (LV) structure: a sequence of
records, running to the end of the chunk's data. A record is `u8` type,
`u8` name length `k` (in UTF-16 code units, including a terminating NUL),
the name (`2k` bytes of UTF-16LE; the name is its units up to the first
NUL, decoded like a string), and a value:

| type | value |
|---|---|
| 1 | bool: `u8` (nonzero is true) |
| 2, 3 | `i32`, `u32` |
| 4, 5 | `i64`, `u64` |
| 6 | binary64 |
| 7 | `u64` (a pointer; the value is meaningless) |
| 8 | string: UTF-16LE code units up to the first NUL unit, which ends the record |
| 9 | byte array: `u64` length `b`, then `b` bytes |
| 11 | level: `u32` item count `c`, `u64` length `L`, then exactly `c` records, which MUST end at `L` bytes from the start of this record (its type byte); then `8c` bytes to skip |

Any other type rejects the input, except that a chunk's data MAY consist of
a single **compressed** record, type 76: the type byte, a name-length byte
(whatever its value), 10 bytes to skip, then from offset 12 a zlib stream
(RFC 1950) that MUST end exactly at the end of the chunk's data. The stream
inflates to the chunk's LV structure (which MUST NOT itself start with a
compressed record).

Levels are nested at most 100 deep, the budget `nd2.lv_depth`, which a caller
raises ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): a chunk's
top-level records are at depth 0, the records of a level at depth `d` are at
depth `d + 1`, and a level record (type 11) at the limit's depth (100) or more
is past it, even if it is empty: the input is a budget error naming it.

**Text.** A name or a string is **well-formed** when its code units hold
no unpaired surrogate. As this section and [§3](#3-metadata) read them, a name or a string
is its text with each unpaired surrogate replaced by U+FFFD; the source
metadata keeps them exactly ([§5.1](#51-decoded-chunks)).

**Values.** All integers are little-endian. A level with at least one
record, all with empty names, is a **list** of their values. Any other level
(including an empty one) is an **object**: as this section and [§3](#3-metadata) read it,
its members are its records by name (read as above), in the order of each
name's first appearance, and a repeated name has its last value. The
source metadata keeps every record, repeated names included ([§5.1](#51-decoded-chunks)). A
chunk's top-level records always form an object. A byte array is a list of
its bytes; each byte counts as a value of type 3. "The members of" an object
or a list are its values in order.

**Paths** name members, for example `SLxImageAttributes/uiWidth`; `a<i>`
names a member like `a0` (`i` in decimal, without leading zeros). Each step
of a path looks up a name in an object; a step from a value that is not an
object (a list, a byte array, a scalar) rejects the input. A missing member
takes the default given, and a missing member without one rejects the
input. A member read as each **kind**:

| kind | the member MUST | its value |
|---|---|---|
| **number** | have type 2–6 | converted to binary64 (rounding to nearest), which MUST be finite |
| **integer** | be a number with an integral value from 0 to 2^53 − 1 | the number |
| **color** | be an integer, but from −2^31 to 2^32 − 1 | the number, taken modulo 2^32 |
| **flag** | have type 1–5 | true if nonzero |
| **string** | have type 8 | the string |
| **object**, **list** | be one (a byte array is a list) | the object or list |

Any other value rejects the input.

## 3. Metadata

Every member listed in this section is read and checked (with the kind
given, [§2.2](#22-lite-variant)) wherever it is present in the places described, whether or not
its value ends up in the output.

**Attributes** (chunk `ImageAttributesLV!`, member `SLxImageAttributes`;
required):

| member | kind | default | value |
|---|---|---|---|
| `uiWidth` | integer | required | at least 1 |
| `uiHeight` | integer | required | at least 1 |
| `uiWidthBytes` | integer | required | |
| `uiComp` | integer | required | the components per pixel: at least 1, and at most 1024 for an output ([§7.2](#72-rejection)), the budget `nd2.components`, which a caller raises ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits); past it, an output refuses the input with a budget error naming it, `budget: more than 1024 components (limit "nd2.components")` at the default; an image of no width, height or components is rejected as `image width, height and components must be at least 1`) |
| `uiBpcInMemory` | integer | required | 8, 16, 32, which give `uint8`, `uint16`, `float32`; other values are rejected |
| `uiBpcSignificant` | number | required | |
| `eCompression` | integer | 2 | 2 is uncompressed and 0 is lossless (zlib); any other value (1 is lossy) is rejected |
| `uiTileWidth`, `uiTileHeight` | integer | 0 | a tile width or height that is positive and differs from the image's is rejected |

Other members, such as `uiSequenceCount` and `ePixelType`, are not read.

**Experiment** (chunk `ImageMetadataLV!`, member `SLxExperiment`; if the
chunk or the member is absent there are no loops) is a tree of objects
(any other value rejects). **Every node of the tree** (the root, and the
children of every node) is checked, whether or not the flattening below
visits it: its `eType` MUST be one of those in the table, and its members
are read as the table says. A **node** has:

| member | kind | default | value |
|---|---|---|---|
| `eType` | integer | required | one of those in the table below |
| `uLoopPars` | object | absent | the loop's members (below) |
| `pItemValid` | a list of flags | absent | a member of the node itself, checked on every node |
| `ppNextLevelEx` | object or list | none | its members are the node's children, each of which MUST be an object |

Each node's loop has a **kind** and a count. Its members are in
`uLoopPars`:

| `eType` | kind | count, and period or step |
|---|---|---|
| 1 | time | integer `uiCount` (default 0); period: number `dPeriod` (ms, default 0) |
| 8 | time | the members `p` of `pPeriod` (object or list, default none) MUST be objects. The count is the sum of integer `p/uiCount` (required) over the valid `p`. The period is number `p/dPeriod` (default 0) of the valid `p` when they all have the same one, and 0 (no time step) when they differ or none is valid. |
| 2 | position | the number of valid members of `Points` (object or list, default none). Each valid member `q` MUST be an object; its **stage position** is numbers `q/dPosX` and `q/dPosY` (µm, default absent). |
| 4 | z | integer `uiCount` (default 0); numbers `dZStep`, `dZLow`, `dZHigh` (default 0); step `abs(dZStep)`, or if that is 0 and the count is more than 1, `abs(dZHigh − dZLow) / (count − 1)` |
| 6 | (spectral) | integer `uiCount`; if it is absent, integer `pPlanes/uiCount` (`pPlanes` is read only then); if that is absent, 0 |

For eType 8, `uiCount` and `dPeriod` are read from every valid member,
and only from those; the sum MUST be at most 2^53 − 1.

**Validity:** the `i`-th member of `pPeriod` (of `Points`) is
**valid** if the list `uLoopPars/pPeriodValid` (for `Points`: the node's
`pItemValid`, not a member of `uLoopPars`) is absent, or if its `i`-th
member exists and is true. Every member of a validity list is a flag.

**Flattening.** The tree is flattened into a list of loops
by visiting nodes depth first, each node before its children. The root has
depth 0 and children are one deeper than their node, except that the
children of a spectral node have the spectral node's depth. A loop is its
kind, depth, count, and period or step. For each node visited, in this
order:

1. without `uLoopPars`, or with a count of 0 (spectral nodes included): the
   node and its children are skipped (not visited, though still checked);
2. spectral: the node is skipped and its children are visited (its planes
   are pixel components, not a loop of the output);
3. otherwise: if the list is empty or the last loop's depth is less than
   the node's, the node's loop is appended. If the last loop has the same
   depth and kind, and its count is less than the node's count, the node's
   loop (with its period or step) replaces it. Otherwise the node's loop is
   dropped. Either way its children are visited.

Rule 3 merges sibling branches that repeat one loop. A time loop with two
position-loop children of 25 and 25 points gives [time, position]; the
second position loop is dropped, and its children are still visited one
level deeper. Rule 3 compares only with the last loop: if the first
position loop had a z-loop child, the last loop is that z loop when the
second position loop is visited, so the second is dropped whatever its
count.

Two loops of the same kind (two time loops, for example) in the final list
are rejected by an output ([§7.2](#72-rejection)).

**Picture metadata** (chunk `ImageMetadataSeqLV|0!`, member
`SLxPictureMetadata`; if the chunk or the member is absent there are no
planes and the image is not calibrated):

| member | kind | default | value |
|---|---|---|---|
| `bCalibrated` | flag | false | |
| `dCalibration` | number | absent | |
| `dAspect` | number | 1 | a `dAspect` that is not positive counts as 1 |
| `dXPos`, `dYPos` | number | absent | the stage position |
| `sPicturePlanes` | object | absent: no planes | the planes, with the two members below |
| `sPicturePlanes/uiCount` | integer | 0 | |
| `sPicturePlanes/sPlaneNew` | object | absent | plane `i` is its member `a<i>` (`sPlaneNew/a<i>`), for `i < uiCount`; each one present MUST be an object, with the members below |
| `dStgLgCT11`, `dStgLgCT12`, `dStgLgCT21`, `dStgLgCT22` | number | 1, 0, 0, 1 | the camera matrix |

A plane has:

| member | kind | default |
|---|---|---|
| `sDescription` | string | empty |
| `uiColor` | color | `0xFFFFFF` |
| `uiCompCount` | integer | 1 |

**Calibration:** the image is **calibrated** if `bCalibrated` is true and
`dCalibration` is present and positive.

**Camera matrix:** the matrix
`C = [[dStgLgCT11, dStgLgCT12], [dStgLgCT21, dStgLgCT22]]` maps
image x and y offsets to stage x and y offsets.

## 4. The image

### 4.1 Frames

The frames are numbered `0 ≤ f < N`, where `N` is the product of the loops'
counts (1 if there are none), which MUST be at most 2^53 − 1. Frame `f`'s coordinates are its row-major
index over the loops in list order (the last loop fastest). Frame `f` is the
chunk named `ImageDataSeq|<f>!` (`f` in decimal, without leading zeros); a
frame absent from the chunk map is missing (no entry). The image ignores
other chunk names, and frames with `f ≥ N`; the file's bytes keep them
([§13](#13-the-sources-bytes)).

### 4.2 Channels

Channels are the components. If `uiCount` is at least 1, every plane
`i < uiCount` exists, every plane's `uiCompCount` is 1 or 3, and they add up to `uiComp`,
the components are labeled plane by plane:

| a plane with | gives | labeled | colored |
|---|---|---|---|
| one component | one channel | `sDescription` | by `uiColor` |
| three components | three channels | `<sDescription> R`, `<sDescription> G`, `<sDescription> B` | `FF0000`, `00FF00`, `0000FF` |

Otherwise channel `k` is labeled `C<k>` and colored `FFFFFF`. A `uiColor` is
`0xAABBGGRR`; its color is the six uppercase hexadecimal digits of red,
green and blue.

### 4.3 Output

The output is a bioformats2raw layout ([§10](#table-collection);
its entries are in [Layout](#layout)):

| entry | what |
|---|---|
| `zarr.json` | the root, a group ([`CollectionRoot`](#type-collectionroot)) with attributes `{"ome": {"version": "0.5", "bioformats2raw.layout": 3}}`, with the convention declared ([§1](#1-declaration)). The images below it do not declare it. |
| `OME/zarr.json` | a group ([`SeriesGroup`](#type-seriesgroup)) with attributes `{"ome": {"version": "0.5", "series": ["0", "1", ...]}}`, one series per position (one if there is no position loop) |
| `"<p>/zarr.json"` | for each position `p`: an image ([§10](#10-images)) with `"name": "position <p>"` and one level, the array `"<p>/0"` |

<a id="type-nd2array"></a>**`Nd2Array`**, each array's `zarr.json` (`<p>/0/zarr.json`): an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | the loops' counts, `uiComp`, then `uiHeight`, `uiWidth` (each only for the axes present) |
| `data_type` | string | required | `uint8`, `uint16` or `float32`, by `uiBpcInMemory` ([§3](#3-metadata)) |
| `chunk_grid` | object | required | regular, its chunk shape 1 for `t` and `z`, `uiComp` for `c`, then `h` and `uiWidth`: one frame, or one row block, per chunk. `h` is `uiHeight`, except for uncompressed frames with padded rows (`uiWidthBytes` more than a row), which the profile splits into blocks of `h` rows, a divisor of `uiHeight` that it chooses to keep each chunk's reference within refkv's limits ([§7.3](#73-frames)) |
| `codecs` | array of object | required | ([§9](#9-arrays)) transpose when `c` is present (frames are interleaved), bytes (with `"endian": "little"` when the data type is larger than 1 byte), and `numcodecs.zlib` if compressed |
| `dimension_names` | array of string | required | the **axes**: `t` if there is a time loop (even of count 1), `c` if `uiComp > 1`, `z` if there is a z loop, then `y`, `x` |

**Units and scales** of each image's axes:

| axis | scale | unit |
|---|---|---|
| `x` | `dCalibration` when calibrated, else 1 | `micrometer` when calibrated, else none |
| `y` | `dCalibration × dAspect` when calibrated, else 1 | `micrometer` when calibrated, else none |
| `z` | its step when the step is positive, else 1 | `micrometer` when the step is positive, else none |
| `t` | `period / 1000` when the period is positive, else 1 | `second` when the period is positive, else none |
| `c` | 1 | none |

**Stage positions:** each image also has a translation ([§10](#10-images), a
[`Translation`](#type-translation)) placing it
where the stage was, when all of these hold: the image is calibrated;
every position's stage position is present (with a position loop,
`dPosX` and `dPosY` of the position loop's `p`-th valid member of
`Points`, for position `p`; without one, the picture metadata's numbers
`dXPos` and `dYPos`, default absent); and `d = dStgLgCT11 × dStgLgCT22 −
dStgLgCT12 × dStgLgCT21` is not 0. Otherwise no image has one. The
stage position `(sx, sy)` is the center of the field of view; in image
coordinates it is

- `u = (dStgLgCT22 × sx − dStgLgCT12 × sy) / d`,
- `v = (dStgLgCT11 × sy − dStgLgCT21 × sx) / d`

(that is, `C⁻¹ (sx, sy)`), and the translation is
`x = u − uiWidth × sx_scale / 2` and `y = v − uiHeight × sy_scale / 2`,
where `sx_scale` and `sy_scale` are the x and y scales, and 0 for the other
axes. (Each expression is computed left to right, products before
differences.) An output rejects the input where a scale, or a translation computed here, is not
finite ([§7.2](#72-rejection)). The position loop is the one in the flattened list ([§3](#3-metadata)):
when rule 3 replaces a loop, the replacing node's `Points` are used.

**omero:** every image's `M` has
`"omero": {"channels": [...]}` (an [`Omero`](#type-omero)), one
[`OmeroChannel`](#type-omerochannel) per channel (even when there is
no `c` axis):

| member | value |
|---|---|
| `label` | the channel's label ([§4.2](#42-channels)) |
| `color` | the channel's color ([§4.2](#42-channels)) |
| `active` | `true` |
| `window` | `{"min": 0, "max": V, "start": 0, "end": V}` with `V = 2^b − 1`, where `b` is `uiBpcSignificant` if it is an integer from 1 to `uiBpcInMemory`, else `uiBpcInMemory`; for `float32` there is no `window` |

**Chunks:** frame `f` at position `p` (0 without a position loop) is the
chunk with coords its `t`, 0 for `c`, its `z` (each only when its axis is
present), then 0, 0. When the z loop's `dZStep` is negative (the stage
moves down), the z index is flipped: index `k` of the loop is `z = Z − 1 −
k`, so that z increases with the stage position, as its positive scale
says; with row blocks, block `j` (rows `j × h` to
`j × h + h − 1`) has coords ..., `j`, 0. A chunk holds the frame's pixels:
`uiHeight` rows of `uiWidth × uiComp` samples, interleaved by component,
of `uiBpcInMemory / 8` little-endian bytes, without the row padding (and
compressed by zlib when `eCompression` is 0); its ranges are an
[`Nd2FrameChunk`](#type-nd2framechunk). A frame that the chunk map
does not list is missing: its chunks are absent (the fill value).

## 5. Source metadata

The root's source metadata `S` is `{"signature": T, "chunks": {...}}`.
Everything else the file holds is in its bytes, which the hierarchy references at
`refkv_source/file` ([§13](#13-the-sources-bytes)).

<a id="type-nd2root"></a>**`Nd2Root`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `signature` | [`Text`](#type-text) | required | `T`, the signature chunk's 64 bytes of data up to the first NUL, as a text value |
| `chunks` | [`Nd2Chunks`](#type-nd2chunks) | required | the decoded chunks of [§5.1](#51-decoded-chunks) that the root keeps |

The chunks are taken in the order of each name's first record in the map
(**map order**), from the offset its last record gives. A chunk takes part
only when its 16-byte header lies within the file and starts with the
magic, and its `d` bytes of data (after its name) lie within the file. A
chunk's name is its bytes up to and including the `!`; where a name is a
key of `chunks`, it is read by
[§12](#12-source-metadata-as-json). Of chunks whose
names read alike, the first in map order is the one `chunks` names.

### 5.1 Decoded chunks

These chunks are decoded, within the budgets below:

| chunk | decoded as |
|---|---|
| a chunk whose name ends in `LV!` or contains `LV\|` | a lite variant ([§2.2](#22-lite-variant)) |
| any other chunk whose name starts with `CustomData\|` and that is not a **stream's** chunk | a lite variant, when it passes the **lossless test** (below): such a chunk holds a lite variant only by guess, so it is decoded only when its JSON keeps every byte of it, up to layout |
| a chunk whose name starts with `CustomDataVar\|` | an **XML variant** (below) |

A stream's chunk is `CustomData|<ID>!` (its ID in UTF-8) for the IDs every
writer uses without declaring them, `AcqTimesCache`, `AcqTimes2Cache`, `X`,
`Y`, `Z`, `Z1`, `Z2` and `AcqFramesCache`, and for each ID that
`CustomDataVar|CustomDataV2_0!` declares: each member of its
`CustomTagDescription_v1.0` that is an object with a string `ID` and a
`Type` that is the number 2 or 3 (the document, its
`CustomTagDescription_v1.0` and each member read as objects; pairs read as
the object of their names, a repeated name having its last value). The
chunks of a family (`CustomDataSeq|<name>|<i>!`), streams and frames are
not decoded. `CustomDataVar|CustomDataV2_0!` is decoded first; the
others in map order.

A chunk that decodes is a member, named by its name, of the root's
`chunks`, except the events (`ImageEventsLV!`,
`CustomData|ExperimentEventsV1_0!`), the picture metadata of frames after
the first (`ImageMetadataSeqLV|<n>!`, where `<n>` is decimal digits whose
value as an integer is at least 1, leading zeros allowed), and every chunk
whose JSON is larger than 16384 bytes, which are in the file's bytes only.

<a id="type-nd2chunks"></a>**`Nd2Chunks`**, the root's `chunks`:

| member | type | presence | value |
|---|---|---|---|
| each kept chunk's name, read as a [`Name`](#type-name) ([§5](#5-source-metadata)) | [`Nd2Document`](#type-nd2document) | optional | a chunk that decodes and that the root keeps (above, and **The root's budget**), in map order |

**The root's budget.** While the root's `chunks` object (its JSON, with the
size below) is larger than 65536 bytes, the chunk of the root with the
largest member (the size of its name as a JSON string, plus 1, plus the
size of its JSON), and of members of equal size the first in map order,
leaves it (it is in the file's bytes only). The members of `chunks` are in map
order, and its size counts 2 for the braces, each member's size, and 1
between members. Since each LV record, and each byte of a byte array, is at
least one byte of its chunk's JSON, a chunk of more than 16384 of them is not in the root.

The **size** of a chunk's JSON is the length in bytes of the UTF-8 encoding
of the text that ECMAScript's `JSON.stringify` writes for it, without
whitespace: numbers in the form of ECMAScript's `Number::toString` (`1`,
`2.5`, `1e-7`, `1e+21`), and strings with its escapes (`\"`, `\\`, `\b`,
`\f`, `\n`, `\r`, `\t`, and `\u00XX` for the other code points below
U+0020).

A chunk that does not decode, being no lite variant or XML variant (or, guessed, failing the
lossless test), is in the file's bytes only. Every chunk is decoded in full, within budgets a caller
raises ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)); a chunk past one refuses the input
with that budget's error, and with the budget raised it decodes as it would with no budget in the
way:

| budget | default | bounds |
|---|---|---|
| `nd2.lv_depth` | 100 | a lite variant's levels, as [§2.2](#22-lite-variant) nests them (`budget: LV levels nested more than <limit> deep (limit "nd2.lv_depth")`) |
| `nd2.xml_depth` | 100 | an XML variant's elements, the `variant` element at level 0 (`budget: XML variant elements nested more than <limit> deep (limit "nd2.xml_depth")`) |
| `nd2.source_bytes` | 2^26 (64 MiB) | the chunks but the profile's together, as charged below, and so their LV records, each at least 3 bytes, which the IR's `records` hold (`budget: the source metadata's chunks take more than <limit> bytes (limit "nd2.source_bytes")`) |

The profile's chunks (`ImageAttributesLV!`, `ImageMetadataLV!`, `ImageMetadataSeqLV|0!`), which it
decoded within its own budgets ([§7.1](#71-chunks)), decode here as they did there, and are charged
nothing.

**Charges.** The other chunks above are charged in the order above, each its `d`, plus, for a
compressed LV record, the size of the data it inflates to: a chunk whose charge takes the
chunks past `nd2.source_bytes` refuses the input, and a compressed LV record may inflate to at most
the **limit**, what is left of the budget after its `d`. When its zlib stream does not inflate (it is
invalid, does not end, or is followed by other bytes), the chunk does not decode, and is charged the
bytes the stream inflated to before it stopped, capped at the limit.

**The lossless test.** A chunk's data passes when it decodes as a lite
variant ([§2.2](#22-lite-variant)) and its JSON keeps every byte of it, up to **layout**: what a
reader rebuilds from the JSON by the canonical choices below. A compressed
record is layout (its first 12 bytes and its zlib stream, as for every
chunk), so a compressed chunk is tested on the LV structure it
inflates to. Every record, at every depth, MUST then be canonical:

| of a record | canonical when |
|---|---|
| its name | when the name is empty, the name length `k` is 0 (no units, no NUL), and otherwise the name's units followed by one NUL unit, its first (`k` is the units plus 1). An empty name of `k ≥ 1` does not pass |
| a bool (type 1) | its byte is 0 or 1 |
| a binary64 (type 6) that is a NaN | its bits are `0x7FF8000000000000`, the NaN that `{"float": "NaN"}` stands for |
| a level (type 11) of `c` records | the `8c` bytes it skips are all zero, or are an **offset table**: `c` little-endian `u64`s that are the offsets of its records from the start of the level record (its type byte), each record's exactly once, in any order. The table is an index of the records' positions: layout, and its order is not kept. (Nikon's writer orders it by the records' names compared by their UTF-16 code units, and records of equal names in no order a reader can tell.) |

A reader rebuilds such a chunk's bytes from its JSON, up to layout, given
the record type of each scalar (which the JSON does not keep; the file's bytes do): it writes each
level's skipped bytes as zero or as an offset table in any valid order (in
name order to match Nikon's writer for distinct names), and compresses the
chunk or not.

**LV values as JSON.** A record's **name** is written as:

| name | as JSON |
|---|---|
| a well-formed name ([§2.2](#22-lite-variant)) | its text |
| any other name | U+0000 followed by the base64 (RFC 4648 §4, with padding) of its UTF-16LE code units, up to its first NUL unit |

Since a name ends at its first NUL, no well-formed name holds U+0000, and the form reads back.

<a id="type-nd2document"></a>**`Nd2Document`**, a decoded chunk's JSON: its top-level records
(a lite variant's) or its `variant` element (an XML variant's, below), always an object:
a JSON object of [`Nd2Value`](#type-nd2value)s, or [`Nd2Pairs`](#type-nd2pairs), as an
object is written below.

<a id="type-nd2value"></a>**`Nd2Value`**, an LV value as JSON, one of:

| form | when |
|---|---|
| a JSON object, with a member per record, in order, named by its name (above), its value an `Nd2Value` | an **object** (a level that is not a list, or a chunk's top-level records) whose records all have different names (as written above), except that it is pairs (next row) when it is one record named `utf16` or `float`, which would read as a tag ([`Nd2Tag`](#type-nd2tag)), and when a record's name is an **array index**: `0`, or a digit 1–9 followed by digits (`1`, `10`, but not `01`), which an ECMAScript object would move before the other members |
| [`Nd2Pairs`](#type-nd2pairs) | an object in which two records have the same name, or one of the two exceptions above: one pair per record, in order; and a **list** every member's value of which is a JSON array of two elements whose first is a string: such a list is written as pairs with empty names, `[["", v0], ["", v1], ...]` |
| array of `Nd2Value` | any other **list**: its members' values |
| array of integer | a byte array: its bytes (decoded as one value, however long) |
| boolean | a bool (type 1): `true` or `false` |
| string | a string (type 8) that is well-formed |
| number | an integer (types 2–5, and 7), a JSON integer exact whatever its magnitude ([`Integer`](#type-integer)); a binary64 (type 6), with its exact value, when it is finite and not −0 |
| [`Nd2Tag`](#type-nd2tag) | any other string or binary64 |

<a id="type-nd2pairs"></a>**`Nd2Pairs`**, a JSON array of **pairs**, one per record (or list
member), in order: each pair is the array `[name, value]`:

| element | type | value |
|---|---|---|
| 0 | string | the record's name, as written above (`""` for a list's member) |
| 1 | [`Nd2Value`](#type-nd2value) | the record's value |

<a id="type-nd2tag"></a>**`Nd2Tag`**, a **tag**, one of:

| form | when |
|---|---|
| `{"utf16": B}` | a string (type 8) that is not well-formed: `B` is the base64 of its UTF-16LE code units (without the NUL) |
| `{"float": "NaN"}`, `{"float": "Infinity"}`, `{"float": "-Infinity"}`, `{"float": "-0"}` | a binary64 (type 6) that is not finite or is −0, so that it reads apart from a string, and −0 apart from 0 (which ECMAScript's `JSON.stringify` writes for both; this replaces the latitude of [§12](#12-source-metadata-as-json)) |

**Reading back.** A chunk's top level is always an object (pairs there
are an object, even when their names are all empty). Elsewhere, a
non-empty JSON array whose every element is an array of two elements, the
first a string, is pairs. Pairs whose names are all empty are a list (an
object with a repeated name has a name that is not empty); other pairs
are an object. Any other array is a list or a byte array. A JSON object
with one member, named `utf16` or `float`, is a **tag** (above);
any other JSON object is an object.

**XML variants.** A `CustomDataVar` chunk is a UTF-8 XML document whose
element `variant` holds elements, each with a `runtype` attribute and
either a `value` attribute or child elements. Its tags are read as the TIFF convention reads OME-XML
([TIFF §3](../tiff/spec.md#3-ome-xml), tag scan and attribute values). The document (an
[`Nd2Document`](#type-nd2document)) is its `variant` element as JSON:

| element | as JSON |
|---|---|
| an element with a `value` attribute | that value (below) |
| any other element | the object of its child elements, a member per child by name, in order; or, when two of its children have the same name, a child's name is an array index (as for LV), or it has one child named `utf16` or `float`, the array of pairs `[name, value]`, one per child, in order ([`Nd2Pairs`](#type-nd2pairs)). (A document has no lists, so any array in it is pairs.) |

A value is:

| runtype | and the value | as JSON |
|---|---|---|
| `lx_int8` … `lx_int64` or `lx_uint8` … `lx_uint64` | matches `[+-]?[0-9]+` | an integer: its value, a JSON integer exact (as for LV, above), when it is within its runtype's width (`lx_int<N>` from −2^(N−1) to 2^(N−1) − 1, `lx_uint<N>` from 0 to 2^N − 1); any other is the value as a string, which the runtype does not have ([§12](#12-source-metadata-as-json)) |
| `double` or `float` | is a decimal ([TIFF §3](../tiff/spec.md#3-ome-xml)) | a number: its binary64 value (rounding to nearest), or, when that is not finite or is −0, the tag `{"float": "Infinity"}`, `{"float": "-Infinity"}` or `{"float": "-0"}` |
| `bool` | is `true` or `false` | `true` or `false`, that word |
| otherwise | | the value as a string |

A chunk that is not valid UTF-8 does not decode. Neither does one with a
mismatched or missing end tag, a tag after the `variant` element's end,
a document element other than `variant`, or a `variant` element with a
`value` attribute. An element of a document whose element is a `variant` without a `value`
attribute, nested deeper than the budget `nd2.xml_depth` (the `variant` element is at depth 0, its
children at depth 1), refuses the input (above); a document of another element does not decode,
however deep it nests.

## 6. Example

The root of a file at `https://example.org/a.nd2` with a time loop of 3,
a z loop of 4 (with a negative step, so its z index is flipped) and two
channels:

```json
"refkv_zarrified": {
  "profile": "nd2",
  "version": 0,
  "source": {
    "url": "https://example.org/a.nd2"
  },
  "nd2": {
    "signature": "Ver3.0",
    "chunks": {
      "ImageAttributesLV!": {
        "SLxImageAttributes": {
          "uiWidth": 5,
          "uiWidthBytes": 20,
          "uiHeight": 6,
          "uiComp": 2,
          "uiBpcInMemory": 16,
          "uiBpcSignificant": 12,
          "uiSequenceCount": 12,
          "uiTileWidth": 5,
          "uiTileHeight": 6,
          "eCompression": 2,
          "dCompressionParam": -1.0,
          "ePixelType": 1,
          "uiVirtualComponents": 2
        }
      },
      "ImageMetadataLV!": {
        "SLxExperiment": {
          "eType": 1,
          "uLoopPars": {
            "uiCount": 3,
            "dPeriod": 2500.0,
            "dStart": 0.0,
            "dDuration": 0.0
          },
          "ppNextLevelEx": [
            {
              "eType": 4,
              "uLoopPars": {
                "uiCount": 4,
                "dZStep": -0.5,
                "dZLow": 0.0,
                "dZHigh": 1.5
              }
            }
          ]
        }
      },
      "ImageMetadataSeqLV|0!": {
        "SLxPictureMetadata": {
          "dCalibration": 0.25,
          "dAspect": 1.0,
          "bCalibrated": true,
          "sPicturePlanes": {
            "uiCount": 2,
            "uiCompCount": 2,
            "sPlaneNew": {
              "a0": {
                "sDescription": "DAPI",
                "uiColor": 16711680,
                "uiCompCount": 1
              },
              "a1": {
                "sDescription": "GFP",
                "uiColor": 65280,
                "uiCompCount": 1
              }
            }
          }
        }
      }
    }
  }
}
```

# Part 2. The profile

The ND2 profile of [spec/zarrify.md](../../spec/zarrify.md) is [§7](#7-nd2-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 7. ND2 profile

**Signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/nd2/profile.json](../../formats/nd2/profile.json)): bytes 0–3 of `H` are `DA CE BE 0A`, the chunk
magic ([§7.1](#71-chunks)). A legacy ND2 file, which starts with the JPEG 2000 signature box
`00 00 00 0C 6A 50 20 20 0D 0A 87 0A`, matches no profile's signature and is rejected.

### 7.1 Chunks

An ND2 file (format version 3 or later) is a sequence of **chunks**. A chunk
at offset `o` has a 16-byte header: `u32` magic `0x0ABECEDA`, `u32` name
length `n`, `u64` data length `d` (all little-endian), then `n` bytes of name
(ASCII, NUL-padded), then `d` bytes of data starting at `o + 16 + n`. Every
chunk the zarrifier reads MUST start with the magic, else the input is
rejected; names are not checked except as stated. Reading a chunk's header
means reading its 16 bytes and its `n` bytes of name (both MUST lie within
the file), not its data.

- **Signature:** the chunk at offset 0 MUST be named
  `ND2 FILE SIGNATURE CHUNK NAME01!`, with `n = 32` and `d = 64`. Its data
  starts with `Ver`, decimal digits (the major version `M`), and `.`; `M`
  MUST be at least 3.
- **Chunk map:** the file MUST be at least 40 bytes long; its last 40 bytes
  are the 32 bytes `ND2 CHUNK MAP SIGNATURE 0000001!` and a `u64` offset
  `m`. The chunk at `m` MUST be named `ND2 FILEMAP SIGNATURE NAME 0001!`
  (its name bytes up to the first NUL, or all `n` if there is none). Its
  data is a sequence of records, each a name running up to and including the
  first `!`, then a `u64` offset and a `u64` size (unused). The record named
  `ND2 CHUNK MAP SIGNATURE 0000001!` ends the map: its offset and size, and
  anything after them, are not read. A record (other than the last) that
  runs past the end of the data, or data without that last record, rejects
  the input. The map gives each named chunk's header offset; of duplicate
  names, the last is used. An offset is checked (≤ 2^53 − 1, chunk magic)
  only when that chunk is read.
- **Inflation limit:** a chunk that the convention's [§3](#3-metadata) reads
  (`ImageAttributesLV!`, `ImageMetadataLV!`, `ImageMetadataSeqLV|0!`) and
  that is a compressed record ([the convention §2.2](#22-lite-variant)) inflates to at most
  2^26 bytes (64 MiB, the source metadata's budget, [the convention §5.1](#51-decoded-chunks)),
  the budget `nd2.inflate`, which a caller raises
  ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): past it, the input is a
  budget error naming it; a zarrifier stops inflating there.
- **Record budget:** those three chunks, read in that order, hold at most
  2^20 LV records and byte-array bytes together: each record counts 1, at
  every depth (a level and each of its records), and a byte array (type 9)
  counts its length too. This is the budget `nd2.profile_records`, which a caller
  raises ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): a file
  whose three chunks hold more is a budget error naming it; a zarrifier stops
  decoding there.

### 7.2 Rejection

Except the rejections by the output below, the input is rejected when a rule of
[§7.1](#71-chunks) or [§7.3](#73-frames) fails, and when the convention gives it no layout:
wherever its [§2.2](#22-lite-variant) (for the chunks that its [§3](#3-metadata) reads),
[§3](#3-metadata) or [§4](#4-the-image) says that the input is rejected, or that something MUST hold
and it does not. The chunks that only the source metadata reads
([the convention §5](#5-source-metadata)) never reject the input, but past a budget of the source
metadata's ([the convention §5.1](#51-decoded-chunks)), which refuses it with that budget's error.

**Rejected by the output.** These rejections are refkv's convention's, of the description the
parser returned ([§7.5](#75-the-description)), for an output of refkv's: `uiComp` more than 1024
([§3](#3-metadata)); two loops of one kind in the flattened list ([§3](#3-metadata)); more than
2^16 positions, or more than 2^20 positions × components ([§7.3](#73-frames)); and a scale or
stage translation that is not finite ([§4.3](#43-output)). The components, positions and positions
× components are budgets a caller raises, and their rejections are budget errors naming them
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)). An input that only these reject has an
IR and a description.

### 7.3 Frames

Frame `f` ([the convention §4.1](#41-frames)) is
the chunk named `ImageDataSeq|<f>!`. A frame's data is an 8-byte timestamp followed by its pixels: `uiHeight`
rows of `uiWidthBytes` bytes, each holding `uiWidth × uiComp` samples
(interleaved by component) of `uiBpcInMemory / 8` little-endian bytes,
then padding. Let `R = uiWidth × uiComp × uiBpcInMemory / 8`;
`uiWidthBytes` MUST be at least `R`.

- **Uncompressed:** the zarrifier MUST read the header of every present
  frame (a frame `f < N` that the chunk map names), and reject the file if
  their name lengths `n` are not all the same, or if any one's data length
  `d` is less than `8 + uiHeight × uiWidthBytes` (a header without the
  magic rejects it too, [§7.1](#71-chunks)): the image takes every frame's pixels at the
  same distance from its chunk's offset. Frame `f`'s pixels start at
  `start = o + 16 + n + 8`, where `o` is its chunk's offset from the chunk
  map. (A frame's ranges MUST lie within the file, [§1.2](../../spec/zarrify.md#12-input); its chunk's data
  need not.) Row `r` of the frame is the range
  `(0, start + r × uiWidthBytes, R)`.
  - If `uiWidthBytes = R`, the frame is one chunk, the single range
    `(0, start, uiHeight × R)`.
  - Otherwise (padded rows) the frame is split into **row blocks** of `h`
    rows: block `j` is the ranges of rows `j × h` to `j × h + h − 1`, in
    order. `h` is the largest divisor of `uiHeight` such that every block of
    every present frame has a payload of at most 65519 bytes ([§1.2](../../spec/zarrify.md#12-input)). (`h = 1`
    always qualifies, so padded frames are never rejected for their payload.)
- **Compressed:** `uiWidthBytes` MUST equal `R`. The zarrifier reads every
  present frame's header; the frame is one chunk, the single range
  `(0, o + 16 + n + 8, d − 8)`, a zlib stream of the pixels, and `d` MUST be
  more than 8.

Let `h` be `uiHeight` except for padded rows, where it is the block height.

<a id="type-nd2framechunk"></a>**`Nd2FrameChunk`**, the ranges of a frame's chunk, or of one of
its row blocks, in order; exactly one of these cases applies:

| part | range | presence | value |
|---|---|---|---|
| the frame's pixels | source range `(0, start, uiHeight × R)` | optional | uncompressed, when `uiWidthBytes = R`: the frame, one chunk |
| row `r` of the frame, for `r` from `j × h` to `j × h + h − 1` | source range `(0, start + r × uiWidthBytes, R)` | optional | uncompressed with padded rows: row block `j`, one range per row, in order |
| the zlib stream | source range `(0, o + 16 + n + 8, d − 8)` | optional | compressed: the frame, one chunk |

The output's source table is source 0 alone: the profile defines no data sources.

**Positions.** Each position is an image of two documents
([the convention §4.3](#43-output)), whether or not
any frame is placed at it, and its `omero` lists every component. The number
of positions `P` (the position loop's count, 1 without one) MUST be at most
2^16, and `P × uiComp` at most 2^20, else an output rejects the input ([§7.2](#72-rejection)):
these are the budgets `nd2.positions` and `nd2.position_channels`, which a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)), and the rejection is a budget error
naming the one passed, which states the limit in force (`budget: more than 65536 positions (limit
"nd2.positions")`, `budget: more than 1048576 positions x components (limit
"nd2.position_channels")` at the defaults).

### 7.4 Chunk references

Frame `f` at position `p` (0 without a position loop) is the
entry `<p>/0/c/<coords>` with its ranges ([§7.3](#73-frames), an
[`Nd2FrameChunk`](#type-nd2framechunk)); coords are its `t`, 0 for
`c`, its `z` (each only when its axis is present), then 0, 0. With row
blocks, block `j` is the entry with coords ..., `j`, 0.

### 7.5 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the file, for a projection to read with the IR and its
stored arrays ([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). Its JSON Schema is
[nd2/description.json](description.json). It holds none of an output's decisions: the number of
positions and frames, the axes, the data type and codecs, the row blocks, the calibration, scales,
units and stage translations, the channels and their window ([§4](#4-the-image)), and which decoded
chunks the root's source metadata holds ([§5.1](#51-decoded-chunks)) are the projection's. Of those,
the frames' layout and data type, the loops' order, the positions and frames, the calibration,
scales, units and stage translations, and the channels are refkv's **plan** of the file, made from
the description alone by the function the convention's projection calls, with the schema's own
derived quantities (`derive` in the source model, `rust/refkv-core/src/formats/nd2/schema.json`);
the projection makes the rest. A layout that wants another image makes its own from the description.
The parser checks the file with the same quantities ([§7.2](#72-rejection)), except the rejections
by the output, which the plan checks first; so a description the parser returns has a plan, or one
of those rejections. The description is a JSON object:

| member | value |
|---|---|
| `attributes` | `SLxImageAttributes`'s members as [§3](#3-metadata) reads them (`uiWidth`, `uiHeight`, `uiWidthBytes`, `uiComp`, `uiBpcInMemory`, `uiBpcSignificant`, `eCompression`, `uiTileWidth`, `uiTileHeight`), an absent member at its default; an integer exactly, a number as a number |
| `loops` | the experiment's loops, flattened by [§3](#3-metadata)'s rules (none without `SLxExperiment`): each `kind` (`t`, `z` or `p`), `count` and `depth`, and a time loop's `period` (ms), a z loop's `step` (µm) and `flip` (whether `dZStep` is negative), or a position loop's `stage`, each valid point's `[dPosX, dPosY]` (µm), an absent coordinate null |
| `picture` | `SLxPictureMetadata`'s members as [§3](#3-metadata) reads them (`bCalibrated`, `dCalibration`, `dAspect`, `dStgLgCT11` to `dStgLgCT22`, `dXPos`, `dYPos`, `sPicturePlanes`), an absent member at its default or null without one, `sPicturePlanes` `{}` where absent; of its planes, `uiCount` and `sPlaneNew`, plane `a<i>` for each `i` below `uiCount` the file has, with `sDescription`, `uiColor` (modulo 2^32) and `uiCompCount`; null where the chunk or the member is absent |
| `chunks` | the chunks the IR holds decoded for the source metadata ([§5.1](#51-decoded-chunks)), in the chunk map's order: each `name` (text, [§12](#12-source-metadata-as-json)), `element`, the IR element of its decoding (`lv` or `xml`, [formats/nd2/source-model.md](source-model.md#elements)), and `records`, the LV records and byte-array bytes its decoding spent (0 for an XML variant) |

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 8. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's ND2 profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata: in this
convention none has, so the root alone declares it ([§1](#1-declaration)). The root has, in its
attributes, the members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the CMO of [§1](#1-declaration) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) | required | the property (below) |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "nd2", "version": N, "source": {"url": "<U>", "size": Z}, "nd2": S}
```

`N` is the convention's version, and `S` is the root's **source metadata**, an object whose content
[§5](#5-source-metadata) specifies: what the source's metadata holds, translated by
[§12](#12-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"nd2"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"nd2"` | object | optional | `S`, the root's source metadata, an [`Nd2Root`](#type-nd2root); present only when `S` has at least one member (it always has `signature` and `chunks`) |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the file |
| `size` | integer | optional | `Z`, the file's size in bytes, after `url`: present for a file input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), which every ND2 input is ([§13](#13-the-sources-bytes)) |

There are no other members. The property holds no time and nothing about the program that made
the hierarchy, so that two conforming producers make equivalent hierarchies from the same source. A
separate convention records the program, on the root only: [spec/provenance.md](../../spec/provenance.md),
whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else; that layout is what a producer of the
format writes. A reader ignores the members it does not know, and the convention's JSON Schema
accepts them without checking them.

**The source metadata node.** The group `refkv_source`, a child of the root, is where a convention
puts the source metadata that grows with the data and the source's values kept as arrays. This
convention puts neither there: the node has no source metadata and no arrays, so it has no
`zarr.json`. The references to the source's bytes are under `refkv_source`, as keys that are not
nodes ([§13](#13-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§10](#10-images)) | the images, and the collection's root and `OME` group |
| `zarr_conventions` | [`Declaration`](#type-declaration) | the root, which declares the convention |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 9. Arrays

Every array's `zarr.json` is the JSON object

```json
{
  "zarr_format": 3,
  "node_type": "array",
  "shape": [...],
  "data_type": "...",
  "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [...]}},
  "chunk_key_encoding": {"name": "default", "configuration": {"separator": "/"}},
  "fill_value": 0,
  "codecs": [...],
  "dimension_names": [...],
  "attributes": {}
}
```

with no other members. Chunk keys are `<array path>/c/<i0>/<i1>/...`. A chunk whose data the file
does not contain has no entry (it reads as the fill value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, which [§4.3](#43-output) gives |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | `0` |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json` (an image's is an
[`ImageGroup`](#type-imagegroup), [§10](#10-images)):

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | the members this convention gives: the root's a [`CollectionRoot`](#type-collectionroot), with a [`Declaration`](#type-declaration) ([§8](#8-attributes)), and `OME`'s a [`SeriesGroup`](#type-seriesgroup) ([§10](#10-images)) |

This document names its arrays' type, [`Nd2Array`](#type-nd2array), after this one, by the members
it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape, `codecs` and `dimension_names`); the
members it does not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that order: `t` (time), `c`
(channel), `z`, `y`, `x` (space). `y` and `x` are always present; [§4.3](#43-output) says when the
others are.

**Codecs.** `codecs` is built from these, in the order of their step: at most one codec of each
step, and always one of step 2.

| step | codec | when |
|---|---|---|
| 1 | `{"name": "transpose", "configuration": {"order": [...]}}` | a chunk's bytes hold the channel axis last ("interleaved"). `order` lists the array's axis indices in stored order: every axis except `c` in array order, then `c` |
| 2 | `{"name": "bytes"}` (no `configuration`) | a 1-byte data type |
| 2 | `{"name": "bytes", "configuration": {"endian": "little"}}` | a larger data type |
| 3 | `{"name": "numcodecs.zlib", "configuration": {"level": 1}}` | the bytes are zlib streams (RFC 1950) |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name, zarr-python's own (and its names for numcodecs' codecs):

| codec | whose name | its Python package |
|---|---|---|
| `bytes` | zarr-python | zarr-python |
| `numcodecs.zlib` | zarr-python | zarr-python |
| `transpose` | zarr-python | zarr-python |

## 10. Images

An image is a group whose `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M}}`, where `M` is the OME-NGFF 0.5
object below, and no other member is allowed: an ND2 image does not declare the convention
([§1](#1-declaration)). `M` is:

```json
{
  "version": "0.5",
  "multiscales": [{
    "name": "...",
    "axes": [{"name": "t", "type": "time", "unit": "second"}, ...],
    "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [...]}]}]
  }],
  "omero": {"channels": [...]}
}
```

Its types, from the group's document down:

<a id="type-imagegroup"></a>**`ImageGroup`**, an image's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `ome`, an [`OmeImage`](#type-omeimage) |

<a id="type-omeimage"></a>**`OmeImage`**, `M`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`Multiscale`](#type-multiscale) | required | one multiscale |
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`; in this convention every image has it ([§4.3](#43-output), **omero**) |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | optional | present only when the convention gives one: in this convention, always, `"position <p>"` ([§4.3](#43-output)) |
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's arrays, in their order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | the pyramid levels, full resolution first: in this convention one, the array `0` |

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"t"`, `"c"`, `"z"`, `"y"` or `"x"` (**Axes**, [§9](#9-arrays)) |
| `type` | string | required | `"time"` for `t`, `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | an OME-NGFF unit ([§11](#11-units)), only when [§4.3](#43-output) gives one (**Units and scales**) |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"` |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), followed by a [`Translation`](#type-translation) only where [§4.3](#43-output) gives one (**Stage positions**) |

<a id="type-scale"></a>**`Scale`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"scale"` |
| `scale` | array of number | required | one number per axis |

<a id="type-translation"></a>**`Translation`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"translation"` |
| `translation` | array of number | required | one number per axis ([§11](#11-units), **Translations**) |

<a id="type-omero"></a>**`Omero`**:

| member | type | presence | value |
|---|---|---|---|
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per channel, as [§4.3](#43-output) gives them |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present when [§4.3](#43-output) gives the channel a window: for every data type but `float32` |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

**A collection.** The ND2 source holds an image per position, laid out as a **bioformats2raw
collection** (the OME-NGFF 0.5 `bioformats2raw.layout`), whose
<a id="table-collection"></a>entries are:

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`CollectionRoot`](#type-collectionroot) | the root, which declares the convention ([§8](#8-attributes)) |
| `OME/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`SeriesGroup`](#type-seriesgroup) | the list of the images |
| `<k>/zarr.json` | group | [`ImageGroup`](#type-imagegroup) | image `k`, numbered from 0 |

`<k>` is an image's index in decimal (the position `<p>` of [Layout](#layout)). The collection
always has at least one image ([§4.3](#43-output)).

<a id="type-collectionroot"></a>**`CollectionRoot`**, the root's attributes:

| member | type | presence | value |
|---|---|---|---|
| `ome` | object | optional | `{"version": "0.5", "bioformats2raw.layout": 3}`, present when the collection has an image: in this convention, always |
| `zarr_conventions`, `refkv_zarrified` | | required | a [`Declaration`](#type-declaration) |

<a id="type-seriesgroup"></a>**`SeriesGroup`**, `OME/zarr.json`'s attributes; it declares no convention:

| member | type | presence | value |
|---|---|---|---|
| `ome` | object | required | `{"version": "0.5", "series": [...]}`, `series` the images' paths, `"0"`, `"1"`, ..., in order |

## 11. Units

The convention's units are the OME-NGFF units `micrometer` and `second`, which
[§4.3](#43-output) gives the axes (**Units and scales**); it reads no unit symbol from the source.

**Translations.** Where the convention places an image in space ([§4.3](#43-output), **Stage
positions**), the translation applies to every level (an ND2 image has one), and is 0 for every
axis it does not name. A position given for the center of an image of level-0 size `W0 × H0` with x
and y scales `sx`, `sy` becomes the translation `x = cx − W0 × sx / 2`, `y = cy − H0 × sy / 2`
(products first).

## 12. Source metadata as JSON

[§5](#5-source-metadata) lists, for the root, the source's fields and how each becomes a member of
`S`. Unless it says otherwise:

- **Names.** A field's member is named as ND2 names the field, and members appear in the order the
  section lists them. A field the source does not have is absent (not `null`). The order of an
  object's members is not significant: producers compare JSON values
  ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)), and a JavaScript producer
  cannot keep integer-like names in place.
- **Values** become JSON by their kind, as the table says; this document names these types in its
  own tables:

  | kind of value | type | JSON |
  |---|---|---|
  | an integer | <a id="type-integer"></a>`Integer` | a JSON integer (an optional `-` and decimal digits, without a fraction or an exponent) of its exact value, whatever its magnitude |
  | a floating-point number | <a id="type-float"></a>`Float` | a number, the source's value converted to binary64 exactly (a binary32 value included); NaN, +∞ and −∞ are the strings `"NaN"`, `"Infinity"` and `"-Infinity"`, as Zarr fill values are. −0 may be written as `0` or `-0.0`; the two are equal |
  | a text field | <a id="type-text"></a>`Text` | a **text value**: a string, or the object `{"latin1": T}` (below) |
  | a name taken from the source (a chunk's name) | <a id="type-name"></a>`Name` | a string, read as a text value is but without the tag: UTF-8 if valid, else ISO 8859-1 |
  | an array of values | `array of T` | an array, in order |
  | opaque bytes (binary fields and payloads the convention does not decode) | <a id="type-base64"></a>`Base64` | the string of their base64 encoding (RFC 4648 §4, with padding) |

- **Text values.** A fixed-size character field's text is its bytes up to the first NUL (all of
  them if there is none). If the bytes are valid UTF-8, the text value is the JSON string they
  encode. Otherwise it is the object `{"latin1": T}`, where `T` is the string in which each byte
  `b` is the code point U+00`bb` (ISO 8859-1, not windows-1252, which some decoders give for that
  label). The tag keeps two byte strings that would read alike apart (`C3 A9` is `"é"`, `E9` is
  `{"latin1": "é"}`), so the bytes can always be recovered.
- **Names from the source.** When two names of one object read alike, the first, in the order the
  convention gives, is kept and the others are left out (their values are not read).

Producers compare these as JSON values: numbers by their values (an integer exactly, every digit),
strings by their characters ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).

An `Integer` past 2^53 − 1 in magnitude has more digits than a binary64 value holds, so a consumer
that needs its exact value parses integers as big integers. In JavaScript, `JSON.parse` with a
reviver that turns into a `BigInt` only a number whose source text (`context.source`) matches
`^-?(0|[1-9][0-9]*)$` and that lies outside −(2^53 − 1) to 2^53 − 1 (any other number, one with a
fraction or an exponent among them, stays a binary64); an engine whose `JSON.parse` gives a reviver
no source text needs a lossless JSON parser instead. Python's `json` module reads every integer
exactly. Where the convention reads an integer from decimal text, it reads it within the range ND2
declares for the value (an XML variant's by its runtype, [§5.1](#51-decoded-chunks)), or, where
ND2 declares none, within a range the convention sets and says: an integer outside that range is
no value of the format, and the convention reads it as it reads text that is not a number. An
integer of the source's binary fields is within its field's width.

These rules apply to values the convention translates from the source's bytes; it copies no JSON
document of the source.

## 13. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by ND2's own
specification. Every ND2 input is a file ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): the
entry `refkv_source/file` is a reference whose single range is `(0, 0, Z)`, the whole file, `Z` its
size, and the root's [`Source`](#type-source) has the member `size`, `Z`. There is no such entry
when `Z` is 0.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/file` | object | the reference `(0, 0, Z)` | the file's bytes, whole; present when `Z` is not 0 |

No Zarr v3 or Zarr v2 reader opens a node at `refkv_source/file`.

**Checking the source** (informative). The source an archive references may change after it is made:
a file re-published under one name. The source table pins the file
([spec/refkv.md §5.1](../../spec/refkv.md#51-pins)) with its size, and its strong ETag when every response
gave the same one ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)). A reader that reads any range of
it, a chunk's or this entry's, fails rather than return the bytes of a file whose pin no longer
holds; but a size pin does not tell apart two files of one size. An archive made with checksums
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), **Checksums**) also carries the CRC-32C of each
referenced range, `refkv_source/file`'s among them: reading that entry whole checks the whole file
against the bytes the archive was made from, which a size pin does not, and which no ETag gives for
a local file or for a server that sends none. refkv's `refkv.build.read_source`, which re-parses the
file for what the convention does not present, compares the file's size with the one the root
records.

These entries are references, not nodes.
