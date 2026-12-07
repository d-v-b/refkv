# N5

The Zarr v3 layout of an N5 container, and its attributes. The rules this
convention shares with refkv's other conventions are stated in
[Part 3](#part-3-the-conventions-general-rules), for it alone. How refkv produces this layout as a reference store
from a listed store is the N5 profile, [Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `ad5d4c39-c69e-48f7-a3ef-4cc8c607d416` ·
Schema: [schema.json](schema.json)

Changes: [changes/n5/](changes/), one file per change.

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
   hierarchy references the source's bytes, whole ([§14](#14-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is on the source metadata node ([§9](#9-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

This convention gives a layout only to the containers that meet its
requirements. Where it says that "the input is rejected", or that
something MUST hold, a container that fails has no layout under this
convention, and the profile rejects it.

An N5 container (the N5 specification, version 4.0.0 and the 2.x versions
before it) is a hierarchy of groups and datasets. Each may have an
`attributes.json` document; a dataset's holds its shape, block size, data
type and compression. A dataset's blocks are objects at keys
`<dataset>/<i0>/<i1>/…`, each a header (mode, number of dimensions and the
block's size along each) followed by the elements in column-major (first
index fastest) order, big-endian, compressed as a whole.

The output is a Zarr v3 hierarchy with a node at the path of every N5 node.
Each N5 dataset becomes an array that reads the blocks with the
**`n5_default`** codec of the zarr-extensions registry
(`codecs/n5_default`), and each chunk holds a whole block object, header
included: the codec parses the header, so a block that is smaller than the
block size (the truncated edge blocks Java N5 writes) or larger (padded
ones) reads correctly. Every object of the container that is not a block
is kept whole, the nodes' documents among them ([§6](#6-other-objects)).

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`N5Group`](#type-n5group) | the root, when it is a group ([§2](#2-nodes)) |
| `zarr.json` | array | [`N5Array`](#type-n5array) | the root, when it is a dataset ([§3](#3-datasets)) |
| `zarr.json#/attributes/ome` | attribute | [`N5Ome`](#type-n5ome) | when the root is a group that [§4](#4-multiscale-images) recognizes as a multiscale image |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | `[C]`, `C` the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"n5"`, `version` the convention's version, `source.url` the store's URL, ending in `/` |
| `zarr.json#/attributes/refkv_zarrified/n5` | attribute | [`N5Node`](#type-n5node) | the root's source metadata ([§5](#5-source-metadata)), when it has any |
| `<path>/zarr.json` | group | [`N5Group`](#type-n5group) | every other group, explicit or implicit ([§2](#2-nodes)) |
| `<path>/zarr.json` | array | [`N5Array`](#type-n5array) | every other dataset ([§3](#3-datasets)) |
| `<path>/zarr.json#/attributes/ome` | attribute | [`N5Ome`](#type-n5ome) | an explicit group that [§4](#4-multiscale-images) recognizes as a multiscale image |
| `<path>/zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | `[C]`, `C` the CMO of [§1](#1-declaration), on a node that has source metadata |
| `<path>/zarr.json#/attributes/refkv_zarrified` | attribute | [`NodeProperty`](#type-nodeproperty) | `{"n5": S}`, on a node that has source metadata ([§1](#1-declaration)) |
| `<path>/zarr.json#/attributes/refkv_zarrified/n5` | attribute | [`N5Node`](#type-n5node) | `S`, the node's source metadata ([§5](#5-source-metadata)) |
| `<block>` | chunk | [`N5Object`](#type-n5object) | each present chunk of the root, when it is a dataset ([§3.1](#31-chunks)) |
| `<path>/<block>` | chunk | [`N5Object`](#type-n5object) | each present chunk of the dataset at `<path>` ([§3.1](#31-chunks)) |
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node, when it has source metadata ([§6](#6-other-objects)). Under a root dataset, a plain key of the archive |
| `refkv_source/zarr.json#/attributes/refkv_zarrified/n5` | attribute | [`N5Listing`](#type-n5listing) | `refkv_source`'s source metadata ([§6](#6-other-objects)) |
| `refkv_source/objects/<k>` | object | [`N5Object`](#type-n5object) | each object that is not empty and not a present chunk's, a node's `attributes.json` or an other object, kept whole ([§6](#6-other-objects), [§14](#14-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<path>` | a node's path, the path of a directory of the store ([§2](#2-nodes)); it stands for one or more segments |
| `<block>` | a chunk key's indexes below its dataset ([§3.1](#31-chunks)), `i0/i1/…/i(n−1)`, each in decimal without leading zeros; it stands for `n` segments |
| `<k>` | the object's key, its last segment escaped ([§14](#14-the-sources-bytes)); it stands for one or more segments |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source
metadata ([§5](#5-source-metadata)), if it has any, as the member `"n5"`, and so does
`refkv_source` when it has source metadata ([§6](#6-other-objects)). Every other
node that has source metadata ([§5](#5-source-metadata)) declares it with `{"n5": S}`.
Its CMO is:

```json
{
  "uuid": "ad5d4c39-c69e-48f7-a3ef-4cc8c607d416",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/n5/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/n5/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a N5 source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables) says how to read
this and the other type tables), with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"ad5d4c39-c69e-48f7-a3ef-4cc8c607d416"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/n5/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-n5-v<N>/formats/n5/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/n5/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-n5-v<N>/formats/n5/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a N5 source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, its tags and the URLs at each, and what a reader does with a version it
does not know, are those of [spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and
versions**.


## 2. Nodes

The **candidates** are the directories `D` (the root included) for which
the store has an object `D/attributes.json` (`attributes.json` for the
root). Each candidate's document is read ([spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents)) and MUST be a JSON object;
otherwise the input is rejected. A document longer than the caller's limit `json_bytes`, or nesting
deeper than its limit `json_depth` (2^24 bytes and 256 unless the caller sets them,
[spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)), is refused as past that budget, naming it, as in
`budget: attributes.json: JSON nests more than 256 deep (limit "json_depth")`.

Candidates are classified from the root down (in order of their number of
segments):

- a candidate inside a dataset (a proper descendant of a directory that is
  a dataset) is **not a node**, and its document is neither read nor
  checked: it, and the blocks of such a nested dataset, are other objects
  ([§6](#6-other-objects));
- otherwise, a candidate whose document has a member `dimensions` is a
  **dataset**;
- otherwise, it is an **explicit group**.

Every directory that is a proper ancestor of a dataset or an explicit
group, and is not one itself, is an **implicit group** (N5 has no document
for a group without attributes; any directory on a file system is a group,
and an object store has directories only as key prefixes). No other
directory is a node: a directory that leads to no `attributes.json` (for
example a directory of other files) is not a node, and its objects are
other objects ([§6](#6-other-objects)).

The hierarchy has one `zarr.json` per node, at `<path>/zarr.json`
(`zarr.json` for the root). A dataset's is [§3](#3-datasets)'s
[`N5Array`](#type-n5array); a group's is
`{"zarr_format": 3, "node_type": "group", "attributes": A}`:

<a id="type-n5group"></a>**`N5Group`**, a group's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | for an implicit group, `{}` (the root's has the declaration of [§1](#1-declaration)); for an explicit group, `A`, which holds the member `ome`, an [`N5Ome`](#type-n5ome), when [§4](#4-multiscale-images) applies, and then the members of a [`Declaration`](#type-declaration), the declaration of [§1](#1-declaration) (on the root, and on a group that has source metadata) |

## 3. Datasets

A dataset's document MUST have these members, or the input is rejected:

| member | value |
|---|---|
| `dimensions` | an array of `n` integers ([spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents)), `1 ≤ n ≤ 32`, each from 0 to 2^53 − 1: the size along each dimension |
| `blockSize` | an array of `n` integers, each from 1 to 2^31 − 1 |
| `dataType` | one of the strings in the table below |
| `compression`, or else `compressionType` (below) | the compression: an object whose member `type` is a string |
| `compressionType`, if there is no member `compression` | the compression: a string `t`, which is read as the object `{"type": t}` (N5 before version 1.0.0) |

The parser holds a dataset whatever its number of dimensions: the bound `n ≤ 32` is the
projection's, of the arrays it presents (the source model's `max_dimensions`), and it rejects the
input with the same message at a dataset of more, once the parser has read the container without
finding another fault.

| `dataType` | Zarr `data_type` | bytes per element `b` |
|---|---|---|
| `uint8`, `int8` | `uint8`, `int8` | 1 |
| `uint16`, `int16` | `uint16`, `int16` | 2 |
| `uint32`, `int32`, `float32` | `uint32`, `int32`, `float32` | 4 |
| `uint64`, `int64`, `float64` | `uint64`, `int64`, `float64` | 8 |

Any other `dataType` (such as `string` or `object`) rejects the input.

**Dimension order.** The array's axes are the N5 dimensions in the order
`dimensions` lists them: the shape is `dimensions` and the chunk shape is
`blockSize`, neither reversed. N5 stores a block's elements with the first
dimension fastest; the `transpose` codec inside `n5_default` (order
`[n−1, …, 0]`) turns that layout into the array's. This is the convention of
the `n5_default` README's example (`examples/zstd_array`, where
`dimensions [256, 128]` becomes `shape [256, 128]`) and of `zarr-n5`, and it
is what makes block keys and chunk keys agree: the block at `i0/i1/…/i(n−1)`
is the chunk whose index along dimension `k` is `ik`.

**Compression.** The compression object's `type` selects the bytes-to-bytes
codec `C`, or none:

| `type` | `C` | members `C` carries |
|---|---|---|
| `raw` | none | `type` |
| `gzip` | `{"name": "gzip", "configuration": {"level": L}}` if the member `useZlib` is absent or `false`; `{"name": "numcodecs.zlib", "configuration": {"level": L}}` if it is `true` | `type`, `useZlib`, `level` |
| `zstd` | `{"name": "zstd", "configuration": {"level": L, "checksum": false}}` | `type`, `level` |
| `blosc` | `{"name": "blosc", "configuration": {"cname": c, "clevel": l, "shuffle": s, "typesize": b, "blocksize": k}}`, see below | `type`, `cname`, `clevel`, `shuffle`, `blocksize` |
| anything else, among them `lz4`, `xz`, `bzip2` and `jpeg` | rejected | |

The values of the codecs, from the compression object's members:

| value | member | MUST be | when the member is absent |
|---|---|---|---|
| `C`'s name, for `gzip` | `useZlib` | a boolean: `numcodecs.zlib` if it is `true`, `gzip` if it is `false`. Java N5 writes a gzip stream (RFC 1952) unless `useZlib` is true, when it writes a zlib stream (RFC 1950) | `gzip` |
| `L`, for `gzip` | `level` | an integer from −1 to 9; `L` is that integer, except that −1 (the default of Java's `Deflater`, which Java N5 writes) is 6, the level it stands for (the Zarr v3 `gzip` and `numcodecs.zlib` codecs take 0 to 9) | 6 |
| `L`, for `zstd` | `level` | an integer from −131072 to 22 (zstd's levels, which the Zarr v3 `zstd` codec takes); `L` is that integer | 3, the default of n5-zstandard |
| `c`, for `blosc` | `cname` | one of `blosclz`, `lz4`, `lz4hc`, `snappy`, `zlib` and `zstd` | rejected |
| `l`, for `blosc` | `clevel` | an integer from 0 to 9 | rejected |
| `s`, for `blosc` | `shuffle` | an integer 0, 1 or 2, for which `s` is `"noshuffle"`, `"shuffle"` or `"bitshuffle"` | rejected |
| `k`, for `blosc` | `blocksize` | an integer from 0 to 2^31 − 1 | 0 |
| `b`, for `blosc` | | the bytes per element | |

Any other value rejects the input. (A level only matters when encoding; the codec carries it
so that the compression can be recovered.) `blosc` is the n5-blosc compression. (A blosc
stream describes itself, so every n5-blosc block decodes with the Zarr `blosc` codec; these
checks make its configuration exactly the compressor's.)

The compression object's members that `C` does not carry (such as
n5-blosc's `nthreads`) are not read here; they are kept in the source
metadata ([§5](#5-source-metadata)).

**The array.** The dataset's `zarr.json` is the object

```json
{
  "zarr_format": 3,
  "node_type": "array",
  "shape": dimensions,
  "data_type": "...",
  "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": blockSize}},
  "chunk_key_encoding": {"name": "v2", "configuration": {"separator": "/"}},
  "fill_value": 0,
  "codecs": [{"name": "n5_default", "configuration": {"codecs": [T, B, C]}}],
  "attributes": A
}
```

with the member `"dimension_names"` only when [§4](#4-multiscale-images) gives the array axis
names, and no other members:

<a id="type-n5array"></a>**`N5Array`**, a dataset's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `dimensions` |
| `data_type` | string | required | from `dataType`, by the table of data types above |
| `chunk_grid` | object | required | regular, its chunk shape `blockSize` |
| `chunk_key_encoding` | object | required | `{"name": "v2", "configuration": {"separator": "/"}}` |
| `codecs` | array of object | required | `[{"name": "n5_default", "configuration": {"codecs": [T, B, C]}}]`, the codecs of `n5_default` below |
| `dimension_names` | array of string | optional | only when [§4](#4-multiscale-images) gives the array axis names: those names, in array order |
| `attributes` | object | required | `A`: the members of a [`Declaration`](#type-declaration), the declaration of [§1](#1-declaration), with the dataset's source metadata ([§5](#5-source-metadata)), when it has any (and on the root, which always declares the convention); otherwise `{}` |

The codecs of `n5_default`, in this order:

| codec | value | when |
|---|---|---|
| `T` | `{"name": "transpose", "configuration": {"order": [n−1, …, 1, 0]}}` | always |
| `B` | `{"name": "bytes", "configuration": {"endian": "big"}}` | `b > 1` |
| `B` | `{"name": "bytes"}` | `b = 1` |
| `C` | the compression codec | when there is one; it is left out (the list is `[T, B]`) when there is none |

N5 has no fill value; blocks that do not exist read as 0.

### 3.1 Chunks

The **chunk keys** of a dataset at path `D` are `D/i0/i1/…/i(n−1)` (or
`i0/…/i(n−1)` for a dataset at the root), where each `ik` is the decimal
form of an integer with `0 ≤ ik < ceil(dimensions[k] / blockSize[k])`,
without leading zeros (`0` itself is the only form of zero). A dataset with
a zero in `dimensions` has no chunk keys. Its chunk objects ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) are the
store's objects with these keys, whatever their size; every other object
under `D` (an object whose name is not a chunk key, or whose index is
outside the grid) is an other object ([§6](#6-other-objects)).

Each chunk is present when its object is (and is not empty): its bytes
are the whole block object, header included, which the `n5_default` codec
decodes. Every other chunk is absent and reads as 0. An empty chunk object
is one of [§6](#6-other-objects)'s empty objects, whose key is kept there. (N5 readers fail on
an empty block, which an interrupted write can leave behind, rather than
read it as absent; the key records that the object was there.)

<a id="type-n5object"></a>**`N5Object`**, a present chunk, or an other object
([§6](#6-other-objects)): the whole of an object of the store, of size `s > 0`:

| part | range | presence | value |
|---|---|---|---|
| the object | source range `(i, 0, s)` | required | every byte of the object (for a chunk, the block, header included), `i` its own `url` source ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) |

An N5 block declares its **mode** in its header:

| mode | value |
|---|---|
| default | 0 |
| varlength | 1 |
| object | 2 |

Only default-mode blocks hold an array of the dataset's
shape, and nothing in a dataset's attributes says which mode its blocks
use, so the zarrifier, which reads no block ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)), cannot know it. The
output always uses `n5_default`. A reader decoding a block whose mode is
not default, or whose header's number of dimensions is not `n`, fails on
that chunk (the `n5_default` codec rejects it, as its README requires);
the rest of the array reads normally.

## 4. Multiscale images

A group may describe a multiscale image in one of two widely used N5
conventions: COSEM (as on OpenOrganelle) and n5-viewer (as written by
BigDataViewer, Fiji's N5 plugins and Paintera). For each explicit group `G`
whose document has no member `ome`, the zarrifier tries COSEM first and
then n5-viewer; the first that **recognizes** `G` gives the OME-NGFF 0.5
object `M`, and `G`'s attributes get the member `"ome": M`. If neither
does, `G` has no `ome`. (A group recognized by both, such as
OpenOrganelle's, which have COSEM `multiscales` and n5-viewer `scales`,
uses COSEM.) Whatever is recognized, the N5 attributes themselves are in the source metadata ([§5](#5-source-metadata)).

**Levels.** A **level path** is a string of one or more segments separated
by `/`, none of them empty, `.` or `..`. It names the node at `G`'s path
joined with it, which MUST be a dataset.

**Axis types.** An axis named `x`, `y` or `z` is a space axis, `t` a time
axis, and `c` a channel axis; any other name is a custom axis (no type).
The axes are **valid** when their names are nonempty and distinct and, in
array order, they are at most one time axis, then at most one channel or
custom axis, then two or three space axes, as OME-NGFF 0.5 requires.

**Units.** A unit string maps by [§12](#12-units)'s table; a string that is already one
of that table's unit names (`micrometer`, `nanometer`, …, `hour`) is kept
as it is. Any other string gives no unit.

**COSEM.** `G` is recognized when all of these hold:

- its member `multiscales` is a nonempty array whose first element `m` is
  an object whose member `datasets` is a nonempty array of objects (only
  `m` is read);
- every element `d` of `datasets` has a member `path` that is a level path,
  and its **transform** is `d`'s member `transform` if `d` has one, and
  otherwise the member `transform` of the level's dataset document; the
  transform is an object with the members of the table below, where `n` is
  the level's number of dimensions;
- every level has the same `n`, and after the reordering below the same
  axes and the same units;
- the axes are valid.

| member | value |
|---|---|
| `axes` | an array of `n` strings |
| `scale` | an array of `n` numbers, each positive |
| `translate` | an array of `n` numbers, or absent (zeros) |
| `units` | an array of `n` strings, or absent (no units) |
| `order` | the string `"C"` or `"F"`, or absent (`"C"`) |

COSEM lists a transform's values in C order, the reverse of N5's dimension
order (OpenOrganelle's `fibsem-uint16/s0` has `dimensions` `[12000, 1600,
6368]` in the order x, y, z, and the transform `"axes": ["z", "y", "x"]`),
unless its `order` is `"F"`. So, for order `"C"`, `axes`, `scale`,
`translate` and `units` are each reversed onto the dimension order; for
`"F"` they are used as they are. Then `M` is

```json
{"version": "0.5", "multiscales": [{
  "name": ...,
  "axes": [{"name": a, "type": ..., "unit": ...}, ...],
  "datasets": [{"path": path, "coordinateTransformations": [
    {"type": "scale", "scale": [...]},
    {"type": "translation", "translation": [...]}]}, ...]
}]}
```

with `name` only when `m`'s member `name` is a string (it is that string);
each axis with `type` only when it has one and `unit` only when its unit
maps; and the datasets in `datasets`' order, each with its path as written
and the scale and translation of its transform (the translation always
present, zeros when `translate` is absent). Its types:

<a id="type-n5ome"></a>**`N5Ome`**, `M`, a recognized group's `ome`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`N5Multiscale`](#type-n5multiscale) | required | one multiscale |

<a id="type-n5multiscale"></a>**`N5Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | optional | COSEM only: `m`'s member `name`, present only when it is a string |
| `axes` | array of [`N5Axis`](#type-n5axis) | required | one per dimension, in array order (the dimension order) |
| `datasets` | array of [`N5Dataset`](#type-n5dataset) | required | the levels: for COSEM in `datasets`' order, for n5-viewer `s0`, …, `s(k−1)` |

<a id="type-n5axis"></a>**`N5Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | the axis's name |
| `type` | string | optional | present only when the axis has a type (**Axis types**): `"space"` for `x`, `y` and `z`, `"time"` for `t`, `"channel"` for `c`; a custom axis has none |
| `unit` | string | optional | present only when the axis's unit maps (**Units**): for n5-viewer, the unit of every space axis |

<a id="type-n5dataset"></a>**`N5Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level path, as written (COSEM), or `s<i>` (n5-viewer) |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), then a [`Translation`](#type-translation), always present |

**n5-viewer.** `G` is recognized when all of these hold:

- the **levels** are found by the first of these that applies:
  - `G` has a member `scales`: it is a nonempty array of `k` arrays, each of
    `n` positive numbers, the **factors** of level `i`; the levels are the
    datasets `s0`, …, `s(k−1)` (level paths), each with `n` dimensions;
  - otherwise: `s0` and `s1` are datasets, and the levels are `s0`, `s1`,
    …, `s(k−1)` for the largest `k` such that each of them is a dataset;
    the factors of `s0` are its member `downsamplingFactors` if it has one,
    else `n` ones; the factors of each later level are its member
    `downsamplingFactors`, which it MUST have; each `downsamplingFactors` is
    an array of `n` positive numbers, and every level has the `n`
    dimensions of `s0`;
- the **resolution** `r` and the **unit**: the member `pixelResolution` of
  `G`, or, if `G` has none, of `s0`'s document. It is either an object with
  `dimensions`, an array of `n` positive numbers (`r`), and optionally
  `unit`, a string; or an array of `n` positive numbers (`r`, no unit). If
  neither document has `pixelResolution`, `r` is `n` ones and there is no
  unit. (`pixelResolution` is in dimension order.)
- the **axes**: `G`'s member `axes`, an array of `n` strings, if it has
  one; else `["x", "y"]` for `n = 2` and `["x", "y", "z"]` for `n = 3`
  (for any other `n`, `G` is not recognized). The axes are valid.

Any member above that is present but not of the stated form means `G` is
not recognized. Then `M` is as for COSEM, without `name`, with the datasets
`s0`, …, `s(k−1)`, each with a scale and a translation: along dimension
`j`, level `i`'s scale is `r[j] × factors_i[j]` and its translation is
`((factors_i[j] − 1) / 2) × r[j]`, since N5's downsampling (as BigDataViewer
and the N5 tools do it) centers a downsampled voxel on the voxels it
averages. The unit, if it maps, is the unit of every space axis.

**Dimension names.** OME-NGFF 0.5 requires every level array to have
`dimension_names` equal to its image's axis names. Groups are considered in
ascending order of path (compared as UTF-8). A group that is recognized,
but one of whose levels is already a level of an earlier recognized group
with different axis names, is not recognized after all: it gets no `ome`. (An array can only have one set of
`dimension_names`, so the later image could not be valid 0.5.) Each level of
each recognized group then gets `"dimension_names"`: the axis names in
array order.

## 5. Source metadata

A node's source metadata `S` ([§9](#9-attributes)) is
the object

```json
{"attributes": A, "metadata": M}
```

where each member is present only when its value is not empty, and
the node has source metadata only when `S` has a member. An implicit group,
which has no document, has none. Each node's document is also kept whole,
byte for byte, under `refkv_source/objects/` ([§6](#6-other-objects)).

<a id="type-n5node"></a>**`N5Node`**, a node's `S`:

| member | type | presence | value |
|---|---|---|---|
| `attributes` | object | optional | `A`, present when not empty: the node's `attributes.json` document without its **layout members**, the container's version `n5`, and, for a dataset, `dimensions`, `blockSize`, `dataType`, `compression` and `compressionType`. It is the user's attributes and those of the multiscale conventions (`pixelResolution`, `transform`, `scales`, ...), unchanged. (A group's `dataType` or `compression` is not a layout member: it describes no dataset.) Every member is under the key, so none can collide with `ome` or with the conventions of the Zarr v3 hierarchy; a document that has its own `refkv_zarrified` or `zarr_conventions` nests them there |
| `metadata` | [`N5Metadata`](#type-n5metadata) | optional | `M`, present when not empty |

<a id="type-n5metadata"></a>**`N5Metadata`**, `M`: the layout members that the Zarr v3
metadata does not reproduce, in this order:

| member | type | presence | value |
|---|---|---|---|
| `n5` | any JSON value | optional | the member as written, when the document has it |
| `compression` | object | optional | for a dataset: the object of the compression object's members that its codec does not carry ([§3](#3-datasets)), when there is any |
| `compressionType` | any JSON value | optional | for a dataset whose document has both `compression` and `compressionType`: the member as written ([§3](#3-datasets) reads only `compression`) |

What `S` leaves out, the Zarr v3 metadata holds: `dimensions`, `blockSize`,
`dataType`, and the compression's `type` and the members its codec
carries. What neither keeps is layout: whether a default level was written
(or was −1 rather than 6), whether `useZlib` was `false` or absent, and
whether an old container wrote `compressionType` rather than `compression`.
So a node's document is recovered from its `zarr.json`: the members that [§3](#3-datasets)
reads back from the Zarr v3 metadata (`dimensions` the shape, `blockSize`
the chunk shape, `dataType` the data type, `compression` from the codec),
then those of `A`, and those of `M` set over them (the members of
`M.compression` over the compression object).

Members are copied as [spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents)
reads them, except that a number written as an integer (a JSON number
with no fraction and no exponent) is kept exactly, every digit, beyond
2^53 − 1 too, and is written back so. Any other number is its binary64
value, and a number whose binary64 value is infinite still rejects the
input. Where [§3](#3-datasets) and [§4](#4-multiscale-images) use a number (a size, a level, a scale), they use
its binary64 value.

Everything else the store holds is in its objects' bytes, which the hierarchy references under
`refkv_source/objects/` ([§6](#6-other-objects), [§14](#14-the-sources-bytes)).

## 6. Other objects

An **other object** is an object of the store
([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) whose size is not
0 and which is neither the `attributes.json` of a node (an explicit group
or a dataset, [§2](#2-nodes)) nor a chunk object of a dataset ([§3.1](#31-chunks)), whatever its
size. Among them are READMEs and other files a writer put next to the
data, the objects of directories that are not nodes, the objects under a
dataset that are not chunk keys, and a dataset nested in a dataset (its
`attributes.json` and its blocks), which is not a node ([§2](#2-nodes)). Each is kept
whole, and so is the `attributes.json` of each node: the hierarchy has the key
`refkv_source/objects/<k>`, where `k` is the object's key, escaped as
[§14](#14-the-sources-bytes) says, and its bytes are the object's. (An
empty object holds nothing, and has no key: `empty` names it, below.)

**Escaping.** `k`'s last segment is escaped as [§14](#14-the-sources-bytes) says.

**Empty objects.** The **empty objects** are the store's objects of size
0, the empty chunk objects ([§3.1](#31-chunks)) among them. They have no key in
the hierarchy, and their keys are the member `empty` of `refkv_source`'s source metadata; the
recorded **ignored keys** of
[spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs) are its member
`ignored`.

**`refkv_source`.** When `refkv_source`'s source metadata has a member, and the root is a group,
the hierarchy has the group `refkv_source`, a child of the root (the
source metadata node of [§9](#9-attributes)), whose
`zarr.json` is `{"zarr_format": 3, "node_type": "group", "attributes": A}`,
`A` declaring the convention ([§1](#1-declaration)) with the source metadata
[`N5Listing`](#type-n5listing) (not a node's `S` of [§5](#5-source-metadata)); the objects' keys
are below it, and the directories between it and the objects are not
nodes and have no `zarr.json`. A hierarchy that then has a node ([§2](#2-nodes)) at
the path `refkv_source`, or below it, is rejected, since its keys would mix
with these. When the root is an array, which can have no children, the
same keys (`refkv_source/zarr.json` and the objects' keys) are
plain keys of the archive under `refkv_source/`, which a Zarr reader that
opens the root never reads as nodes.

<a id="type-n5listing"></a>**`N5Listing`**, `refkv_source`'s source metadata:

| member | type | presence | value |
|---|---|---|---|
| `empty` | array of string | optional | the keys of the empty objects, in ascending order of their UTF-8 bytes; present only when there is one |
| `ignored` | array of string | optional | the recorded ignored keys of [spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs), in ascending order of their UTF-8 bytes; present only when there is one |

## 7. Example

The level `s0` of a COSEM multiscale image `em/fibsem-uint8` of the store
`https://example.org/c.n5/`, whose compression is
`{"type": "gzip", "level": -1, "useZlib": false}`:

```json
{
  "zarr_format": 3,
  "node_type": "array",
  "shape": [
    12,
    10,
    8
  ],
  "data_type": "uint8",
  "chunk_grid": {
    "name": "regular",
    "configuration": {
      "chunk_shape": [
        12,
        10,
        8
      ]
    }
  },
  "chunk_key_encoding": {
    "name": "v2",
    "configuration": {
      "separator": "/"
    }
  },
  "fill_value": 0,
  "codecs": [
    {
      "name": "n5_default",
      "configuration": {
        "codecs": [
          {
            "name": "transpose",
            "configuration": {
              "order": [
                2,
                1,
                0
              ]
            }
          },
          {
            "name": "bytes"
          },
          {
            "name": "gzip",
            "configuration": {
              "level": 6
            }
          }
        ]
      }
    }
  ],
  "dimension_names": [
    "x",
    "y",
    "z"
  ],
  "attributes": {
    "zarr_conventions": [
      {
        "uuid": "ad5d4c39-c69e-48f7-a3ef-4cc8c607d416",
        "schema_url": "https://d-v-b.github.io/refkv/conventions/n5/schema.json",
        "spec_url": "https://d-v-b.github.io/refkv/conventions/n5/",
        "name": "refkv_zarrified",
        "description": "The Zarr layout of a N5 source zarrified by refkv, and the source's metadata"
      }
    ],
    "refkv_zarrified": {
      "n5": {
        "attributes": {
          "transform": {
            "axes": [
              "z",
              "y",
              "x"
            ],
            "scale": [
              5.24,
              4.0,
              4.0
            ],
            "translate": [
              0.0,
              0.0,
              0.0
            ],
            "units": [
              "nm",
              "nm",
              "nm"
            ]
          },
          "pixelResolution": {
            "dimensions": [
              4.0,
              4.0,
              5.24
            ],
            "unit": "nm"
          }
        }
      }
    }
  }
}
```

# Part 2. The profile

The N5 profile of [spec/zarrify.md](../../spec/zarrify.md) is [§8](#8-n5-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 8. N5 profile

The profile was chosen because the store's root has an `attributes.json`
([§1.4](../../spec/zarrify.md#14-store-inputs)). The store is listed ([§1.5](../../spec/zarrify.md#15-listing-a-store)), and its documents are read as JSON
([§1.6](../../spec/zarrify.md#16-json-documents)): the `attributes.json` of each candidate of
[the convention §2](#2-nodes), which MUST be a
JSON object. They are read in rounds: each round is
every candidate not read yet whose candidates above it are read and are
groups, read concurrently, each document once and whole; a candidate inside
a dataset is never read. Their integer literals are kept exactly where the convention
copies them ([its §5](#5-source-metadata)),
beyond 2^53 − 1 too, in place of [§1.6](../../spec/zarrify.md#16-json-documents)'s last paragraph; every number the
convention uses is its binary64 value, as [§1.6](../../spec/zarrify.md#16-json-documents) says.

### 8.1 Rejection

The input is rejected when a rule of [§1.4](../../spec/zarrify.md#14-store-inputs)–[§1.6](../../spec/zarrify.md#16-json-documents) fails, and when the
convention gives it no layout: wherever it says that the input is
rejected, or that something MUST hold and it does not.

### 8.2 Chunks and other objects

Each chunk object is a chunk entry referencing the whole object ([§1.4](../../spec/zarrify.md#14-store-inputs)); an
object of size 0 has no entry, and its key is one of [the convention §6](#6-other-objects)'s
empty objects' keys. The block's header is not read: the output
depends only on the keys and sizes in the listing.

Every other object, and every node's `attributes.json`, is referenced whole in the same way
([the convention §6](#6-other-objects)), by an entry under the key
`refkv_source/objects/<k>` (with a `~` appended when [the convention §14](#14-the-sources-bytes)
escapes `k`'s last segment) whose `url` source is the URL of the object `k`
([§1.4](../../spec/zarrify.md#14-store-inputs)). (This is the one place where an entry's key is not its object's
key; [§1.4](../../spec/zarrify.md#14-store-inputs)'s rules otherwise apply: the sources are in ascending order of
their entries' keys, each entry referencing its object's whole range.)
`refkv_source/zarr.json` is, like the chunks, not among the documents a reader fetches
when it opens the archive ([the convention §9](#9-attributes)).

### 8.3 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the store: what it found of the source, in N5's own
terms, for a projection to read with the IR. Its JSON Schema is
[n5/description.json](description.json). The parser describes no stored array
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)): a dataset's chunks are the listing's
objects at the keys of its grid, which its document gives. The description holds none of an
output's decisions: each dataset's `zarr.json` (its data type, codecs and chunk grid,
[the convention §3](#3-datasets)), the multiscale images recognized and their `ome`
([§4](#4-multiscale-images)), the source metadata ([§5](#5-source-metadata)) and which objects are
chunks ([§6](#6-other-objects)) are the projection's, which makes them from the description and the
listing. It is a JSON object with these members:

| member | value |
|---|---|
| `nodes` | each node ([the convention §2](#2-nodes)), in the order the parser read them (by depth, then path): `path`, `kind` (`dataset`, a document with a member `dimensions`, or `group`), and `json`, its `attributes.json` as parsed, as text (its integers and strings as written, its members in order) |
| `documents` | the keys of the documents the IR holds ([N5's source model](source-model.md#elements)), in the order of `nodes` |
| `ignored` | the keys the listing ignored ([the convention §6](#6-other-objects)), where there are any |

A candidate inside a dataset is no node, and is not described: its document is never read
([§8](#8-n5-profile)).

### 8.4 Summary

This section is informative. Both implementations print a one-line JSON
summary, with these members:

| member | value |
|---|---|
| `groups` | the groups, explicit and implicit |
| `arrays` | the arrays |
| `chunks` | the number of chunk entries |
| `emptyChunks` | the chunk objects of size 0 |
| `objects` | the store's objects |
| `otherObjects` | the other objects ([the convention §6](#6-other-objects)) |
| `images` | the recognized groups, each `{"path", "convention"}` |
| `listingRequests` | the listing's requests |
| `format` | from the Rust core |
| `reads` | from the Rust core, the store run's counts: the objects read, the batches, the ranges asked and their bytes, the requests, spans and bytes read, the objects listed |
| `elements` | from the Rust core: the IR's elements |

The members are the implementations', not the convention's.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 9. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares this
convention, in an output refkv's profiles write. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below). A node
that declares it has, in its attributes, the members of a
<a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on any other node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "n5", "version": N, "source": {"url": "<U>"}, "n5": S}
```

and on any other node `{"n5": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§5](#5-source-metadata) specifies, and
[§6](#6-other-objects) for `refkv_source`: what the container's documents and listing hold for
that node, copied as [§13](#13-source-metadata-as-json) says.

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"n5"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"n5"` | [`N5Node`](#type-n5node) | optional | `S`, the root's source metadata; present only when `S` has at least one member |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"n5"` | [`N5Node`](#type-n5node) or [`N5Listing`](#type-n5listing) | required | `S`, the node's source metadata, which has at least one member: `refkv_source`'s is an `N5Listing` |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the store, ending in `/` |

It has no `size`, which only a file input has: the input is a store ([§14](#14-the-sources-bytes)).

There are no other members. The property holds no time and nothing about the program that
made the hierarchy, so that two conforming producers make equivalent
hierarchies from the same source. A separate convention records the program, on the root
only: [spec/provenance.md](../../spec/provenance.md), whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else; that layout is what a producer of the
convention writes. A reader ignores the members it does not know, and the convention's JSON Schema
accepts them without checking them.

**The source metadata node.** The group `refkv_source`, a child of the root, is the source
metadata node. It declares the convention, with its own source metadata, when it has any
([§6](#6-other-objects)). OME-NGFF readers ignore it. Producers SHOULD store its documents so
that a reader fetches them only when it opens the node (refkv writes them with the chunks, not
with the documents read when an archive is opened). The node's `zarr.json` exists only when it has
source metadata (the store's `empty` and `ignored` keys, [§14](#14-the-sources-bytes)). The
references to the source's bytes are under it too, as keys that are not nodes
([§14](#14-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§11](#11-images)) | the explicit groups [§4](#4-multiscale-images) recognizes as multiscale images |
| `zarr_conventions` | [`Declaration`](#type-declaration) | nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, including
attributes a source store had (and the conventions they declare), so it can neither collide with
nor masquerade as the target formats' metadata. A source that is itself such a hierarchy
therefore nests its own record.

## 10. Arrays

Every array's `zarr.json` is defined by this convention: it is [§3](#3-datasets)'s
[`N5Array`](#type-n5array), the `ArrayDocument` below with the members [§3](#3-datasets) gives. A
chunk whose data the store does not hold has no entry (it reads as the fill value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, which the convention gives |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | `0` |
| `codecs` | array of object | required | the array's codecs, in their order |
| `dimension_names` | array of string | required | the axes' names, in order |
| `attributes` | object | required | `{}`, or a [`Declaration`](#type-declaration) when the array has source metadata ([§9](#9-attributes)) |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `{}`, or the members the convention gives: a [`Declaration`](#type-declaration) when the group declares the convention ([§9](#9-attributes)) |

`N5Array` names the members it gives; the members it does not name are as here.

**Codec names.** Every codec the convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own (and its names for numcodecs' codecs), or the zarr-extensions registry's.
This table lists them, one row per codec, by name:

| codec | whose name | its Python package |
|---|---|---|
| `blosc` | zarr-python | zarr-python |
| `bytes` | zarr-python | zarr-python |
| `gzip` | zarr-python | zarr-python |
| `n5_default` | zarr-extensions | refkv |
| `numcodecs.zlib` | zarr-python | zarr-python |
| `transpose` | zarr-python | zarr-python |
| `zstd` | zarr-python | zarr-python |

refkv's Python package provides `n5_default` to zarr-python through the `zarr.codecs` entry
points.

## 11. Images

An image is an explicit group that [§4](#4-multiscale-images) recognizes as a multiscale image:
its attributes have the member `ome`, an OME-NGFF 0.5 object `M`, followed by those of
[§9](#9-attributes) (the convention's declaration and property) when the group declares the
convention, and no other member. Its images carry the container's own axes and level paths, so
[§4](#4-multiscale-images) defines their OME metadata itself ([`N5Ome`](#type-n5ome)), with
these types for a level's coordinate transformations:

<a id="type-scale"></a>**`Scale`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"scale"` |
| `scale` | array of number | required | one number per axis |

<a id="type-translation"></a>**`Translation`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"translation"` |
| `translation` | array of number | required | one number per axis ([§4](#4-multiscale-images)) |

## 12. Units

OME-XML unit symbols map to OME-NGFF units:

| symbol | unit |
|---|---|
| `µm` (U+00B5), `μm` (U+03BC), `um` | `micrometer` |
| `nm` | `nanometer` |
| `mm` | `millimeter` |
| `cm` | `centimeter` |
| `m` | `meter` |
| `Å` (U+00C5), `Å` (U+212B) | `angstrom` |
| `pm` | `picometer` |
| `in` | `inch` |
| `ft` | `foot` |
| `s` | `second` |
| `ms` | `millisecond` |
| `min` | `minute` |
| `h` | `hour` |

Any other symbol gives no unit (the scale is still used), but for the unit names themselves,
which [§4](#4-multiscale-images) keeps as they are.

## 13. Source metadata as JSON

The convention's source metadata is copied from the container's JSON documents
([§5](#5-source-metadata)), and from its listing ([§6](#6-other-objects)), not translated from
the source's bytes. Members copied from a JSON document of the source are copied as JSON values,
not translated: their numbers are read as [spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents)
says. A number written as an integer (no fraction or exponent) is copied exactly, every digit,
even beyond 2^53 − 1, and written back so; any other number is its binary64 value. Where the
convention uses a number in the layout, it uses the binary64 value.

The order of an object's members is not significant: producers compare JSON values
([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)), numbers by their values (an
integer exactly, every digit), strings by their characters, and a JavaScript producer cannot keep
integer-like names in place.

An integer past 2^53 − 1 in magnitude has more digits than a binary64
value holds, so a consumer that needs its exact value parses integers as
big integers. In JavaScript, `JSON.parse` with a reviver that turns into a
`BigInt` only a number whose source text (`context.source`) matches
`^-?(0|[1-9][0-9]*)$` and that lies outside −(2^53 − 1) to 2^53 − 1 (any
other number, one with a fraction or an exponent among them, stays a
binary64); an engine whose `JSON.parse` gives a reviver no source text needs
a lossless JSON parser instead. Python's `json` module reads every integer
exactly.

## 14. The source's bytes

The convention's hierarchy references the bytes it was made from, under `refkv_source`, and
records nothing of how a producer read them: no structure of the source beyond what the
convention presents. A reader that wants a value the hierarchy does not present reads it from
those bytes, by the N5 specification. The input is a store
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§1.4](../../spec/zarrify.md#14-store-inputs)). Every
object whose size `s` is not 0, and that no other entry of the hierarchy references whole (by a
range of that object from 0, of `s` bytes, as a present chunk's entry does), is the entry
`refkv_source/objects/<k>`, `k` its key escaped (below), a reference whose single range is the
whole object. The keys of the objects of size 0 are the member `empty` of `refkv_source`'s source
metadata ([§9](#9-attributes)), and the keys the listing ignores and records
([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) its member `ignored`, each in ascending
order of their UTF-8 bytes, and each present only when it is not empty. So every object of the
store is referenced whole, in one range, by an entry, or named in `empty`, and the listing is
recovered from the hierarchy.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node ([§9](#9-attributes)), present when it has source metadata: at least its `empty` or `ignored` member |
| `refkv_source/objects/<k>` | object | the reference `(i, 0, s)`, `i` the object's source | an object of the store that no other entry references whole, and whose size `s` is not 0 |

**Escaping.** A last segment that a Zarr reader would take for a node's document does not end a
key under `refkv_source/objects/`: when the last segment of `k` is `zarr.json`, `.zarray` or
`.zgroup` followed by any number (zero included) of `~`, one `~` is appended to it. So
`zarr.json` is kept at `refkv_source/objects/zarr.json~`, `a/.zgroup` at
`refkv_source/objects/a/.zgroup~`, and `zarr.json~` at `refkv_source/objects/zarr.json~~`. The
escape is one to one: a key whose last segment is one of these names followed by at least one
`~` is the object's key with one `~` removed, and every other key is the object's. No Zarr v3 or
Zarr v2 reader then opens a node under `refkv_source/objects/`.

**Checking the source** (informative). The source an archive references may change after it is made:
an object of the store replaced. The source table pins each of these references' sources
([spec/refkv.md §5.1](../../spec/refkv.md#51-pins)) with its object's size alone ([spec/zarrify.md
§1.4](../../spec/zarrify.md#14-store-inputs)). A reader that reads any range of one, a chunk's or this
entry's, fails rather than return the bytes of an object whose pin no longer holds; but a size pin
does not tell apart two objects of one size. **An object pinned by its size alone and replaced by
another of the same size is detected only in an archive made with checksums** ([spec/zarrify.md
§1.2](../../spec/zarrify.md#12-input), **Checksums**), which carries the CRC-32C of each referenced range,
each `refkv_source/objects/<k>`'s among them: reading that entry whole checks the whole object
against the bytes the archive was made from, which a size pin does not. To detect such a
replacement, make the archive with checksums.

These entries are references, not nodes. A hierarchy whose root is an array has them, and
`refkv_source/zarr.json`, as plain keys of the archive. A node of the presented hierarchy at
`refkv_source` or below it rejects the input ([§6](#6-other-objects)).
